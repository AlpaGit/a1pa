// The project's scripts and services (`scripts` in the engine, its words copied faithfully): a
// sheet from the "+" menu of a conversation that works in a folder, as the window's git panel
// shows them. Each script with where it stands (a failure in the alert's color) and a button that
// runs it or stops it; a tap on the row opens the end of its output just above it, as tall as
// its last lines whatever it holds (the row tapped and those under it stay where they are),
// read again each second while it shows, only its changes crossing from the PC. What the project
// declares is read on the PC when the sheet opens; the rows are drawn again only when a run
// changes, and the output's box only when its text does.

import { S, call, onChange } from "./state.js";
import { openSheet } from "./sheet.js";
import { clean, el, fill, icon, t } from "./ui.js";

const READ_EVERY = 1000;
const TAIL_LINES = 12;

/** The sheet shown now: its conversation, what was read, the script whose output shows, the
 * number of its last change and its text, the box that shows it, the runs drawn last, the timer
 * that reads it again; null while it is closed. */
let shown = null;

// The runs change while the sheet is open: drawn again in place, when they did.
onChange((d) => {
  if (shown && d.has("scripts")) shown.draw();
});

/** Whether `v`, a value as serde writes an enum, is the variant `key` that holds a value. */
function holds(v, key) {
  return typeof v === "object" && v !== null && key in v;
}

/** Where run `r` stands, in words (`said::state`). */
export function stateWords(r) {
  const port = r.port == null ? "" : String(r.port);
  const s = r.state;
  if (s === "Running") return t(r.service ? "scripts.starting" : "scripts.running");
  if (s === "Healthy") return t("scripts.healthy", { port });
  if (s === "Unhealthy") return t("scripts.unhealthy", { port });
  if (s === "NoAnswer") return t("scripts.no_answer", { port });
  if (s === "Stopped") return t("scripts.stopped");
  if (holds(s, "Exited")) {
    if (s.Exited === 0) return t("scripts.done");
    if (s.Exited == null) return t("scripts.ended");
    return t("scripts.failed_code", { code: s.Exited });
  }
  if (holds(s, "Failed")) return t("scripts.did_not_start", { why: clean(s.Failed) });
  return "";
}

/** Whether run `r` stands failed (`State::failed`). */
export function failed(r) {
  const s = r.state;
  if (s === "Unhealthy") return true;
  if (holds(s, "Failed")) return true;
  return holds(s, "Exited") && s.Exited != null && s.Exited !== 0;
}

/** Whether run `r` is still at work (`State::running`). */
export function running(r) {
  return !!r && ["Running", "Healthy", "Unhealthy", "NoAnswer"].includes(r.state);
}

/** Why no scripts are offered, in a line (`said::unoffered`). */
export function unofferedWords(u) {
  if (u === "NoFolder") return t("scripts.no_folder");
  if (u === "Held") return t("scripts.held");
  if (holds(u, "Unreadable")) return t("scripts.unreadable", { why: clean(u.Unreadable) });
  if (holds(u, "NoScript")) return t("scripts.no_script", { name: u.NoScript });
  return t("scripts.not_now");
}

/** The end of an output: its last lines, without the blank ones they begin with. */
function tail(out) {
  const end = out.replace(/\s+$/, "").split("\n").slice(-TAIL_LINES);
  while (end.length && !end[0].trim()) end.shift();
  return end.join("\n");
}

/** Script `name`'s last run in `root`, as the PC told it. */
function runOf(root, name) {
  return (S.scriptRuns || []).find((r) => r.root === root && r.name === name);
}

function stopReading() {
  if (!shown) return;
  clearTimeout(shown.timer);
  shown.timer = null;
}

/** The open output's box: filled with its last lines, or the word for none. */
function fillOutput() {
  if (!shown || !shown.box) return;
  const out = shown.out;
  const empty = out == null || !out.trim();
  shown.box.classList.toggle("faint", empty);
  shown.box.textContent = empty ? t("scripts.no_output") : tail(out);
}

/** Reads the open script's output now, then again each second while it shows: only what changed
 * since the change it has comes, and only then is its box filled again. */
