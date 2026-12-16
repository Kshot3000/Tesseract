-- | Haskell test of the Tesseract C ABI, through "Tesseract.FFI".
-- Run by ffi/run-tests.sh. Seeds are fixed test values, not secrets.
module Main (main) where

import Control.Concurrent (forkIO, newEmptyMVar, putMVar, takeMVar, threadDelay)
import Control.Monad (forM, forM_, unless)
import qualified Data.ByteString as BS
import Data.Bits (xor)
import Data.Either (isRight, rights)
import Data.IORef
import Data.Word (Word32, Word64)
import System.Exit (exitFailure)
import System.Mem (performGC)
import Tesseract.FFI

mp :: Num a => a
mp = 8

spp :: Num a => a
spp = 64

main :: IO ()
main = do
  failures <- newIORef (0 :: Int)
  count <- newIORef (0 :: Int)
  let check name good = do
        modifyIORef' count (+ 1)
        unless good $ do
          modifyIORef' failures (+ 1)
          putStrLn ("FAIL " ++ name)
      ok what = either (\e -> error (what ++ ": " ++ show e)) id
      flipBit bs i = BS.take i bs <> BS.pack [BS.index bs i `xor` 1] <> BS.drop (i + 1) bs

  check "abi version" (abiVersion == 1)

  -- hash KES
  let seed = BS.replicate 32 0x11
      msg = BS.pack [104, 101, 97, 100, 101, 114]
  k <- ok "generate" <$> hkesGenerate seed mp spp
  pk <- hkesPublicKey k
  check "sig len" (hkesSigLen mp spp == 1292)
  (sig, st) <- ok "sign" <$> hkesSign k mp spp 3 msg
  check "sign length" (BS.length sig == hkesSigLen mp spp && BS.length st == 13)
  check "verify" (hkesVerify pk mp spp 0 3 msg sig == Right ())
  check "wrong message" (hkesVerify pk mp spp 0 3 (msg <> BS.singleton 0) sig == Left Invalid)
  check "wrong slot" (hkesVerify pk mp spp 0 4 msg sig == Left Invalid)
  check "truncated" (hkesVerify pk mp spp 0 3 msg (BS.init sig) == Left ErrDecode)
  check "short pk" (hkesVerify (BS.take 31 pk) mp spp 0 3 msg sig == Left ErrParam)
  check "flipped bits refused"
    (all (\i -> hkesVerify pk mp spp 0 3 msg (flipBit sig i) /= Right ()) [0 .. BS.length sig - 1])
  r1 <- hkesSign k mp spp 3 msg
  r2 <- hkesSign k mp spp 2 msg
  check "reuse refused" (fmap fst r1 == Left ErrReuse && fmap fst r2 == Left ErrReuse)
  r3 <- hkesSign k mp spp spp msg
  check "offset out of range" (fmap fst r3 == Left ErrParam)
  r4 <- hkesSign k 0 spp 5 msg
  check "bad parameters" (fmap fst r4 == Left ErrParam)
  cp <- hkesCheckpoint k
  check "checkpoint matches sign" (cp == st)

  -- restore: the slot signed before the checkpoint stays refused
  k2 <- ok "restore" <$> hkesRestore seed mp spp st
  pk2 <- hkesPublicKey k2
  check "restored pk" (pk2 == pk)
  r5 <- hkesSign k2 mp spp 3 msg
  check "restored reuse refused" (fmap fst r5 == Left ErrReuse)
  (sig6, _) <- ok "sign after restore" <$> hkesSign k2 mp spp 6 msg
  check "verify after restore" (hkesVerify pk mp spp 0 6 msg sig6 == Right ())
  bad <- hkesRestore seed mp spp (BS.take 12 st)
  check "bad checkpoint" (either (== ErrDecode) (const False) bad)

  -- evolution
  e1 <- hkesEvolveTo k 2
  p1 <- hkesPeriod k
  e2 <- hkesEvolveTo k 1
  check "evolve forward only" (e1 == Right () && p1 == 2 && e2 == Left ErrParam)
  (sigP2, _) <- ok "sign in period 2" <$> hkesSign k mp spp 0 msg
  check "verify in period 2" (hkesVerify pk mp spp 2 0 msg sigP2 == Right ())
  check "old signature still valid" (hkesVerify pk mp spp 0 3 msg sig == Right ())

  -- external monotonic anchor: an IORef standing in for a TPM counter or
  -- a separate signer
  let seedM = BS.replicate 32 0xab
  km <- ok "generate" <$> hkesGenerate seedM mp spp
  pkm <- hkesPublicKey km
  mark <- newIORef (Nothing :: Maybe (Word32, Word64))
  up <- newIORef True
  let reserve key p o = do
        avail <- readIORef up
        cur <- readIORef mark
        let above = maybe True (< (p, o)) cur
        if avail && key == pkm && above
          then writeIORef mark (Just (p, o)) >> pure True
          else pure False
      throwing _ _ _ = ioError (userError "anchor unreachable")
  (_, st3) <- ok "anchored sign 3" <$> hkesSignAnchored km reserve mp spp 3 msg
  (_, _) <- ok "anchored sign 5" <$> hkesSignAnchored km reserve mp spp 5 msg
  writeIORef up False
  d <- hkesSignAnchored km reserve mp spp 6 msg
  writeIORef up True
  t <- hkesSignAnchored km throwing mp spp 6 msg
  check "unavailable or throwing anchor signs nothing" (fmap fst d == Left ErrAnchor && fmap fst t == Left ErrAnchor)
  rolled <- ok "plain restore" <$> hkesRestore seedM mp spp st3
  q4 <- hkesSignAnchored rolled reserve mp spp 4 msg
  check "rolled-back image refused by the anchor" (fmap fst q4 == Left ErrAnchor)
  hw <- readIORef mark
  (kr, resumed) <- ok "anchored restore" <$> hkesRestoreAnchored seedM mp spp st3 hw
  cpr <- hkesCheckpoint kr
  q5 <- hkesSignAnchored kr reserve mp spp 5 msg
  q6 <- hkesSignAnchored kr reserve mp spp 6 msg
  check "anchored restore resumes at the mark"
    (hw == Just (0, 5) && resumed == cpr && fmap fst q5 == Left ErrReuse && isRight q6)
  noMark <- hkesRestoreAnchored seedM mp spp st3 Nothing
  check "history without a mark refused" (either (== ErrAnchor) (const False) noMark)

  -- anchored hash KES
  ka <- ok "generate" <$> hkesGenerate (BS.replicate 32 0x99) mp spp
  pka <- hkesPublicKey ka
  a0 <- ok "anchor" <$> hkesAnchor ka mp
  check "anchor length" (BS.length a0 == hkesAnchorLen mp && hkesSlotSigLen spp == 658)
  check "anchor verifies" (hkesVerifyAnchor pka mp a0 == Right 0)
  check "anchor flipped bits refused"
    (all (\i -> not (isRight (hkesVerifyAnchor pka mp (flipBit a0 i)))) [0 .. BS.length a0 - 1])
  (sa, _) <- ok "sign" <$> hkesSign ka mp spp 4 msg
  let slot = ok "slot part" (hkesSlotPart mp spp sa)
  check "slot half verifies" (hkesVerifySlot a0 mp spp 0 4 msg slot == Right ())
  check "slot half wrong offset" (hkesVerifySlot a0 mp spp 0 5 msg slot == Left Invalid)
  a3 <- ok "anchor at 3" <$> hkesAnchorAt ka mp 3
  _ <- hkesEvolveTo ka 3
  a3' <- ok "anchor in 3" <$> hkesAnchor ka mp
  check "anchor ahead of time is the anchor" (a3 == a3' && hkesVerifyAnchor pka mp a3 == Right 3)
  (s3, _) <- ok "sign in 3" <$> hkesSign ka mp spp 0 msg
  let slot3 = ok "slot part 3" (hkesSlotPart mp spp s3)
  check "period-3 slot against its anchor" (hkesVerifySlot a3 mp spp 3 0 msg slot3 == Right ())
  check "period-3 slot against period 0" (hkesVerifySlot a0 mp spp 3 0 msg slot3 == Left Invalid)

  -- iVRF
  let slots = 100
      nonce = BS.replicate 32 0x33
  v <- ok "ivrf generate" <$> ivrfGenerate (BS.replicate 32 0x22) 5 slots
  c <- ivrfCommitment v
  (lo, no, proof) <- ok "ivrf eval" <$> ivrfEval v slots 7 nonce
  check "proof length" (BS.length proof == ivrfProofLen slots && ivrfProofLen slots == 257)
  check "ivrf verify" (ivrfVerify c slots 7 nonce proof == Right (lo, no))
  check "ivrf wrong index" (ivrfVerify c slots 8 nonce proof == Left Invalid)
  check "ivrf index outside epoch" (ivrfVerify c slots slots nonce proof == Left ErrParam)
  check "ivrf flipped bits refused"
    (all (\i -> not (isRight (ivrfVerify c slots 7 nonce (flipBit proof i)))) [0 .. BS.length proof - 1])
  ev <- ivrfEval v slots slots nonce
  check "ivrf eval outside epoch" (either (== ErrParam) (const False) ev)

  -- the iVRF outputs agree with the C test's leader rate at f = 1/20
  big <- ok "ivrf 4000" <$> ivrfGenerate (BS.replicate 32 0x44) 0 4000
  leads <- forM [0 .. 3999] $ \i -> do
    (l, _, _) <- ok "eval" <$> ivrfEval big 4000 i (BS.replicate 32 0x55)
    pure (if leaderCheck l 1 20 1 1 == Right True then 1 else 0 :: Int)
  putStrLn ("leader check: " ++ show (sum leads) ++ " of 4000 slots led at f = 1/20 with all the stake")
  check "leader rate matches the C test" (sum leads == 221)
  check "leader bad f" (leaderCheck lo 11 20 1 10 == Left ErrParam)

  -- cold key and operational certificates
  cold <- ok "cold" <$> coldGenerate (BS.replicate 32 0x66)
  vk <- coldVerKey cold
  check "pool id" (isRight (poolId vk))
  let kes = BS.replicate 32 0x77
      hot = BS.replicate 32 0x03 -- decompresses as a non-weak Ed25519 point
  oc <- ok "issue" <$> opCertIssue cold 3 Nothing kes 9 4
  check "opcert verify" (opCertVerify vk oc == Right ())
  check "opcert fields" (opCertFields oc == Right (OpCertFields 3 kes 9 4 Nothing))
  check "opcert tampered" (opCertVerify vk (flipBit oc 2) == Left Invalid)
  check "opcert truncated" (opCertVerify vk (BS.init oc) == Left ErrDecode)
  oc2 <- ok "issue hybrid" <$> opCertIssue cold 2 (Just hot) kes 10 5
  check "hybrid opcert" (opCertVerify vk oc2 == Right ()
                         && opCertFields oc2 == Right (OpCertFields 2 kes 10 5 (Just hot)))

  -- threaded, at -N1 (issue #264): an accessor that waits on the key's
  -- lock must not block the RTS capability the anchor callback needs.
  -- The callback waits for a release only the main thread can send, so
  -- an unsafe accessor import deadlocks this instead of passing it.
  kd <- ok "gen deadlock" <$> hkesGenerate (BS.replicate 32 0x13) mp spp
  let duringAnchor offset accessor = do
        started <- newEmptyMVar
        release <- newEmptyMVar
        signDone <- newEmptyMVar
        accDone <- newEmptyMVar
        let waiting _ _ _ = putMVar started () >> takeMVar release >> pure True
        _ <- forkIO (hkesSignAnchored kd waiting mp spp offset msg >>= putMVar signDone)
        takeMVar started
        _ <- forkIO (accessor >>= putMVar accDone)
        threadDelay 200000
        putMVar release ()
        signed <- takeMVar signDone
        seen <- takeMVar accDone
        pure (isRight signed && seen)
  d1 <- duringAnchor 0 ((== 0) <$> hkesPeriod kd)
  check "period during anchor callback" d1
  d2 <- duringAnchor 1 ((== 32) . BS.length <$> hkesPublicKey kd)
  check "public key during anchor callback" d2
  d3 <- duringAnchor 2 ((== 13) . BS.length <$> hkesCheckpoint kd)
  check "checkpoint during anchor callback" d3

  -- eight Haskell threads, one slot: one signature between them
  kc <- ok "gen concurrent" <$> hkesGenerate (BS.replicate 32 0x14) mp spp
  boxes <- forM [1 .. 8 :: Int] $ \_ -> do
    box <- newEmptyMVar
    _ <- forkIO (hkesSign kc mp spp 3 msg >>= putMVar box)
    pure box
  outcomes <- forM boxes takeMVar
  check "8 Haskell threads, one slot, one signature"
    (length (rights outcomes) == 1
       && length [() | Left ErrReuse <- outcomes] == 7)

  -- an empty message is a message; parameters smaller than the key's
  -- must not spend the slot. This was ErrBuffer when the wrapper only
  -- sized a buffer from them and the C call refused it (issue #264);
  -- since issue #383 the wrapper checks them against the key first, so
  -- the refusal is ErrParam, before any C call.
  ke <- ok "gen empty" <$> hkesGenerate (BS.replicate 32 0x15) mp spp
  pke <- hkesPublicKey ke
  (sigE, _) <- ok "empty sign" <$> hkesSign ke mp spp 0 BS.empty
  check "empty message verifies" (hkesVerify pke mp spp 0 0 BS.empty sigE == Right ())
  tooSmall <- hkesSign ke 2 4 1 msg
  afterSmall <- hkesSign ke mp spp 1 msg
  check "undersized parameters spend no slot"
    (fmap fst tooSmall == Left ErrParam && isRight afterSmall)

  -- redundant handle parameters (issue #383): the Rust handle stores a
  -- key's parameters and the C calls take none, so the ones this wrapper
  -- re-accepts must match the key exactly. Unchecked, same-depth drift
  -- (5\/5 for an 8\/8 key: same tree depths, so the buffer fits) and
  -- larger drift both spent the one-time slot on a signature no verifier
  -- at the drifted shape accepts, and anchored drift consumed the anchor
  -- reservation too. Every drift below is ErrParam, and the slot, anchor
  -- or evaluation is still there for the correct parameters.
  kf <- ok "gen drift" <$> hkesGenerate (BS.replicate 32 0x16) 8 8
  pkf <- hkesPublicKey kf
  sameDepth <- hkesSign kf 5 5 7 msg
  afterSame <- hkesSign kf 8 8 7 msg
  check "same-depth drift refused, slot unspent"
    (fmap fst sameDepth == Left ErrParam
       && either (const False)
            (\(s, _) -> hkesVerify pkf 8 8 0 7 msg s == Right ()) afterSame)
  let seedG = BS.replicate 32 0x17
  kg <- ok "gen larger" <$> hkesGenerate seedG 8 8
  larger <- hkesSign kg 64 64 3 msg
  afterLarger <- hkesSign kg 8 8 3 msg
  check "larger drift refused, slot unspent"
    (fmap fst larger == Left ErrParam && isRight afterLarger)
  let seedH = BS.replicate 32 0x18
  kh <- ok "gen anchored drift" <$> hkesGenerate seedH 8 8
  reserveCalls <- newIORef ([] :: [(Word32, Word64)])
  let counting _ p o = modifyIORef' reserveCalls (++ [(p, o)]) >> pure True
  anchoredDrift <- hkesSignAnchored kh counting 5 5 3 msg
  callsAfterDrift <- readIORef reserveCalls
  anchoredOk <- hkesSignAnchored kh counting 8 8 3 msg
  callsAfterOk <- readIORef reserveCalls
  check "anchored drift reserves and spends nothing"
    (fmap fst anchoredDrift == Left ErrParam && callsAfterDrift == []
       && isRight anchoredOk && callsAfterOk == [(0, 3)])
  anchorDrift <- hkesAnchor kf 5
  anchorOk <- hkesAnchor kf 8
  check "anchor drift refused" (anchorDrift == Left ErrParam && isRight anchorOk)
  anchorAtDrift <- hkesAnchorAt kf 5 1
  anchorAtOk <- hkesAnchorAt kf 8 1
  check "anchor-at drift refused" (anchorAtDrift == Left ErrParam && isRight anchorAtOk)
  -- restored keys carry their parameters too, both restore paths
  cpG <- hkesCheckpoint kg
  kgr <- ok "restore drift" <$> hkesRestore seedG 8 8 cpG
  restoredDrift <- hkesSign kgr 5 5 4 msg
  restoredOk <- hkesSign kgr 8 8 4 msg
  check "restored key drift refused, slot unspent"
    (fmap fst restoredDrift == Left ErrParam && isRight restoredOk)
  cpH <- hkesCheckpoint kh
  (khr, _) <- ok "anchored restore drift"
    <$> hkesRestoreAnchored seedH 8 8 cpH (Just (0, 3))
  resumedDrift <- hkesSign khr 5 5 4 msg
  resumedOk <- hkesSign khr 8 8 4 msg
  check "anchored-restored key drift refused, slot unspent"
    (fmap fst resumedDrift == Left ErrParam && isRight resumedOk)
  vf <- ok "ivrf drift" <$> ivrfGenerate (BS.replicate 32 0x19) 5 slots
  ivrfDrift <- ivrfEval vf 65 7 nonce
  ivrfOk <- ivrfEval vf slots 7 nonce
  check "ivrf drift refused"
    (either (== ErrParam) (const False) ivrfDrift && isRight ivrfOk)

  -- finalizers: many keys allocated and dropped, then collected
  forM_ [1 .. 200 :: Int] $ \i -> do
    kk <- ok "gen" <$> hkesGenerate (BS.replicate 32 (fromIntegral i)) 4 8
    _ <- hkesSign kk 4 8 0 msg
    pure ()
  performGC
  check "after GC" True

  n <- readIORef count
  f <- readIORef failures
  putStrLn ("Haskell ABI test: " ++ show n ++ " checks, " ++ show f ++ " failures")
  unless (f == 0) exitFailure
