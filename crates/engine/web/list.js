// The list of conversations, calm: one row per family of branches, laid out by the same sections
// as the window's and the terminal's (sections.js): the pinned, the projects with their
// conversations set in under them, the conversations with no folder, then snoozed and settled,
// folded; without any project, newest first under quiet date groups. The trash is left out; a
// conversation at work, or whose agent waits on the user, says so at its row's end. And search:
// titles at once, the messages as the engine finds them (the index on the PC), each opening its
// conversation at the message.

import { S, changed, hasPending, search, setProject } from "./state.js";
import { openActions, openProjectActions } from "./sheet.js";
import { el, fill, fold, icon, iconButton, t } from "./ui.js";
import { risen, tracks } from "./track.js";

const { rows: sectionRows, heldBy, projectName, projectOf } = self.A1paSections;
/** The settings' days before an inactive conversation is settled, when they say none
 * (`config::DEFAULT_PUT_AWAY_DAYS`). */
const PUT_AWAY_DAYS = 7;
const SECTION_WORDS = {
  Pinned: "pinned_group",
  Rooms: "rooms_group",
  Projects: "projects_group",
  Conversations: "conversations_group",
  Active: "active_group",
  Working: "working_group",
  Snoozed: "snoozed_group",
  Settled: "settled_group",
};

/** Conversations shown at most by search, before the messages. */
const TITLES = 6;
/** A press this long on a row opens its actions. */
const LONG_PRESS = 500;

/** The conversations by family (a branch and where it grew from), most recently updated first;
 * those that live in a track (`track.js`) left out. */
export function families(list) {
  const byId = new Map(list.map((m) => [m.id, m]));
  const tracked = tracks(list);
  const rootOf = (m) => {
    let at = m;
    for (let k = 0; k < list.length; k++) {
      const p = at.parent && byId.get(at.parent.id);
      if (!p) break;
      at = p;
    }
    return at.id;
  };
  const sorted = list.filter((m) => !m.trashed && !tracked.has(m.id)).sort((a, b) => b.updated - a.updated || (b.id < a.id ? -1 : 1));
  const out = [];
  const index = new Map();
  for (const m of sorted) {
    const root = rootOf(m);
    if (index.has(root)) out[index.get(root)].members.push(m.id);
    else {
      index.set(root, out.length);
      out.push({ root, members: [m.id], latest: m });
    }
  }
  return out;
}

function group(updated) {
  const day = new Date(updated);
  const today = new Date();
  const d0 = Date.UTC(today.getFullYear(), today.getMonth(), today.getDate());
  const d1 = Date.UTC(day.getFullYear(), day.getMonth(), day.getDate());
  const days = Math.round((d0 - d1) / 86400000);
  if (days <= 0) return "today_group";
  if (days === 1) return "yesterday_group";
  if (days <= 7) return "week_group";
  if (days <= 30) return "month_group";
  return "older_group";
}

export function titleOf(m) {
  const s = ((m && m.title) || "").trim();
  return s || t("untitled");
}

function marker(f, up) {
  const ths = f.members.map((id) => S.threads.get(id)).filter(Boolean);
  if (ths.some((th) => th.asks.length)) return el("span.row-mark.warning", { title: t("waiting_you"), "aria-label": t("waiting_you") }, icon("alert-circle"));
  if (goalWaits(f.latest)) return el("span.row-mark.warning", { title: t("goal_waits_you"), "aria-label": t("goal_waits_you") }, icon("alert-circle"));
  // What calls the user in its track, risen to its row (`track.js`).
  if (f.members.some((id) => up.has(id))) return el("span.row-mark.warning", { title: t("track_row_waits"), "aria-label": t("track_row_waits") }, icon("alert-circle"));
  if (ths.some(atWork)) return working();
  if (f.members.some((id) => hasPending(id))) return el("span.row-mark.faint", { title: t("row_waiting"), "aria-label": t("row_waiting") }, icon("clock"));
  return unseenMark(f.members);
}

/** A goal blocked on the user's answer: the conversation waits for the user, as an approval
 * does (`goal::waits_for_user`). */
