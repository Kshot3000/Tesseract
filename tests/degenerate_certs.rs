//! Issue #304: degenerate certificate parameters must fail closed.
//! The choosers never emit these; hand-built public fields could.
use tesseract::vote::{
    prove, telescope_search, verify_alba, verify_full, verify_telescope_with, AlbaCert, AlbaParams,
    Ballot, Committee, FullCert, TelescopeCert, TelescopeParams,
};
use tesseract::wire;

fn committee() -> Committee {
    Committee {
        keys: vec![[1; 32]],
        max_periods: 2,
        rounds_per_period: 8,
        scheme_id: 1,
    }
}
fn alba(u: usize) -> AlbaParams {
    AlbaParams {
        n_p: 10,
        n_f: 3,
        u,
        r_max: 4,
        threshold: u64::MAX,
    }
}
fn tele(n_p: usize, u: usize) -> TelescopeParams {
    TelescopeParams {
        n_p,
        n_f: 3,
        u,
        starts: 4,
        threshold: u64::MAX,
    }
}
#[derive(Clone)]
struct Dummy(u32);
impl Ballot for Dummy {
    fn seat(&self) -> u32 {
        self.0
    }
    fn wire_len(&self) -> usize {
        4
    }
    fn encode_to(&self, out: &mut Vec<u8>) -> Option<()> {
        out.extend_from_slice(&self.0.to_le_bytes());
        Some(())
    }
}

#[test]
fn zero_quorum_full_cert_is_refused() {
    let empty = FullCert { votes: vec![] };
    assert!(!verify_full(&committee(), 1, &[7; 32], 0, &empty));
    assert!(!verify_full(&committee(), 1, &[7; 32], 1, &empty));
}

#[test]
fn zero_u_alba_is_refused_everywhere() {
    let p = alba(0);
    let empty = AlbaCert {
        attempt: 0,
        votes: vec![],
    };
    assert!(!verify_alba(&committee(), &p, 1, &[7; 32], &empty));
    assert!(prove(&p, 1, &[7; 32], &[]).is_none());
    assert!(wire::decode_alba_cert(&0u32.to_le_bytes(), &p, &committee()).is_err());
}

#[test]
fn zero_u_telescope_is_refused_everywhere() {
    let p = tele(10, 0);
    let empty: TelescopeCert<Dummy> = TelescopeCert {
        start: 0,
        chain: vec![],
        votes: vec![],
    };
    assert!(!verify_telescope_with(&p, 1, &[7; 32], &empty, |_| true));
    assert_eq!(telescope_search(&p, 1, &[7; 32], &[0]).0, None);
    assert!(wire::decode_telescope(&0u32.to_le_bytes(), &p, &committee()).is_err());
}

#[test]
fn zero_bins_telescope_fails_closed_without_panic() {
    let p = tele(0, 1);
    let cert: TelescopeCert<Dummy> = TelescopeCert {
        start: 0,
        chain: vec![0],
        votes: vec![Dummy(0)],
    };
    assert!(!verify_telescope_with(&p, 1, &[7; 32], &cert, |_| true));
    assert_eq!(telescope_search(&p, 1, &[7; 32], &[0]), (None, 0));
    // 4-byte start + one 2-byte seat: decoder must refuse on params, not decode.
    let mut bytes = 0u32.to_le_bytes().to_vec();
    bytes.extend_from_slice(&0u16.to_le_bytes());
    assert!(wire::decode_telescope(&bytes, &p, &committee()).is_err());
}
