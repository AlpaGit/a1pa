// The work the conversation's coding agent runs in the background (`jobs` in the engine, its
// words copied faithfully): one quiet line each over the composer, three at most (more: one line
// counts them and opens the list above it), what it does and for how long, a tap on the line to
// open the end of its output just above it (read again each second while it shows), and a quiet
// cross that stops it. The block grows upward from the composer: what opens goes above the line
// tapped, which stays where it was.

import { call, S } from "./state.js";
import { el, icon, t } from "./ui.js";

const SHOWN = 3;
const READ_EVERY = 1000;
const TAIL_LINES = 8;

/** The job whose output shows, what was read of it, the list of more than three opened, and the
 * timer that draws the lines again when how long one has run says something else. */
const open = { id: null, job: null, out: undefined, timer: null, all: false, tick: null };

const ICONS = { command: "terminal", monitor: "eye", agent: "message-square", other: "clock" };

/** A kind of work, in the interface's words (`jobs::kind`). */
function kind(k) {
  return t("jobs.kind_" + k);
}

/** How long a job has run, to the minute, then in days (`jobs::ran`). */
function ran(since) {
  const m = Math.floor(Math.max(0, Date.now() - since) / 60000);
  if (m === 0) return t("jobs.since_moment");
  const [d, h] = [Math.floor(m / 1440), Math.floor(m / 60) % 24];
  const day = t("jobs.day");
  const time =
    d > 0 ? (h > 0 ? `${d} ${day} ${h} h` : `${d} ${day}`) : m < 60 ? `${m} min` : `${h} h ${String(m % 60).padStart(2, "0")}`;
  return t("jobs.since", { time });
}

/** When `ran` says something else for one of `jobs`: at the next minute of the soonest. */
function nextChange(jobs) {
  const now = Date.now();
  return Math.min(...jobs.map((j) => 60000 - (Math.max(0, now - j.since) % 60000)));
}

/** The line for more than three (`jobs::line`). */
function counted(jobs) {
  const same = jobs.every((j) => j.kind === jobs[0].kind);
  const many = { command: "commands_many", monitor: "monitors_many", agent: "agents_many" };
  return t("jobs." + ((same && many[jobs[0].kind]) || "jobs_many"), { n: jobs.length });
}

function stopReading() {
  clearTimeout(open.timer);
  open.timer = null;
}

/** Reads the open job's output now, then again each second while it shows. */
function read(redraw) {
  const { id, job } = open;
  call("job_output", { id, job }, (out) => {
    if (open.id !== id || open.job !== job) return;
    open.out = out === undefined ? null : out;
    redraw();
    open.timer = setTimeout(() => read(redraw), READ_EVERY);
  });
}

/** Enter and Space act as a tap on a line that is a button. */
function keyed(act) {
  return (e) => {
    if (e.target !== e.currentTarget || (e.key !== "Enter" && e.key !== " ")) return;
    e.preventDefault();
    act();
  };
}

/** The end of an output: its last lines, without the blank ones they begin with (`jobs::tail`). */
function tail(out) {
  const end = out.replace(/\s+$/, "").split("\n").slice(-TAIL_LINES);
  while (end.length && !end[0].trim()) end.shift();
  return end.join("\n");
}

/** Fills `box` with conversation `id`'s background work, hidden when none runs. */
export function drawJobs(box, id) {
  const th = S.threads.get(id);
  // A subagent of the CLI's shows in the track, with its thread.
  const jobs = ((th && th.jobs) || []).filter((j) => !j.agent);
  if (open.id && (open.id !== id || !jobs.some((j) => j.id === open.job))) {
    stopReading();
    Object.assign(open, { id: null, job: null, out: undefined });
  }
  if (!jobs.length) open.all = false;
  box.hidden = !jobs.length;
  const redraw = () => drawJobs(box, id);
  clearTimeout(open.tick);
  open.tick = jobs.length ? setTimeout(redraw, nextChange(jobs)) : null;
  const rows = [];
  const folded = jobs.length > SHOWN && !open.all;
  for (const j of jobs) {
    const shows = open.id === id && open.job === j.id;
    // Counted and folded, the job whose output shows stays, above the line that counts.
    if (folded && !shows) continue;
    const toggle = () => {
      stopReading();
      if (shows) Object.assign(open, { id: null, job: null, out: undefined });
      else {
        Object.assign(open, { id, job: j.id, out: undefined });
        read(redraw);
      }
      redraw();
    };
    if (shows) {
      const out = open.out;
      const empty = out === undefined || out === null || !out.trim();
      const text =
        out === undefined ? t("jobs.reading") : out === null ? t("jobs.output_gone") : empty ? t("jobs.no_output") : tail(out);
      rows.push(el("pre.job-output" + (empty ? ".faint" : ""), { text }));
    }
    rows.push(
      el(
        "div.goal-line.wake-line.job-line",
        {
          role: "button",
          tabindex: "0",
          "aria-expanded": shows ? "true" : "false",
          "aria-label": `${(j.what || "").trim() || kind(j.kind)}, ${t(shows ? "jobs.output_close" : "jobs.output")}`,
          onclick: toggle,
          onkeydown: keyed(toggle),
        },
        icon(ICONS[j.kind] || "clock"),
        el("span.wake-text", { text: (j.what || "").trim() || kind(j.kind) }),
        el("span.job-since", { text: ran(j.since) }),
        el(
          "button.icon-btn.small",
          {
            type: "button",
            "aria-label": t("jobs.stop"),
            title: t("jobs.stop"),
            onclick: (e) => {
              e.stopPropagation();
              call("stop_jobs", { id, job: j.id });
            },
          },
          icon("x"),
        ),
      ),
    );
  }
  if (jobs.length > SHOWN) {
    const fold = () => {
      open.all = !open.all;
      redraw();
    };
    rows.push(
      el(
        "div.goal-line.wake-line",
        {
          role: "button",
          tabindex: "0",
          "aria-expanded": open.all ? "true" : "false",
          "aria-label": t(open.all ? "jobs.list_close" : "jobs.list_open"),
          onclick: fold,
          onkeydown: keyed(fold),
        },
        icon("terminal"),
        el("span.wake-text", { text: counted(jobs) }),
        el(
          "button.icon-btn.small",
          {
            type: "button",
            "aria-label": t("jobs.stop_all"),
            title: t("jobs.stop_all"),
            onclick: (e) => {
              e.stopPropagation();
              call("stop_jobs", { id, job: null });
            },
          },
          icon("x"),
        ),
      ),
    );
  }
  box.replaceChildren(...rows);
}