const goalWaits = (m) => !!(m && m.goal && m.goal.state === "blocked") || questionWaits(m);

/** A question the agent waits on, not answered (`questions::waits_for_user`). */
const questionWaits = (m) => !!(m && (m.questions || []).some((s) => (s.questions || []).some((q) => !q.answer && q.question && q.question.blocks)));

// At work: running or settling, never a turn waiting for a limit's end or a retry.
const atWork = (th) => th.turn === "Running" || th.turn === "Settling";

/** At work: the waiting line's asterisk, small, turning a step at a time (still under reduced
 * motion). Never a dot (AGENTS.md §4). */
function working() {
  return el("span.row-mark.working", { title: t("running"), "aria-label": t("running") }, icon("asterisk", "waiting-mark"));
}

/** A turn of one of `ids` that ended unseen, a failure first: its icon, quiet, until the
 * conversation opens (a tap on its row). An icon with its words, never a button inside the
 * row's own. */
function unseenMark(ids) {
  const marked = ids.filter((id) => S.unseen.has(id));
  if (!marked.length) return null;
  const failed = marked.some((id) => S.unseen.get(id) === "failed");
  const label = t(failed ? "unseen_failed" : "unseen_finished");
  return el("span.row-mark.faint", { title: label, "aria-label": label, role: "img" }, icon(failed ? "alert-triangle" : "check"));
}

/** A folded project's mark: a turn of the conversations it holds that failed unseen first, else
 * one at work, else one that finished unseen. */
function projectMark(ids) {
  const failed = ids.some((id) => S.unseen.get(id) === "failed");
  if (!failed && ids.some((id) => S.threads.has(id) && atWork(S.threads.get(id)))) return working();
  return unseenMark(ids);
}

/** A row that opens on a tap and shows its actions on a long press (`onActions`, else the
 * conversation's). */
function row(id, kids, onOpen, onActions = openActions, cls = "button.row") {
  const node = el(cls, { type: "button", "data-id": id }, kids);
  let timer = null;
  let long = false;
  let start = null;
  node.addEventListener("pointerdown", (e) => {
    long = false;
    start = [e.clientX, e.clientY];
    timer = setTimeout(() => {
      long = true;
      onActions(id);
    }, LONG_PRESS);
  });
  const cancel = () => clearTimeout(timer);
  node.addEventListener("pointerup", cancel);
  node.addEventListener("pointercancel", cancel);
  node.addEventListener("pointermove", (e) => {
    if (start && Math.hypot(e.clientX - start[0], e.clientY - start[1]) > 8) cancel();
  });
  node.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    cancel();
    if (!long) onActions(id);
    long = true;
  });
  node.addEventListener("click", () => {
    if (long) {
      long = false;
      return;
    }
    onOpen(id);
  });
  return node;
}

export function makeList({ onOpen, onNew, onSearch, onUsage }) {
  const state = el("span.link-state", { role: "status" });
  const header = el(
    "header.bar",
    null,
    el("div.brand", { "aria-label": t("app") }, "a", el("span.sig", { text: "1" }), "pa"),
    state,
    iconButton("gauge", t("usage.title"), () => onUsage()),
    iconButton("search", t("action_search"), () => onSearch()),
    iconButton("pencil", t("action_new"), () => onNew(), "new"),
  );
  const column = el("div.column.list");
  const body = el("div.scroll", null, column);

  function update(dirty) {
    if (dirty.has("link") || dirty.has("screen")) {
      const words = { connecting: t("link_connecting"), offline: t("link_offline"), away: t("link_offline"), rescan: t("link_offline") };
      state.textContent = S.welcomed ? "" : words[S.link] || "";
    }
    if (!(dirty.has("list") || dirty.has("screen") || dirty.has("link") || [...dirty].some((d) => d.startsWith("thread:")))) return;
    const fams = families([...S.list.values()].filter((m) => !S.local.has(m.id)));
    if (!fams.length) {
      fill(
        column,
        el(
          "div.empty.list-empty",
          null,
          el("p.empty-title", { text: t("no_conversations") }),
          el("p.faint", { text: t("no_conversations_body") }),
          el("button.primary-btn", { type: "button", onclick: () => onNew() }, icon("pencil"), t("action_new")),
        ),
      );
      return;
    }
    fill(column, laidOut(fams, onOpen));
  }

  return { header, body, update };
}

