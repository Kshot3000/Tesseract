//! Issue #249: the example binaries that produce published
//! bench/results numbers must refuse a command line they cannot run
//! exactly, in the #210 style — exit 2 naming the argument, no report —
//! never silently run the default bench, another scheme, a truncated
//! count or a shadowed duplicate whose numbers could then be published.
//! Every refusal case is rejected before any bench work, so this stays
//! fast; the one valid-path smoke is the cheap diffusion model.
//!
//! Examples have no `CARGO_BIN_EXE_*`; they land in
//! `<profile>/examples/` (CI builds them before testing). The test
//! binary's own depth under `<profile>/` varies by cargo version
//! (`deps/` vs `build/<pkg>/<hash>/out/`), so walk up to the profile
//! directory that holds `examples/`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn find_example(exe: &Path, name: &str) -> Option<PathBuf> {
    let filename = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    exe.ancestors()
        .map(|dir| dir.join("examples").join(&filename))
        .find(|path| path.is_file())
}

fn example(name: &str) -> PathBuf {
    let exe = std::env::current_exe().expect("test binary path");
    if let Some(path) = find_example(&exe, name) {
        return path;
    }
    panic!(
        "example {name} not built under any ancestor of {} — run `cargo build --examples` first",
        exe.display()
    );
}

#[test]
fn example_lookup_uses_platform_executable_suffix() {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("tesseract-examples-{}-{stamp}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let root = Scratch(root);
    let profile = root.0.join("release");
    let examples = profile.join("examples");
    fs::create_dir_all(&examples).unwrap();
    let extensionless = examples.join("sample");
    let windows = examples.join("sample.exe");
    fs::write(&extensionless, b"not executed").unwrap();
    fs::write(&windows, b"not executed").unwrap();

    let runner = profile.join("build/pkg/hash/out/test-runner");
    let expected = if cfg!(windows) { windows } else { extensionless };
    assert_eq!(find_example(&runner, "sample"), Some(expected));
    assert_eq!(find_example(&runner, "missing"), None);
}

fn run(name: &str, args: &[&str]) -> Output {
    Command::new(example(name))
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("run {name}: {e}"))
}

fn refuses(name: &str, cases: &[(&[&str], &str)]) {
    for (args, needle) in cases {
        let out = run(name, args);
        assert_eq!(out.status.code(), Some(2), "{name} {args:?} must exit 2");
        let msg = String::from_utf8(out.stderr).unwrap();
        assert!(
            msg.contains(needle),
            "{name} {args:?}: expected {needle:?} in {msg:?}"
        );
        assert!(
            out.stdout.is_empty(),
            "{name} {args:?} must print no report"
        );
    }
}

/// `bench` dispatched with `args().any(...)`: a typo ran the default
/// bench, two modes together silently picked the first checked, and
/// extras were ignored.
#[test]
fn bench_unknown_or_extra_modes_exit_2() {
    refuses(
        "bench",
        &[
            (&["wots-verfy"], "wots-verfy"),
            (&["wots-verify", "wots-verify-w256"], "wots-verify-w256"),
            (&["extra", "wots-verify"], "extra"),
            (&["--quick"], "--quick"),
            (&["wots-verify", "wots-verify"], "wots-verify"),
        ],
    );
}

/// The no-argument examples ignored any argument entirely (and
/// `wots_vectors` rewrote its vector files under one).
#[test]
fn no_argument_examples_refuse_arguments() {
    for name in ["aura", "certs", "chains", "wots_vectors", "wots_w256"] {
        refuses(name, &[(&["typo=1"], "typo=1"), (&["--quick"], "--quick")]);
    }
}

