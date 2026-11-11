// Conversations that launch conversations, on the phone (`subchats::track` and `subchats::said`,
// the same rules in JavaScript): the children live in their parent's track, not in the list, and
// what calls the user in one (or in one it started, or in a branch of it) rises to the
// conversation of the list they come from; a report reads as one quiet line that names who sent
// it; above a child's composer, who started it; above a parent's, its track in words, a tap away
// from its sheet (each child, what it does; open one, tidy the finished ones, detach one, stop
// all, each tidying and detaching with Undo).

import { S, call } from "./state.js";
import { modeOf, openSheet, closeSheet, toast } from "./sheet.js";
import { capitalized, clean, effortInForce, el, fill, icon, modeLabel, modelLabel, t } from "./ui.js";

const BOOT = self.A1PA_BOOT || {};

/** The conversation a branch grew from, up through its forks; itself when it is no branch. */
function branchRoot(byId, m) {
  let at = m;
  for (let k = 0; k < 64; k++) {
    const p = at.parent && byId.get(at.parent.id);
    if (!p) break;
    at = p;
  }
  return at;
}

/** For each conversation of `list` that lives in a track, the one whose track it is in. */
function upMap(list) {
  const byId = new Map(list.map((m) => [m.id, m]));
  const up = new Map();
  for (const m of list) {
    const root = branchRoot(byId, m);
    const by = root.launched_by && byId.get(root.launched_by);
    if (by && !by.trashed && !root.settled && by.id !== root.id) up.set(m.id, by.id);
  }
  return up;
}

/** For each conversation of `list` that lives in a track, the conversation of the list it rises
 * to (`track::Tracks`). */
export function tracks(list) {
  const up = upMap(list);
  const top = new Map();
  for (const [m, by] of up) {
    let at = by;
    for (let k = 0; k < 64; k++) {
      if (top.has(at)) {
        at = top.get(at);
        break;
      }
      if (!up.has(at)) break;
      at = up.get(at);
    }
    top.set(m, at);
  }
  return top;
}

/** The conversations with something that calls the user under them in their track
 * (`Tracks::below`). */
function below(list) {
  const up = upMap(list);
  const out = new Set();
  for (const m of list) {
    if (m.trashed || !calls(stateOf(m))) continue;
    let at = m.id;
    for (let k = 0; k < 64 && up.has(at) && !out.has(up.get(at)); k++) {
      at = up.get(at);
      out.add(at);
    }
  }
  return out;
}

/** What conversation `m` does now (`track::state`): an approval, a blocked goal, work, a
 * failure, or rest. */
export function stateOf(m) {
  const th = S.threads.get(m.id);
  if (th && th.asks.length) return "waiting";
  if (m.goal && m.goal.state === "blocked") return "blocked";
  // At work as the list says it: never a wait for a limit's end.
  if (th && (th.turn === "Running" || th.turn === "Settling")) return "working";
  if (th && th.failure) return "failed";
  return "rest";
}

const RANK = { waiting: 5, blocked: 4, below: 3, failed: 2, working: 1, rest: 0 };

/** Whether a state calls the user: it rises, never hidden. */
export const calls = (s) => s === "waiting" || s === "blocked" || s === "below" || s === "failed";

/** The conversations of the list under which something calls the user in a track. */
export function risen(list, top) {
  const out = new Set();
  for (const m of list) if (!m.trashed && top.has(m.id) && calls(stateOf(m))) out.add(top.get(m.id));
  return out;
}

/** The children in the track of conversation `id` (`track::children`): started by it or by one
 * it branched from, one per family of branches, each with its latest member and its most
 * pressing state; the most recently updated first. */
export function childrenOf(id) {
  const list = [...S.list.values()];
  const byId = new Map(list.map((m) => [m.id, m]));
  const line = [];
  for (let at = byId.get(id); at && line.length < 64 && !line.includes(at.id); at = at.parent && byId.get(at.parent.id)) line.push(at.id);
  const out = new Map();
  for (const m of list) {
    if (!m.trashed && !m.settled && m.launched_by && line.includes(m.launched_by)) out.set(m.id, { root: m, latest: m, members: [m] });
  }
  for (const m of list) {
    if (m.trashed || !m.parent) continue;
    const c = out.get(branchRoot(byId, m).id);
    if (!c) continue;
    c.members.push(m);
    if (m.updated > c.latest.updated) c.latest = m;
  }
  const deeper = below(list);
  return [...out.values()]
    .map((c) => {
      const states = c.members.map(stateOf).concat(c.members.some((m) => deeper.has(m.id)) ? ["below"] : []);
      return { ...c, state: states.reduce((a, b) => (RANK[b] > RANK[a] ? b : a), "rest") };
    })
    .sort((a, b) => b.latest.updated - a.latest.updated || (b.root.id < a.root.id ? -1 : 1));
}

