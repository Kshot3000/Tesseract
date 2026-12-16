//! Strict command line for the signature bench (issue #249, the #210
//! rules). The old parsing took `--quick` by `any()` and `--json` by
//! position: a typo'd `--quik` silently ran the full bench, an unknown
//! flag was ignored, a trailing `--json` with no path wrote no JSON,
//! and duplicates were shadowed first-wins — publishable numbers from
//! a command other than the one stated.
//!
//! Kept dependency-free in its own module so its tests can run even
//! where the vendored liboqs build cannot (it needs libclang). CI's
//! sigbench job installs libclang and builds/tests the whole crate
//! (issue #259).

use std::ffi::OsString;

pub const USAGE: &str = "usage: tesseract-sigbench [--quick] [--json out.json]";

/// The process arguments after the program name, as text (issue
/// #429). `std::env::args()` panics inside the standard library on
/// an argument that is not valid UTF-8, before [`parse`] can refuse
/// it; this exits 2 naming the first such argument instead, in its
/// escaped debug form so the refusal is always printable. The core
/// crate carries the same boundary in `src/cli.rs`; this crate does
/// not depend on the core crate and this module is dependency-free,
/// so it keeps its own copy.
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

/// Parse `[--quick] [--json out.json]` in either order. Anything else —
/// unknown, duplicate, or a `--json` without its path — is an error
/// naming the argument.
pub fn parse(args: &[String]) -> Result<(bool, Option<String>), String> {
    let mut quick = false;
    let mut json_out: Option<String> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--quick" if !quick => quick = true,
            "--json" if json_out.is_none() => {
                let Some(p) = it.next() else {
                    return Err(format!("--json needs an output path — {USAGE}"));
                };
                if p == "--quick" || p == "--json" {
                    return Err(format!("--json needs an output path, got {p} — {USAGE}"));
                }
                json_out = Some(p.clone());
            }
            "--quick" | "--json" => return Err(format!("duplicate {a} — give it once")),
            other => return Err(format!("unknown argument {other} — {USAGE}")),
        }
    }
    Ok((quick, json_out))
}

#[cfg(test)]
mod tests {
    use super::{parse, utf8};
    use std::ffi::OsString;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn documented_invocations_parse() {
        assert_eq!(parse(&args(&[])), Ok((false, None)));
        assert_eq!(parse(&args(&["--quick"])), Ok((true, None)));
        assert_eq!(
            parse(&args(&["--json", "results/my-machine.json"])),
            Ok((false, Some("results/my-machine.json".to_string())))
        );
        assert_eq!(
            parse(&args(&["--json", "out.json", "--quick"])),
            Ok((true, Some("out.json".to_string())))
        );
        assert_eq!(
            parse(&args(&["--quick", "--json", "out.json"])),
            Ok((true, Some("out.json".to_string())))
        );
    }

    #[test]
    fn malformed_arguments_are_named_errors() {
        for (v, needle) in [
            (&["--quik"][..], "--quik"),
            (&["typo"], "typo"),
            (&["--quick", "extra"], "extra"),
            (&["--json"], "--json needs an output path"),
            (&["--json", "--quick"], "--json needs an output path"),
            (&["--quick", "--quick"], "duplicate --quick"),
            (
                &["--json", "a.json", "--json", "b.json"],
                "duplicate --json",
            ),
            (&["--json=a.json"], "--json=a.json"),
        ] {
            let e = parse(&args(v)).expect_err("must refuse");
            assert!(e.contains(needle), "{v:?}: expected {needle:?} in {e:?}");
        }
    }

    #[test]
    fn text_arguments_pass_through_in_order() {
        assert_eq!(utf8(Vec::<OsString>::new()), Ok(vec![]));
        assert_eq!(
            utf8([OsString::from("--quick")]),
            Ok(vec!["--quick".to_string()])
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_first_non_utf8_argument_is_the_one_named() {
        use std::os::unix::ffi::OsStringExt;
        let bad = OsString::from_vec(vec![0xff]);
        assert_eq!(utf8([OsString::from("--quick"), bad.clone()]), Err(bad));
    }
}