/// `sync kes=hashh` ran the anchored bench; unknown keys were ignored,
/// duplicates shadowed first-wins, malformed values panicked, and zero
/// counts divided by zero or reported `f64::MAX` timings.
#[test]
fn sync_malformed_arguments_exit_2() {
    refuses(
        "sync",
        &[
            (&["kes=hashh"], "unknown kes=hashh"),
            (&["kes=mldsa"], "unknown kes=mldsa"),
            (&["typo=9"], "unknown argument typo=9"),
            (&["blocks=1", "blocks=9999"], "duplicate blocks="),
            (&["blocks"], "expected key=value"),
            (&["blocks="], "non-empty"),
            (&["blocks=abc"], "blocks=abc"),
            (&["blocks=1.5"], "blocks=1.5"),
            (&["blocks=-1"], "blocks=-1"),
            (&["blocks=0"], "blocks=0"),
            (&["pools=0"], "pools=0"),
            (&["reps=0"], "reps=0"),
            (&["threads=1,,2"], "threads="),
            (&["threads=0"], "threads=0"),
            (&["threads=1,x"], "threads=x"),
        ],
    );
}

/// `diffusion` read every value as f64 and cast: `nodes=60.9` ran 60,
/// `slow=1.5 latmul=-1` printed a table, `runs=0` averaged zero blocks,
/// `nodes=0` panicked.
#[test]
fn diffusion_malformed_arguments_exit_2() {
    refuses(
        "diffusion",
        &[
            (&["typo=9"], "unknown argument typo=9"),
            (&["nodes=60", "nodes=3000"], "duplicate nodes="),
            (&["nodes"], "expected key=value"),
            (&["nodes="], "non-empty"),
            (&["nodes=abc"], "nodes=abc"),
            (&["nodes=60.9"], "nodes=60.9"),
            (&["nodes=0"], "nodes=0"),
            (&["nodes=1"], "peers < nodes"),
            (&["nodes=10", "peers=10"], "peers < nodes"),
            (&["peers=0"], "peers=0"),
            (&["runs=0"], "runs=0"),
            (&["slow=1.5"], "slow=1.5"),
            (&["slow=-0.1"], "slow=-0.1"),
            (&["slow=NaN"], "slow=NaN"),
            (&["slowmbps=0"], "slowmbps=0"),
            (&["slowmbps=inf"], "slowmbps=inf"),
            (&["latmul=-1"], "latmul=-1"),
        ],
    );
}

/// Control: a documented-shape diffusion command still runs and states
/// the configuration it was given (the heavy benches' valid paths are
/// not re-run in CI; their dispatch is the same match the refusal cases
/// exercise, and the documented invocations were inventoried in #249).
#[test]
fn diffusion_valid_arguments_still_run() {
    let out = run(
        "diffusion",
        &[
            "nodes=60",
            "peers=5",
            "runs=2",
            "slow=0.5",
            "slowmbps=10",
            "latmul=0.5",
        ],
    );
    assert!(out.status.success(), "{:?}", out.status);
    let s = String::from_utf8(out.stdout).unwrap();
    assert!(s.contains("60 relays, each dials 5 peers"), "{s}");
    assert!(s.contains("2 blocks"), "{s}");
    assert!(s.contains("latency scaled x0.5"), "{s}");
    assert!(s.contains("uplinks 50% at 10 Mbit/s"), "{s}");
}

