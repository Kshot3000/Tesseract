//! One attestor's signing tool: it signs what the attestor saw given back on
//! Midnight, for the Cardano contract.
//!
//!     l2attestor <dir> key <rollup>
//!     l2attestor <dir> sign <rollup> <number> <key> <lovelace>
//!
//! `key` prints what the settlement record holds for this attestor, and makes
//! its secret, `<dir>/secret`, if there is none. `sign` prints a signature on
//! entry `number` of the Midnight contract's `returns`. Each takes some
//! seconds, since the whole key is made again.
//!
//! Two different returns signed under one number give the key away for that
//! number, so `<dir>/signed` keeps what was signed, and must never be lost or
//! copied to a second machine that signs too. Sign only what is final on
//! Midnight.
//!
//! Test networks only.

use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::Path;
use std::process::ExitCode;

use tesseract_l2::defaults::ATTESTOR_DEPTH;
use tesseract_l2::hash::{fixed, hex, Hash};
use tesseract_l2::key::AttestorKey;

type Res<T> = Result<T, String>;

/// Write `path` for good, unless it is there already. False if it is.
fn keep(path: &Path, text: &str) -> Res<bool> {
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    let made = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path);
    let mut file = match made {
        Err(e) if e.kind() == ErrorKind::AlreadyExists => return Ok(false),
        made => made.map_err(fail)?,
    };
    file.write_all(text.as_bytes()).map_err(fail)?;
    file.sync_all().map_err(fail)?;
    // The file's name is kept by its directory.
    File::open(path.parent().unwrap())
        .and_then(|d| d.sync_all())
        .map_err(fail)?;
    Ok(true)
}

fn read(path: &Path) -> Res<String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn attestor(dir: &Path, rollup: &str) -> Res<AttestorKey> {
    let secret: Hash = fixed(&read(&dir.join("secret"))?).map_err(|_| "bad secret file")?;
    let rollup: [u8; 28] = fixed(rollup)?;
    Ok(AttestorKey::new(&secret, &rollup, ATTESTOR_DEPTH))
}

/// Remember that return `number` of `rollup` is this one, or refuse.
fn promise(dir: &Path, rollup: &str, number: u64, key: &Hash, amount: u64) -> Res<()> {
    let file = dir.join("signed").join(format!("{rollup}-{number}"));
    let text = format!("{} {amount}", hex(key));
    if keep(&file, &text)? || read(&file)? == text {
        Ok(())
    } else {
        Err(format!("already signed another return as number {number}"))
    }
}

fn run(args: &[&str]) -> Res<String> {
    match args {
        [dir, "key", rollup] => {
            let dir = Path::new(dir);
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir.join("signed"))
                .map_err(|e| format!("{}: {e}", dir.display()))?;
            let mut secret: Hash = [0; 32];
            File::open("/dev/urandom")
                .and_then(|mut f| f.read_exact(&mut secret))
                .map_err(|e| format!("no randomness: {e}"))?;
            keep(&dir.join("secret"), &hex(&secret))?;
            Ok(hex(&attestor(dir, rollup)?.commitment()))
        }
        [dir, "sign", rollup, number, key, amount] => {
            let dir = Path::new(dir);
            let num = |s: &str| s.parse().map_err(|_| format!("not a number: {s}"));
            let (number, key, amount) = (num(number)?, fixed(key)?, num(amount)?);
            let mut a = attestor(dir, rollup)?;
            promise(dir, &rollup.to_lowercase(), number, &key, amount)?;
            let sig = a
                .sign(number, &key, amount)
                .map_err(|e| format!("cannot sign: {e:?}"))?;
            Ok(hex(&sig))
        }
        _ => Err("usage: l2attestor <dir> key <rollup> | \
                  l2attestor <dir> sign <rollup> <number> <key> <lovelace>"
            .into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args.iter().map(String::as_str).collect::<Vec<_>>()) {
        Ok(out) => {
            println!("{out}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_promised_once() {
        let dir = std::env::temp_dir().join(format!("l2attestor-{}", std::process::id()));
        fs::create_dir_all(dir.join("signed")).unwrap();
        let (a, b) = ("aa".repeat(28), "bb".repeat(28));
        assert_eq!(promise(&dir, &a, 0, &[1; 32], 5), Ok(()));
        assert_eq!(promise(&dir, &a, 0, &[1; 32], 5), Ok(()), "the same again");
        assert!(promise(&dir, &a, 0, &[1; 32], 6).is_err());
        assert!(promise(&dir, &a, 0, &[2; 32], 5).is_err());
        assert_eq!(promise(&dir, &a, 1, &[2; 32], 5), Ok(()));
        assert_eq!(promise(&dir, &b, 0, &[2; 32], 5), Ok(()));
        // Cut off while writing: nothing was signed, but nobody can tell.
        fs::write(dir.join("signed").join(format!("{a}-2")), "").unwrap();
        assert!(promise(&dir, &a, 2, &[1; 32], 5).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }
}
