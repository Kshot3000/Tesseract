   Compiling tesseract v0.1.0 (/home/user/Tesseract)
    Finished `release` profile [optimized] target(s) in 2.50s
     Running `target/release/examples/certs`
vote size (hash KES, 1024 rounds/period x 64 periods): 1408 B

committee 500, 128-bit soundness, honest failure <= 2^-40, at most 2^16 attempts/starts
| n_p | n_f | full quorum (n_p votes) B | lottery: votes | lottery B | telescope: chain u | starts | distinct votes (mean of 20) | telescope B | prover hashes (mean) |
|---|---|---|---|---|---|---|---|---|---|
| 475 | 250 | 668800 | 189 | 266116 | 144 | 6999 | 124 | 175447 | 41107 |
| 450 | 250 | 633600 | 199 | 280196 | 157 | 10600 | 132 | 185470 | 31435 |
| 450 | 300 | 633600 | 267 | 375940 | 228 | 10240 | 178 | 251577 | 69622 |
| 450 | 350 | 633600 | 342 | 481540 | 367 | 33455 | 252 | 355484 | 452692 |
| 425 | 300 | 598400 | 281 | 395652 | 265 | 17848 | 200 | 282204 | 186219 |
| 400 | 250 | 563200 | 222 | 312580 | 196 | 42849 | 155 | 219129 | 187130 |
| 375 | 125 | 528000 | 95 | 133764 | 84 | 6168 | 76 | 106828 | 15624 |

keygen 500 seats: 3.747706181s
cast 450 votes (incl. first bottom-tree build each): 49.629543136s
lottery:   u=267 size=375940 B prove=68.290581ms (attempt 928) verify=28.91066ms
telescope: u=228 distinct votes=184 size=259532 B prove=8.916079ms (start 54) verify=19.677996ms
full cert (375 votes): size=528000 B verify=42.271452ms