function pinOf(f) {
  return Math.max(...f.members.map((id) => S.list.get(id).pinned || 0));
}

/** The list's rows for `fams`, by the sections. */
function laidOut(fams, onOpen) {
  // What calls the user in a track, at any depth, rises to the conversation of the list.
  const list = [...S.list.values()];
  const up = risen(list, tracks(list));
  const placed = fams.map((f) => {
    const m = f.latest;
    const ths = f.members.map((id) => S.threads.get(id)).filter(Boolean);
    const folder = m.folders && m.folders[0];
    return {
      project: folder ? projectOf(S.projects, folder) : null,
      pinned: pinOf(f) || null,
      updated: m.updated,
      // A turn of it under way, waiting for a limit's end included (as the window's and the
      // terminal's sections); the row's mark says at work for running or settling only.
      working: ths.some((th) => !!th.turn),
      waiting: ths.some((th) => th.asks.length || th.failure) || goalWaits(m) || f.members.some((id) => up.has(id)),
      snoozed: m.snoozed || null,
      settled: !!m.settled,
      back: m.back || null,
      room: !!m.room,
    };
  });
  const config = S.config || {};
  const days = config.put_away_days != null ? config.put_away_days : PUT_AWAY_DAYS;
  const pinnedProjects = Object.entries(S.projects.states)
    .filter(([, s]) => s.pinned)
    .map(([key, s]) => [key, s.pinned]);
  const now = Date.now();
  const rows = sectionRows(placed, config.list_grouping || "projects", days, now, {
    section: (s) => S.sideOpen[s],
    project: (key) => !(S.projects.states[key] && S.projects.states[key].closed),
    pinned: pinnedProjects,
  });
  const kids = [];
  // Rows still to come under the last section's heading; under a project, every one is set in.
  let left = 0;
  let nested = false;
  let day = null;
  for (const r of rows) {
    if (r.section) {
      nested = false;
      left = r.open && r.section !== "Projects" ? r.count : 0;
      kids.push(sectionRow(r));
    } else if (r.project) {
      nested = true;
      // Folded, what it holds, for its mark (open, its rows show them).
      const held = r.open ? [] : fams.flatMap((f, k) => (heldBy(placed[k], r.project, days, now) ? f.members : []));
      kids.push(projectRow(r, held));
    } else {
      const f = fams[r.family];
      if (left > 0 || nested) left = Math.max(0, left - 1);
      else {
        // The stretch by recency, with no section above it: its date groups.
        const g = group(f.latest.updated);
        if (g !== day) {
          day = g;
          kids.push(el("div.group", { text: t(g) }));
        }
      }
      const m = f.latest;
      // A tap opens the branch marked, so it is seen; else the newest (its actions stay the
      // newest's).
      const opens = f.members.find((id) => S.unseen.get(id) === "failed") || f.members.find((id) => S.unseen.has(id)) || m.id;
      kids.push(row(m.id, [el("span.row-title", { text: titleOf(m) }), marker(f, up)], () => onOpen(opens), openActions, nested ? "button.row.nested" : "button.row"));
    }
  }
  return kids;
}

/** A section's heading: a tap folds or unfolds it; folded, it says how many it holds. */
function sectionRow(r) {
  const name = t(SECTION_WORDS[r.section]);
  return el(
    "button.group.fold",
    {
      type: "button",
      "aria-expanded": String(r.open),
      onclick: () => {
        S.sideOpen[r.section] = !r.open;
        changed("list");
      },
    },
    icon(r.open ? "chevron-down" : "chevron-right"),
    el("span", { text: r.open ? name : `${name} (${r.count})` }),
  );
}

/** A project: a tap opens or closes it (for every interface), a long press shows its actions.
 * When conversations inside wait for the user, its name is in bold with a short text; folded,
 * the mark of the conversations it holds (`held`). */
