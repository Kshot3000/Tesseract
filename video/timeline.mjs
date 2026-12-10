// The hype video's timeline, in bars of 128 BPM, shared by the music and
// the visuals so every cut lands on the beat.
export const BPM = 128;
export const BEAT = 60 / BPM;
export const BAR = 4 * BEAT;

const at = (bars) => bars * BAR;
export const SECTIONS = {
  open: at(0), //      the threat: Cardano and Midnight sign with elliptic curves
  swap: at(2), //      three broken parts, three hash-based replacements (riser in bar 5)
  title: at(6), //     the drop: Tesseract
  numbers: at(8), //   three pairs of measured numbers, two bars each
  midnight: at(14), // live on Midnight Preview: 14 transactions, 1, 131,072 signatures
  stress: at(20), //   the simulator's gossip attacks; common prefix held
  honest: at(24), //   breakdown: what is and is not proven
  outro: at(26), //    title, links
};
export const DURATION = at(30);

// Beat-synced moments the music accents.
export const PAIRS = [0, 1, 2].map((k) => SECTIONS.numbers + k * 2 * BAR);
export const STEPS = [0, 1, 2].map((k) => SECTIONS.midnight + k * 2 * BAR);
export const STAMPS = [0, 1, 2, 3].map((k) => SECTIONS.stress + k * 2 * BEAT);
export const LEDGER = [0, 1, 2, 3].map((k) => SECTIONS.midnight + 4 * BAR + (2 + k) * BEAT);
