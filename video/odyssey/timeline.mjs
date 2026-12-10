// The Odyssey video's timeline, in bars of 96 BPM, shared by the music and
// the picture so every cut lands on the beat.
export const BPM = 96;
export const BEAT = 60 / BPM;
export const BAR = 4 * BEAT;

const at = (bars) => bars * BAR;
export const SECTIONS = {
  prophecy: at(0), // the threat: a quantum computer breaks elliptic curves
  forge: at(4), //    three parts, reforged from hashes (build, riser in bar 8)
  title: at(8), //    the drop: Tesseract
  feats: at(10), //   three measured feats, two bars each
  gifts: at(16), //   the new features, two bars each
  honest: at(26), //  quiet: what is and is not proven
  outro: at(28), //   last drop, title, links
};
export const DURATION = at(32);

export const FEATS = [0, 1, 2].map((k) => SECTIONS.feats + k * 2 * BAR);
export const GIFTS = [0, 1, 2, 3, 4].map((k) => SECTIONS.gifts + k * 2 * BAR);
// The three forged parts land one per bar in the build.
export const FORGED = [0, 1, 2].map((k) => SECTIONS.forge + (k + 1) * BAR);
