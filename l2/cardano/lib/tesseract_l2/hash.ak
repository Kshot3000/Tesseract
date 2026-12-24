//// SHA-256 under Tesseract's domain framing, as `tesseract::wots::Sha256`:
//// `u32le(len tag) || tag || for each part: u64le(len part) || part`.
////
//// A `prefix` below is everything up to the first part's length.

use aiken/builtin.{
  append_bytearray, integer_to_bytearray, length_of_bytearray, sha2_256,
}

pub fn u64(n: Int) -> ByteArray {
  integer_to_bytearray(False, 8, n)
}

pub fn prefix(tag: ByteArray) -> ByteArray {
  append_bytearray(
    integer_to_bytearray(False, 4, length_of_bytearray(tag)),
    tag,
  )
}

/// The hash of one part.
pub fn h1(prefix: ByteArray, part: ByteArray) -> ByteArray {
  sha2_256(
    append_bytearray(
      prefix,
      append_bytearray(u64(length_of_bytearray(part)), part),
    ),
  )
}
