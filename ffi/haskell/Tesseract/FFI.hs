{-# LANGUAGE ForeignFunctionInterface #-}
{-# LANGUAGE ScopedTypeVariables #-}
-- | Haskell bindings to Tesseract's C ABI (@ffi/include/tesseract.h@).
--
-- A Cardano node's crypto layer (cardano-crypto-class) reaches libsodium
-- through foreign imports like these. This module gives the same kind of
-- access to Tesseract's post-quantum primitives:
--
--   * hash KES: generate, evolve, sign with a write-ahead checkpoint,
--     restore, verify;
--   * the iVRF: the epoch commitment, evaluation and verification;
--   * the leader check;
--   * the SLH-DSA cold key and operational certificates.
--
-- Secret keys live in Rust-owned memory behind a 'ForeignPtr'. A finalizer
-- frees them, and freeing zeroizes their secret state. Seeds pass through
-- Haskell 'ByteString's, which this module cannot zeroize. Keeping seeds
-- in mlocked memory, as cardano-crypto-class does, is left to the caller.
--
-- Verification functions are pure: the C calls they make have no side
-- effects.
--
-- A key remembers the parameters it was made with. The Rust handle stores
-- them and the C calls take none, so the parameters this module re-accepts
-- on a key (to size an output buffer) are redundant: they must match the
-- key exactly, and a mismatch is 'ErrParam' before any C call, buffer or
-- anchor reservation. Unchecked, drifted parameters whose buffer happened
-- to fit spent a one-time hash-KES slot -- and, anchored, its reservation
-- -- on a signature no verifier at the drifted shape accepts (issue #383).

-- A key may be shared between threads: each Rust handle carries its own
-- lock and calls on it serialize, so two threads asking for the same
-- hash-KES slot get one signature between them, not two. A call waits
-- for any call already running on the same key, including a period's
-- slow bottom-tree build, and a 'Reserve' callback must not use the key
-- it is reserving for. Every call that takes a handle's lock is imported
-- @safe@, even the quick accessors: an @unsafe@ call blocks its RTS
-- capability until it returns, and one waiting on a lock that an anchored
-- signature holds while its 'Reserve' callback runs in Haskell can
-- deadlock the runtime at @-N1@ (issue #264). Only lock-free calls with
-- bounded work (lengths, decodes, verifications) are @unsafe@.
--
-- Research prototype. Not audited. Not for production.
module Tesseract.FFI
  ( TessError (..)
  , abiVersion
    -- * Hash KES
  , HkesKey
  , hkesSigLen
  , hkesGenerate
  , hkesRestore
  , hkesPublicKey
  , hkesPeriod
  , hkesEvolveTo
  , hkesCheckpoint
  , hkesSign
  , hkesVerify
    -- * External monotonic anchor
  , Reserve
  , hkesSignAnchored
  , hkesRestoreAnchored
    -- * Anchored hash KES
  , hkesAnchorLen
  , hkesSlotSigLen
  , hkesAnchor
  , hkesAnchorAt
  , hkesSlotPart
  , hkesVerifyAnchor
  , hkesVerifySlot
    -- * iVRF
  , IvrfKey
  , ivrfProofLen
  , ivrfGenerate
  , ivrfCommitment
  , ivrfEval
  , ivrfVerify
    -- * Leader check
  , leaderCheck
    -- * Cold key and operational certificates
  , ColdKey
  , OpCertFields (..)
  , coldGenerate
  , coldVerKey
  , poolId
  , opCertIssue
  , opCertVerify
  , opCertFields
  ) where

import Control.Exception (SomeException, bracket, catch)
import qualified Data.ByteString as BS
import qualified Data.ByteString.Internal as BSI
import Data.ByteString.Unsafe (unsafeUseAsCStringLen)
import Data.Int (Int32)
import Data.Word (Word32, Word64, Word8)
import Foreign.C.Types (CSize (..))
import Foreign.ForeignPtr
import Foreign.Marshal.Alloc (alloca)
import Foreign.Ptr
import Foreign.Storable (peek, poke)
import System.IO.Unsafe (unsafePerformIO)

-- | Every non-success result of the C ABI.
data TessError
  = Invalid      -- ^ a verification ran and failed
  | ErrNull
  | ErrParam     -- ^ a parameter is out of range
  | ErrReuse     -- ^ hash KES: slot already signed; one-time key reuse refused
  | ErrBuffer
  | ErrDecode    -- ^ malformed encoding for these parameters
  | ErrAnchor    -- ^ the monotonic anchor refused; nothing was signed
  | ErrPanic
  | ErrUnknown Int32
  deriving (Eq, Show)

toResult :: Int32 -> Either TessError ()
toResult c = case c of
  0 -> Right ()
  1 -> Left Invalid
  -1 -> Left ErrNull
  -2 -> Left ErrParam
  -3 -> Left ErrReuse
  -4 -> Left ErrBuffer
  -5 -> Left ErrDecode
  -6 -> Left ErrAnchor
  -99 -> Left ErrPanic
  _ -> Left (ErrUnknown c)

type Bytes = Ptr Word8

-- A ByteString as (pointer, length). A fixed-size argument is checked for
-- its length first, so the C side never reads past the end.
withBytes :: BS.ByteString -> (Bytes -> CSize -> IO a) -> IO a
withBytes bs k = unsafeUseAsCStringLen bs $ \(p, n) -> k (castPtr p) (fromIntegral n)

withFixed :: Int -> BS.ByteString -> (Bytes -> IO (Either TessError a)) -> IO (Either TessError a)
withFixed n bs k
  | BS.length bs /= n = pure (Left ErrParam)
  | otherwise = withBytes bs (\p _ -> k p)

-- Allocate n bytes, let the call fill them, keep them on success.
outBytes :: Int -> (Bytes -> IO Int32) -> IO (Either TessError BS.ByteString)
outBytes n call = do
  (bs, rc) <- BSI.createAndTrim' n $ \p -> do
    rc <- call p
    pure (0, if rc == 0 then n else 0, rc)
  pure (bs <$ toResult rc)

-- Like outBytes, for calls that report the length they wrote.
outBytesLen :: Int -> (Bytes -> CSize -> Ptr CSize -> IO Int32) -> IO (Either TessError BS.ByteString)
outBytesLen cap call = alloca $ \lenP -> do
  (bs, rc) <- BSI.createAndTrim' cap $ \p -> do
    rc <- call p (fromIntegral cap) lenP
    len <- if rc == 0 then fromIntegral <$> peek lenP else pure 0
    pure (0, len, rc)
  pure (bs <$ toResult rc)

foreign import ccall unsafe "tess_abi_version" c_abi_version :: IO Word32

-- | The ABI version of the linked library.
abiVersion :: Word32
abiVersion = unsafePerformIO c_abi_version
{-# NOINLINE abiVersion #-}

-- ------------------------------------------------------------ hash KES

data CHkes

-- | A hash-KES secret key, with the (periods, slots per period) it was
-- made with. Freed, and its secret zeroized, by its finalizer.
data HkesKey = HkesKey Word32 Word64 (ForeignPtr CHkes)

foreign import ccall unsafe "tess_hkes_sig_len" c_hkes_sig_len :: Word32 -> Word64 -> IO CSize
foreign import ccall safe "tess_hkes_generate" c_hkes_generate :: Bytes -> Word32 -> Word64 -> Ptr (Ptr CHkes) -> IO Int32
foreign import ccall safe "tess_hkes_restore" c_hkes_restore :: Bytes -> Word32 -> Word64 -> Bytes -> CSize -> Ptr (Ptr CHkes) -> IO Int32
foreign import ccall unsafe "&tess_hkes_free" p_hkes_free :: FunPtr (Ptr CHkes -> IO ())
foreign import ccall safe "tess_hkes_public_key" c_hkes_public_key :: Ptr CHkes -> Bytes -> IO Int32
foreign import ccall safe "tess_hkes_period" c_hkes_period :: Ptr CHkes -> IO Word32
foreign import ccall safe "tess_hkes_evolve_to" c_hkes_evolve_to :: Ptr CHkes -> Word32 -> IO Int32
foreign import ccall safe "tess_hkes_checkpoint" c_hkes_checkpoint :: Ptr CHkes -> Bytes -> IO Int32
foreign import ccall safe "tess_hkes_sign" c_hkes_sign :: Ptr CHkes -> Word64 -> Bytes -> CSize -> Bytes -> CSize -> Ptr CSize -> Bytes -> IO Int32
foreign import ccall safe "tess_hkes_verify" c_hkes_verify :: Bytes -> Word32 -> Word64 -> Word32 -> Word64 -> Bytes -> CSize -> Bytes -> CSize -> IO Int32

stateLen :: Int
stateLen = 13

-- | Signature length for these parameters, or 0 if they are out of range.
hkesSigLen :: Word32 -> Word64 -> Int
hkesSigLen mp spp = fromIntegral (unsafePerformIO (c_hkes_sig_len mp spp))

wrapHkes :: Word32 -> Word64 -> (Ptr (Ptr CHkes) -> IO Int32)
         -> IO (Either TessError HkesKey)
wrapHkes mp spp make = alloca $ \out -> do
  poke out nullPtr
  rc <- make out
  case toResult rc of
    Left e -> pure (Left e)
    Right () -> Right . HkesKey mp spp <$> (peek out >>= newForeignPtr p_hkes_free)

-- | Generate a key from a 32-byte secret seed, at period 0.
hkesGenerate :: BS.ByteString -> Word32 -> Word64 -> IO (Either TessError HkesKey)
hkesGenerate seed mp spp = withFixed 32 seed $ \s -> wrapHkes mp spp (c_hkes_generate s mp spp)

-- | Regenerate a key from its seed and a checkpoint written by 'hkesSign'.
hkesRestore :: BS.ByteString -> Word32 -> Word64 -> BS.ByteString -> IO (Either TessError HkesKey)
hkesRestore seed mp spp st = withFixed 32 seed $ \s ->
  withBytes st $ \sp sn -> wrapHkes mp spp (c_hkes_restore s mp spp sp sn)

hkesPublicKey :: HkesKey -> IO BS.ByteString
hkesPublicKey (HkesKey _ _ fp) = withForeignPtr fp $ \k ->
  either (error . show) id <$> outBytes 32 (c_hkes_public_key k)

hkesPeriod :: HkesKey -> IO Word32
hkesPeriod (HkesKey _ _ fp) = withForeignPtr fp c_hkes_period

-- | Move forward to a period, erasing earlier periods' secrets. Never back.
hkesEvolveTo :: HkesKey -> Word32 -> IO (Either TessError ())
hkesEvolveTo (HkesKey _ _ fp) t = withForeignPtr fp $ \k -> toResult <$> c_hkes_evolve_to k t

hkesCheckpoint :: HkesKey -> IO BS.ByteString
hkesCheckpoint (HkesKey _ _ fp) = withForeignPtr fp $ \k ->
  either (error . show) id <$> outBytes stateLen (c_hkes_checkpoint k)

-- | Sign slot @offset@ of the current period. Returns the signature and
-- the checkpoint to persist durably /before/ the signature is released.
hkesSign :: HkesKey -> Word32 -> Word64 -> Word64 -> BS.ByteString
         -> IO (Either TessError (BS.ByteString, BS.ByteString))
hkesSign (HkesKey mp0 spp0 fp) mp spp offset msg
  | mp /= mp0 || spp /= spp0 = pure (Left ErrParam)
  | otherwise = withForeignPtr fp $ \k -> withBytes msg $ \m mn ->
      signInto mp spp (c_hkes_sign k offset m mn)

-- Run a signing call with room for the signature and the checkpoint.
signInto :: Word32 -> Word64 -> (Bytes -> CSize -> Ptr CSize -> Bytes -> IO Int32)
         -> IO (Either TessError (BS.ByteString, BS.ByteString))
signInto mp spp call
  | hkesSigLen mp spp == 0 = pure (Left ErrParam)
  | otherwise = do
      stP <- mallocForeignPtrBytes stateLen
      r <- withForeignPtr stP $ \st ->
        outBytesLen (hkesSigLen mp spp) $ \sig sc sl -> call sig sc sl st
      case r of
        Left e -> pure (Left e)
        Right sig -> do
          st <- withForeignPtr stP $ \p -> BS.packCStringLen (castPtr p, stateLen)
          pure (Right (sig, st))

-- | An external monotonic anchor's reservation (@src/anchor.rs@): given
-- the key's public key and a position @(period, offset)@, return 'True'
-- only once that position is durably reserved, strictly above the
-- anchor's high-water mark for the key. An exception counts as a refusal.
type Reserve = BS.ByteString -> Word32 -> Word64 -> IO Bool

type ReserveC = Ptr () -> Bytes -> Word32 -> Word64 -> IO Int32

foreign import ccall "wrapper" mkReserve :: ReserveC -> IO (FunPtr ReserveC)
foreign import ccall safe "tess_hkes_sign_anchored" c_hkes_sign_anchored :: Ptr CHkes -> FunPtr ReserveC -> Ptr () -> Word64 -> Bytes -> CSize -> Bytes -> CSize -> Ptr CSize -> Bytes -> IO Int32
foreign import ccall safe "tess_hkes_restore_anchored" c_hkes_restore_anchored :: Bytes -> Word32 -> Word64 -> Bytes -> CSize -> Word8 -> Word32 -> Word64 -> Ptr (Ptr CHkes) -> Bytes -> IO Int32

-- | 'hkesSign', reserving the position on an external monotonic anchor
-- before the signature is created. A refusal is 'ErrAnchor', and then
-- nothing is signed.
hkesSignAnchored :: HkesKey -> Reserve -> Word32 -> Word64 -> Word64 -> BS.ByteString
                 -> IO (Either TessError (BS.ByteString, BS.ByteString))
hkesSignAnchored (HkesKey mp0 spp0 fp) reserve mp spp offset msg
  | mp /= mp0 || spp /= spp0 = pure (Left ErrParam)
  | otherwise = bracket (mkReserve cb) freeHaskellFunPtr $ \f ->
    withForeignPtr fp $ \k -> withBytes msg $ \m mn ->
      signInto mp spp (c_hkes_sign_anchored k f nullPtr offset m mn)
  where
    cb _ pkP period off = do
      pk <- BS.packCStringLen (castPtr pkP, 32)
      ok <- reserve pk period off `catch` \(_ :: SomeException) -> pure False
      pure (if ok then 0 else 1)

-- | Restore under the anchor's high-water mark ('Nothing' if it has
-- reserved nothing): resumes at the mark after an image rollback, and
-- refuses ('ErrAnchor') a local checkpoint ahead of it. Also returns the
-- state the key resumed from, to persist before signing.
hkesRestoreAnchored :: BS.ByteString -> Word32 -> Word64 -> BS.ByteString -> Maybe (Word32, Word64)
                    -> IO (Either TessError (HkesKey, BS.ByteString))
hkesRestoreAnchored seed mp spp st hw = withFixed 32 seed $ \s -> withBytes st $ \sp sn -> do
  outP <- mallocForeignPtrBytes stateLen
  let (has, hp, ho) = maybe (0, 0, 0) (\(p, o) -> (1, p, o)) hw
  r <- withForeignPtr outP $ \o -> wrapHkes mp spp (\out -> c_hkes_restore_anchored s mp spp sp sn has hp ho out o)
  case r of
    Left e -> pure (Left e)
    Right k -> do
      resumed <- withForeignPtr outP $ \p -> BS.packCStringLen (castPtr p, stateLen)
      pure (Right (k, resumed))

-- | Verify a signature. 'Right' () only for a valid one.
hkesVerify :: BS.ByteString -> Word32 -> Word64 -> Word32 -> Word64 -> BS.ByteString
           -> BS.ByteString -> Either TessError ()
hkesVerify pk mp spp period offset msg sig = unsafePerformIO $
  withFixed 32 pk $ \pkp -> withBytes msg $ \m mn -> withBytes sig $ \s sn ->
    toResult <$> c_hkes_verify pkp mp spp period offset m mn s sn

-- ------------------------------------------------------------ anchored hash KES
--
-- A period anchor certifies one period's bottom root under the public key
-- and is published once per period; each header then carries only the slot
-- half (834 bytes at Cardano's parameters). Verify an anchor once, keep it,
-- and check slot halves against it.

foreign import ccall unsafe "tess_hkes_anchor_len" c_hkes_anchor_len :: Word32 -> IO CSize
foreign import ccall unsafe "tess_hkes_slot_sig_len" c_hkes_slot_sig_len :: Word64 -> IO CSize
foreign import ccall safe "tess_hkes_anchor" c_hkes_anchor :: Ptr CHkes -> Bytes -> CSize -> Ptr CSize -> IO Int32
foreign import ccall safe "tess_hkes_anchor_at" c_hkes_anchor_at :: Ptr CHkes -> Word32 -> Bytes -> CSize -> Ptr CSize -> IO Int32
foreign import ccall unsafe "tess_hkes_slot_part" c_hkes_slot_part :: Word32 -> Word64 -> Bytes -> CSize -> Bytes -> CSize -> Ptr CSize -> IO Int32
foreign import ccall safe "tess_hkes_verify_anchor" c_hkes_verify_anchor :: Bytes -> Word32 -> Bytes -> CSize -> Ptr Word32 -> IO Int32
foreign import ccall safe "tess_hkes_verify_slot" c_hkes_verify_slot :: Bytes -> CSize -> Word32 -> Word64 -> Word32 -> Word64 -> Bytes -> CSize -> Bytes -> CSize -> IO Int32

hkesAnchorLen :: Word32 -> Int
hkesAnchorLen mp = fromIntegral (unsafePerformIO (c_hkes_anchor_len mp))

hkesSlotSigLen :: Word64 -> Int
hkesSlotSigLen spp = fromIntegral (unsafePerformIO (c_hkes_slot_sig_len spp))

-- | The current period's anchor. Builds the period's bottom tree if it is
-- not built yet: call it when a period starts, off any leader slot.
hkesAnchor :: HkesKey -> Word32 -> IO (Either TessError BS.ByteString)
hkesAnchor (HkesKey mp0 _ fp) mp
  | mp /= mp0 = pure (Left ErrParam)
  | otherwise = withForeignPtr fp $ \k ->
      outBytesLen (hkesAnchorLen mp) (c_hkes_anchor k)

-- | A later period's anchor, without evolving the key.
hkesAnchorAt :: HkesKey -> Word32 -> Word32 -> IO (Either TessError BS.ByteString)
hkesAnchorAt (HkesKey mp0 _ fp) mp period
  | mp /= mp0 = pure (Left ErrParam)
  | otherwise = withForeignPtr fp $ \k ->
      outBytesLen (hkesAnchorLen mp) (c_hkes_anchor_at k period)

-- | The slot half of a full signature.
hkesSlotPart :: Word32 -> Word64 -> BS.ByteString -> Either TessError BS.ByteString
hkesSlotPart mp spp sig = unsafePerformIO $ withBytes sig $ \s sn ->
  outBytesLen (hkesSlotSigLen spp) (c_hkes_slot_part mp spp s sn)

-- | Check an anchor under a public key; its period on success.
hkesVerifyAnchor :: BS.ByteString -> Word32 -> BS.ByteString -> Either TessError Word32
hkesVerifyAnchor pk mp anchor = unsafePerformIO $ withFixed 32 pk $ \p ->
  withBytes anchor $ \a an -> alloca $ \perP -> do
    rc <- c_hkes_verify_anchor p mp a an perP
    case toResult rc of
      Left e -> pure (Left e)
      Right () -> Right <$> peek perP

-- | Check a slot half against an anchor that already passed
-- 'hkesVerifyAnchor'.
hkesVerifySlot :: BS.ByteString -> Word32 -> Word64 -> Word32 -> Word64 -> BS.ByteString
               -> BS.ByteString -> Either TessError ()
hkesVerifySlot anchor mp spp period offset msg slot = unsafePerformIO $
  withBytes anchor $ \a an -> withBytes msg $ \m mn -> withBytes slot $ \s sn ->
    toResult <$> c_hkes_verify_slot a an mp spp period offset m mn s sn

-- ------------------------------------------------------------ iVRF

data CIvrf

-- | A pool's iVRF key for one epoch, with the epoch's slot count.
data IvrfKey = IvrfKey Word64 (ForeignPtr CIvrf)

foreign import ccall unsafe "tess_ivrf_proof_len" c_ivrf_proof_len :: Word64 -> IO CSize
foreign import ccall safe "tess_ivrf_generate" c_ivrf_generate :: Bytes -> Word64 -> Word64 -> Ptr (Ptr CIvrf) -> IO Int32
foreign import ccall unsafe "&tess_ivrf_free" p_ivrf_free :: FunPtr (Ptr CIvrf -> IO ())
foreign import ccall safe "tess_ivrf_commitment" c_ivrf_commitment :: Ptr CIvrf -> Bytes -> IO Int32
foreign import ccall safe "tess_ivrf_eval" c_ivrf_eval :: Ptr CIvrf -> Word64 -> Bytes -> Bytes -> Bytes -> Bytes -> CSize -> Ptr CSize -> IO Int32
foreign import ccall unsafe "tess_ivrf_verify" c_ivrf_verify :: Bytes -> Word64 -> Word64 -> Bytes -> Bytes -> CSize -> Bytes -> Bytes -> IO Int32

ivrfProofLen :: Word64 -> Int
ivrfProofLen s = fromIntegral (unsafePerformIO (c_ivrf_proof_len s))

ivrfGenerate :: BS.ByteString -> Word64 -> Word64 -> IO (Either TessError IvrfKey)
ivrfGenerate seed epoch slots = withFixed 32 seed $ \s -> alloca $ \out -> do
  poke out nullPtr
  rc <- c_ivrf_generate s epoch slots out
  case toResult rc of
    Left e -> pure (Left e)
    Right () -> Right . IvrfKey slots <$> (peek out >>= newForeignPtr p_ivrf_free)

ivrfCommitment :: IvrfKey -> IO BS.ByteString
ivrfCommitment (IvrfKey _ fp) = withForeignPtr fp $ \k ->
  either (error . show) id <$> outBytes 32 (c_ivrf_commitment k)

-- | Evaluate at a slot index: (leader output, nonce contribution, proof).
ivrfEval :: IvrfKey -> Word64 -> Word64 -> BS.ByteString
         -> IO (Either TessError (BS.ByteString, BS.ByteString, BS.ByteString))
ivrfEval (IvrfKey slots0 fp) slots index nonce
  | slots /= slots0 = pure (Left ErrParam)
  | otherwise = withForeignPtr fp $ \k -> withFixed 32 nonce $ \n -> do
  loP <- mallocForeignPtrBytes 32
  noP <- mallocForeignPtrBytes 32
  r <- withForeignPtr loP $ \lo -> withForeignPtr noP $ \no ->
    outBytesLen (ivrfProofLen slots) $ \pf pc pl -> c_ivrf_eval k index n lo no pf pc pl
  case r of
    Left e -> pure (Left e)
    Right proof -> do
      lo <- withForeignPtr loP $ \p -> BS.packCStringLen (castPtr p, 32)
      no <- withForeignPtr noP $ \p -> BS.packCStringLen (castPtr p, 32)
      pure (Right (lo, no, proof))

-- | Verify a proof against a commitment: (leader output, nonce contribution).
ivrfVerify :: BS.ByteString -> Word64 -> Word64 -> BS.ByteString -> BS.ByteString
           -> Either TessError (BS.ByteString, BS.ByteString)
ivrfVerify c slots index nonce proof = unsafePerformIO $
  withFixed 32 c $ \cp -> withFixed 32 nonce $ \np -> withBytes proof $ \pp pn -> do
    loP <- mallocForeignPtrBytes 32
    noP <- mallocForeignPtrBytes 32
    rc <- withForeignPtr loP $ \lo -> withForeignPtr noP $ \no ->
      c_ivrf_verify cp slots index np pp pn lo no
    case toResult rc of
      Left e -> pure (Left e)
      Right () -> do
        lo <- withForeignPtr loP $ \p -> BS.packCStringLen (castPtr p, 32)
        no <- withForeignPtr noP $ \p -> BS.packCStringLen (castPtr p, 32)
        pure (Right (lo, no))

-- ------------------------------------------------------------ leader check

foreign import ccall unsafe "tess_leader_check" c_leader_check :: Bytes -> Word64 -> Word64 -> Word64 -> Word64 -> Ptr Word8 -> IO Int32

-- | Is a pool with @stake@ of @total@ the leader for this iVRF leader
-- output, at active-slot coefficient @fNum / fDen@?
leaderCheck :: BS.ByteString -> Word64 -> Word64 -> Word64 -> Word64 -> Either TessError Bool
leaderCheck out fNum fDen stake total = unsafePerformIO $ withFixed 32 out $ \o ->
  alloca $ \isP -> do
    rc <- c_leader_check o fNum fDen stake total isP
    case toResult rc of
      Left e -> pure (Left e)
      Right () -> Right . (/= 0) <$> peek isP

-- ------------------------------------------------------------ cold key

data CCold

-- | A pool's SLH-DSA cold key.
newtype ColdKey = ColdKey (ForeignPtr CCold)

data OpCertFields = OpCertFields
  { ocSchemeId :: Word8
  , ocKesPk :: BS.ByteString
  , ocCounter :: Word64
  , ocStartPeriod :: Word32
  , ocClassicalVk :: Maybe BS.ByteString
  } deriving (Eq, Show)

foreign import ccall unsafe "tess_opcert_len" c_opcert_len :: Word8 -> IO CSize
foreign import ccall safe "tess_cold_generate" c_cold_generate :: Bytes -> Ptr (Ptr CCold) -> IO Int32
foreign import ccall unsafe "&tess_cold_free" p_cold_free :: FunPtr (Ptr CCold -> IO ())
foreign import ccall safe "tess_cold_vk" c_cold_vk :: Ptr CCold -> Bytes -> IO Int32
foreign import ccall unsafe "tess_pool_id" c_pool_id :: Bytes -> Bytes -> IO Int32
foreign import ccall safe "tess_opcert_issue" c_opcert_issue :: Ptr CCold -> Word8 -> Bytes -> Bytes -> Word64 -> Word32 -> Bytes -> CSize -> Ptr CSize -> IO Int32
foreign import ccall safe "tess_opcert_verify" c_opcert_verify :: Bytes -> Bytes -> CSize -> IO Int32
foreign import ccall unsafe "tess_opcert_fields" c_opcert_fields :: Bytes -> CSize -> Ptr Word8 -> Bytes -> Ptr Word64 -> Ptr Word32 -> Ptr Word8 -> Bytes -> IO Int32

coldVkLen :: Int
coldVkLen = 32

coldGenerate :: BS.ByteString -> IO (Either TessError ColdKey)
coldGenerate seed = withFixed 32 seed $ \s -> alloca $ \out -> do
  poke out nullPtr
  rc <- c_cold_generate s out
  case toResult rc of
    Left e -> pure (Left e)
    Right () -> Right . ColdKey <$> (peek out >>= newForeignPtr p_cold_free)

coldVerKey :: ColdKey -> IO BS.ByteString
coldVerKey (ColdKey fp) = withForeignPtr fp $ \k ->
  either (error . show) id <$> outBytes coldVkLen (c_cold_vk k)

poolId :: BS.ByteString -> Either TessError BS.ByteString
poolId vk = unsafePerformIO $ withFixed coldVkLen vk $ \v -> outBytes 32 (c_pool_id v)

-- | Issue an operational certificate. The scheme id must be registered,
-- with @Just@ the classical key for 0x01\/0x02\/0x04\/0x06 and @Nothing@
-- for the post-quantum-only 0x03\/0x05\/0x07; any other pair, or a
-- present key that does not decompress as a non-weak Ed25519 point, is
-- refused before signing.
opCertIssue :: ColdKey -> Word8 -> Maybe BS.ByteString -> BS.ByteString -> Word64 -> Word32
            -> IO (Either TessError BS.ByteString)
opCertIssue (ColdKey fp) sid classical kesPk counter start =
  withForeignPtr fp $ \k -> withFixed 32 kesPk $ \kp -> do
    let cap = fromIntegral (unsafePerformIO (c_opcert_len 1))
        go hot = outBytesLen cap $ \o oc ol -> c_opcert_issue k sid hot kp counter start o oc ol
    case classical of
      Nothing -> go nullPtr
      Just vk -> withFixed 32 vk go

opCertVerify :: BS.ByteString -> BS.ByteString -> Either TessError ()
opCertVerify vk oc = unsafePerformIO $ withFixed coldVkLen vk $ \v ->
  withBytes oc $ \o on -> toResult <$> c_opcert_verify v o on

-- | Read a certificate's fields without checking its signature.
opCertFields :: BS.ByteString -> Either TessError OpCertFields
opCertFields oc = unsafePerformIO $ withBytes oc $ \o on ->
  alloca $ \sidP -> alloca $ \ctrP -> alloca $ \spP -> alloca $ \hcP -> do
    kesP <- mallocForeignPtrBytes 32
    hotP <- mallocForeignPtrBytes 32
    rc <- withForeignPtr kesP $ \kes -> withForeignPtr hotP $ \hot ->
      c_opcert_fields o on sidP kes ctrP spP hcP hot
    case toResult rc of
      Left e -> pure (Left e)
      Right () -> do
        hc <- peek hcP
        kes <- withForeignPtr kesP $ \p -> BS.packCStringLen (castPtr p, 32)
        hot <- withForeignPtr hotP $ \p -> BS.packCStringLen (castPtr p, 32)
        sid <- peek sidP
        ctr <- peek ctrP
        sp <- peek spP
        pure (Right (OpCertFields sid kes ctr sp (if hc /= 0 then Just hot else Nothing)))