function projectRow(r, held) {
  const waiting = r.waiting === 1 ? t("project_waiting_one") : r.waiting > 1 ? t("project_waiting_many").replace("{n}", r.waiting) : "";
  const aside = waiting || (!r.open && r.count ? String(r.count) : "");
  const idle = r.count === 0;
  const cls = "button.row.project" + (r.waiting ? ".waits" : "") + (idle ? ".idle" : "");
  const toggle = () => {
    const state = { ...(S.projects.states[r.project] || {}) };
    state.closed = !state.closed;
    setProject(r.project, state);
  };
  const node = row(
    r.project,
    [
      icon(r.open && !idle ? "chevron-down" : "chevron-right"),
      el("span.row-title", { text: projectName(S.projects, r.project) }),
      !r.open && !r.waiting ? projectMark(held) : null,
      aside ? el("span.row-aside", { text: aside }) : null,
    ],
    toggle,
    openProjectActions,
    cls,
  );
  node.setAttribute("aria-expanded", String(r.open));
  return node;
}

/** The snippet with the words found emphasized: the engine gives byte ranges of its UTF-8. */
function snippet(text, found) {
  const bytes = new TextEncoder().encode(text);
  const dec = new TextDecoder();
  const at = (b) => dec.decode(bytes.subarray(0, b)).length;
  const kids = [];
  let pos = 0;
  for (const r of (found || []).slice().sort((a, b) => a.start - b.start)) {
    const s = at(r.start);
    const e = at(r.end);
    if (s < pos) continue;
    kids.push(text.slice(pos, s), el("mark", { text: text.slice(s, e) }));
    pos = e;
  }
  kids.push(text.slice(pos));
  return kids;
}

export function makeSearch({ onBack, onOpen }) {
  const input = el("input.search-input", {
    type: "search",
    enterkeyhint: "search",
    autocomplete: "off",
    placeholder: t("search_placeholder"),
    "aria-label": t("search_placeholder"),
  });
  input.addEventListener("input", () => search(input.value));
  const header = el("header.bar.search-bar", null, iconButton("chevron-left", t("action_back"), () => onBack()), input);
  const column = el("div.column.list");
  const body = el("div.scroll", null, column);

  function update(dirty) {
    if (!(dirty.has("search") || dirty.has("screen") || dirty.has("list") || dirty.has("link"))) return;
    input.placeholder = t("search_placeholder");
    const q = S.search.query;
    if (input.value !== q && document.activeElement !== input) input.value = q;
    const words = q.split(/\s+/).filter(Boolean).map(fold);
    if (!words.length) return column.replaceChildren();
    const kids = [];
    const titles = families([...S.list.values()].filter((m) => !S.local.has(m.id)))
      .map((f) => f.latest)
      .filter((m) => words.every((w) => fold(titleOf(m)).includes(w)))
      .slice(0, TITLES);
    if (titles.length) {
      kids.push(el("div.group", { text: t("search_conversations") }));
      for (const m of titles) kids.push(row(m.id, [el("span.row-title", { text: titleOf(m) })], (id) => onOpen(id, null)));
    }
    const found = S.search.found;
    if (!S.welcomed) {
      kids.push(el("p.search-note", { text: t("search_offline") }));
    } else if (found && found.hits.length) {
      kids.push(el("div.group", { text: t("search_messages") }));
      for (const hit of found.hits) {
        const m = S.list.get(hit.conversation);
        const node = el(
          "button.row.hit",
          { type: "button", onclick: () => onOpen(hit.conversation, hit.index) },
          el("span.hit-title", { text: titleOf(m) }),
          el("span.hit-snippet", null, snippet(hit.snippet, hit.found)),
        );
        kids.push(node);
      }
      if (found.partial) kids.push(el("p.search-note", { text: t("search_indexing") }));
    } else if (found && S.search.asked === q) {
      if (!titles.length) kids.push(el("p.search-note", { text: t("search_nothing") }));
      if (found.partial) kids.push(el("p.search-note", { text: t("search_indexing") }));
    }
    fill(column, kids);
  }

  return {
    header,
    body,
    update,
    focus() {
      input.focus({ preventScroll: true });
    },
  };
}
