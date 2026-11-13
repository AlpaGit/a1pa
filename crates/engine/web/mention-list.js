// The `@` list above the phone's field (`mention.js`): the files of the conversation's folders
// that the PC finds for what follows an `@` (`files_in`, asked when those words change; the last
// answer shows while the next is read), then the other conversations found by it, read when the
// field's words or its caret change (its rows never move while another conversation moves up the
// list). The arrows move in it, Tab or Enter (on a keyboard) picks, as a tap does, Escape puts it
// away while the field keeps its words. A file picked is named in the field with the range typed
// before the pick and, unless a coding agent works in the folders (it reads the file itself),
// joins the draft, read and kept by the PC; a conversation picked is named and its key points
// join the draft, by the "+" menu's path.

import { S, call, ensureCreated, filesOf, joinContext, joinPicked, typed } from "./state.js";
import { ROWS, answers, at, named, offered, pathOf, spelled, written } from "./mention.js";
import { el, fill, icon, t } from "./ui.js";

/** A conversation's key points as a draft names them (`plus::context::name`). */
function pointsName(title) {
  const shown = title.trim() || t("context_untitled");
  return t("context_points_name").replace("{title}", shown.replace(/[/\\]/g, " "));
}

/** White space, as Rust's `char::is_whitespace` reads it. */
const SPACE = /\p{White_Space}/u;

/** What line `k` of offer `o` stands for: a file's path or a conversation's id. */
function keyOf(o, k) {
  return k < o.files.length ? `file:${o.files[k]}` : `conv:${(o.found[k - o.files.length] || {}).id}`;
}

/**
 * The list of the field `field` of the conversation `idOf()` names; `onWritten` once a pick has
 * changed the field. Its `box` goes above the field.
 */
