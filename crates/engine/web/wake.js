// A conversation's wake-ups (`wake::said` in the engine, copied faithfully): one quiet line each
// over the composer, its name, cadence and end, whether it is paused, waits for the turn or came
// late, a quiet pause or resume, and a quiet cross that stops it, with an undo.

import { call } from "./state.js";
import { el, icon, t } from "./ui.js";
import { toast } from "./sheet.js";

/** A cadence in the interface's words (`said::every`). */
function every(e) {
  if (e && typeof e.cron === "string") return t("wake_cron", { line: e.cron });
  const m = e && e.minutes;
  if (m % (60 * 24) === 0) return m === 60 * 24 ? t("wake_day") : t("wake_days", { n: m / (60 * 24) });
  if (m % 60 === 0) return m === 60 ? t("wake_hour") : t("wake_hours", { n: m / 60 });
  return m === 1 ? t("wake_minute") : t("wake_minutes", { n: m });
}

/** A moment: its time today, else its date and time (`said::moment`). */
function moment(at) {
  const d = new Date(at);
  const two = (n) => String(n).padStart(2, "0");
  const time = `${two(d.getHours())}:${two(d.getMinutes())}`;
  return d.toDateString() === new Date().toDateString() ? time : `${two(d.getDate())}/${two(d.getMonth() + 1)} ${time}`;
}

/** Wake-up `w`'s line (`said::line`). */
export function wakeLine(w) {
  let s = t("wake_line", { name: w.name, every: every(w.every) });
  if (w.until) s += t("wake_until", { at: moment(w.until) });
  if (w.left === 1) s += t("wake_last");
  else if (w.left) s += t("wake_runs", { n: w.left });
  if (w.paused) s += t("wake_paused");
  else if (w.waiting) s += t("wake_waiting");
  else if (w.late) s += t("wake_late");
  return s;
}

/** Fills `box` with conversation `m`'s wake-ups, hidden when it has none. */
export function drawWakes(box, id, m) {
  const wakes = (m && m.wakes) || [];
  box.hidden = !wakes.length;
  box.replaceChildren(
    ...wakes.map((w, at) =>
      el(
        "div.goal-line.wake-line",
        null,
        icon("bell"),
        el("span.wake-text", { text: wakeLine(w) }),
        el(
          "button.icon-btn.small",
          {
            type: "button",
            "aria-label": t(w.paused ? "wake_resume" : "wake_pause"),
            title: t(w.paused ? "wake_resume" : "wake_pause"),
            onclick: () => call("pause_wake", { id, name: w.name, paused: !w.paused }),
          },
          icon(w.paused ? "play" : "pause"),
        ),
        // A quiet cross, as in the window: the composer's own Stop stays the strong one.
        el(
          "button.icon-btn.small",
          {
            type: "button",
            "aria-label": t("wake_stop_entry_plain"),
            title: t("wake_stop_entry_plain"),
            onclick: () => {
              call("remove_wake", { id, name: w.name });
              toast(t("wake_stopped"), t("undo"), () => call("put_wake", { id, at, wake: w }));
            },
          },
          icon("x"),
        ),
      ),
    ),
  );
}
