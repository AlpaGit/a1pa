// A word without case, accents or ligatures, as the engine compares words (`search::fold`), read
// one for one: French ligatures spelled out (œ as oe), combining marks dropped, lowercase, and the
// Latin letters that carry their accent in themselves (ø, ł, đ) made plain.

/** Combining marks, as the engine counts them. */
const MARKS = /[\u0300-\u036f\u1ab0-\u1aff\u1dc0-\u1dff\u20d0-\u20ff\ufe20-\ufe2f]/gu;
/** Letters no decomposition takes their accent from. */
const PLAIN = { "ø": "o", "đ": "d", "ħ": "h", "ı": "i", "ŀ": "l", "ł": "l", "ŧ": "t" };

/** `s` folded. */
export function fold(s) {
  return String(s)
    .replace(/œ/g, "oe")
    .replace(/Œ/g, "OE")
    .replace(/æ/g, "ae")
    .replace(/Æ/g, "AE")
    .normalize("NFD")
    .replace(MARKS, "")
    .toLowerCase()
    .replace(/[øđħıŀłŧ]/g, (c) => PLAIN[c]);
}
