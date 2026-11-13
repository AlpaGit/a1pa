// The ready-made agents (`ready` in the engine) in the Usage sheet, as the PC's settings show them:
// a row each (what it takes: Automatic and the model it finds, the model fixed, or hidden from the
// agents), a tap opens its sheet (its model, effort, mode, note, whether the agents see it, back to
// its defaults with Undo). What Automatic runs on is the PC's to find (`ready_now`): until it
// answers, the page says Automatic alone, never a model it would guess.

import { MODES, capitalized, el, fill, icon, t, effortsOf, modeLabel, modelLabel, sameModel } from "./ui.js";
import { S, call } from "./state.js";
import { modelsOf, openSheet, toast } from "./sheet.js";

/** Each agent's own rule, effort and mode, as the engine gives them with its texts (`ready::for_page`). */
export const AGENTS = (self.A1PA_BOOT && self.A1PA_BOOT.ready) || [];
/** What this version knows of an agent's line (`ready::Changed`); the rest is a newer one's. */
const KNOWN = ["connector", "model", "effort", "mode", "when", "hidden"];

/** What each agent runs on now for a new conversation, as the PC finds it (`ready_now`): by name,
 *  its pick, or null when nothing can run it; absent until the PC answered, and again once the
 *  agent changed until it answers anew. */
const now = {};
/** What shows the agents now, to say again what the PC's answer changed: the Usage sheet's rows,
 *  or an agent's lines. */
let showing = null;
/** Opens the Usage sheet again, on the agents (`readyBlock`). */
let backToUsage = () => {};
/** The asks made: only the answer to the latest is taken (a slow link may bring an older one
 *  after it). */
let asked = 0;

/** Asks the PC what the agents run on now. What it changed is said where it shows: in place on
 *  the Usage sheet's rows (their words only), an agent's lines drawn again when its own changed. */
function askNow() {
  const mine = ++asked;
  call("ready_now", {}, (list) => {
    if (!Array.isArray(list) || mine !== asked) return;
    const changed = list.filter((n) => JSON.stringify(now[n.name]) !== JSON.stringify(n.pick || null));
    for (const n of list) now[n.name] = n.pick || null;
    if (!changed.length || !showing || !showing.rows.isConnected) return;
    if (showing.agent) {
      if (changed.some((n) => n.name === showing.agent.name)) fill(showing.rows, agentLines(showing.agent));
      return;
    }
    AGENTS.forEach((a, k) => {
      const detail = showing.rows.children[k] && showing.rows.children[k].querySelector(".picker-detail");
      if (detail) detail.textContent = nowWords(a, changedOf(a), now[a.name]);
    });
  });
}

/** What the user changed of agent `a`, as the settings say it; null for nothing. */
export function changedOf(a) {
  // By its name whatever its case, as the engine reads it (`ready::changed`).
  return ((S.config && S.config.agent) || []).find((c) => String(c.name).trim().toLowerCase() === a.name) || null;
}

/** Whether `c` changes anything this version knows (a mode a newer version wrote is its own). */
export function changes(c) {
  return !!c && KNOWN.some((k) => k in c && (k !== "mode" || MODES.includes(c.mode)));
}

/** Agent `a`'s line `was` with `change` made: what equals its own is written as none (its own
 *  mode none at all is the conversation's, "full": never freer than the conversation, full runs
 *  as that one's), an empty note is a1pa's; `back` takes away all this version knows. What a
 *  newer version wrote stays. */
export function changeOf(a, was, change, back = false) {
  const c = { ...(was || {}), name: a.name };
  const set = (k, v) => (v === null || v === undefined || v === false || v === "" ? delete c[k] : (c[k] = v));
  if (back) for (const k of KNOWN) if (k !== "mode" || MODES.includes(c.mode)) delete c[k];
  if ("model" in change) set("connector", change.model && change.model.connector);
  if ("model" in change) set("model", change.model && change.model.model);
  if ("effort" in change) set("effort", change.effort === a.effort ? null : change.effort);
  if ("mode" in change) set("mode", change.mode === (a.mode || "full") ? null : change.mode);
  if ("when" in change) set("when", (change.when || "").trim());
  if ("hidden" in change) set("hidden", change.hidden);
  return c;
}

/** `list` with line `c` in it as the PC puts it: in its place (found by its name whatever its
 *  case), gone once it holds its name only. */
