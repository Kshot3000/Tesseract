// The video's timeline, in bars of 110 BPM, shared by the music and the
// visuals so they stay in sync.
export const BPM = 110;
export const BEAT = 60 / BPM;
export const BAR = 4 * BEAT;

const at = (bars) => bars * BAR;
export const SECTIONS = {
  intro: at(0), //    hash rain, title
  chains: at(3), //   the 35 WOTS+ chains of the signature we verified
  split: at(6), //    one k=23 proof is too big; 12 groups of 3 chains (the drop)
  terminal: at(9), // the 16 Preview transactions land, one every 2 beats
  stats: at(17), //   what it cost
  scope: at(20), //   what it does and does not show (breakdown)
  outro: at(23), //   title, links
};
export const DURATION = at(26);

// When each of the 16 transaction lines appears.
export const TX_LINE_TIMES = Array.from({ length: 16 }, (_, i) => SECTIONS.terminal + BEAT * (1 + 2 * i) * 0.97);