function read() {
  if (!shown || !shown.open) return;
  const { id, open } = shown;
  call("script_output", { id, name: open, seen: shown.seq }, (got) => {
    if (!shown || shown.id !== id || shown.open !== open) return;
    if (got && got.seq !== shown.seq) {
      shown.seq = got.seq;
      if (typeof got.text === "string") shown.out = got.text;
      fillOutput();
    }
    shown.timer = setTimeout(read, READ_EVERY);
  });
}

/** The scripts' sheet of conversation `id`. */
export function openScripts(id) {
  const body = el("div.actions.scripts");
  stopReading();
  shown = { id, listed: undefined, open: null, seq: 0, out: null, box: null, drawn: "", refused: null, timer: null };
  shown.draw = (force) => draw(body, force);
  call("scripts", { id }, (reply) => {
    if (!shown || shown.id !== id) return;
    // No answer: why is not known, and nothing is made up.
    shown.listed = reply === undefined || reply === null ? { Err: "NotNow" } : reply;
    shown.draw(true);
  });
  shown.draw(true);
  openSheet(t("scripts.title"), body, {
    onClose: () => {
      stopReading();
      shown = null;
    },
  });
}

/** One script's row: its name, "service", where it stands, the button that runs or stops it. */
function row(script, root) {
  const r = runOf(root, script.name);
  const at = running(r);
  const opens = shown.open === script.name;
  const toggle = () => {
    stopReading();
    shown.open = opens ? null : script.name;
    Object.assign(shown, { seq: 0, out: null });
    shown.draw(true);
    if (!opens) read();
  };
  const act = at ? t("scripts.stop") : t("scripts.start");
  return el(
    "div.script-row" + (opens ? ".on" : ""),
    {
      role: "button",
      tabindex: "0",
      "aria-expanded": opens ? "true" : "false",
      "aria-label": `${script.name}, ${t("scripts.output")}`,
      onclick: toggle,
      onkeydown: (e) => {
        if (e.target !== e.currentTarget || (e.key !== "Enter" && e.key !== " ")) return;
        e.preventDefault();
        toggle();
      },
    },
    el("span.script-name", { text: script.name }),
    script.service ? el("span.script-kind", { text: t("scripts.service") }) : null,
    el("span.script-state" + (r && failed(r) ? ".danger" : ""), { text: r ? stateWords(r) : "" }),
    el(
      "button.icon-btn.small",
      {
        type: "button",
        "aria-label": `${act} ${script.name}`,
        title: act,
        onclick: (e) => {
          e.stopPropagation();
          // Why an earlier start was refused goes with the next gesture.
          shown.refused = null;
          if (at) call("stop_script", { id: shown.id, name: script.name });
          else
            call("start_script", { id: shown.id, name: script.name }, (reply) => {
              if (reply && reply.Err !== undefined && shown) {
                shown.refused = unofferedWords(reply.Err);
                shown.draw(true);
              }
            });
        },
      },
      icon(at ? "stop" : "play"),
    ),
  );
}

/** The sheet's body: why none is offered, else each script, the open one's output above it.
 * Drawn again only when what it shows changed (`force`: a gesture, an answer): a tap on a node
 * replaced meanwhile would be lost. */
function draw(body, force) {
  if (!shown) return;
  const listed = shown.listed;
  if (listed === undefined) return fill(body, el("p.faint", { text: t("scripts.reading") }));
  if (listed.Err !== undefined) return fill(body, el("p.faint", { text: unofferedWords(listed.Err) }));
  const { root, scripts } = listed.Ok;
  if (!scripts.length) return fill(body, el("p.faint", { text: t("scripts.none") }));
  const runs = JSON.stringify(scripts.map((s) => runOf(root, s.name) || null));
  if (!force && runs === shown.drawn) return;
  shown.drawn = runs;
  const rows = [el("p.faint.script-root", { text: root })];
  shown.box = null;
  for (const s of scripts) {
    if (shown.open === s.name) {
      shown.box = el("pre.job-output.script-output");
      rows.push(shown.box);
    }
    rows.push(row(s, root));
  }
  if (shown.refused) rows.push(el("p.faint", { text: shown.refused }));
  fill(body, ...rows);
  fillOutput();
}
