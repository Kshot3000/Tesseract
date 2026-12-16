//! Issue #455: the vectors binary pre-opens every output before any
//! generation work, so an unwritable late file is refused with exit 2
//! naming the path while the previous vector set is still intact,
//! instead of panicking after earlier files were already overwritten.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "tesseract-vectors-455-{}-{name}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(dir: &PathBuf, mainnet: bool) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_vectors"));
    cmd.arg(dir);
    if mainnet {
        cmd.arg("--mainnet");
    }
    cmd.output().unwrap()
}

#[test]
fn late_unwritable_output_refuses_before_touching_the_previous_set() {
    let dir = scratch("late");
    fs::create_dir_all(dir.join("anchored")).unwrap();
    fs::create_dir_all(dir.join("wots/expected.json")).unwrap();
    fs::write(
        dir.join("anchored/genesis.bin"),
        b"SENTINEL-PREVIOUS-GENESIS",
    )
    .unwrap();

    let out = run(&dir, false);
    assert_eq!(
        out.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("expected.json"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        fs::read(dir.join("anchored/genesis.bin")).unwrap(),
        b"SENTINEL-PREVIOUS-GENESIS"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn unwritable_mainnet_json_refuses_before_any_work() {
    let dir = scratch("mainnet");
    fs::create_dir_all(dir.join("anchored")).unwrap();
    fs::create_dir_all(dir.join("mainnet.json")).unwrap();
    fs::write(dir.join("anchored/genesis.bin"), b"SENTINEL").unwrap();

    let out = run(&dir, true);
    assert_eq!(
        out.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("mainnet.json"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        fs::read(dir.join("anchored/genesis.bin")).unwrap(),
        b"SENTINEL"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn successful_run_replaces_longer_previous_files_with_no_tail() {
    let dir = scratch("ok");
    fs::create_dir_all(dir.join("anchored")).unwrap();
    // Longer than the real genesis and expected.json, so a missing
    // truncation would leave a visible tail.
    fs::write(dir.join("anchored/genesis.bin"), vec![b'x'; 200_000]).unwrap();
    fs::write(dir.join("anchored/expected.json"), vec![b'x'; 200_000]).unwrap();

    let out = run(&dir, false);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    for kes in ["anchored", "wots"] {
        for name in [
            "genesis.bin",
            "blocks.bin",
            "bad-registration.bin",
            "next.bin",
            "expected.json",
        ] {
            let bytes = fs::read(dir.join(kes).join(name)).unwrap();
            assert!(!bytes.is_empty(), "{kes}/{name} empty");
        }
    }
    // The two seeded files shrank below their previous length: no tail.
    assert!(
        fs::metadata(dir.join("anchored/genesis.bin"))
            .unwrap()
            .len()
            < 200_000
    );
    assert!(
        fs::metadata(dir.join("anchored/expected.json"))
            .unwrap()
            .len()
            < 200_000
    );
    let expected = fs::read_to_string(dir.join("anchored/expected.json")).unwrap();
    assert!(expected.trim_end().ends_with('}'), "{expected}");
    let _ = fs::remove_dir_all(&dir);
}
