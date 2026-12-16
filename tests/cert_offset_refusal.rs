//! Issue #433: certificate encoders refuse a full vote's hash-KES
//! offset past its 4-byte field. On the base, offset `1 << 32` encoded
//! byte-identically to offset 0 in the Telescope, full-collection,
//! ALBA and Peras forms, and the strict Telescope decoder accepted
//! those bytes as the offset-0 certificate.

use tesseract::hashkes::HashKesSignature;
use tesseract::peras::{PerasCert, PerasTelescopeCert, Point};
use tesseract::vote::{
    AlbaCert, Committee, FullCert, ShortVote, Support, TelescopeCert, TelescopeParams, Vote,
};
use tesseract::wire;
use tesseract::wots::LEN;

fn vote(offset: u64) -> Vote {
    Vote {
        seat: 0,
        sig: HashKesSignature {
            period: 0,
            offset,
            pub_seed: [0; 16],
            wots: vec![[0; 16]; LEN],
            bottom_path: vec![],
            top_wots: vec![[0; 16]; LEN],
            top_path: vec![],
        },
    }
}

fn telescope(v: Vote) -> TelescopeCert {
    TelescopeCert {
        start: 0,
        chain: vec![0],
        votes: vec![v],
    }
}

fn point() -> Point {
    Point {
        slot: 2,
        hash: [3; 32],
    }
}

#[test]
fn offset_past_u32_is_refused_by_every_certificate_encoder() {
    for offset in [1u64 << 32, (1 << 32) + 7, u64::MAX] {
        let v = vote(offset);
        assert_eq!(wire::encode_telescope(&telescope(v.clone())), None);
        assert_eq!(
            wire::encode_telescope(&TelescopeCert {
                start: 0,
                chain: vec![0],
                votes: vec![Support {
                    block: [9; 32],
                    vote: v.clone()
                }],
            }),
            None,
            "descendant-support ballot"
        );
        assert_eq!(
            wire::encode_full_cert(&FullCert {
                votes: vec![v.clone()]
            }),
            None
        );
        assert_eq!(
            wire::encode_alba_cert(&AlbaCert {
                attempt: 0,
                votes: vec![v.clone()]
            }),
            None
        );
        assert_eq!(
            wire::encode_peras_cert(&PerasCert {
                round: 1,
                point: point(),
                votes: vec![v.clone()]
            }),
            None
        );
        assert_eq!(
            wire::encode_peras_telescope_cert(&PerasTelescopeCert {
                round: 1,
                point: point(),
                cert: telescope(v),
            }),
            None
        );
    }
    // One bad vote among good ones refuses the whole certificate.
    let mut second = vote(1 << 32);
    second.seat = 1;
    assert_eq!(
        wire::encode_full_cert(&FullCert {
            votes: vec![vote(0), second]
        }),
        None
    );
}

#[test]
fn boundary_and_ordinary_offsets_still_encode_and_round_trip() {
    // At the width limit every form still encodes (decoding it is the
    // committee's range rule, not the encoder's).
    let v = vote(u64::from(u32::MAX));
    assert!(wire::encode_telescope(&telescope(v.clone())).is_some());
    assert!(wire::encode_full_cert(&FullCert {
        votes: vec![v.clone()]
    })
    .is_some());
    assert!(wire::encode_alba_cert(&AlbaCert {
        attempt: 0,
        votes: vec![v.clone()]
    })
    .is_some());
    assert!(wire::encode_peras_cert(&PerasCert {
        round: 1,
        point: point(),
        votes: vec![v]
    })
    .is_some());

    assert!(wire::encode_peras_telescope_cert(&PerasTelescopeCert {
        round: 1,
        point: point(),
        cert: telescope(vote(u64::from(u32::MAX))),
    })
    .is_some());
    assert!(wire::encode_telescope(&TelescopeCert {
        start: 0,
        chain: vec![0],
        votes: vec![Support {
            block: [9; 32],
            vote: vote(u64::from(u32::MAX))
        }],
    })
    .is_some());

    // The ordinary form still round-trips through the strict decoder
    // (the encoding path itself is unchanged; only the refusal in
    // front of it is new).
    let c = Committee {
        keys: vec![[1; 32]],
        max_periods: 1,
        rounds_per_period: 1,
        scheme_id: 0,
    };
    let p = TelescopeParams {
        n_p: 1,
        n_f: 0,
        u: 1,
        starts: 1,
        threshold: u64::MAX,
    };
    let bytes = wire::encode_telescope(&telescope(vote(0))).unwrap();
    let back = wire::decode_telescope(&bytes, &p, &c).unwrap();
    assert_eq!(back.votes[0].sig.offset, 0);
    assert_eq!(wire::encode_telescope(&back).unwrap(), bytes);
    // Empty certificates keep their forms.
    assert_eq!(
        wire::encode_full_cert(&FullCert { votes: vec![] }),
        Some(vec![])
    );
}

#[test]
fn node_counts_past_one_byte_are_refused_too() {
    let mut v = vote(0);
    v.sig.wots = vec![[0; 16]; 255];
    assert!(wire::encode_full_cert(&FullCert {
        votes: vec![v.clone()]
    })
    .is_some());
    v.sig.wots = vec![[0; 16]; 256];
    assert_eq!(
        wire::encode_full_cert(&FullCert {
            votes: vec![v.clone()]
        }),
        None
    );
    assert_eq!(wire::encode_telescope(&telescope(v.clone())), None);
    // Each of the full vote's other counts, and the short vote's.
    for field in 0..3 {
        let mut v = vote(0);
        match field {
            0 => v.sig.bottom_path = vec![[0; 16]; 256],
            1 => v.sig.top_wots = vec![[0; 16]; 256],
            _ => v.sig.top_path = vec![[0; 16]; 256],
        }
        assert_eq!(wire::encode_full_cert(&FullCert { votes: vec![v] }), None);
    }
    let mut short = ShortVote::from(&vote(0));
    short.sig.wots = vec![[0; 16]; 256];
    assert_eq!(
        wire::encode_telescope(&TelescopeCert {
            start: 0,
            chain: vec![0],
            votes: vec![short],
        }),
        None
    );
    let mut short = ShortVote::from(&vote(0));
    short.sig.bottom_path = vec![[0; 16]; 256];
    assert_eq!(
        wire::encode_telescope(&TelescopeCert {
            start: 0,
            chain: vec![0],
            votes: vec![short],
        }),
        None
    );
}
