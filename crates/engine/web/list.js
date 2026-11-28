// The list of conversations, calm: one row per family of branches, laid out by the same sections
// as the window's and the terminal's (sections.js): the pinned, the projects with their
// conversations set in under them (their latest, "Show more" for the rest, those sharing a working
// copy under its branch), the conversations with no folder, then snoozed and settled, folded;
// without any project, newest first under quiet date groups; or by status. The trash is left out;
// a conversation at work, or whose agent waits on the user, says so at its row's end, else when it
// was last active. A project shows its icon (the PC reads it), else its initial. And search:
// titles at once, the messages as the engine finds them (the index on the PC), each opening its
// conversation at the message.

import { S, call, changed, fromBase64, hasPending, search, setProject } from "./state.js";
import { openActions, openProjectActions } from "./sheet.js";
import { el, fill, fold, icon, iconButton, inCopy, rowTime, t } from "./ui.js";
import { risen, tracks } from "./track.js";

const { rows: sectionRows, projectName, projectOf } = self.A1paSections;
/** The settings' days before an inactive conversation is settled, when they say none
 * (`config::DEFAULT_PUT_AWAY_DAYS`). */
const PUT_AWAY_DAYS = 7;
const SECTION_WORDS = {
  Pinned: "pinned_group",
  Projects: "projects_group",
  Conversations: "conversations_group",
  Yours: "yours_group",
  Failed: "failed_group",
  Review: "review_group",
  Working: "working_group",
  Done: "done_group",
  Snoozed: "snoozed_group",
  Settled: "settled_group",
};

/** The projects' icons as the PC gave them (`project_icon`), by project: `{ pick, url }`, the
 * user's pick it was asked for (another pick asks again) and an object URL, or null for none. */
const ICONS = new Map();
/** Draws the list again when a row's time changes its words (`sections::said::row_time`). */
let timesTimer = null;
const ICON_TYPES = { Png: "image/png", Svg: "image/svg+xml", Jpeg: "image/jpeg", Gif: "image/gif", Webp: "image/webp" };

/** A project's icon, 16 px: the PC's image once it came, else its initial on a neutral box. */
function projectIcon(key, name) {
  const pick = (S.projects.states[key] && S.projects.states[key].icon) || null;
  const had = ICONS.get(key);
  if (!had || had.pick !== pick) {
    if (had && had.url) URL.revokeObjectURL(had.url);
    ICONS.set(key, { pick, url: null });
    call("project_icon", { key }, (icon) => {
      const now = ICONS.get(key);
      if (!icon || !ICON_TYPES[icon.format] || !now || now.pick !== pick) return;
      now.url = URL.createObjectURL(new Blob([fromBase64(icon.data)], { type: ICON_TYPES[icon.format] }));
      changed("list");
    });
  }
  const url = ICONS.get(key).url;
  if (url) return el("img.proj-icon", { src: url, alt: "" });
  const initial = (name.match(/[\p{L}\p{N}]/u) || [name.charAt(0)])[0].toUpperCase();
  return el("span.proj-icon.initial", { text: initial, "aria-hidden": "true" });
}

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

/** Which branch of family `f` a list row represents and opens: the one shown, else the one the
 * user last chose in this family, else one currently at work, else one marked unseen, else latest. */
export function familyMember(f) {
  if (S.current && f.members.includes(S.current)) return S.current;
  const chosen = S.chosenBranches.get(f.root);
  if (chosen && f.members.includes(chosen)) return chosen;
  const working = f.members.find((id) => {
    const th = S.threads.get(id);
    return th && atWork(th);
  });
  if (working) return working;
  return f.members.find((id) => S.unseen.get(id) === "failed") || f.members.find((id) => S.unseen.has(id)) || f.latest.id;
}

function familyMeta(f) {
  return S.list.get(familyMember(f)) || f.latest;
}

function marker(f, up) {
  const opens = familyMember(f);
  const m = S.list.get(opens) || f.latest;
  const ths = f.members.map((id) => S.threads.get(id)).filter(Boolean);
  const waits = (label) => el("span.row-mark.warning", { title: t(label), "aria-label": t(label) }, icon("alert-triangle"));
  if (ths.some((th) => th.asks.length)) return waits("waiting_you");
  if (goalWaits(m)) return waits("goal_waits_you");
  // A failure the user acts on waits for the user too.
  if (ths.some((th) => th.failure)) return waits("mark_failure");
  // What calls the user in its track, risen to its row (`track.js`).
  if (f.members.some((id) => up.has(id))) return waits("track_row_waits");
  if (ths.some(atWork)) return working();
  if (f.members.some((id) => hasPending(id))) return el("span.row-mark.faint", { title: t("row_waiting"), "aria-label": t("row_waiting") }, icon("clock"));
  return unseenMark([opens]);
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

/** A folded project's badge: the most pressing of what it holds (`sections::Urgent`), small, on
 * its icon's corner; never a dot. */
function projectBadge(urgent) {
  if (!urgent) return null;
  const [name, cls, label] = {
    Waiting: ["alert-triangle", ".warning", "mark_waiting"],
    Failed: ["alert-triangle", "", "unseen_failed"],
    Working: ["asterisk", "", "mark_working"],
    Unseen: ["check", "", "unseen_finished"],
  }[urgent];
  return el("span.proj-badge" + cls, { title: t(label), "aria-label": t(label), role: "img" }, icon(name));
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
    timesAgain(fams);
  }

  return { header, body, update };
}

