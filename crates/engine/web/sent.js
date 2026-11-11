// A user's message as the page shows it: its own words, then the files a1pa wrote after them
// when it was sent, as the engine reads them (`crates/engine/src/sent_files.rs`, one for one):
// a text file under its name and a fence, another file named with where it is kept, a note for
// one the store had lost. They show as chips, never as the fences a model reads.

const SIZE = /^(\d+ (B|KB)|\d+\.\d+ MB)$/;
const KEPT = /^(.+), (\S+ \S+), kept at files\/[0-9a-fA-F]{32}(\.[A-Za-z0-9]*)?$/;
// What follows the opening fence of a text file a1pa joins (`sent_files::MARK`): a file under
// any name. A message logged before it has a bare fence, read by the name alone.
const MARK = "file";

/** The text file written at `at` (the start of a line): its name, its words, where it ends,
 * whether its fence carries the mark. */
function blockAt(text, at) {
  const lineEnd = text.indexOf("\n", at);
  if (lineEnd < 0 || lineEnd - 1 <= at || text[lineEnd - 1] !== ":") return null;
  const open = lineEnd + 1;
  let fenceLen = 0;
  while (text[open + fenceLen] === "`") fenceLen++;
  if (fenceLen < 3) return null;
  const marked = text.startsWith(MARK + "\n", open + fenceLen);
  const info = marked ? MARK.length : 0;
  if (text[open + fenceLen + info] !== "\n") return null;
  const fence = text.slice(open, open + fenceLen);
  const bodyAt = open + fenceLen + info + 1;
  let look = bodyAt;
  for (;;) {
    const found = text.indexOf(fence, look);
    if (found < 0) return null;
    const after = text[found + fenceLen];
    if ((found === bodyAt || text[found - 1] === "\n") && (after === undefined || after === "\n")) {
      const wordsEnd = found > bodyAt ? found - 1 : bodyAt;
      return { name: text.slice(at, lineEnd - 1), words: text.slice(bodyAt, wordsEnd), end: found + fenceLen, marked };
    }
    look = found + fenceLen;
  }
}

/** A note for a file not in the text, alone on its line at `at`. */
function noteAt(text, at) {
  const nl = text.indexOf("\n", at);
  const end = nl < 0 ? text.length : nl;
  const line = text.slice(at, end);
  if (!line.startsWith("[") || !line.endsWith("]")) return null;
  const inner = line.slice(1, -1);
  const lost = inner.endsWith(" could not be read") ? inner.slice(0, -" could not be read".length) : null;
  if (lost) return { name: lost, kind: "lost", end };
  if (!inner.startsWith("file ")) return null;
  const m = KEPT.exec(inner.slice(5));
  if (!m || !SIZE.test(m[2])) return null;
  return { name: m[1], kind: "kept", size: m[2], end };
}

/** Whether a block's name reads as a file's: with an extension, a dot file, or a piece of a file
 * by its place (`src/main.rs:12-18`); a label typed before a block (`Error`) is none. */
function namedLikeAFile(name) {
  const colon = name.lastIndexOf(":");
  const place = colon >= 0 && /^\d+(-\d+)*$/.test(name.slice(colon + 1)) ? name.slice(0, colon) : name;
  if (!place || /\s$/.test(place)) return false;
  const last = place.split(/[/\\]/).pop();
  const dot = last.lastIndexOf(".");
  if (dot < 0) return false;
  const ext = last.slice(dot + 1);
  return /^[A-Za-z0-9]{1,16}$/.test(ext) && (dot > 0 || !/\s/.test(last));
}

/** The files from `at` to the end, each after a blank line; null when anything else comes. */
function filesFrom(text, at) {
  const out = [];
  for (;;) {
    let piece = null;
    if (text[at] === "[") piece = noteAt(text, at);
    else {
      const b = blockAt(text, at);
      if (b && (b.marked || namedLikeAFile(b.name))) piece = { name: b.name, kind: "text", words: b.words, end: b.end };
    }
    if (!piece) return null;
    out.push(piece);
    if (piece.end === text.length) return out;
    if (!text.startsWith("\n\n", piece.end)) return null;
    at = piece.end + 2;
  }
}

/** The files that end `text` and its own words before them; null when it ends with none. */
export function sentFiles(text) {
  // Each place two line ends lead to, the first first (a third one starts another).
  for (let at = 0; at >= 0 && at < text.length; ) {
    const files = filesFrom(text, at);
    if (files) return { words: text.slice(0, Math.max(at - 2, 0)).replace(/\s+$/, ""), files };
    if (at >= 2 && text[at - 1] === "\n" && text[at] === "\n") {
      at += 1;
      continue;
    }
    const blank = text.indexOf("\n\n", at);
    at = blank < 0 ? -1 : blank + 2;
  }
  return null;
}
