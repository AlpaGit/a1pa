// The drafts (AGENTS.md §3: never lose what the user typed): the field as this phone has it, and
// the draft as the engine last had it from this phone (its base). Several front ends write one
// draft: a save replaces it when no one changed it since this base, else the engine keeps both;
// a draft another front end saved is taken in only once the user pauses, and only if the field
// holds nothing more than this phone saved.

import * as store from "./store.js";
import { S, TYPING, armCards, call, changed, ensureCreated } from "./state.js";
import { debounce } from "./ui.js";

export function draft(id) {
  let d = S.drafts.get(id);
  if (!d) {
    d = { field: "", base: "", known: false };
    S.drafts.set(id, d);
  }
  return d;
}

// Drafts (AGENTS.md §3: never lose what the user typed; several front ends, one draft).

export function typed(id, text) {
  const d = draft(id);
  d.field = text;
  noteTyping();
  saveDrafts();
  saveDraftSoon(id);
}

/** A keystroke anywhere on the page (the composer, a sheet's field, the search): a card that
 *  comes meanwhile takes no message until the user pauses (AGENTS.md §3, "Focus"). */
export function noteTyping() {
  const now = Date.now();
  if (S.typedAt === now) return;
  armCards(now);
  S.typedAt = now;
}

const draftTimers = new Map();

/** A message sent: the save it would have made is void. */
export function cancelSave(id) {
  clearTimeout(draftTimers.get(id));
  draftTimers.delete(id);
}

export function saveDraftSoon(id) {
  clearTimeout(draftTimers.get(id));
  draftTimers.set(
    id,
    setTimeout(() => saveDraftNow(id), 600),
  );
}

export function saveDraftNow(id) {
  clearTimeout(draftTimers.get(id));
  draftTimers.delete(id);
  const d = draft(id);
  if (S.local.has(id)) {
    if (!d.field.trim()) return;
    ensureCreated(id);
  }
  const text = d.field;
  call("set_draft", { id, draft: text }, (v) => {
    if (v === null || v === undefined) {
      d.base = text;
      d.known = true;
      saveDrafts();
    }
  });
}

function draftSaving(id) {
  if (draftTimers.has(id)) return true;
  for (const w of S.waiting.values()) if (w.name === "set_draft" && w.args.id === id) return true;
  return false;
}

/** Drafts another front end saved, taken in once the user pauses, if the field holds no more. */
export function takeDrafts() {
  if (Date.now() - S.typedAt < TYPING) {
    setTimeout(takeDrafts, TYPING);
    return;
  }
  for (const [id, text] of S.drafted) {
    S.drafted.delete(id);
    const d = S.drafts.get(id);
    if (!d) continue;
    if (d.field === text) {
      d.base = text;
      continue;
    }
    const untouched = !draftSaving(id) && (!d.field.trim() || d.field === d.base);
    if (untouched) {
      d.field = text;
      saveDraftNow(id);
      changed("composer");
    }
  }
  saveDrafts();
}

export function putBefore(text, draftText) {
  return draftText.trim() ? `${text}\n\n${draftText}` : text;
}

/** Text came back (a stop took back what no model got): before what the field holds. */
export function givenBack(id, text) {
  const d = S.drafts.get(id);
  if (!d) return;
  d.field = putBefore(text, d.field);
  if (!draftSaving(id)) d.base = putBefore(text, d.base);
  saveDrafts();
  changed("composer");
}

export const saveDrafts = debounce(() => {
  for (const [id, d] of S.drafts) store.put("drafts", id, { field: d.field, base: d.base, known: d.known });
}, 300);