export function putIn(list, c) {
  const all = list || [];
  const at = all.findIndex((x) => String(x.name).trim().toLowerCase() === c.name.trim().toLowerCase());
  const kept = Object.keys(c).length > 1 ? [c] : [];
  return at < 0 ? [...all, ...kept] : [...all.slice(0, at), ...kept, ...all.slice(at + 1)];
}

/** `c` sent to the PC, shown here at once; `model`: its model may change, and what the agent runs
 *  on is not known again until the PC says it. */
function setChanged(c, model) {
  if (S.config) S.config.agent = putIn(S.config.agent, c);
  if (model) delete now[c.name];
  call("set_ready_agent", { changed: c });
  askNow();
}

/** A model fixed, in words: its name, and its account where there are several. */
function modelWords(connector, model) {
  const view = S.connectors.find((v) => v.config.id === connector);
  const m = view && modelsOf(view).find((x) => sameModel(connector, model, x.id));
  const name = (m && m.label) || modelLabel(model);
  return view && S.connectors.length > 1 ? `${name}, ${view.config.name}` : name;
}

/** What agent `a` takes, in words: hidden from the agents, the model fixed while it can run,
 *  else Automatic and the model its rule finds (`p`, as the PC found it: null, nothing can run
 *  it; undefined, not known yet: the model fixed, or Automatic alone). */
export function nowWords(a, c, p) {
  if (c && c.hidden) return t("ready.hidden");
  const fixed = !!(c && c.connector && c.model);
  if (p === undefined) return fixed ? modelWords(c.connector, c.model) : t("ready.automatic");
  if (p === null) return t("ready.none_can");
  const same = fixed && c.connector === p.connector && sameModel(p.connector, c.model, p.model);
  return same ? modelWords(p.connector, p.model) : t("ready.automatic_now", { model: modelWords(p.connector, p.model) });
}

/** A row: its title, what it says under it, its value at the end (else the mark that it opens);
 *  `on`: the choice in force, checked. Without `onclick`, it opens nothing. */
function readyRow(title, detail, value, onclick, on = null) {
  const mark = on ? icon("check", "picker-check") : el("span.picker-check-space");
  const end = on !== null ? mark : value ? el("span.picker-note", { text: value }) : icon("chevron-right", "picker-check");
  const two = el("span.picker-two", null, el("span.picker-model", { text: title }), detail ? el("span.picker-detail", { text: detail }) : null);
  const radio = on !== null ? { role: "menuitemradio", "aria-checked": String(on) } : {};
  return el("button.picker-row.tall" + (on ? ".on" : ""), { type: "button", onclick, disabled: !onclick, ...radio }, two, end);
}

/** The agents' rows: a row each, what it takes now under its name. */
function readyRows() {
  return AGENTS.map((a) => readyRow(t("ready.name_" + a.name), nowWords(a, changedOf(a), now[a.name]), null, () => openAgent(a)));
}

/** The agents in the Usage sheet: what they are, then a row each; what they run on asked of the
 *  PC. `back` opens that sheet again, on them. */
export function readyBlock(back) {
  backToUsage = back;
  const rows = el("div.picker", null, readyRows());
  const block = el("section.usage-block", null, el("h3.usage-title", { text: t("ready.ready_title") }), el("p.faint.ready-about", { text: t("ready.ready_about") }), rows);
  showing = { rows };
  askNow();
  return block;
}

/** A line's choices, by group (a connector's name over its models), the one in force checked;
 *  one chosen, the agent's sheet again. */
function choose(a, title, groups, pick) {
  const head = (h) => h && el("div.picker-head", null, el("div.picker-head-line", null, el("span.picker-account", { text: h })));
  const row = ([value, label, detail, on]) => readyRow(label, detail, null, () => (pick(value), openAgent(a)), !!on);
  openSheet(title, el("div.picker", null, groups.map(([h, rows]) => el("div.picker-group", { role: "group", "aria-label": h || title }, head(h), rows.map(row)))));
}

/** The effort levels to offer: those of the model the agent runs on as the PC found it (`p`),
 *  else the fixed model's, else, until the PC answers, every level a model of the connectors
 *  takes (the model Automatic finds keeps those it takes), least first. */
export function levelsFor(c, p) {
  if (p) return effortsOf(p.connector, p.model);
  if (c && c.connector && c.model) return effortsOf(c.connector, c.model);
  const lists = S.connectors.flatMap((v) => modelsOf(v).map((m) => effortsOf(v.config.id, m.id)));
  lists.sort((x, y) => y.length - x.length);
  return lists.flat().filter((l, k, all) => all.findIndex((x) => x.id === l.id) === k);
}

