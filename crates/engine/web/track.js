// Conversations that launch conversations, on the phone (`subchats::track` and `subchats::said`,
// the same rules in JavaScript): the children live in their parent's track, not in the list, and
// what calls the user in one (or in one it started, or in a branch of it) rises to the
// conversation of the list they come from; a report reads as one quiet line that names who sent
// it; above a child's composer, who started it; above a parent's, its track in words, a tap away
// from its sheet (each child, what it does; open one, tidy the finished ones, detach one, stop
// all, each tidying and detaching with Undo); after the children, its CLI's own subagents
// (`track::agents`): those that run, then those of the latest turn, a tap away from their thread,
// read only, live while it runs.

import { S, call, thread } from "./state.js";
import { render as markdown } from "./md.js";
import { trafficLine } from "./context.js";
import { limitLine, readLimits, openSubagentLimits } from "./subagent_limits.js";
import { modeOf, openSheet, closeSheet, toast } from "./sheet.js";
import { capitalized, clean, effortInForce, el, fill, icon, modeLabel, modelLabel, t, tokens } from "./ui.js";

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
  const shell = shellOf(text);
  if (shell) {
    // A cut output says where the whole of it is kept, as the window and the terminal do (`said::body`).
    const path = "`" + shell.kept + "`";
    const said = () => shell.leftOut > 0
      ? t("shell_part", { mb: String(Math.ceil(shell.leftOut / 1048576)), path })
      : t("shell_kept", { path });
    const kept = shell.kept ? "\n\n" + said() : "";
    return { said: "shell", title: shell.command.split("\n")[0], id: "", body: shell.output + kept, ended: shell.ended };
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

/** A command the user ran with `!`, read in its logged text (`bang::prompt::read`): `{dir, ended,
 * command, output}` (`ended`: `{code}`, `{noCode}`, `{stopped}` or `{unstarted: why}`; `output`:
 * its fenced block, empty when it wrote nothing), or null. */
export function shellOf(text) {
  const [head, afterDir, exited, noCode, stopped, unstarted, output, nothing] = BOOT.shell_heads || [];
  if (!head || !text.startsWith(head)) return null;
  const rest = text.slice(head.length);
  const nl = rest.indexOf("\n");
  if (nl < 0) return null;
  const first = rest.slice(0, nl);
  let dir = null;
  let ended = null;
  for (let from = 0; ; ) {
    const at = first.indexOf(afterDir, from);
    if (at < 0) break;
    const said = first.slice(at + afterDir.length);
    if (said.startsWith(exited) && said.endsWith(".") && /^-?\d+$/.test(said.slice(exited.length, -1))) ended = { code: Number(said.slice(exited.length, -1)) };
    else if (said === noCode) ended = { noCode: true };
    else if (said === stopped) ended = { stopped: true };
    else if (said.startsWith(unstarted) && said.endsWith(".")) ended = { unstarted: said.slice(unstarted.length, -1) };
    if (ended) {
      dir = first.slice(0, at);
      break;
    }
    from = at + afterDir.length;
  }
  if (!ended) return null;
  let body = rest.slice(nl + 1);
  const ticks = body.length - body.replace(/^`+/, "").length;
  if (ticks < 3) return null;
  const fence = body.slice(0, ticks);
  if (!body.startsWith(fence + "sh\n")) return null;
  body = body.slice(ticks + 3);
  // The command's closing fence: the first line that is the fence alone.
  let close = -1;
  for (let at = 0; at <= body.length; ) {
    const nl = body.indexOf("\n", at);
    const end = nl < 0 ? body.length : nl;
    if (body.slice(at, end).replace(/\r$/, "") === fence) {
      close = at;
      break;
    }
    if (nl < 0) break;
    at = nl + 1;
  }
  if (close < 0) return null;
  const command = body.slice(0, close).replace(/\n$/, "");
  const after = body.slice(close + fence.length);
  if (!after.startsWith("\n")) return null;
  const tail = after.slice(1);
  let out;
  if (tail.startsWith(output)) out = tail.slice(output.length);
  else if (tail === nothing) out = "";
  else return null;
  // The line after a cut output's block that says where it is kept (`Ran::kept`), and the bytes
  // its file left out of the middle past its ceiling (`Ran::left_out`, 0: whole).
  let kept = null;
  let leftOut = 0;
  const [, , , , , , , , whole, keptAt, part, ends, leftWords] = BOOT.shell_heads || [];
  const nl2 = out.lastIndexOf("\n");
  if (whole && nl2 >= 0 && out.slice(0, nl2).endsWith("`")) {
    const last = out.slice(nl2 + 1);
    const lead = whole + keptAt + " ";
    const partLead = part ? part + keptAt + " " : null;
    if (last.startsWith(lead) && last.endsWith(".")) {
      kept = last.slice(lead.length, -1);
      out = out.slice(0, nl2);
    } else if (partLead && last.startsWith(partLead) && last.endsWith(leftWords)) {
      const rest = last.slice(partLead.length, -leftWords.length);
      const at = rest.indexOf(ends);
      // Digits only, never 0: as the engine writes it.
      const digits = at < 0 ? "" : rest.slice(at + ends.length);
      const left = /^\d+$/.test(digits) ? Number(digits) : 0;
      if (left > 0) {
        kept = rest.slice(0, at);
        leftOut = left;
        out = out.slice(0, nl2);
      }
    }
  }
  return { dir, ended, command, output: out, kept, leftOut };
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
  if (r.said === "shell") {
    const e = r.ended || {};
    const words =
      e.code === 0 || !r.ended ? "shell_done" : e.code !== undefined ? "shell_code" : e.noCode ? "shell_no_code" : e.stopped ? "shell_stopped" : "shell_unstarted";
    return t(words, { title: r.title.trim(), code: e.code ?? "", why: clean(e.unstarted || "") });
  }
  if (r.said === "reviewed") {
    const words = r.findings === 0 ? "review_none" : r.findings === 1 ? "review_one" : r.findings ? "review_many" : "review_done";
    return t(words, { model: clean(r.model.trim()) || "a1pa", n: r.findings || 0 });
  }
  const title = !r.title.trim() || r.title.trim() === "Untitled chat" ? t("subchat_untitled") : clean(r.title.trim());
  const why = (BOOT.subchat_reasons || []).find(([words]) => words === r.body);
  return t(SAID_WORDS[r.said], { title, why: t(why ? why[1] : "subchat_refused") });
}

/** Whether a report's words show by default (a task, a message), and whether it has any. */
export const reportOpen = (said) => ["task", "wrote", "room", "mentioned", "user_room", "shell"].includes(said);
export const reportHasBody = (said) => ["task", "wrote", "finished", "waits", "wake", "room", "mentioned", "user_room", "reviewed", "shell"].includes(said);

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
  const agents = id ? agentsShown(id) : [];
  const limits = id && readLimits(id, () => { if (box.isConnected && S.current === id) drawTrack(box, id, onOpen); });
  const bounded = limitLine(limits);
  box.hidden = !kids.length && !agents.length && !bounded;
  if (box.hidden) return box.replaceChildren();
  const words = bounded || agentsLine(trackLine(kids.map((c) => c.state)), agents);
  box.onclick = () => kids.length || agents.length ? openTrack(id, onOpen) : openSubagentLimits(id);
  fill(box, [icon("message-square"), el("span.goal-text", { text: words })]);
  box.setAttribute("aria-label", `${kids.length ? t("track_title") : agentsHeading(agents)}: ${words}`);
}

