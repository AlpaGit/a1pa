// The model's panel, as in the window, compact: on its top row the speed's bolt at the left (a
// tap goes to the next speed the model runs at; its label says the speed and its price; the
// place kept empty for a model with one speed), the effort in force in big words in the middle,
// in the signature color, and back to the defaults at the right (the model's default effort, the
// normal speed); the model's name under the level, which opens the list; at its foot a slider
// with a stop per level, its pill filled up to the knob, and under it, once a turn went, where its
// context went in one line, which opens it whole (`context.js`). It stays open while it changes: each
// change is drawn again in place, the focus kept on the control that had it.

import { S, modelsTouched, pickOf, setPick, setProfile } from "./state.js";
import { closeSheet, openPicker, openSheet } from "./sheet.js";
import { contextLine, openContext } from "./context.js";
import { capitalized, clean, effortInForce, effortsOf, el, fill, icon, modelLabel, recallOf, speedIcon, speedsOf, t } from "./ui.js";

/** The controls that keep the focus across a redraw, by their class. */
const KEEP = ["panel-slider", "panel-speed", "panel-reset", "panel-model", "panel-profile"];

/** The profiles conversation `id`'s agent offers (Kiro's agents, another agent's modes), and the
 * one in force: the one chosen on its connector while the agent lists it, else the agent's own
 * default, else its first (`alpaa_engine::profile::in_force`). Null: it offers none. */
export function profilesOf(id) {
  const pick = pickOf(id);
  const view = pick && S.connectors.find((c) => c.config.id === pick.connector);
  const agent = view && view.config.agent;
  const list = (agent && agent.profiles) || [];
  // Nothing to choose under two.
  if (list.length < 2) return null;
  const m = S.list.get(id);
  const chosen = m && m.profile && m.profile[0] === pick.connector ? m.profile[1] : null;
  const at = list.find((p) => p.id === chosen) || list.find((p) => p.id === agent.profile) || list[0];
  return { list, at };
}

/** The agent's profiles, each by its name with what the agent says of it, the one in force
 * checked; a tap sets it. */
export function openProfiles(id) {
  const offered = profilesOf(id);
  if (!offered) return;
  const box = el("div.picker-group", { role: "group", "aria-label": t("profile_title") });
  for (const p of offered.list) {
    const on = p.id === offered.at.id;
    box.append(
      el(
        "button.picker-row.tall" + (on ? ".on" : ""),
        {
          type: "button",
          role: "menuitemradio",
          "aria-checked": on ? "true" : "false",
          onclick: () => {
            setProfile(id, p.id === (pickAgent(id) || {}).profile ? null : p.id);
            closeSheet();
          },
        },
        // The agent's words, written plainly as everywhere (AGENTS.md §4).
        el("span.picker-two", null, el("span.picker-model", { text: clean(p.name || p.id) }), p.about ? el("span.picker-detail", { text: clean(p.about) }) : null),
        on ? icon("check", "picker-check") : el("span.picker-check-space"),
      ),
    );
  }
  openSheet(t("profile_title"), el("div.picker", null, box));
}

/** The settings of conversation `id`'s agent. */
function pickAgent(id) {
  const pick = pickOf(id);
  const view = pick && S.connectors.find((c) => c.config.id === pick.connector);
  return view && view.config.agent;
}

export function openPanel(id) {
  const pick = pickOf(id);
  if (!pick) return openPicker(id);
  modelsTouched(pick.connector);
  const body = el("div.panel");
  openSheet(null, body, { label: t("pick_model") });
  fillPanel(id, body);
}

/** The effort kept when `level` is chosen: none for the model's default level (it follows that
 * default again, as the PC keeps it), else the level. */
function chosen(connector, model, level) {
  const base = effortInForce(connector, model, null);
  return base && base.id === level ? null : level;
}