/** The track's line in words (`track::line`); "" without children. */
export function trackLine(states) {
  if (!states.length) return "";
  const n = (s) => states.filter((x) => s.includes(x)).length;
  const [working, failed, waiting] = [n(["working"]), n(["failed"]), n(["waiting", "blocked", "below"])];
  const parts = [];
  if (working) parts.push(t("track_working", { n: working }));
  if (failed) parts.push(t("track_failed", { n: failed }));
  if (waiting === 1) parts.push(t("track_waiting_one"));
  else if (waiting) parts.push(t("track_waiting_many", { n: waiting }));
  if (parts.length) return parts.join(", ");
  return states.length === 1 ? t("track_rest_one") : t("track_rest_many", { n: states.length });
}

const STATE_WORDS = { working: "track_state_working", waiting: "track_state_waiting", blocked: "track_state_blocked", below: "track_state_below", failed: "track_state_failed", rest: "track_state_rest" };

/** A report or a message of another conversation, read in its logged text (`said::read`):
 * `{said, title, id, body}`, or null. */
export function readReport(kind, text) {
  if (kind !== "work" || !text.startsWith("[")) return null;
  // A conversation's own wake-up: its name, its instruction (`said::wake_of`).
  const [head, due, instruction] = BOOT.wake_heads || [];
  if (head && text.startsWith(head)) {
    const at = text.indexOf(due, head.length);
    const words = at < 0 ? -1 : text.indexOf(instruction, at + due.length);
    if (words >= 0) return { said: "wake", title: text.slice(head.length, at), id: "", body: text.slice(words + instruction.length) };
  }
  const heads = BOOT.subchat_heads || [];
  let from = 1;
  for (;;) {
    const at = text.indexOf("] Chat ", from);
    if (at < 0) return null;
    const title = text.slice(1, at);
    const rest = text.slice(at + "] Chat ".length);
    const space = rest.indexOf(" ");
    if (space > 0) {
      const after = rest.slice(space + 1);
      const review = reviewOf(after);
      if (review) return { said: "reviewed", title, id: rest.slice(0, space), ...review };
      const head = heads.find(([h]) => after.startsWith(h));
      if (head) return { said: head[1], title, id: rest.slice(0, space), body: after.slice(head[0].length) };
    }
    from = at + 1;
  }
}

/** A review's report after "[Title] Chat <id> " (`said::review_of`): its model, its findings
 * counted (null: its reply numbers none), its reply; or null. */
function reviewOf(after) {
  const [head, end, none, one, many, below] = BOOT.review_heads || [];
  if (!head || !after.startsWith(head)) return null;
  const close = after.indexOf(end, head.length);
  if (close < 0) return null;
  const inside = after.slice(head.length, close);
  const comma = inside.lastIndexOf(", ");
  if (comma < 0) return null;
  const count = inside.slice(comma + 2);
  let findings;
  if (count === none) findings = 0;
  else if (count === one) findings = 1;
  else if (count === below) findings = null;
  else if (count.endsWith(many) && /^\d+$/.test(count.slice(0, -many.length))) findings = Number(count.slice(0, -many.length));
  else return null;
  return { model: inside.slice(0, comma), findings, body: after.slice(close + end.length) };
}

const SAID_WORDS = { task: "subchat_task", wrote: "subchat_wrote", finished: "subchat_finished", silent: "subchat_silent", failed: "subchat_failed", waits: "subchat_waits", stopped: "subchat_stopped", wake: "subchat_wake", room: "subchat_room", mentioned: "subchat_mentioned", user_room: "subchat_user_room" };

/** The quiet line a report shows as (`said::line`). */
export function reportLine(r) {
  if (r.said === "reviewed") {
    const words = r.findings === 0 ? "review_none" : r.findings === 1 ? "review_one" : r.findings ? "review_many" : "review_done";
    return t(words, { model: clean(r.model.trim()) || "a1pa", n: r.findings || 0 });
  }
  const title = !r.title.trim() || r.title.trim() === "Untitled chat" ? t("subchat_untitled") : clean(r.title.trim());
  const why = (BOOT.subchat_reasons || []).find(([words]) => words === r.body);
  return t(SAID_WORDS[r.said], { title, why: t(why ? why[1] : "subchat_refused") });
}

