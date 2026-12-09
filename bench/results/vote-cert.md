    Finished `release` profile [optimized] target(s) in 0.02s
     Running `target/release/examples/certs`
vote size (hash KES, 1024 rounds/period x 64 periods): 1408 B

committee 500, 128-bit soundness, honest-failure <= 2^-40, r_max <= 2^16
| n_p (honest prover) | n_f (assured >) | u | r_max | p | cert B | vs full quorum |
|---|---|---|---|---|---|---|
| 475 | 250 | 189 | 65536 | 0.3257 | 266116 | 2.5x |
| 450 | 250 | 199 | 65536 | 0.3651 | 280196 | 2.3x |
| 450 | 300 | 267 | 65536 | 0.5145 | 375940 | 1.7x |
| 450 | 350 | 342 | 32768 | 0.6920 | 481540 | 1.3x |
| 425 | 300 | 281 | 65536 | 0.5827 | 395652 | 1.5x |
| 400 | 250 | 222 | 65536 | 0.4708 | 312580 | 1.8x |
| 375 | 125 | 95 | 32768 | 0.1868 | 133764 | 3.9x |

keygen 500 seats: 3.58745315s
cast 450 votes (incl. first bottom-tree build each): 49.34222972s
prove: 971.279308ms (attempt 1207)
lottery cert: u=267 size=375940 B verify=29.539751ms
full cert (375 votes): size=528000 B verify=40.32903ms
