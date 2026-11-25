// The waiting line, the same as the window's and the terminal's (`alpaa_engine::waiting`): while a
// turn waits for its first word, thinks, or waits between two steps, a verb drawn for the turn
// ("Mijotant…", "Julienning…") and how long it has run, from when the engine began it (else
// the journal's dates); a long turn keeps its duration under the reply that ended it. The verb's
// look (a small mark that turns, its letters lit in turn) is the stylesheet's, still under
// reduced motion.

const BOOT = globalThis.A1PA_BOOT || {};
/** The verbs' text names, in the engine's order (`waiting::verb_index`). */
const VERBS = BOOT.verbs || [];
/** The note a turn resumed after a restart opens with. */
const RESUMED = (BOOT.notes || {}).resumed;
/** A turn that ran at least this long keeps its duration shown once it ends. */
const KEPT_AFTER_MS = BOOT.kept_after_ms ?? 10000;

/** Whether a message opens a turn: the user's, or a resumed turn's note. */
function opens(r) {
  return r.kind === "user" || (r.kind === "note" && r.text === RESUMED);
}

/** The first page of the message whose page `r` is. */
function firstPage(roots, r) {
  for (let before = roots.get(r.i - 1); before && before.more && before.kind === r.kind; before = roots.get(r.i - 1)) r = before;
  return r;
}

/** The message the latest turn opened with, among the messages loaded (a map by index). */
export function opener(roots) {
  let last = -1;
  for (const i of roots.keys()) if (i > last) last = i;
  for (let i = last; roots.has(i); i--) {
    const r = roots.get(i);
    if (opens(r)) return firstPage(roots, r);
  }
  return null;
}

/** Where the verb of the turn opened by message `first` of `conversation` stands: FNV-1a over
 *  the conversation's id and the message's index (8 bytes, little-endian), as the engine draws. */
export function verbIndex(conversation, first) {
  const bytes = [...new TextEncoder().encode(conversation)];
  let f = BigInt(first);
  for (let k = 0; k < 8; k++) {
    bytes.push(Number(f & 0xffn));
    f >>= 8n;
  }
  let h = 0xcbf29ce484222325n;
  for (const b of bytes) {
    h ^= BigInt(b);
    h = (h * 0x100000001b3n) & 0xffffffffffffffffn;
  }
  return Number(h % BigInt(Math.max(1, VERBS.length)));
}

/** The text name of that verb (`t` says it in the interface's language). */
export function verbName(conversation, first) {
  return VERBS[verbIndex(conversation, first)] || "thinking";
}

/** How long a turn has run, as every interface says it: "4 s", "1 min 12", "1 h 03". */
export function elapsed(ms) {
  const s = Math.floor(Math.max(0, ms) / 1000);
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const pad = (n) => String(n).padStart(2, "0");
  if (h === 0 && m === 0) return `${s % 60} s`;
  if (h === 0) return `${m} min ${pad(s % 60)}`;
  return `${h} h ${pad(m)}`;
}

/** When the elapsed text of a turn `ms` long next changes, in ms from now. */
export function changesIn(ms) {
  const step = ms < 3600000 ? 1000 : 60000;
  return step - (Math.max(0, ms) % step);
}

/** The turn at work: the message it opened with (its verb's seed) and when it began, as the
 *  engine says it (`began`: { at, opener }), else as the journal tells; message 0 when neither
 *  names it. */
export function atWork(began, roots) {
  const journal = opener(roots);
  if (began) return { i: began.opener ?? (journal ? journal.i : 0), at: began.at };
  return journal ? { i: journal.i, at: journal.date } : null;
}

/** Whether a message is a step of the agent: a call to a tool, or what it answered. */
const step = (r) => r.kind === "tool" || r.kind === "echo";

/** How long the turn ended by the message starting at `first` ran, when that message is the
 *  turn's last and the turn ran long enough, to the last page of this one; the engine's rule
 *  (`waiting::kept`), case for case. `seen`: when the engine began each turn this phone saw at
 *  work, in order (`began`, in memory only): the latest one opened at or before `first` began
 *  this turn, whatever was sent into it since. A turn older than all of them counts from the
 *  message it opened with, unless the journal cannot tell: a message that follows a step of the
 *  agent may have been sent into a turn at work, and then nothing shows rather than a wrong
 *  time. `over`: no turn is at work. Imported turns keep nothing. */
export function kept(roots, first, over, seen = []) {
  let last = roots.get(first);
  if (!last) return null;
  while (last.more) {
    last = roots.get(last.i + 1);
    if (!last) return null;
  }
  const next = roots.get(last.i + 1);
  const endedHere = next ? opens(next) : over;
  if (!endedHere || last.imported) return null;
  let lived = null;
  for (let k = seen.length - 1; k >= 0 && !lived; k--) {
    const b = seen[k];
    if (b.at <= last.date && b.opener != null && b.opener <= first) lived = b;
  }
  // A turn this phone did not see may have opened after that one (a link lost a while): a
  // message that opened a turn for sure, after a message that is no step, says so.
  const missed = (from) => {
    for (let i = from + 1; i < first; i++) {
      const r = roots.get(i);
      const before = roots.get(i - 1);
      if (r && opens(r) && before && !step(before) && before.kind !== "user") return true;
    }
    return false;
  };
  let since;
  if (lived) {
    if (missed(lived.opener)) return null;
    since = lived.at;
  } else if (seen.some((b) => b.at <= last.date)) {
    // Seen at work on this phone, its opener not known: the journal is no surer.
    return null;
  } else {
    // Back to the message the turn opened with, through what is loaded: a gap leaves it unknown.
    let from = null;
    for (let i = first - 1; roots.has(i) && !from; i--) {
      const r = roots.get(i);
      if (r.imported || opens(r)) from = r;
    }
    if (!from || from.imported) return null;
    const before = roots.get(from.i - 1);
    if (before && step(before)) return null;
    since = from.date;
  }
  const ms = last.date - since;
  return ms >= KEPT_AFTER_MS ? ms : null;
}

/** The ids of the images a `generate_image` result names (`kept at <path>/<id>.png`, or `.jpg`
 * or `.webp` as the provider made it: the engine's `image_gen::made_in`, the same cases). */
export function madeIn(text) {
  const out = [];
  for (const m of text.matchAll(/kept at [^\n]*?[\\/]([0-9a-f]{32})\.(?:png|jpg|webp)(?![0-9A-Za-z])/g)) out.push(m[1]);
  return out;
}

/** The images a `show_image` result names, each `{ id, w, h }` (`kept at <path>/<id>.png (WxH)`,
 * the extension of its type; its size 0 when unsaid: the engine's `image_gen::kept_in`). */
export function shownIn(text) {
  const out = [];
  const kept = /kept at [^\n]*?[\\/]([0-9a-f]{32})\.(?:png|jpg|webp|gif|bmp|tiff)(?![0-9A-Za-z])(?: \((\d+)x(\d+)\))?/g;
  for (const m of text.matchAll(kept)) out.push({ id: m[1], w: Number(m[2] || 0), h: Number(m[3] || 0) });
  return out;
}