/** Whether a report's words show by default (a task, a message), and whether it has any. */
export const reportOpen = (said) => ["task", "wrote", "room", "mentioned", "user_room"].includes(said);
export const reportHasBody = (said) => ["task", "wrote", "finished", "waits", "wake", "room", "mentioned", "user_room", "reviewed"].includes(said);

/** The conversation that started `id`'s family of branches, while it is not in the trash, with
 * that family's root (`track::launcher`). */
export function launcher(id) {
  const byId = S.list;
  const m = byId.get(id);
  if (!m) return null;
  const root = branchRoot(byId, m);
  const by = root.launched_by && byId.get(root.launched_by);
  return by && !by.trashed && by.id !== root.id ? { root, by } : null;
}

/** Above a child's composer (or one of its branches'): who started it, a tap away. */
export function drawLineage(box, id, onOpen) {
  const l = id && launcher(id);
  const by = l && l.by;
  const show = !!by;
  box.hidden = !show;
  if (!show) return box.replaceChildren();
  const title = by.title.trim() ? clean(by.title.trim()) : t("subchat_untitled");
  box.onclick = () => onOpen(by.id);
  fill(box, [icon("message-square"), el("span.goal-text", { text: t("subchat_started_by", { title }) })]);
}

/** Above a parent's composer: its track in words, its sheet a tap away. */
export function drawTrack(box, id, onOpen) {
  const kids = id ? childrenOf(id) : [];
  box.hidden = !kids.length;
  if (!kids.length) return box.replaceChildren();
  const words = trackLine(kids.map((c) => c.state));
  box.onclick = () => openTrack(id, onOpen);
  fill(box, [icon("message-square"), el("span.goal-text", { text: words })]);
  box.setAttribute("aria-label", `${t("track_title")}: ${words}`);
}

/** A child's row, under its title: what it does first, then its model and the effort it runs
 * at, its mode. */
function detail(c) {
  const parts = [t(STATE_WORDS[c.state])];
  const pick = c.latest.pick;
  if (pick) {
    parts.push(modelLabel(pick.model));
    const effort = effortInForce(pick.connector, pick.model, pick.effort);
    if (effort) parts.push(capitalized(effort.label || effort.id));
  }
  if (c.latest.folders && c.latest.folders.length) parts.push(modeLabel(modeOf(c.latest.id)));
  return parts.join(", ");
}

/** The track's sheet: each child, a tap opens it (its latest branch); Detach on its row; the
 * finished ones tidied and all stopped below. */
export function openTrack(id, onOpen) {
  const kids = childrenOf(id);
  if (!kids.length) return;
  const rows = kids.map((c) =>
    el(
      "div.track-row",
      null,
      el(
        "button.action-row.grow",
        { type: "button", onclick: () => { onOpen(c.latest.id); closeSheet(); } },
        el("span.grow", null, el("span", { text: c.root.title.trim() ? clean(c.root.title.trim()) : t("subchat_untitled") }), el("span.faint.track-detail", { text: detail(c) })),
      ),
      // Quieter than the row: one main action per row, opening it.
      el("button.link-btn", { type: "button", onclick: () => { closeSheet(); detach(c.root.id, c.root.launched_by); } }, t("track_detach")),
    ),
  );
  const acts = [];
  if (kids.some((c) => c.state === "rest")) acts.push(el("button.secondary-btn", { type: "button", onclick: () => { closeSheet(); tidy(id); } }, icon("archive"), t("track_tidy")));
  if (kids.some((c) => c.state === "working" || c.state === "waiting" || c.state === "below")) acts.push(el("button.secondary-btn", { type: "button", onclick: () => { closeSheet(); call("stop_all", { id }); } }, icon("stop"), t("track_stop_all")));
  openSheet(t("track_title"), el("div.goal-sheet", null, ...rows, acts.length ? el("div.goal-acts", null, ...acts) : null));
}

/** Child `child` out of the track of `from`, offered back for a moment. */
function detach(child, from) {
  call("detach", { id: child });
  toast(t("track_detached"), t("undo"), () => call("reattach", { id: child, to: from }));
}

/** The children at rest of `id` tidied; those the engine says it tidied are offered back. */
function tidy(id) {
  call("tidy", { id }, (ids) => {
    if (!Array.isArray(ids) || !ids.length) return;
    const said = ids.length === 1 ? t("track_tidied_one") : t("track_tidied_many", { n: ids.length });
    toast(said, t("undo"), () => call("untidy", { id, ids }));
  });
}
