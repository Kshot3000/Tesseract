//! The command-line boundary shared by the binaries and examples
//! (issue #429).
//!
//! Every strict command line here refuses a command it cannot run
//! exactly — exit 2 naming the argument, no report (issues #210 and
//! #249). Reading the arguments with `std::env::args()` put one
//! malformed command line outside those rules: an argument that is
//! not valid UTF-8 panics inside the standard library, exit 101,
//! before any refusal logic runs.
//!
//! [`args`] is where arguments enter the core binaries, the
//! examples, and the wasm vectors binary: it reads `args_os`,
//! skips the program name, and exits 2 naming the first argument
//! that is not valid UTF-8. The name is the `OsString` debug form,
//! escaped, so the refusal itself is always printable. A non-UTF-8
//! path argument is refused the same way; it was never usable
//! through `env::args()`, and the parsers behind this boundary are
//! text everywhere else. Sigbench does not depend on this crate and
//! keeps the same boundary in `bench/src/cli.rs`. The one Rust
//! command line outside this class is `demo/midnight-preview/native`:
//! its own workspace, not in CI, and it panics on missing or
//! malformed arguments generally, so it makes no exit-2 promise.

use std::ffi::OsString;

/// The process arguments after the program name, as text. Exits 2,
/// naming the argument, if any of them is not valid UTF-8.
pub fn args() -> Vec<String> {
    match utf8(std::env::args_os().skip(1)) {
        Ok(args) => args,
        Err(bad) => {
            eprintln!("argument {bad:?} is not valid UTF-8");
            std::process::exit(2);
        }
    }
}

/// Convert every argument to text, or return the first one that is
/// not valid UTF-8.
fn utf8(raw: impl IntoIterator<Item = OsString>) -> Result<Vec<String>, OsString> {
    raw.into_iter().map(OsString::into_string).collect()
}

#[cfg(test)]
mod tests {
    use super::utf8;
    use std::ffi::OsString;

    #[test]
    fn text_arguments_pass_through_in_order() {
        assert_eq!(utf8(Vec::<OsString>::new()), Ok(vec![]));
        assert_eq!(
            utf8([OsString::from("pools=10"), OsString::from("µs")]),
            Ok(vec!["pools=10".to_string(), "µs".to_string()])
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_first_non_utf8_argument_is_the_one_named() {
        use std::os::unix::ffi::OsStringExt;
        let bad = OsString::from_vec(vec![0xff]);
        let later = OsString::from_vec(vec![0xfe]);
        assert_eq!(
            utf8([OsString::from("pools=10"), bad.clone(), later]),
            Err(bad)
        );
        // A valid prefix does not rescue a truncated sequence.
        let truncated = OsString::from_vec(b"pools=\xc2".to_vec());
        assert_eq!(utf8([truncated.clone()]), Err(truncated));
    }
}