/** The list drawn again at the next minute, hour or day a row's time changes (none past a week,
 * a date never changes): one timer. */
function timesAgain(fams) {
  clearTimeout(timesTimer);
  const now = Date.now();
  const steps = fams
    .map((f) => {
      const age = Math.max(0, now - familyMeta(f).updated);
      const step = age < 3600000 ? 60000 : age < 86400000 ? 3600000 : age < 604800000 ? 86400000 : 0;
      return step ? step - (age % step) : Infinity;
    })
    .filter(Number.isFinite);
  if (!steps.length) return;
  timesTimer = setTimeout(() => changed("list"), Math.min(...steps) + 50);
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
    const opens = familyMember(f);
    const m = S.list.get(opens) || f.latest;
    const ths = f.members.map((id) => S.threads.get(id)).filter(Boolean);
    const copy = inCopy(m);
    const folder = copy ? copy.repo : m.folders && m.folders[0];
    const unseen = S.unseen.get(opens);
    return {
      project: folder ? projectOf(S.projects, folder) : null,
      failedUnseen: unseen === "failed",
      doneUnseen: unseen === "finished",
      copy: copy ? copy.path : null,
      shown: f.members.includes(S.current),
      pinned: pinOf(f) || null,
      // When its root was made (its oldest member's, the root gone): a project dates from it.
      created: Math.min(...[f.root, ...f.members].map((id) => S.list.get(id)).filter(Boolean).map((x) => x.created || 0)),
      updated: m.updated,
      // A turn of it under way, waiting for a limit's end included (as the window's and the
      // terminal's sections); the row's mark says at work for running or settling only.
      working: ths.some((th) => !!th.turn),
      // A goal waiting on any branch calls the user from the row, whichever branch it opens.
      waiting:
        ths.some((th) => th.asks.length || th.failure) ||
        f.members.some((id) => goalWaits(S.list.get(id) || m)) ||
        f.members.some((id) => up.has(id)),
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
    more: (key) => S.sideMore.has(key),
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
      kids.push(projectRow(r));
    } else if (r.copy) {
      // A working copy several conversations share: its branch, its rows set in under it.
      const c = fams.map((f) => inCopy(familyMeta(f))).find((c) => c && c.path === r.copy);
      kids.push(el("div.row.copy-line", null, icon("git-branch"), el("span.row-title", { text: c ? c.branch : "" })));
    } else if (r.more) {
      kids.push(
        el(
          "button.row.more.nested",
          {
            type: "button",
            onclick: () => {
              if (!S.sideMore.delete(r.more)) S.sideMore.add(r.more);
              changed("list");
            },
          },
          el("span.row-title", { text: r.open ? t("show_less") : t("show_more").replace("{n}", r.hidden) }),
        ),
      );
    } else {
      const under = r.inCopy !== undefined;
      const f = fams[under ? r.inCopy : r.family];
      const opens = familyMember(f);
      const m = S.list.get(opens) || f.latest;
      if (left > 0 || nested) left = Math.max(0, left - 1);
      else {
        // The stretch by recency, with no section above it: its date groups.
        const g = group(m.updated);
        if (g !== day) {
          day = g;
          kids.push(el("div.group", { text: t(g) }));
        }
      }
      const mark = marker(f, up);
      const ago = mark ? "" : rowTime(m.updated, now);
      const when = ago ? el("span.row-aside", { text: ago }) : null;
      const cls = under ? "button.row.nested.in-copy" : nested ? "button.row.nested" : "button.row";
      kids.push(row(opens, [el("span.row-title", { text: titleOf(m) }), mark, when], () => onOpen(opens), openActions, cls));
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
 * Its icon first (the chevron in its place under the keyboard's focus and the pointer); folded,
 * how many it holds and the badge of the most pressing of what it holds. */
function projectRow(r) {
  const aside = !r.open && r.count ? String(r.count) : "";
  const idle = r.count === 0;
  const cls = "button.row.project" + (idle ? ".idle" : "");
  const name = projectName(S.projects, r.project);
  const toggle = () => {
    const state = { ...(S.projects.states[r.project] || {}) };
    state.closed = !state.closed;
    setProject(r.project, state);
  };
  const node = row(
    r.project,
    [
      el("span.proj-lead", null, projectIcon(r.project, name), icon(r.open && !idle ? "chevron-down" : "chevron-right", "chev"), r.open ? null : projectBadge(r.urgent)),
      el("span.row-title", { text: name }),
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
      .map((f) => familyMeta(f))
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