/** Agent `a`'s lines: its model, its effort (in place, opening nothing, when that model takes
 *  none: the PC's answer never moves a line), its mode, each opening its choices. */
function agentLines(a) {
  const c = changedOf(a);
  const update = (change) => setChanged(changeOf(a, changedOf(a), change), "model" in change);
  const fixed = !!(c && c.connector && c.model);
  const p = now[a.name];
  const levels = levelsFor(c, p);
  const label = (id) => capitalized((levels.find((l) => l.id === id) || { label: id }).label);
  // The level in force as far as the page knows: the one set where the model takes it, else its
  // own (none is sent then); the Worker's own is the conversation's.
  const wanted = (c && c.effort) || a.effort;
  const effort = levels.some((l) => l.id === wanted) ? wanted : null;
  const mode = (c && c.mode) || a.mode || "full";
  const modeWord = (m) => (m === "full" ? t("ready.mode_conversation") : modeLabel(m));
  const auto = [null, t("ready.automatic"), t("ready.rule_" + a.rule), !fixed];
  const listed = (v) => modelsOf(v).map((m) => [{ connector: v.config.id, model: m.id }, m.label || modelLabel(m.id), "", fixed && c.connector === v.config.id && sameModel(v.config.id, c.model, m.id)]);
  const models = () => choose(a, t("ready.field_model"), [[null, [auto]], ...S.connectors.map((v) => [v.config.name, listed(v)])], (model) => update({ model }));
  const levelRows = [...(a.effort ? [] : [[null, t("ready.effort_auto"), t("ready.mode_conversation"), !effort]]), ...levels.map((l) => [l.id, label(l.id), "", effort === l.id])];
  const efforts = () => choose(a, t("ready.field_effort"), [[null, levelRows]], (value) => update({ effort: value }));
  // The four that bound it, then the conversation's.
  const modeRows = MODES.map((m) => [m, modeWord(m), m === "full" ? "" : t(`mode_${m}_detail`), mode === m]);
  const modes = () => choose(a, t("ready.field_mode"), [[null, modeRows]], (value) => update({ mode: value }));
  // The model fixed, else Automatic and what the PC found it runs on; its rule is said among the
  // choices, beside Automatic.
  const model = fixed ? modelWords(c.connector, c.model) : p ? t("ready.automatic_now", { model: modelWords(p.connector, p.model) }) : t("ready.automatic");
  const effortRow = levels.length
    ? readyRow(t("ready.field_effort"), "", effort ? label(effort) : t("ready.effort_auto"), efforts)
    : readyRow(t("ready.field_effort"), "", t("ready.effort_none"), null);
  return [readyRow(t("ready.field_model"), "", model, models), effortRow, readyRow(t("ready.field_mode"), "", modeWord(mode), modes)];
}

/** Agent `a`'s sheet: its lines (`agentLines`); its note (empty: a1pa's); whether the agents see
 *  it; back to its defaults, in its place and inert until it changed, with Undo, back on the
 *  Usage sheet it came from. */
function openAgent(a) {
  const c = changedOf(a);
  const name = t("ready.name_" + a.name);
  const update = (change) => setChanged(changeOf(a, changedOf(a), change), false);
  const note = el("textarea.field.ready-note", { rows: 3, text: (c && c.when) || "", placeholder: t("ready.note_" + a.name), enterkeyhint: "done", "aria-label": t("ready.field_when") });
  // One paragraph: Enter keeps it, as the field's key says.
  note.addEventListener("keydown", (e) => e.key === "Enter" && (e.preventDefault(), note.blur()));
  note.addEventListener("change", () => (update({ when: note.value }), openAgent(a)));
  const offered = el("input", { type: "checkbox", checked: !(c && c.hidden), onchange: (e) => (update({ hidden: !e.currentTarget.checked }), openAgent(a)) });
  const back = () => {
    setChanged(changeOf(a, c, {}, true), true);
    backToUsage();
    toast(t("ready.back_done", { name }), t("undo"), () => setChanged(c, true));
  };
  const lines = el("div.picker", null, agentLines(a));
  const backRow = el("div.goal-acts", null, el("button.secondary-btn.ready-back", { type: "button", disabled: !changes(c), onclick: back }, t("ready.back_default")));
  const offeredRow = el("label.ready-offered", null, offered, el("span", { text: t("ready.field_offered") }));
  openSheet(name, el("div.goal-sheet", null, lines, el("label.goal-label.ready-label", { text: t("ready.field_when") }), note, offeredRow, backRow));
  showing = { rows: lines, agent: a };
}
