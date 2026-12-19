vote size (hash KES, 1024 rounds/period x 64 periods): 1408 B
short vote (slot half only): 726 B; period anchor, once per seat per period: 694 B

committee 500, 128-bit soundness, honest failure <= 2^-40, at most 2^16 attempts/starts
| n_p | n_f | full quorum (n_p votes) B | lottery: votes | lottery B | telescope: chain u | starts | distinct votes (mean of 20) | telescope B | telescope, short votes B | prover hashes (mean) |
|---|---|---|---|---|---|---|---|---|---|---|
| 475 | 250 | 668800 | 189 | 266116 | 144 | 6999 | 124 | 175447 | 90606 | 41107 |
| 450 | 250 | 633600 | 199 | 280196 | 157 | 10600 | 132 | 185470 | 95787 | 31435 |
| 450 | 300 | 633600 | 267 | 375940 | 228 | 10240 | 178 | 251577 | 129942 | 69622 |
| 450 | 350 | 633600 | 342 | 481540 | 367 | 33455 | 252 | 355484 | 183654 | 452692 |
| 425 | 300 | 598400 | 281 | 395652 | 265 | 17848 | 200 | 282204 | 145770 | 186219 |
| 400 | 250 | 563200 | 222 | 312580 | 196 | 42849 | 155 | 219129 | 113180 | 187130 |
| 375 | 125 | 528000 | 95 | 133764 | 84 | 6168 | 76 | 106828 | 55166 | 15624 |

keygen 500 seats: 3.620469711s
cast 450 votes (incl. first bottom-tree build each): 52.325476174s
lottery:   u=267 size=375940 B prove=68.032932ms (attempt 928) verify=28.983964ms
telescope: u=228 distinct votes=184 size=259532 B prove=9.128009ms (start 54) verify=20.641264ms
register 500 anchors: 27.426049ms (694 B each, 347000 B for the committee per period)
telescope, short votes: distinct votes=184 size=134044 B prove=8.915219ms verify=10.235406ms
saved per certificate: 125488 B; anchors pay for themselves after 2.8 certificates per period seen by the same verifier
full cert (375 votes): size=528000 B verify=40.61439ms

---

Cross-reference (2026-12-18, issue #515): this file is left unmodified as the historical
500-seat record (earlier tree and machine). The same certificate machinery, re-measured on
alien at the committee scales the Leios design reports (CIP-164 Table 7 N_c = 900 at
tau = 0.75; the 500-seat technical-report floor; simulation-observed 448/208; the 1500
everyone-votes bracket), is in bench/results/leios-cert-scales.md.
