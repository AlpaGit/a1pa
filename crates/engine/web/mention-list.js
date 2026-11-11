// The `@` list above the phone's field (`mention.js`): the other conversations found by what
// follows an `@`, read when the field's words or its caret change (its rows never move while
// another conversation moves up the list). The arrows move in it, Tab or Enter (on a keyboard)
// picks, as a tap does, Escape puts it away while the field keeps its words; the one picked is
// named in the field and its key points join the draft, by the "+" menu's path.

import { S, filesOf, joinContext, typed } from "./state.js";
import { offered, written } from "./mention.js";
import { el, fill, icon, t } from "./ui.js";

/** A conversation's key points as a draft names them (`plus::context::name`). */
function pointsName(title) {
  const named = title.trim() || t("context_untitled");
  return t("context_points_name").replace("{title}", named.replace(/[/\\]/g, " "));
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

  function offer() {
    const id = idOf();
    if (!id || hidden === field.value || field.selectionStart !== field.selectionEnd) return null;
    // In a room, `@` names a member by its short name: the field keeps it as typed.
    const conv = S.list.get(id);
    if (conv && conv.room) return null;
    const key = `${id}\n${field.selectionEnd}\n${field.value}`;
    if (!kept || kept.key !== key) {
      const joined = filesOf(id).map((f) => f.name);
      kept = { key, offer: offered(S.list.values(), id, field.value, field.selectionEnd, joined, pointsName) };
    }
    return kept.offer;
  }

  /** The field typed: the list starts at its top again, Escape's words forgotten once gone. */
  function changed() {
    sel = 0;
    if (hidden !== field.value) hidden = null;
    draw();
  }

  /** Conversation `m` named in the field, its key points joined; the list stays away after. */
  function choose(m) {
    const o = offer();
    const id = idOf();
    if (!o || !m || !id) return;
    const { start, end } = o.replaced;
    const words = written(m.title, field.value.slice(end));
    field.value = field.value.slice(0, start) + words + field.value.slice(end);
    field.setSelectionRange(start + words.length, start + words.length);
    hidden = field.value;
    sel = 0;
    typed(id, field.value);
    joinContext(id, m.id, "points");
    onWritten();
    field.focus({ preventScroll: true });
    draw();
  }

  /** The main button while the list shows: what Enter does. True: the list took it. */
  function pick() {
    const o = offer();
    if (!o) return false;
    choose(o.found[Math.min(sel, o.found.length - 1)]);
    return true;
  }

  /** The keys the list takes while it shows: true when it took one. */
  function key(e) {
    const o = offer();
    if (!o || e.isComposing) return false;
    const n = o.found.length;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      sel = (sel + (e.key === "ArrowDown" ? 1 : n - 1)) % n;
    } else if (e.key === "Tab" || (e.key === "Enter" && !e.shiftKey && matchMedia("(pointer: fine)").matches)) {
      choose(o.found[Math.min(sel, n - 1)]);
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
    const o = offer();
    const list = o ? o.found : null;
    // Drawn again only when its lines or the one chosen change: a tap is never lost to a redraw.
    const now = list ? JSON.stringify([sel, list.map((m) => m.id)]) : "";
    if (now === drawn) return;
    drawn = now;
    box.hidden = !list;
    if (!list) return box.replaceChildren();
    sel = Math.min(sel, list.length - 1);
    const rows = list.map((m, k) => {
      const row = el(
        "button.slash-row",
        { type: "button", role: "option", "aria-selected": String(k === sel), onclick: () => choose(m) },
        icon("message-square"),
        el("span.slash-name.mention-name", { text: m.title }),
      );
      row.addEventListener("pointerdown", (e) => e.preventDefault());
      return row;
    });
    fill(box, rows);
    rows[sel].scrollIntoView({ block: "nearest" });
  }

  return { box, changed, draw, key, pick };
}
