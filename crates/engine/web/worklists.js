// Work lists on the phone (`worklists`, the rules of the window's panel): the lists of the
// conversation's project, one at a time, its items in their rank with their state and who holds
// each; the one main action that follows the list (start, pause, resume), a field that adds an
// item, a tap on an item that opens the conversation holding it. Every change offers Undo.

import { S, call, onChange } from "./state.js";
import { closeSheet, openSheet, toast } from "./sheet.js";
import { clean, el, fill, icon, t } from "./ui.js";

const { projectOf } = self.A1paSections;
const BOOT = self.A1PA_BOOT || {};

const STATE_WORDS = {
  todo: "worklists.state_todo",
  doing: "worklists.state_doing",
  done: "worklists.state_done",
  verified: "worklists.state_verified",
  dropped: "worklists.state_dropped",
};

const STATE_ICONS = { todo: "square", doing: "pencil", done: "check", verified: "square-check", dropped: "minus" };

const finished = (s) => s === "done" || s === "verified" || s === "dropped";

/** The lists of conversation `id`'s project (its first folder), oldest first (`lists_for`). */
export function listsFor(id) {
  const m = id && S.list.get(id);
  const folder = m && m.folders && m.folders.length ? m.folders[0] : null;
  const here = folder ? projectOf(S.projects, folder) : null;
  return (S.worklists || []).filter((l) => {
    if (l.trashed) return false;
    if (l.project && here) return projectOf(S.projects, l.project) === here;
    return !l.project && !here;
  });
}

/** Where a list stands: its items by state, those with none left out (`said::summary`). */
function summary(l) {
  const count = (s) => l.items.filter((i) => i.state === s).length;
  const [doing, todo, done, verified] = [count("doing"), count("todo"), count("done"), count("verified")];
  const parts = [];
  if (doing) parts.push(t("worklists.count_doing", { n: doing }));
  if (todo) parts.push(t("worklists.count_todo", { n: todo }));
  if (done) parts.push(done === 1 ? t("worklists.count_done_one") : t("worklists.count_done", { n: done }));
  if (verified) parts.push(verified === 1 ? t("worklists.count_verified_one") : t("worklists.count_verified", { n: verified }));
  return parts.join(", ");
}

/** What an item's row says beside its state (`said::status`), else who holds it. */
function status(i) {
  if ((i.asked || []).some((q) => q.answer == null)) return t("worklists.waits_answer");
  // As the engine writes it: "None", { Running: reviewer }, "Answering", "Stopped".
  const review = i.review || "None";
  if (typeof review === "object" && review.Running !== undefined) return t("worklists.reviewing");
  if (review === "Answering") return t("worklists.answering");
  if (review === "Stopped") return t("worklists.review_stopped");
  if (i.state === "doing" && (i.quiet || 0) >= (BOOT.worklist_quiet || 3)) return t("worklists.quiet", { n: i.quiet });
  // Held while it is worked on; once finished, who did it (dropped: no one to name).
  if (i.holder && i.state !== "dropped") {
    const h = S.list.get(i.holder);
    const title = h && h.title.trim() ? clean(h.title.trim()) : t("subchat_untitled");
    return t(finished(i.state) ? "worklists.done_by" : "worklists.held_by", { title });
  }
  return "";
}

/** The sheet shown now (its conversation and how to draw it again), while it is open. */
let shown = null;

// The engine's lists change while the sheet is open: drawn again in place (what is typed stays).
onChange((d) => {
  if (shown && d.has("worklists")) shown.draw();
});

/** The work lists' sheet of conversation `id`'s project: the list `pick` (else the first);
 * `onOpen` opens a conversation. */