function fillPanel(id, body) {
  const pick = pickOf(id);
  if (!pick) return;
  const view = S.connectors.find((c) => c.config.id === pick.connector);
  const levels = effortsOf(pick.connector, pick.model);
  const at = effortInForce(pick.connector, pick.model, pick.effort);
  const speeds = speedsOf(pick.connector, pick.model);
  const had = KEEP.find((k) => document.activeElement && document.activeElement.classList.contains(k));
  const set = (next) => {
    setPick(id, next);
    fillPanel(id, body);
  };
  // The bolt: the speed in force, the next one on a tap.
  let bolt = el("span.panel-slot");
  if (speeds.length) {
    const all = [{ id: null, label: t("speed_normal") }, ...speeds];
    const k = Math.max(0, all.findIndex((s) => s.id === (pick.speed || null)));
    const now = all[k];
    const said = now.price || t("speed_now", { speed: now.label });
    bolt = el(
      "button.icon-btn.panel-speed" + (pick.speed ? ".on" : ""),
      {
        type: "button",
        "aria-label": said,
        title: said,
        onclick: () => {
          const next = { ...pick };
          const to = all[(k + 1) % all.length];
          if (to.id) next.speed = to.id;
          else delete next.speed;
          set(next);
        },
      },
      icon(speedIcon(pick.speed) || "zap"),
    );
  }
  // What a reset would change: a level or a speed the conversation chose.
  const resettable = !!(pick.speed || pick.effort);
  const reset = el(
    "button.icon-btn.panel-reset",
    {
      type: "button",
      "aria-label": t("panel_reset"),
      title: t("panel_reset"),
      disabled: resettable ? null : true,
      onclick: () => {
        const next = { ...pick };
        delete next.effort;
        delete next.speed;
        set(next);
      },
    },
    icon("undo"),
  );
  // A model the PC lists without levels says so; one it does not list keeps its level, if any.
  const listed = levels.length > 0 || speeds.length > 0;
  const word = at
    ? el("div.panel-effort", { text: capitalized(at.label) })
    : pick.effort && !listed
      ? el("div.panel-effort", { text: capitalized(pick.effort) })
      : el("div.panel-effort.none", { text: listed ? t("effort_none") : "" });
  const account = view && S.connectors.length > 1 ? view.config.name : "";
  const name = el(
    "button.chip.panel-model",
    { type: "button", "aria-label": t("change_model_named", { model: modelLabel(pick.model) }), onclick: () => openPicker(id) },
    el("span.chip-label", { text: modelLabel(pick.model) }),
    account ? el("span.chip-faint", { text: account }) : null,
    icon("chevron-down", "chip-caret"),
  );
  // A stop per level: the native range, its keys and its drag; nothing for a model without.
  let slider = el("div.panel-slider-space");
  if (levels.length) {
    const input = el("input.panel-slider", {
      type: "range",
      min: "0",
      max: String(levels.length - 1),
      step: "1",
      value: String(Math.max(0, levels.findIndex((l) => l.id === at.id))),
      "aria-label": t("effort_title"),
      "aria-valuetext": capitalized(at.label),
    });
    input.addEventListener("change", () => {
      const level = levels[Number(input.value)];
      if (!level) return;
      const keep = chosen(pick.connector, pick.model, level.id);
      if (keep === (pick.effort || null)) return;
      const next = { ...pick };
      if (keep) next.effort = keep;
      else delete next.effort;
      set(next);
    });
    // The pill under the range, filled up to the knob, a dot at each stop it stops at.
    const stops = el("div.panel-stops", { "aria-hidden": "true" }, ...levels.map(() => el("span.panel-stop")));
    slider = el("div.panel-slider-row", null, stops, input);
    // Where the knob is, drawn while it is dragged too (the level is kept once let go).
    const place = () => {
      const k = Number(input.value);
      slider.style.setProperty("--f", String(levels.length > 1 ? k / (levels.length - 1) : 0));
      stops.childNodes.forEach((dot, i) => dot.classList.toggle("on", i < k));
    };
    input.addEventListener("input", place);
    place();
  }
  // The agent's profile beside the model, when it offers some.
  const offered = profilesOf(id);
  const profile = offered
    ? el(
        "button.chip.panel-profile",
        { type: "button", "aria-label": t("profile_named", { profile: offered.at.name || offered.at.id }), onclick: () => openProfiles(id) },
        // A person: the agent's own way of working, never taken for a model.
        icon("user"),
        el("span.chip-label", { text: clean(offered.at.name || offered.at.id) }),
        icon("chevron-down", "chip-caret"),
      )
    : null;
  const names = profile ? el("div.panel-names", null, name, profile) : name;
  // From which effort the model searches its memory on its own, when the PC knows: said
  // whatever the level, so moving it never moves the slider.
  // Smart-Compact off, there is no memory to search: nothing said.
  const m = S.list.get(id);
  const compacts = !!m?.python_only || (m && m.smart && typeof m.smart.on === "boolean" ? m.smart.on : !(S.config && S.config.smart_compact === false));
  const floor = compacts ? recallOf(pick.connector, pick.model) : null;
  const recall = floor ? el("p.panel-recall", { text: t("effort_recall", { effort: capitalized(floor.label) }) }) : null;
  // Where the last turn's context went, in one line that opens it whole.
  const said = contextLine(id);
  const context = said ? el("button.panel-context", { type: "button", onclick: () => openContext(id) }, said) : null;
  fill(body, el("div.panel-top", null, bolt, word, reset), names, slider, recall, context);
  // The control that had the focus has it again (a keyboard's next step goes on from there).
  if (had) {
    const again = body.querySelector("." + had);
    if (again && !again.disabled) again.focus({ preventScroll: true });
  }
}