export function makeMentionList({ field, idOf, onWritten }) {
  const box = el("div.slash", { hidden: true, role: "listbox", "aria-label": t("context_filter") });
  let sel = 0;
  // The field's words when Escape or a pick put the list away: it stays away while they do.
  let hidden = null;
  // The offer as last read, and the field it was read for.
  let kept = null;
  // The files found, as last read (`{ id, path, rows, written, agent }`), and the conversation
  // and path they were last asked for: an answer for another is dropped.
  let files = null;
  let asked = null;

  function offer() {
    const id = idOf();
    if (!id || hidden === field.value || field.selectionStart !== field.selectionEnd) return null;
    // In a room, `@` names a member by its short name: the field keeps it as typed.
    const conv = S.list.get(id);
    if (conv && conv.room) return null;
    const key = `${id}\n${field.selectionEnd}\n${field.value}`;
    if (!kept || kept.key !== key) kept = { key, offer: read(id) };
    return kept.offer;
  }

  /** The offer for the field as it is: the files found (or the last ones while they are read),
   * then the conversations. */
  function read(id) {
    const text = field.value;
    const caret = field.selectionEnd;
    const a = at(text, caret);
    // The files found for the start of these words (none once the words are no `@`, or a
    // mention made).
    const mine = files && files.id === id && a && answers(files.path, a.query) ? files : null;
    const rows = mine ? mine.rows : [];
    const writes = mine ? mine.written : [];
    const agent = !!(mine && mine.agent);
    // A file is written as `[id, name]`.
    const joined = filesOf(id).map((f) => f[1]);
    const o = offered(S.list.values(), id, text, caret, joined, pointsName);
    if (!o) {
      if (!a || !rows.length) return null;
      const after = text.slice(a.end);
      const space = after.search(SPACE);
      const end = a.end + (space < 0 ? after.length : space);
      return { replaced: { start: a.start, end }, wordEnd: end, files: rows, written: writes, found: [], word: text.slice(a.start + 1, end), agent };
    }
    // The word after the `@`, up to its end (a range past the caret included).
    const after = a ? text.slice(a.end) : "";
    const space = after.search(SPACE);
    const wordEnd = a ? a.end + (space < 0 ? after.length : space) : 0;
    const word = a ? text.slice(a.start + 1, wordEnd) : "";
    return { ...o, files: rows, written: writes, word, wordEnd, agent };
  }

  /** The files the words after the `@` find, asked of the PC when they differ from the last
   * asked; never in a room, nor for a conversation with no folder. */
  function askFiles() {
    const id = idOf();
    const conv = id ? S.list.get(id) : null;
    if (!conv || conv.room || !(conv.folders || []).length) return;
    const a = at(field.value, field.selectionEnd);
    if (!a || SPACE.test(a.query)) return;
    const path = pathOf(a.query);
    const key = `${id}\n${path}`;
    if (asked === key) return;
    asked = key;
    // A conversation still on this phone only: the PC knows its folders once it has it.
    ensureCreated(id);
    call("files_in", { id, query: path, most: ROWS }, (o) => {
      if (asked !== key) return;
      // The line chosen stays on what it was, the files coming above it.
      const before = offer();
      const chosen = before ? keyOf(before, sel) : null;
      files = { id, path, rows: (o && o.rows) || [], written: (o && o.written) || [], agent: !!(o && o.agent) };
      kept = null;
      const now = offer();
      const k = now && chosen !== null ? [...Array(now.files.length + now.found.length).keys()].find((i) => keyOf(now, i) === chosen) : undefined;
      sel = k === undefined ? 0 : k;
      draw();
    });
  }

  /** The field typed: the list starts at its top again, Escape's words forgotten once gone. */
  function changed() {
    sel = 0;
    if (hidden !== field.value) hidden = null;
    askFiles();
    draw();
  }

  /** The words a pick writes put in the field in place of what the offer replaces; the list
   * stays away after. */
  function write(o, words) {
    const id = idOf();
    const { start, end } = o.replaced;
    field.value = field.value.slice(0, start) + words + field.value.slice(end);
    field.setSelectionRange(start + words.length, start + words.length);
    hidden = field.value;
    sel = 0;
    typed(id, field.value);
  }

  /** Line `k` picked: a file named and joined (unless a coding agent reads it itself), or a
   * conversation named and its key points joined. */
  function choose(k) {
    const o = offer();
    const id = idOf();
    if (!o || !id) return;
    const path = o.files[k];
    files = null;
    asked = null;
    if (path !== undefined) {
      const lines = named(o.word).lines;
      const shown = o.agent ? o.written[k] || path : path;
      // A file replaces the word after the `@` only.
      const f = { ...o, replaced: { start: o.replaced.start, end: o.wordEnd } };
      write(f, written(spelled(shown, lines), field.value.slice(o.wordEnd)));
      joinPicked(id, path, lines, !o.agent);
    } else {
      const m = o.found[k - o.files.length];
      if (!m) return;
      write(o, written(m.title, field.value.slice(o.replaced.end)));
      joinContext(id, m.id, "points");
    }
    onWritten();
    field.focus({ preventScroll: true });
    draw();
  }

  /** The main button while the list shows: what Enter does. True: the list took it. */
  function pick() {
    const o = offer();
    if (!o) return false;
    choose(Math.min(sel, o.files.length + o.found.length - 1));
    return true;
  }

  /** The keys the list takes while it shows: true when it took one. */
  function key(e) {
    const o = offer();
    if (!o || e.isComposing) return false;
    const n = o.files.length + o.found.length;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      sel = (sel + (e.key === "ArrowDown" ? 1 : n - 1)) % n;
    } else if (e.key === "Tab" || (e.key === "Enter" && !e.shiftKey && matchMedia("(pointer: fine)").matches)) {
      choose(Math.min(sel, n - 1));
    } else if (e.key === "Escape") {
      hidden = field.value;
    } else {
      return false;
    }
    e.preventDefault();
    draw();
    return true;
  }

  let drawn = "";
  function draw() {
    // The caret may have moved to another `@`: its files are asked for first.
    askFiles();
    const o = offer();
    // Drawn again only when its lines or the one chosen change: a tap is never lost to a redraw.
    const now = o ? JSON.stringify([sel, o.files, o.found.map((m) => m.id)]) : "";
    if (now === drawn) return;
    drawn = now;
    box.hidden = !o;
    if (!o) return box.replaceChildren();
    sel = Math.min(sel, o.files.length + o.found.length - 1);
    const line = (k, glyph, name) => {
      const row = el(
        "button.slash-row",
        { type: "button", role: "option", "aria-selected": String(k === sel), onclick: () => choose(k) },
        icon(glyph),
        name,
      );
      row.addEventListener("pointerdown", (e) => e.preventDefault());
      return row;
    };
    // A file by its path, cut at its start (its end tells it apart); a conversation by its title.
    const rows = [
      ...o.files.map((p, k) => line(k, "file-text", el("span.slash-name.mention-name.mention-path", {}, el("bdi", { dir: "ltr", text: p })))),
      ...o.found.map((m, k) => line(o.files.length + k, "message-square", el("span.slash-name.mention-name", { text: m.title }))),
    ];
    fill(box, rows);
    rows[sel].scrollIntoView({ block: "nearest" });
  }

  return { box, changed, draw, key, pick };
}
