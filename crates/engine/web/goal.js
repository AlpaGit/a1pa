// The conversation's goal on the phone (`goal::said`, the same rules in JavaScript): one line above
// the composer while it has one (its objective and its state), and a sheet on a tap
// (the whole objective, the rounds, the reviewer's last word and next step, the user's limit,
// Pause or Resume, Edit, Clear with Undo). Every gesture says what `/goal ...` would.

import { S, call, thread } from "./state.js";
import { openSheet, closeSheet, toast } from "./sheet.js";
import { clean, el, fill, icon, t } from "./ui.js";

/** The limits offered, in their order: none, then rounds, then hours (`said::LIMITS`). */
const LIMITS = [null, { rounds: 10 }, { rounds: 25 }, { minutes: 60 }, { minutes: 240 }];

/** How a goal shows (`said::shown`): its state, its turn and an approval waiting. */
export function shownOf(goal, th, asking) {
  if (goal.state === "done") return { k: "met" };
  if (goal.state === "paused") return { k: "paused", limited: !!goal.limited };
  if (goal.state === "blocked") return { k: "blocked" };
  if (asking) return { k: "approval" };
  if (goal.checking) return { k: "checking" };
  const w = th && th.turn && th.turn.Waiting;
  if (w && w.folder) return { k: "folder" };
  if (w) return { k: "waiting", until: w.until || null, limit: !!w.limit };
  return { k: "on", round: goal.round || 0 };
}

/** The line's one action in a state (`said::action`): "pause", "resume", "reply" or none. */
export function actionOf(s) {
  if (s.k === "on" || s.k === "checking" || s.k === "waiting" || s.k === "folder") return "pause";
  if (s.k === "paused") return "resume";
  if (s.k === "blocked") return "reply";
  return null;
}

const clock = (at) => new Date(at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false });

/** The state in words (`said::line_state`); empty for a goal at work before its first round. */
export function lineState(goal, s) {
  switch (s.k) {
    case "on":
      return s.round ? t("goal_round").replace("{n}", s.round) : "";
    case "checking":
      return t("goal_checking");
    case "waiting":
      return s.limit && s.until ? t("goal_waiting_limit").replace("{time}", clock(s.until)) : t("goal_waiting");
    case "folder":
      return t("goal_waiting_folder");
    case "approval":
      return t("goal_approval");
    case "paused":
      return s.limited ? t("goal_limited") : t("goal_paused");
    case "blocked": {
      const why = (goal.why || "").trim();
      return why ? t("goal_blocked").replace("{why}", clean(why)) : t("goal_blocked_plain");
    }
    default:
      return t("goal_met");
  }
}

const actionWords = { pause: "goal_pause", resume: "goal_resume", reply: "goal_reply" };

function limitWords(l) {
  if (!l) return t("goal_no_limit");
  if (l.rounds) return t("goal_limit_rounds").replace("{n}", l.rounds);
  return t("goal_limit_hours").replace("{n}", Math.floor(l.minutes / 60));
}

const sameLimit = (a, b) => (a ? a.rounds || null : null) === (b ? b.rounds || null : null) && (a ? a.minutes || null : null) === (b ? b.minutes || null : null);

/** The goal of conversation `id` and how it shows now; null without one. */
export function goalOf(id) {
  const m = S.list.get(id);
  const goal = m && m.goal;
  if (!goal) return null;
  const th = thread(id);
  const asking = !!(th && th.asks.length);
  const s = shownOf(goal, th, asking);
  return { goal, s, state: lineState(goal, s), action: actionOf(s) };
}

/** `/goal <words>` for conversation `id`; what a clear takes away is offered back. */
function command(id, words) {
  // Read now: the sheet may have stayed open while the goal moved on.
  const m = S.list.get(id);
  const goal = m && m.goal;
  call("goal", { id, words });
  if (words === "clear" && goal && goal.state !== "done") toast(t("goal_cleared"), t("undo"), () => call("goal_restore", { id, goal }));
}

/** The line above the composer: drawn into `box`, hidden without a goal. `onReply` gives the
 * field the focus (a blocked goal resumes on the user's next message); `onEdit` puts the
 * objective back in the field. */
export function drawGoalLine(box, id, { onReply, onEdit }) {
  const g = id && goalOf(id);
  box.hidden = !g;
  if (!g) return box.replaceChildren();
  const first = (g.goal.text.split("\n").find((l) => l.trim()) || "").trim();
  box.onclick = () => openGoal(id, { onReply, onEdit });
  const parts = [icon("flag", "goal-flag"), el("span.goal-text", { text: first })];
  if (g.state) parts.push(el("span.goal-state", { text: g.state }));
  fill(box, parts);
  box.setAttribute("aria-label", `${t("goal_title")}: ${first}${g.state ? ", " + g.state : ""}`);
}

/** The goal's sheet: the whole objective and its gestures. */
export function openGoal(id, { onReply, onEdit }) {
  const g = goalOf(id);
  if (!g) return;
  const { goal } = g;
  const label = (k) => el("div.goal-label", { text: t(k) });
  const body = [el("div.goal-whole", { text: goal.text }), el("div.goal-by", { text: t(goal.by === "agent" ? "goal_by_agent" : "goal_by_user") })];
  // Blocked, its reason follows under "Last review": the state is said alone.
  if (g.s.k === "blocked") body.push(el("div.goal-by", { text: t("goal_blocked_plain") }));
  else if (g.state && g.s.k !== "on") body.push(el("div.goal-by", { text: g.state }));
  body.push(el("div.goal-by", { text: goal.round === 1 ? t("goal_round_so_far") : t("goal_rounds_so_far").replace("{n}", goal.round || 0) }));
  for (const [k, words] of [["goal_last_word", goal.why], ["goal_next_step", goal.next]]) {
    if (words && words.trim()) body.push(el("div.goal-said", null, label(k), el("div", { text: clean(words.trim()) })));
  }
  // The limit: one row each, the one in force ticked.
  const limits = LIMITS.map((l) =>
    el(
      "button.action-row",
      { type: "button", "aria-pressed": String(sameLimit(l, goal.limit)), onclick: () => { call("goal_limit", { id, limit: l }); closeSheet(); } },
      el("span.grow", { text: limitWords(l) }),
      sameLimit(l, goal.limit) ? icon("check") : null,
    ),
  );
  body.push(el("div.goal-said", null, label("goal_limit_title"), ...limits));
  const acts = [];
  if (g.action === "pause" || g.action === "resume") {
    acts.push(el("button.primary-btn", { type: "button", onclick: () => { command(id, g.action); closeSheet(); } }, t(actionWords[g.action])));
  } else if (g.action === "reply") {
    acts.push(el("button.primary-btn", { type: "button", onclick: () => { closeSheet(); onReply(); } }, t(actionWords.reply)));
  }
  acts.push(el("button.secondary-btn", { type: "button", onclick: () => { closeSheet(); onEdit(goal.text); } }, t("goal_edit")));
  acts.push(el("button.secondary-btn", { type: "button", onclick: () => { closeSheet(); command(id, "clear"); } }, t("goal_clear")));
  body.push(el("div.goal-acts", null, ...acts));
  openSheet(t("goal_title"), el("div.goal-sheet", null, ...body));
}
