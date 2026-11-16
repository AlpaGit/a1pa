// Simultaneous subagents: the PC decides inheritance, admission and live counts.
import { S, call } from "./state.js";
import { openSheet } from "./sheet.js";
import { el, t } from "./ui.js";

const statuses = new Map();
let asked = 0;

export function countWords(active, limit) {
  return limit ? t("subagents.bounded", { active, limit }) : t("subagents.unbounded", { active });
}

export function limitLine(status) {
  if (!status || !(status.limits.total || status.limits.each)) return "";
  return t("subagents.track", { total: countWords(status.total_active, status.limits.total), each: countWords(status.each_active, status.limits.each) });
}

/** Read on display changes only, deduplicated for two seconds; no guesses from the phone's list. */
export function readLimits(id, changed) {
  const old = statuses.get(id);
  if (old && Date.now() - old.at < 2000) return old.status;
  const status = old && old.status;
  statuses.set(id, { at: Date.now(), status });
  call("subagent_status", { id }, (status) => {
    if (!status) return;
    statuses.set(id, { at: Date.now(), status });
    changed(status);
  });
  return status;
}

/** The same sheet for a conversation and the global choice in Usage. Inputs stay mounted while typing. */
export function openSubagentLimits(id = null) {
  const request = ++asked;
  const global = id === null;
  let status = global ? { own: S.config?.subagents || {}, limits: S.config?.subagents || {} } : null;
  let local = status && { ...(status.own || status.limits) };
  let revision = 0;
  const summary = el("p.faint", { text: t("subagents.reading"), "aria-live": "polite" });
  const error = el("p.limit-error", { "aria-live": "polite" });
  const inputs = {};
  const field = (key) => {
    const input = el("input.limit-input", { type: "text", inputmode: "numeric", autocomplete: "off", placeholder: t("subagents.unlimited"), "aria-label": t("subagents." + key), disabled: !status });
    inputs[key] = input;
    return el("label.limit-row", null, el("span", { text: t("subagents." + key) }), input);
  };
  const total = field("total");
  const each = field("each");
  const only = el("input", { type: "checkbox", disabled: !status });
  const inherit = el("button.secondary-btn", { type: "button", disabled: !status, onclick: () => {
    if (!status) return;
    const changed = ++revision;
    error.textContent = "";
    if (global) {
      local = {};
      call("apply_setting", { change: { Subagents: local } });
      if (S.config) S.config.subagents = local;
      status = { own: local, limits: local };
      show(true);
    } else {
      call("set_subagents", { id, limits: null });
      const meta = S.list.get(id);
      if (meta) delete meta.subagents;
      call("subagent_status", { id }, (s) => { if (s && request === asked && changed === revision && body.isConnected) { status = s; local = { ...(s.own || s.limits) }; show(true); } });
    }
  } }, t(global ? "ready.back_default" : "subagents.inherit"));
  const body = el("div.limit-editor", null,
    el("p.faint", { text: t("subagents.about") }), total, each,
    el("label.limit-row", null, el("span", { text: t("subagents.only") }), only),
    el("p.faint", { text: t("subagents.routed") }), el("p.faint", { text: t("subagents.next_call") }),
    summary, error, inherit);
  function show(fields) {
    if (!status) return;
    summary.textContent = global ? "" : limitLine(status) || t("subagents.unlimited");
    inherit.disabled = !global && !status.own;
    for (const key of ["total", "each"]) {
      inputs[key].disabled = false;
      if (fields) inputs[key].value = local[key] || "";
    }
    only.disabled = false;
    if (fields) only.checked = !!local.a1pa_only;
  }
  function keep() {
    const changed = ++revision;
    const parse = (value) => {
      if (!value.trim()) return null;
      const n = Number(value);
      return /^\d+$/.test(value.trim()) && Number.isSafeInteger(n) && n > 0 && n <= 4294967295 ? n : undefined;
    };
    const total = parse(inputs.total.value), each = parse(inputs.each.value);
    if (total === undefined || each === undefined) { error.textContent = t("subagents.invalid"); return; }
    error.textContent = "";
    local = { total, each, a1pa_only: only.checked };
    if (global) {
      call("apply_setting", { change: { Subagents: local } });
      if (S.config) S.config.subagents = local;
      status = { own: local, limits: local };
      show(false);
    } else {
      call("set_subagents", { id, limits: local });
      const meta = S.list.get(id);
      if (meta) meta.subagents = local;
      inherit.disabled = false;
      call("subagent_status", { id }, (s) => { if (s && request === asked && changed === revision && body.isConnected) { status = s; show(false); } });
    }
  }
  inputs.total.addEventListener("input", keep);
  inputs.each.addEventListener("input", keep);
  only.addEventListener("change", keep);
  openSheet(t("subagents.settings"), body);
  if (status) show(true);
  else call("subagent_status", { id }, (s) => {
    if (!s || request !== asked || !body.isConnected) return;
    status = s;
    local = { ...(s.own || s.limits) };
    show(true);
  });
}

export function limitsBlock() {
  return el("section.usage-block", null, el("h3.usage-title", { text: t("subagents.settings") }),
    el("button.picker-row.tall", { type: "button", onclick: () => openSubagentLimits() }, el("span.picker-model", { text: t("subagents.title") })));
}