/** The subagents a track shows (`track::agents::shown`): those that run, then those started
 * since the user's last message loaded here, the newest first. */
export function agentsShown(id) {
  const th = S.threads.get(id);
  if (!th) return [];
  let since = null;
  for (const r of [...th.roots.values()].reverse()) {
    if (r.kind === "user") {
      since = r.date;
      break;
    }
  }
  return th.agents
    .filter((a) => a.ended == null || (since !== null && a.started >= since))
    .sort((a, b) => (a.ended != null) - (b.ended != null) || b.started - a.started);
}

/** The track's line with its subagents (`track::agents::line`). */
export function agentsLine(children, agents) {
  const working = agents.filter((a) => a.ended == null).length;
  let own = "";
  if (working === 1) own = t("agents_working_one");
  else if (working) own = t("agents_working_many", { n: working });
  else if (agents.length && !children) own = agents.length === 1 ? t("agents_rest_one") : t("agents_rest_many", { n: agents.length });
  return [children, own].filter(Boolean).join(", ");
}

/** The title over subagents: their CLI's name when they share it, else a plain word
 * (`track::agents::heading`). */
export function agentsHeading(agents) {
  return agents.length && agents.every((a) => a.cli === agents[0].cli)
    ? t("agents_title", { cli: agents[0].cli })
    : t("agents_title_mixed");
}

/** A subagent's title (`track::agents::title`). */
function agentTitle(a) {
  const w = [a.what, a.kind].map((x) => (x || "").trim()).find(Boolean);
  return w ? clean(w) : t("agent_untitled");
}

