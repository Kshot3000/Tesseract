//! Issue #429: a non-UTF-8 argument used to panic inside
//! `std::env::args()`, exit 101, before any of the strict #210/#249
//! refusal logic could run. The core binaries and examples now read
//! their arguments through `tesseract::cli::args` (the wasm vectors
//! binary shares it; sigbench keeps its own copy, unit-tested there),
//! so the same command line exits 2 naming the argument, with no
//! report. This file process-tests the core binaries and examples.
//!
//! Unix-only: constructing a non-UTF-8 argument needs `OsStringExt`.
//! Examples land in `<profile>/examples/`, found the same way as in
//! `tests/example_cli.rs`.
#![cfg(unix)]

use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;
use std::process::Command;

fn example(name: &str) -> PathBuf {
    let exe = std::env::current_exe().expect("test binary path");
    for dir in exe.ancestors() {
        let p = dir.join("examples").join(name);
        if p.is_file() {
            return p;
        }
    }
    panic!(
        "example {name} not built under any ancestor of {} — run `cargo build --examples` first",
        exe.display()
    );
}

fn refuses_non_utf8(label: &str, exe: &std::path::Path, args: &[OsString]) {
    let out = Command::new(exe)
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("run {label}: {e}"));
    assert_eq!(
        out.status.code(),
        Some(2),
        "{label} must exit 2, not panic: {:?}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.stdout.is_empty(), "{label} must print no report");
    let msg = String::from_utf8(out.stderr).expect("the refusal itself is printable");
    assert!(msg.contains("not valid UTF-8"), "{label}: {msg:?}");
    assert!(msg.contains("\\xFF"), "{label} must name it: {msg:?}");
}

#[test]
fn binaries_refuse_a_non_utf8_argument() {
    let bad = OsString::from_vec(vec![0xff]);
    refuses_non_utf8(
        "sim",
        PathBuf::from(env!("CARGO_BIN_EXE_sim")).as_path(),
        std::slice::from_ref(&bad),
    );
    refuses_non_utf8(
        "netsim",
        PathBuf::from(env!("CARGO_BIN_EXE_netsim")).as_path(),
        std::slice::from_ref(&bad),
    );
    // A valid argument first does not let a later bad one through,
    // and no work starts before the whole command line is text.
    refuses_non_utf8(
        "sim",
        PathBuf::from(env!("CARGO_BIN_EXE_sim")).as_path(),
        &[OsString::from("2"), bad],
    );
}

#[test]
fn examples_refuse_a_non_utf8_argument() {
    let bad = OsString::from_vec(vec![0xff]);
    for name in [
        "aura",
        "bench",
        "certs",
        "chains",
        "diffusion",
        "gpu_grind",
        "gpu_wots",
        "sync",
        "wots_vectors",
        "wots_w256",
    ] {
        refuses_non_utf8(name, &example(name), std::slice::from_ref(&bad));
    }
}
