// The PC returns the actual conversation: the phone never guesses a branch or its tool set.
import { S, call, ensureCreated, pickOf, acceptMeta } from "./state.js";
import { closeSheet, hooks, toast } from "./sheet.js";
import { el, t } from "./ui.js";

const pending = new Set();

export function pythonOnly(id) {
  return !!S.list.get(id)?.python_only;
}

export function pythonChoice(id) {
  const next = !pythonOnly(id);
  const row = el("button.picker-row.tall", { type: "button", onclick: () => {
    if (pending.has(id)) return;
    pending.add(id);
    ensureCreated(id);
    closeSheet();
    call("continue_with_python", { id, python_only: next }, (meta) => {
      pending.delete(id);
      if (!meta) { toast(t("python.failed")); return; }
      acceptMeta(meta);
      if (S.current === id && hooks.openConversation) hooks.openConversation(meta.id);
    });
  } }, el("span.picker-two", null,
    el("span.picker-model", { text: t(next ? "python.enter" : "python.leave") }),
    el("span.picker-detail", { text: t(next ? "python.enter_about" : "python.leave_about") }),
    codex(id) ? el("span.picker-detail", { text: t("python.codex_transport") }) : null));
  return row;
}

function codex(id) {
  const pick = pickOf(id);
  return pick && S.connectors.some((view) => view.config.id === pick.connector && view.config.kind === "chatgpt-account");
}