export function openWorklists(id, onOpen, pick) {
  const body = el("div.goal-sheet");
  const tabs = el("div.goal-acts");
  const head = el("p.goal-by.wl-head");
  const rows = el("div.goal-sheet");
  const acts = el("div.goal-acts");
  const input = el("input.field", { type: "text", placeholder: t("worklists.add_hint"), "aria-label": t("worklists.add_hint"), enterkeyhint: "done" });
  let listId = pick;
  const current = () => {
    const lists = listsFor(id);
    return { lists, list: lists.find((l) => l.id === listId) || lists[0] || null };
  };
  const draw = () => {
    const { lists, list } = current();
    fill(
      tabs,
      ...(lists.length > 1
        ? lists.map((l) =>
            el("button.secondary-btn" + (l === list ? ".on" : ""), { type: "button", onclick: () => { listId = l.id; draw(); } }, clean(l.title)),
          )
        : []),
    );
    tabs.hidden = lists.length < 2;
    if (!list) {
      head.textContent = t("worklists.empty");
      fill(rows);
      fill(acts, el("button.primary-btn", { type: "button", onclick: () => newList(id, onOpen) }, icon("plus"), t("worklists.new_list")));
      return;
    }
    const led = !!list.coordinator || list.items.some((i) => i.holder);
    const state = list.running ? t("worklists.running") : led ? t("worklists.paused") : "";
    head.textContent = [summary(list), state].filter(Boolean).join(", ") || t("worklists.no_items");
    fill(rows, ...list.items.map((i) => itemRow(list, i, onOpen)));
    const label = list.running ? t("worklists.pause") : led ? t("worklists.resume") : t("worklists.run");
    fill(
      acts,
      el("button.primary-btn", { type: "button", onclick: () => call("worklist_run", { list: list.id, on: !list.running, from: id }) }, icon(list.running ? "pause" : "play"), label),
      el("button.secondary-btn", { type: "button", onclick: () => newList(id, onOpen) }, icon("plus"), t("worklists.new_list")),
    );
  };
  const add = () => {
    const title = input.value.trim();
    if (!title) return;
    input.value = "";
    const to = (target) =>
      call("worklist_add", { list: target, item: { title } }, (n) => {
        if (typeof n !== "number") return;
        toast(t("worklists.added"), t("undo"), () => edit(target, { Remove: { item: n } }));
      });
    const { list } = current();
    if (list) to(list.id);
    else call("worklist_new", { project: projectFolder(id), title: t("worklists.untitled") }, (made) => typeof made === "string" && to(made));
  };
  input.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      add();
    }
  });
  body.append(tabs, head, rows, input, acts);
  draw();
  const { list } = current();
  shown = { id, draw };
  openSheet(list ? t("worklists.show_list", { title: clean(list.title) }) : t("worklists.title"), body, {
    onClose: () => {
      shown = null;
    },
  });
}

/** The folder a new list of conversation `id` belongs to: its first, or none. */
function projectFolder(id) {
  const m = S.list.get(id);
  return m && m.folders && m.folders.length ? projectOf(S.projects, m.folders[0]) : null;
}

/** A new list in conversation `id`'s project, named in a field, then shown. */
function newList(id, onOpen) {
  const input = el("input.field", { type: "text", placeholder: t("worklists.name_hint"), "aria-label": t("worklists.name_hint"), enterkeyhint: "done" });
  const make = () => {
    const title = input.value.trim() || t("worklists.untitled");
    call("worklist_new", { project: projectFolder(id), title }, (made) => {
      if (typeof made !== "string") return;
      toast(t("worklists.new_list"), t("undo"), () => edit(made, { Trash: true }));
      openWorklists(id, onOpen, made);
    });
  };
  input.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      make();
    }
  });
  openSheet(t("worklists.new_list"), el("div.rename", null, input, el("button.primary-btn", { type: "button", onclick: make }, t("worklists.save"))));
  input.focus();
}

/** An item's row: its state's icon, its number and title, what it waits for or who holds it; a
 * tap opens its holder; Drop beside it, with Undo. */
function itemRow(list, i, onOpen) {
  const open = i.holder && S.list.get(i.holder);
  const more = status(i);
  const main = el(
    "button.action-row.grow",
    {
      type: "button",
      disabled: !open,
      onclick: () => {
        if (!open) return;
        closeSheet();
        onOpen(i.holder);
      },
    },
    icon(STATE_ICONS[i.state] || "square"),
    el(
      "span.grow",
      null,
      el("span", { text: `${i.id}. ${clean(i.title)}` }),
      el("span.faint.track-detail", null, el("span", { text: t(STATE_WORDS[i.state]) }), more ? el("span.wl-more", { text: more }) : null),
    ),
  );
  // Done, its review stopped: asked again beside it, while its holder is there to read.
  const holder = i.holder && S.list.get(i.holder);
  if (i.state === "done" && i.review === "Stopped" && holder && !holder.trashed) {
    const again = el(
      "button.link-btn",
      {
        type: "button",
        onclick: () => {
          edit(list.id, { Review: { item: i.id } });
          toast(t(list.running ? "worklists.review_asked" : "worklists.review_asked_paused"));
        },
      },
      t("worklists.review_again"),
    );
    return el("div.track-row", null, main, again);
  }
  // Only what is still ahead can be dropped: a finished row stays calm.
  const drop =
    i.state !== "todo" && i.state !== "doing"
      ? null
      : el(
          "button.link-btn",
          {
            type: "button",
            onclick: () => {
              const was = i.state;
              edit(list.id, { State: { item: i.id, state: "dropped" } });
              toast(t("worklists.dropped"), t("undo"), () => edit(list.id, { State: { item: i.id, state: was } }));
            },
          },
          t("worklists.drop"),
        );
  return el("div.track-row", null, main, drop);
}

/** A change of list `list`, told to the engine. */
function edit(list, change) {
  call("worklist_edit", { list, edit: change });
}
