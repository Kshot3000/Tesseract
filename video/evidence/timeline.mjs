// The evidence video's timeline, in bars of 128 BPM, shared by the music and
// the visuals so every cut lands on the beat. Same tempo, key and sound as
// the first video (../timeline.mjs); a longer arrangement with two drops.
export const BPM = 128;
export const BEAT = 60 / BPM;
export const BAR = 4 * BEAT;

const at = (bars) => bars * BAR;
export const SECTIONS = {
  open: at(0), //     the threat
  build: at(2), //    the contents of the reel, then the riser
  title: at(5), //    drop 1: Tesseract
  header: at(7), //   Fig. 2, header size, bars on the beat
  hash: at(11), //    Fig. 3, one bit in, half the bits out
  ledger: at(14), //  Fig. 4, Midnight Preview: every transaction
  consensus: at(18), // Fig. 5, Midnight's consensus, measured
  cardano: at(22), // Fig. 6, Cardano, measured at its parameters
  local: at(26), //   Fig. 7, the local machine (half-time; roll into drop 2)
  claude: at(30), //  drop 2: Fig. 8, the tests Claude ran
  claims: at(34), //  Fig. 9, thirty-six claims, each labelled
  honest: at(38), //  breakdown: what is not proven
  outro: at(40), //   title, links
};
export const DURATION = at(44);

// Moments the music accents and the visuals land on.
const beats = (t0, ks) => ks.map((k) => t0 + k * BEAT);
export const HEADER_ROWS = beats(SECTIONS.header, [1, 2, 3, 4, 5, 6, 7, 8]);
export const HEADER_RULES = beats(SECTIONS.header, [10, 11]);
export const FLIPS = beats(SECTIONS.hash, [2, 6, 8, 10]); // the first draws the grid
export const RUNS = beats(SECTIONS.ledger, [2, 4, 6, 8]);
export const TOTAL = SECTIONS.ledger + 3 * BAR;
export const SEALS = beats(SECTIONS.consensus, [1, 2, 3, 9, 10, 11]);
export const CERTS = beats(SECTIONS.cardano, [1, 2, 3, 4]);
export const STAMP = SECTIONS.cardano + 3 * BAR;
export const BENCH = beats(SECTIONS.local, [2, 4, 6, 8, 10]);
export const TILES = beats(SECTIONS.claude, [0, 2, 4, 6, 8, 10]);
export const LABELS = beats(SECTIONS.claims, [6, 7, 8, 9, 10, 11]);
