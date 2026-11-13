// `@` in the composer, as the engine has it (`crates/engine/src/plus/mention.rs` and
// `plus/context.rs`), read one for one: an `@` at the start of a word offers the other
// conversations found by what follows it, the most recent first (the "+" menu's list finds them
// the same way), and the one picked is named in the field while its key points join the draft as
// a text file. A mention made stays made: once its key points are joined, or once words follow a
// whole title that no longer title begins, the list does not come back for it. In a conversation
// tied to folders, the files the PC finds come first (`plus/files.rs`): `named` and `spelled` read
// and write their ranges as the engine does.

import { fold } from "./fold.js";

/** Conversations the list offers at most: what is typed after the `@` finds the others. */
export const ROWS = 8;
/** What may follow an `@` and still be looked up, in bytes: past it, the words are a sentence. */
const LONGEST = 100;

/** White space, as Rust's `char::is_whitespace` reads it. */
const SPACE = /\p{White_Space}/u;

/** Whether conversation `m` may be offered to conversation `here`: never the trash, `here`, or
 * one not named yet. */
function eligible(m, here) {
  const trashed = m.trashed !== undefined && m.trashed !== null && m.trashed !== false;
  return !trashed && m.id !== here && !!m.title && m.title.trim() !== "";
}

/**
 * The other conversations of `list` found by every word of `typed` in their title, the most
 * recent first, `rows` at most.
 */
export function others(list, here, typed, rows) {
  const words = fold(typed).split(/\s+/u).filter(Boolean);
  return [...list]
    .filter((m) => eligible(m, here))
    .filter((m) => {
      const title = fold(m.title);
      return words.every((w) => title.includes(w));
    })
    .sort((a, b) => (b.updated || 0) - (a.updated || 0))
    .slice(0, rows);
}

/**
 * The `@` the caret at `caret` of `text` types after, as `{ start, end, query }`, or null: the last
 * one on its line before the caret, at the start of a word, followed by a word rather than a
 * space, and not too far back.
 */
export function at(text, caret) {
  const before = text.slice(0, caret);
  const line = before.lastIndexOf("\n") + 1;
  const found = before.slice(line).lastIndexOf("@");
  if (found < 0) return null;
  const start = line + found;
  const word = start === 0 || SPACE.test(text[start - 1]);
  const query = text.slice(start + 1, caret);
  const long = new TextEncoder().encode(query).length > LONGEST;
  if (!word || (query && SPACE.test(query[0])) || long) return null;
  return { start, end: caret, query };
}

/** Whether `rest`, what follows a title, ends it there: nothing, or a space. */
function ends(rest) {
  return rest === "" || SPACE.test(rest[0]);
}

/**
 * What the list offers while the caret types after an `@`, in a draft whose files are named
 * `joined` (`nameOf(title)`: a conversation's key points' name in a draft): `{ replaced: { start,
 * end }, found }`, or null when nothing is found or the mention there is made.
 */
export function offered(list, here, text, caret, joined, nameOf) {
  const a = at(text, caret);
  if (!a) return null;
  const typed = fold(a.query);
  // Read once: `list` may be an iterator (the page's map of conversations).
  const all = [...list];
  const titled = all.filter((m) => eligible(m, here)).map((m) => [m, fold(m.title.trim())]);
  const soFar = typed.trimEnd();
  const longer = titled.some(([, t]) => t.length > soFar.length && t.startsWith(soFar));
  for (const [m, t] of titled) {
    if (!typed.startsWith(t)) continue;
    const rest = typed.slice(t.length);
    if (!ends(rest)) continue;
    if (joined.includes(nameOf(m.title)) || (rest !== "" && !longer)) return null;
  }
  const found = others(all, here, a.query, ROWS);
  if (!found.length) return null;
  return { replaced: { start: a.start, end: replacedEnd(text, a, titled) }, found };
}

/** Where a pick's replacement ends: the end of the word the caret is in, or of a title written
 * whole after the `@`. */
function replacedEnd(text, a, titled) {
  const after = text.slice(a.end);
  const space = after.search(SPACE);
  let end = a.end + (space < 0 ? after.length : space);
  const named = text.slice(a.start + 1);
  for (const [m] of titled) {
    const t = m.title.trim();
    if (named.startsWith(t) && ends(named.slice(t.length))) end = Math.max(end, a.start + 1 + t.length);
  }
  return end;
}

/** A range's number as Rust's `u32` parse reads it, or NaN. */
function number(text) {
  const n = /^\+?\d+$/.test(text) ? Number(text) : NaN;
  return n <= 0xffffffff ? n : NaN;
}

/**
 * What follows an `@`, read as a file and its lines (`plus::files::named`): `{ path, lines }`,
 * `lines` a pair `[a, b]` when a range follows the path (`#20-45`, `#20`), else null.
 */
export function named(after) {
  const k = after.lastIndexOf("#");
  if (k < 0) return { path: after, lines: null };
  const range = after.slice(k + 1);
  const dash = range.indexOf("-");
  const [x, y] = dash < 0 ? [number(range), number(range)] : [number(range.slice(0, dash)), number(range.slice(dash + 1))];
  // Written the other way round (`#45-20`), the same lines.
  const [a, b] = [Math.min(x, y), Math.max(x, y)];
  if (!(a >= 1)) return { path: after, lines: null };
  return { path: after.slice(0, k), lines: [a, b] };
}

/** The path in what follows an `@` (`plus::files::path_of`), a range left out, one being typed
 * too (`#`, `#7`, `#7-`). */
export function pathOf(after) {
  const k = after.lastIndexOf("#");
  if (k < 0) return after;
  const range = after.slice(k + 1);
  return /^[0-9]*-?[0-9]*$/.test(range) ? after.slice(0, k) : after;
}

/** Whether files found for path `asked` may show while `typed` follows the `@`
 * (`plus::files::answers`): they answer the start of what is typed, and no space follows it. */
export function answers(asked, typed) {
  return !SPACE.test(typed) && pathOf(typed).startsWith(asked);
}

/** How a file picked is written after the `@` (`plus::files::spelled`): its path, then the
 * range typed before the pick. */
export function spelled(path, lines) {
  if (!lines) return path;
  return lines[0] === lines[1] ? `${path}#${lines[0]}` : `${path}#${lines[0]}-${lines[1]}`;
}

/** What takes the place of the `@` and the words after it once conversation `title` is picked. */
export function written(title, after) {
  return `@${title.trim()}${SPACE.test(after.slice(0, 1)) ? "" : " "}`;
}