/// Issue #251: a shape dense enough that inbound links leave a relay
/// fewer than `peers` new peers used to spin in the graph builder
/// forever (verified `timeout 3` exit 124 on each case below). It now
/// exits 2 naming the shape, with no report. Bounded wait so a
/// regression fails this test instead of hanging CI.
#[test]
fn diffusion_too_dense_shapes_exit_2_instead_of_spinning() {
    use std::process::Stdio;
    use std::time::{Duration, Instant};
    for args in [
        &["nodes=3", "peers=2", "runs=1"][..],
        &["nodes=4", "peers=3", "runs=1"],
        &["nodes=10", "peers=9", "runs=1"],
        &["nodes=10", "peers=8", "runs=1"],
    ] {
        let mut child = Command::new(example("diffusion"))
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let start = Instant::now();
        let status = loop {
            if let Some(s) = child.try_wait().unwrap() {
                break s;
            }
            if start.elapsed() > Duration::from_secs(10) {
                child.kill().unwrap();
                panic!("diffusion {args:?} still running after 10 s — dense-graph spin is back");
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        let out = child.wait_with_output().unwrap();
        assert_eq!(status.code(), Some(2), "diffusion {args:?}");
        assert!(
            out.stdout.is_empty(),
            "diffusion {args:?} must print no report"
        );
        let msg = String::from_utf8(out.stderr).unwrap();
        assert!(msg.contains("too dense"), "diffusion {args:?}: {msg:?}");
        assert!(msg.contains(args[0]) && msg.contains(args[1]), "{msg:?}");
    }
}

/// Issue #255: finite diffusion floats whose derived arithmetic leaves
/// f64. `latmul=1e308` and `slowmbps=5e-324` panicked at the
/// connectedness assert after printing the model header; finite
/// latencies/transmission times could still overflow cumulatively;
/// and the same assert conflated a genuinely disconnected graph.
/// All now exit 2 naming the arguments, with no report.
#[test]
fn diffusion_non_finite_derived_times_exit_2() {
    refuses(
        "diffusion",
        &[
            (&["latmul=1e308"], "latmul=1e308"),
            (
                &["nodes=60", "peers=5", "runs=1", "slow=1", "slowmbps=5e-324"],
                "slowmbps=5e-324",
            ),
            (
                &["nodes=60", "peers=5", "runs=1", "latmul=1e306"],
                "latmul=1e306",
            ),
            (
                &["nodes=60", "peers=5", "runs=1", "slow=1", "slowmbps=1e-305"],
                "slowmbps=1e-305",
            ),
            (&["nodes=19", "peers=1", "runs=1"], "disconnected"),
        ],
    );
}

/// Issue #255 controls: representability, not caps. Finite adoptions
/// whose sum over runs used to overflow (`runs=20 latmul=1e305`
/// printed inf/NaN rows at exit 0) now report their finite mean; an
/// unused `slowmbps` and a huge finite one still run.
#[test]
fn diffusion_representable_extremes_still_run() {
    for args in [
        &["nodes=60", "peers=5", "runs=20", "latmul=1e305"][..],
        &["nodes=60", "peers=5", "runs=1", "slow=0", "slowmbps=5e-324"],
        &["nodes=60", "peers=5", "runs=1", "slow=1", "slowmbps=1e308"],
    ] {
        let out = run("diffusion", args);
        assert!(out.status.success(), "diffusion {args:?}: {:?}", out.status);
        let s = String::from_utf8(out.stdout).unwrap();
        assert!(
            !s.contains("inf") && !s.contains("NaN"),
            "diffusion {args:?} printed a non-finite row"
        );
    }
}

/// Issue #257: `blocks=129600` did all the setup work and panicked 101
/// (period 0 holds slots 1..129600, one block per slot at most), and
/// `blocks=1 threads=1000000` exited 0 claiming a million threads ran.
/// Both now exit 2 before any work, with no report. The exact-parts
/// half (5 blocks / 4 threads used to make 3 parts) is pinned by the
/// `partition` unit test in src/ledger.rs; the heavy valid sync path is
/// not re-run in CI, as in #249.
#[test]
fn sync_impossible_shapes_exit_2() {
    refuses(
        "sync",
        &[
            (
                &["blocks=129600", "pools=1", "threads=1", "reps=1"],
                "blocks=129600",
            ),
            (
                &["blocks=18446744073709551615", "pools=1", "threads=1"],
                "blocks=18446744073709551615",
            ),
            (
                &["blocks=1", "pools=1", "threads=1000000", "reps=1"],
                "threads=1000000 blocks=1",
            ),
            (&["blocks=5", "threads=1,6"], "threads=6 blocks=5"),
        ],
    );
}

#[test]
fn gpu_grind_malformed_arguments_exit_2() {
    refuses(
        "gpu_grind",
        &[
            (&[], "usage"),
            (&["gen", "1"], "usage"),
            (&["gen", "one", "10", "/nonexistent"], "not a number"),
            (&["gen", "0", "10", "/nonexistent"], "candidates must be"),
            (&["gen", "1", "0", "/nonexistent"], "slots must be"),
            (&["gen", "1", "1048577", "/nonexistent"], "slots must be"),
            (
                &["gen", "257", "1048576", "/nonexistent"],
                "candidates must be",
            ),
            (
                &["gen", "18446744073709551615", "1048576", "/nonexistent"],
                "candidates must be",
            ),
            (&["gen", "1", "10", "/nonexistent", "7", "extra"], "usage"),
            (&["bench", "/nonexistent", "0"], "reps must be"),
            (&["score", "/nonexistent"], "usage"),
        ],
    );
}

#[test]
fn gpu_wots_malformed_arguments_exit_2() {
    refuses(
        "gpu_wots",
        &[
            (&[], "usage"),
            (&["gen"], "usage"),
            (&["gen", "ten", "/nonexistent"], "not a number"),
            (&["gen", "0", "/nonexistent"], "count must be"),
            (&["gen", "262145", "/nonexistent"], "count must be"),
            (&["gen", "1", "/nonexistent", "7", "extra"], "usage"),
            (&["bench", "/nonexistent", "0"], "reps must be"),
            (&["verify", "/nonexistent"], "usage"),
        ],
    );
}

/// Issue #397: unrepresentable example counts exit 2, not
/// capacity-overflow panic 101 (verified exit 101 on 6249c3c).
#[test]
fn unrepresentable_example_counts_exit_2() {
    let max = usize::MAX.to_string();
    refuses("sync", &[(&[&format!("pools={max}")], "cannot fit a Vec")]);
    refuses(
        "diffusion",
        &[
            (&[&format!("nodes={max}"), "peers=1"], "cannot fit a Vec"),
            (
                &["nodes=3", "peers=1", &format!("runs={max}")],
                "cannot fit a Vec",
            ),
        ],
    );
}

/// Issue #451: `wots_vectors` generated both bodies, then wrote the
/// two files one at a time with `unwrap()`, so a `wots-blake2b.json`
/// that cannot be written panicked (exit 101) only after the previous
/// `wots-sha256.json` had already been overwritten. All outputs are
/// pre-opened now. The output directory is hardcoded from
/// `CARGO_MANIFEST_DIR`, so this saves the tracked vectors and
/// restores them on drop, panic included; the other `wots_vectors`
/// invocations in the suite refuse their arguments before touching
/// the filesystem, and no other test reads these files.
#[test]
fn wots_vectors_refuses_bad_output_before_touching_previous_set() {
    struct Restore(Vec<(PathBuf, Vec<u8>)>);
    impl Drop for Restore {
        fn drop(&mut self) {
            for (path, bytes) in &self.0 {
                if path.is_dir() {
                    let _ = std::fs::remove_dir(path);
                }
                let _ = std::fs::write(path, bytes);
            }
        }
    }
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("demo/midnight-preview/vectors");
    let sha = dir.join("wots-sha256.json");
    let blake = dir.join("wots-blake2b.json");
    let tracked_sha = std::fs::read(&sha).unwrap();
    let tracked_blake = std::fs::read(&blake).unwrap();
    let _restore = Restore(vec![
        (sha.clone(), tracked_sha.clone()),
        (blake.clone(), tracked_blake.clone()),
    ]);

    std::fs::write(&sha, b"SENTINEL-PREVIOUS-SHA256-VECTORS").unwrap();
    std::fs::remove_file(&blake).unwrap();
    std::fs::create_dir(&blake).unwrap();
    let out = run("wots_vectors", &[]);
    assert_eq!(out.status.code(), Some(2), "{:?}", out.status);
    assert!(out.stdout.is_empty(), "must print no report");
    let msg = String::from_utf8(out.stderr).unwrap();
    assert!(msg.contains("wots-blake2b.json"), "{msg:?}");
    assert_eq!(
        std::fs::read(&sha).unwrap(),
        b"SENTINEL-PREVIOUS-SHA256-VECTORS",
        "previous wots-sha256.json must be intact"
    );
    assert!(blake.is_dir());

    // Control: regenerating over longer previous files is
    // byte-identical to the tracked vectors, with no tail left.
    std::fs::remove_dir(&blake).unwrap();
    std::fs::write(&sha, vec![b'x'; tracked_sha.len() + 4096]).unwrap();
    std::fs::write(&blake, vec![b'x'; tracked_blake.len() + 4096]).unwrap();
    let out = run("wots_vectors", &[]);
    assert!(out.status.success(), "{:?}: {:?}", out.status, out.stderr);
    assert_eq!(std::fs::read(&sha).unwrap(), tracked_sha);
    assert_eq!(std::fs::read(&blake).unwrap(), tracked_blake);
}