/** What a subagent does now, where it runs, then its kind (`track::agents::state`). */
function agentState(a) {
  const parts = [a.ended == null ? t("agent_working") : a.ok ? t("agent_done") : t("agent_unfinished")];
  if (a.background && a.ended == null) parts.push(t("agent_background"));
  const kind = (a.kind || "").trim();
  if (kind && kind !== (a.what || "").trim()) parts.push(clean(kind));
  return parts.join(", ");
}

/** A subagent's thread, read only, in a sheet: its task, its replies, a quiet line a step; live
 * while it runs, an entry missed on the way reading it whole again. */
function openAgent(id, a) {
  const th = thread(id);
  const body = el("div.agent-thread");
  let count = 0;
  const add = (e) => {
    count += 1;
    if (e.kind === "user") {
      body.append(el("div.faint.agent-task", { text: t("agent_task") }), el("div.md.agent-text", null, markdown(e.text)));
    } else if (e.kind === "a1pa") {
      body.append(el("div.md.agent-text", null, markdown(e.text)));
    } else {
      const line = (e.text.split("\n").find((l) => l.trim()) || "").trim();
      body.append(el("div.faint.agent-step", { text: line }));
    }
  };
  const read = () =>
    call("cli_agent", { id, call: a.call }, (got) => {
      body.replaceChildren();
      count = 0;
      if (!got) return body.append(el("div.faint", { text: t("agent_unreadable") }));
      for (const e of got.entries) add(e);
    });
  th.onAgentEntry = (c, n, e) => {
    if (c !== a.call || !body.isConnected) return;
    if (n === count) add(e);
    else if (n > count) read();
  };
  read();
  // Its head follows its row; one at work in the background stops by its background work.
  const title = el("span", { text: agentTitle(a) });
  const state = el("span.faint.track-detail", { text: agentState(a) });
  // Its one action, as the track's own "Stop all".
  const stop = el("button.secondary-btn", { type: "button", hidden: true }, icon("stop"), t("agent_stop"));
  const head = el("div.agent-head", null, title, state, stop);
  const traffic = el("p.faint");
  const show = (row) => {
    state.textContent = agentState(row);
    traffic.textContent = (row.traffic || []).map((m) => `${clean(m.model)}: ${trafficLine(m.traffic)} ${t("context.first_context", { n: tokens(m.traffic.first) })} ${t("context.last_context", { n: tokens(m.traffic.last) })}`).join("\n");
    traffic.hidden = !traffic.textContent;
    const job = row.background && row.ended == null ? th.jobs?.find((j) => j.agent === row.call) : null;
    stop.hidden = !job;
    stop.onclick = job ? () => call("stop_jobs", { id, job: job.id }) : null;
  };
  // Its row or the background work changed.
  th.onAgentRow = () => {
    const row = th.agents.find((x) => x.call === a.call);
    if (row && head.isConnected) show(row);
  };
  show(a);
  openSheet(`${t("agent_of", { cli: a.cli })}, ${t("agent_read_only")}`, el("div.goal-sheet", null, head, traffic, body));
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

/** The track's sheet: each child, a tap opens it (its latest branch); Detach on its row; its
 * CLI's own subagents after them, a tap opens one's thread; the finished children tidied and
 * all stopped below. */
export function openTrack(id, onOpen) {
  const kids = childrenOf(id);
  const agents = agentsShown(id);
  if (!kids.length && !agents.length) return;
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
  // Under the children, their own title; alone, the sheet's title names them.
  if (agents.length && kids.length) rows.push(el("div.faint.track-head", { text: agentsHeading(agents) }));
  for (const a of agents) {
    rows.push(
      el(
        "div.track-row",
        null,
        el(
          "button.action-row.grow",
          // Its thread takes the sheet's place (and its entry in the history).
          { type: "button", onclick: () => openAgent(id, a) },
          el("span.grow", null, el("span", { text: agentTitle(a) }), el("span.faint.track-detail", { text: agentState(a) })),
        ),
      ),
    );
  }
  const acts = [el("button.secondary-btn", { type: "button", onclick: () => openSubagentLimits(id) }, t("subagents.settings"))];
  if (kids.some((c) => c.state === "rest")) acts.push(el("button.secondary-btn", { type: "button", onclick: () => { closeSheet(); tidy(id); } }, icon("archive"), t("track_tidy")));
  if (kids.some((c) => c.state === "working" || c.state === "waiting" || c.state === "below")) acts.push(el("button.secondary-btn", { type: "button", onclick: () => { closeSheet(); call("stop_all", { id }); } }, icon("stop"), t("track_stop_all")));
  openSheet(kids.length ? t("track_title") : agentsHeading(agents), el("div.goal-sheet", null, ...rows, acts.length ? el("div.goal-acts", null, ...acts) : null));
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
