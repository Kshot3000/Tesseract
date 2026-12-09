# Header sizes at mainnet parameters (forged and validated)

Raw output of the last section of `cargo run --release --example bench`. Each header
is forged by a pool at Cardano mainnet parameters, validated by the ledger, and
measured with `Header::size()`. Sizes are deterministic. `scripts/check_evidence.py`
checks the tables in `docs/SPEC.md` §6 and `docs/whitepaper.md` §8.1 against this file.

```
Forged and validated headers (Header::size):
  MlDsa44, PqOnly                      scheme 0x05   4693 B
  MlDsa44, Hybrid                      scheme 0x04   4757 B
  HashWots, PqOnly                     scheme 0x03   2280 B
  HashWots, Hybrid                     scheme 0x02   2344 B
  HashAnchored, PqOnly                 scheme 0x07   1598 B
  (anchored: one 727 B anchor registration per pool per KES period;
   about 6480 blocks per KES period at f = 1/20)
  HashAnchored, Hybrid                 scheme 0x06   1662 B
```
