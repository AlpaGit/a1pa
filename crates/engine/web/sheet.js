// What rises from the bottom for a moment: the model and account list (grouped by connector, a
// thin usage gauge each), the agent's mode, a conversation's actions, renaming; and the notice
// that offers to undo (AGENTS.md §3: undo rather than confirm). The model's panel is `panel.js`.

import { S, call, changed, ensureCreated, modelsTouched, pickOf, rename, restore, roomOf, setMode, setPick, setProject, setSettled, setSnoozed, trash } from "./state.js";
import { openSubagentLimits } from "./subagent_limits.js";
import { pythonChoice, pythonOnly } from "./python.js";
import {
  MODES,
  catalog,
  effortsOf,
  el,
  fill,
  icon,
  kindLabel,
  limitedFor,
  modeLabel,
  modelLabel,
  duration,
  inCopy,
  isAccount,
  rowTimeSentence,
  sameModel,
  speedsOf,
  t,
  usageDetail,
  usageFill,
} from "./ui.js";

let current = null;

/** The head of a conversation's sheet, as the window's card over its row: its project and
 * folder, its working copy's branch and pull request, its model, when it was last active. */
function cardOf(m) {
  if (!m) return null;
  const folder = m.folders && m.folders[0];
  const copy = inCopy(m);
  const key = copy ? copy.repo : folder;
  const lines = [];
  if (key) lines.push(self.A1paSections.projectName(S.projects, self.A1paSections.projectOf(S.projects, key)));
  if (folder) lines.push(folder);
  if (copy) lines.push(copy.pr ? `${copy.branch}, #${copy.pr}` : copy.branch);
  if (m.pick && m.pick.model) lines.push(modelLabel(m.pick.model));
  lines.push(rowTimeSentence(m.updated, Date.now()));
  return el("div.sheet-card", null, ...lines.map((text) => el("p", { text })));
}

/** A sheet over the screen: closed by a tap outside, a swipe down, Escape or Back. */
export function openSheet(title, body, { onClose, label } = {}) {
  // A sheet that takes another's place (renaming, a snooze's presets) takes its entry in the
  // history too: going back from it there would close the new one as it opens.
  const replacing = !!current && !!(history.state && history.state.sheet);
  if (current) {
    const c = current;
    current = null;
    c.close();
  }
  const root = document.getElementById("overlay");
  const panel = el(
    "div.sheet",
    { role: "dialog", "aria-modal": "true", "aria-label": label || title || "" },
    el("div.sheet-grip", { "aria-hidden": "true" }),
    title ? el("div.sheet-title", { text: title }) : null,
    el("div.sheet-body", null, body),
  );
  const backdrop = el("div.backdrop", { onclick: () => closeSheet() });
  root.replaceChildren(backdrop, panel);
  root.hidden = false;
  requestAnimationFrame(() => root.classList.add("open"));
  const prev = document.activeElement;
  let startY = null;
  panel.addEventListener("touchstart", (e) => {
    const body = panel.querySelector(".sheet-body");
    startY = body.scrollTop <= 0 ? e.touches[0].clientY : null;
  }, { passive: true });
  panel.addEventListener("touchmove", (e) => {
    if (startY === null) return;
    const dy = e.touches[0].clientY - startY;
    if (dy > 0) panel.style.transform = `translateY(${dy}px)`;
  }, { passive: true });
  panel.addEventListener("touchend", (e) => {
    if (startY === null) return;
    const dy = (e.changedTouches[0] || {}).clientY - startY;
    panel.style.transform = "";
    startY = null;
    if (dy > 80) closeSheet();
  });
  const keys = (e) => {
    if (e.key === "Escape") closeSheet();
  };
  document.addEventListener("keydown", keys);
  current = {
    root,
    close() {
      document.removeEventListener("keydown", keys);
      root.classList.remove("open");
      root.hidden = true;
      root.replaceChildren();
      if (prev && prev.focus && document.contains(prev)) prev.focus({ preventScroll: true });
      if (onClose) onClose();
    },
  };
  if (replacing) history.replaceState({ sheet: true }, "");
  else history.pushState({ sheet: true }, "");
  // A field to type in takes the focus (the sheet came from the user's own gesture); a list of
  // choices does not, so that no ring shows under a finger.
  const first = panel.querySelector("[data-autofocus]");
  if (first) first.focus({ preventScroll: true });
  return current;
}

export function closeSheet(fromHistory) {
  if (!current) return false;
  const c = current;
  current = null;
  c.close();
  if (!fromHistory && history.state && history.state.sheet) history.back();
  return true;
}

export function sheetOpen() {
  return !!current;
}

// The picker.

/** Model ids a connector offers, from the engine's catalog, else from what is known of it. */
export function modelsOf(view) {
  const id = view.config.id;
  const seen = [];
  const add = (p) => p && p.connector === id && p.model && seen.push(p.model);
  const c = S.config || {};
  add(c.default_pick);
  (c.compactor || []).forEach(add);
  for (const fav of c.favorite_models || []) {
    const [conn, ...rest] = fav.split("/");
    if (conn === id) seen.push(rest.join("/"));
  }
  for (const m of S.list.values()) add(m.pick);
  for (const key in view.limited_models || {}) if (key.includes("-")) seen.push(key);
  let models = catalog(id, seen);
  const hidden = new Set((c.hidden_models || []).filter((h) => h.startsWith(id + "/")).map((h) => h.slice(id.length + 1)));
  models = models.filter((m) => !hidden.has(m.id));
  const favs = (c.favorite_models || []).filter((f) => f.startsWith(id + "/")).map((f) => f.slice(id.length + 1));
  // Starred first, the latest starred first among them; then the catalog's order.
  models.sort((a, b) => {
    const fa = favs.lastIndexOf(a.id);
    const fb = favs.lastIndexOf(b.id);
    return (fb >= 0 ? fb + 1 : 0) - (fa >= 0 ? fa + 1 : 0);
  });
  return models;
}

/** The user's presets whose connector is there (`presets::usable`), in their order. */
function presetsShown() {
  const ids = new Set(S.connectors.map((v) => v.config.id));
  return ((S.config && S.config.preset) || []).filter((p) => ids.has(p.connector));
}

/** What a preset sets, in words (`presets::summary`): the model, the effort in force, the speed
 * when not normal, the mode, and the account when there are several. */
function presetLine(p) {
  const view = S.connectors.find((v) => v.config.id === p.connector);
  const m = modelsOf(view).find((x) => sameModel(p.connector, p.model, x.id));
  const parts = [(m && m.label) || modelLabel(p.model)];
  const levels = effortsOf(p.connector, p.model);
  const level = levels.find((l) => l.id === p.effort) || levels.find((l) => m && l.id === m.effort);
  if (level) parts.push(level.label.toLowerCase());
  const speed = p.speed && speedsOf(p.connector, p.model).find((s) => s.id === p.speed);
  if (speed) parts.push(speed.label.toLowerCase());
  if (p.mode) parts.push(modeLabel("full").toLowerCase());
  if (S.connectors.length > 1) parts.push(view.config.name);
  return parts.join(", ");
}

/** A preset applied to conversation `id`: its values become the conversation's choice, and it
 * is forgotten (`Engine::apply_preset`). Shown at once, as a pick is. */
function applyPreset(id, p) {
  const m = S.list.get(id);
  if (m) {
    m.pick = { connector: p.connector, model: p.model };
    if (p.effort) m.pick.effort = p.effort;
    if (p.speed) m.pick.speed = p.speed;
    m.mode = "full";
    m.plan = null;
  }
  call("apply_preset", { id: id || null, name: p.name });
  changed("composer", "thread:" + id);
}

function gauge(fillValue) {
  const level = fillValue === null ? "none" : fillValue >= 1 ? "full" : fillValue >= 0.8 ? "high" : "ok";
  const bar = el("div.gauge", { "data-level": level, "aria-hidden": "true" }, el("div.gauge-used"));
  bar.firstChild.style.width = `${Math.round((fillValue || 0) * 100)}%`;
  return bar;
}

/** The models of every connector, the one in use checked; the agent's mode below, when it works. */
export function openPicker(id) {
  const now = Date.now();
  const pick = pickOf(id);
  if (pick) modelsTouched(pick.connector);
  const body = el("div.picker");
  // The user's presets first: a set of choices in one tap.
  const presets = presetsShown();
  if (presets.length) {
    const group = el(
      "div.picker-group",
      { role: "group", "aria-label": t("presets_title") },
      el("div.picker-head", null, el("div.picker-head-line", null, el("span.picker-account", { text: t("presets_title") }))),
    );
    for (const p of presets) {
      group.append(
        el(
          "button.picker-row",
          {
            type: "button",
            role: "menuitem",
            onclick: () => {
              applyPreset(id, p);
              closeSheet();
            },
          },
          el(
            "span.picker-name",
            { title: p.when ? `${p.name}: ${p.when}` : null },
            el("span.picker-model", { text: p.name }),
            // What it sets, then the user's note on when to use it: a touch screen shows no title.
            el("span.picker-about", { text: p.when ? `${presetLine(p)}. ${p.when}` : presetLine(p) }),
          ),
          el("span.picker-check-space"),
        ),
      );
    }
    body.append(group);
  }
  // The conversation's connector first: its models are the likeliest next choice.
  const views = [...S.connectors].sort((a, b) => (pick && b.config.id === pick.connector) - (pick && a.config.id === pick.connector));
  for (const view of views) {
    const models = modelsOf(view);
    const detail = usageDetail(view, now);
    const head = el(
      "div.picker-head",
      null,
      el(
        "div.picker-head-line",
        null,
        el("span.picker-account", { text: view.config.name || kindLabel(view.config.kind) }),
        // The kind, unless the account is named after it.
        el("span.picker-kind", { text: view.config.name && view.config.name !== kindLabel(view.config.kind) ? kindLabel(view.config.kind) : "" }),
        el("span.picker-usage", { text: detail }),
      ),
      view.usage?.identity?.trim() ? el("div.picker-identity", { text: view.usage.identity.trim(), title: view.usage.identity.trim() }) : null,
      gauge(usageFill(view, now)),
    );
    const group = el("div.picker-group", { role: "group", "aria-label": view.config.name }, head);
    for (const m of models) {
      const on = pick && pick.connector === view.config.id && sameModel(view.config.id, pick.model, m.id);
      const until = limitedFor(view, m.id, now);
      const row = el(
        "button.picker-row" + (on ? ".on" : ""),
        {
          type: "button",
          role: "menuitemradio",
          "aria-checked": on ? "true" : "false",
          onclick: () => {
            const next = { connector: view.config.id, model: m.id };
            // The effort and the speed stay where the model picked takes them.
            if (pick && pick.effort && effortsOf(view.config.id, m.id).some((l) => l.id === pick.effort)) next.effort = pick.effort;
            // The speed stays where the model picked runs at it.
            if (pick && pick.speed && speedsOf(view.config.id, m.id).some((s) => s.id === pick.speed)) next.speed = pick.speed;
            setPick(id, next);
            closeSheet();
          },
        },
        // What its provider says of it, muted after its name, cut to the room (whole when the
        // row is long-pressed or read aloud).
        el(
          "span.picker-name",
          { title: m.about ? `${m.label || modelLabel(m.id)}: ${m.about}` : null },
          el("span.picker-model", { text: m.label || modelLabel(m.id) }),
          m.about ? el("span.picker-about", { text: m.about }) : null,
        ),
        until && !view.limited ? el("span.picker-note", { text: t("model_back_in", { in: duration(until - now) }) }) : null,
        on ? icon("check", "picker-check") : el("span.picker-check-space"),
      );
      group.append(row);
    }
    body.append(group);
  }
  if (!S.connectors.length) {
    body.append(el("div.sheet-empty", null, el("p.strong", { text: t("no_connector_title") }), el("p.faint", { text: t("no_connector_body") })));
  }
  openSheet(t("pick_model"), body);
}

/** The modes of the conversation's coding agent, each with a sentence, the one in force checked:
 * only those its agent works in. */
export function openModes(id) {
  const modes = modesFor(id);
  openSheet(t("action_mode"), el("div.picker", null, modeChoices(id, modes, false)));
}

/** Tool sets and delegation belong to Agent, separate from permission choices. */
export function openAgent(id) {
  const m = S.list.get(id);
  if (m?.room) return;
  const body = el("div.picker", null);
  if (pythonOnly(id)) body.append(el("p.picker-detail", { text: t("python.full") }));
  else {
    const pick = pickOf(id);
    const view = pick && S.connectors.find((c) => c.config.id === pick.connector);
    if (m && view && isAccount(view.config.kind)) {
      const global = S.config?.review !== false;
      const on = typeof m.review === "boolean" ? m.review : global;
      body.append(el("button.picker-row.tall" + (on ? ".on" : ""), {
        type: "button", role: "menuitemcheckbox", "aria-checked": String(on),
        onclick: () => {
          ensureCreated(id);
          const next = !on;
          m.review = next === global ? undefined : next;
          call("set_review", { id, on: next === global ? null : next });
          changed("composer");
          closeSheet();
        },
      }, el("span.picker-two", null,
        el("span.picker-model", { text: t("skills.review_title") }),
        el("span.picker-detail", { text: t(on ? "skills.review_here_on" : "skills.review_here_off") })),
      on ? icon("check", "picker-check") : el("span.picker-check-space")));
    }
    // Auto decisions, the same switch as the decisions' block: the conversation's choice, else
    // the settings'.
    if (m) {
      const global = !!(S.config && S.config.auto_answers);
      const auto = typeof m.auto_answers === "boolean" ? m.auto_answers : global;
      body.append(el("button.picker-row.tall" + (auto ? ".on" : ""), {
        type: "button", role: "menuitemcheckbox", "aria-checked": String(auto),
        onclick: () => {
          ensureCreated(id);
          m.auto_answers = !auto;
          call("set_auto_answers", { id, on: !auto });
          changed("composer");
          closeSheet();
        },
      }, el("span.picker-two", null,
        el("span.picker-model", { text: t("decisions_auto") }),
        el("span.picker-detail", { text: t("decisions_auto_tip") })),
      auto ? icon("check", "picker-check") : el("span.picker-check-space")));
    }
    body.append(el("button.picker-row.tall", { type: "button", onclick: () => openSubagentLimits(id) }, el("span.picker-model", { text: t("subagents.settings") })));
  }
  body.append(pythonChoice(id));
  openSheet(t("python.options"), body);
}

/** The agent's modes, independent of the conversation's project folders. */
export function modesFor(id) {
  if (pythonOnly(id)) return [];
  const m = S.list.get(id);
  if (!m || m.room) return [];
  const pick = pickOf(id);
  const view = pick && S.connectors.find((c) => c.config.id === pick.connector);
  return ((view && view.modes) || []).filter((m) => m === "full");
}

export function modeOf(id) {
  return "full";
}

function modeChoices(id, modes, titled = true) {
  const m = S.list.get(id);
  const head = el("div.picker-head", null, el("div.picker-head-line", null, el("span.picker-account", { text: t("action_mode") })));
  const box = el("div.picker-group", { role: "group", "aria-label": t("action_mode") }, titled ? head : null);
  if (m?.python_only) {
    box.append(el("p.picker-detail", { text: t("python.full") }));
    return box;
  }
  // The mode in force is the one checked, the settings' when the conversation picked none.
  const now = modeOf(id);
  const row = (mode, label, detail) => {
    const on = !!mode && mode === now;
    return el(
      "button.picker-row.tall" + (on ? ".on" : ""),
      {
        type: "button",
        role: "menuitemradio",
        "aria-checked": on ? "true" : "false",
        onclick: () => {
          setMode(id, mode);
          closeSheet();
        },
      },
      el("span.picker-two", null, el("span.picker-model", { text: label }), detail ? el("span.picker-detail", { text: detail }) : null),
      on ? icon("check", "picker-check") : el("span.picker-check-space"),
    );
  };
  for (const mode of MODES.filter((x) => modes.includes(x))) box.append(row(mode, modeLabel(mode), t(`mode_${mode}_detail`)));
  return box;
}

// A conversation's actions.

/** What the app does for the sheets: a new conversation in folders, opened (`app.js`). */
export const hooks = { openNew: null, openConversation: null };

/** An action's row: its icon, its words, what it does (the sheet closes first). */
function actionRow(name, words, run) {
  return el(
    "button.action-row",
    {
      type: "button",
      onclick: () => {
        closeSheet();
        run();
      },
    },
    icon(name),
    el("span", { text: words }),
  );
}

/** Snoozed until then (null: woken), or settled (or not), with the notice's undo. */
function rest(id, change) {
  const m = S.list.get(id) || {};
  const was = { snoozed: m.snoozed || null, settled: !!m.settled };
  let line;
  if (change.snoozed !== undefined) {
    setSnoozed(id, change.snoozed);
    line = change.snoozed ? t("snoozed_line") : t("woken_line");
  } else {
    setSettled(id, change.settled);
    line = change.settled ? t("settled_line") : t("unsettled_line");
  }
  toast(line, t("undo"), () => {
    setSnoozed(id, was.snoozed);
    setSettled(id, was.settled);
  });
}

/** A conversation's snooze presets, in a sheet of their own. */
function openSnooze(id) {
  const { snoozeUntil, SNOOZES } = self.A1paSections;
  const words = { Hour: "snooze_hour", Evening: "snooze_evening", Morning: "snooze_morning", Monday: "snooze_monday" };
  const body = el(
    "div.actions",
    null,
    SNOOZES.map((p) => actionRow("bell", t(words[p]), () => rest(id, { snoozed: snoozeUntil(p, new Date()) }))),
  );
  openSheet(t("snooze"), body);
}

/** A project's actions: a new conversation in it, pinned among the projects or unpinned. */
export function openProjectActions(key) {
  const state = S.projects.states[key] || {};
  const pinned = !!state.pinned;
  const pin = () => {
    const was = { ...state };
    setProject(key, { ...state, pinned: pinned ? null : Date.now() });
    if (pinned) toast(t("project_unpinned"), t("undo"), () => setProject(key, was));
  };
  const body = el(
    "div.actions",
    null,
    // It opens a conversation: the sheet's place in the history is the list's, not a step to go
    // back over (going back from it would leave the new conversation as it opens).
    el(
      "button.action-row",
      {
        type: "button",
        onclick: () => {
          closeSheet(true);
          history.replaceState(null, "");
          if (hooks.openNew) hooks.openNew([key]);
        },
      },
      icon("plus"),
      el("span", { text: t("project_new_conversation") }),
    ),
    actionRow(pinned ? "pin-off" : "pin", t(pinned ? "project_unpin" : "project_pin"), pin),
  );
  openSheet(self.A1paSections.projectName(S.projects, key), body);
}

export function openActions(id, { onTrashed } = {}) {
  const m0 = S.list.get(id) || {};
  const now = Date.now();
  const th = S.threads.get(id);
  const waiting = !!(th && (th.asks.length || th.failure)) || !!(m0.goal && m0.goal.state === "blocked");
  const snoozed = m0.snoozed && m0.snoozed > now && !waiting;
  // Where it shows says what its menu offers: one settled for its inactivity is brought back too.
  const days = S.config && S.config.put_away_days != null ? S.config.put_away_days : 7;
  const working = !!(th && (th.turn === "Running" || th.turn === "Settling"));
  const settled = self.A1paSections.settled(
    { pinned: m0.pinned || null, updated: m0.updated, working, waiting, snoozed: m0.snoozed || null, settled: !!m0.settled, back: m0.back || null },
    days,
    now,
  );
  // A room is no row of the list: a member's actions lead to it.
  const room = roomOf(m0);
  const body = el(
    "div.actions",
    null,
    cardOf(m0.id ? m0 : null),
    room && hooks.openConversation ? actionRow("users", t("room_open_entry"), () => hooks.openConversation(room.id)) : null,
    el("button.action-row", { type: "button", onclick: () => openRename(id) }, icon("pencil"), el("span", { text: t("action_rename") })),
    snoozed
      ? actionRow("bell", t("wake"), () => rest(id, { snoozed: null }))
      : el("button.action-row", { type: "button", onclick: () => openSnooze(id) }, icon("bell"), el("span", { text: t("snooze") })),
    actionRow("archive", t(settled ? "unsettle" : "settle"), () => rest(id, { settled: !settled })),
    el(
      "button.action-row",
      {
        type: "button",
        onclick: () => {
          closeSheet();
          trash(id);
          if (onTrashed) onTrashed();
          toast(t("trashed"), t("undo"), () => restore(id));
        },
      },
      icon("trash"),
      el("span", { text: t("action_trash") }),
    ),
  );
  const m = S.list.get(id);
  openSheet((m && m.title) || t("untitled"), body);
}

export function openRename(id) {
  const m = S.list.get(id);
  const input = el("input.field", { type: "text", value: (m && m.title) || "", placeholder: t("rename_placeholder"), enterkeyhint: "done", "data-autofocus": true, maxlength: "200" });
  const done = () => {
    const title = input.value.trim();
    if (title && (!m || title !== m.title)) rename(id, title);
    closeSheet();
  };
  input.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      done();
    }
  });
  const body = el("div.rename", null, input, el("button.primary-btn", { type: "button", onclick: done }, t("action_rename")));
  openSheet(t("action_rename"), body);
  input.select();
}

// The notice that offers to undo: 5 s, counted only while the page is shown.

let toastState = null;

export function toast(text, actionLabel, onAction) {
  const root = document.getElementById("toast");
  clearToast();
  const node = el(
    "div.toast",
    { role: "status" },
    el("span.toast-text", { text }),
    actionLabel
      ? el(
          "button.toast-action",
          {
            type: "button",
            onclick: () => {
              clearToast();
              onAction();
            },
          },
          actionLabel,
        )
      : null,
  );
  fill(root, node);
  root.hidden = false;
  toastState = { left: 5000, since: Date.now(), timer: null };
  const run = () => {
    toastState.since = Date.now();
    toastState.timer = setTimeout(clearToast, toastState.left);
  };
  toastState.pause = () => {
    clearTimeout(toastState.timer);
    toastState.left -= Date.now() - toastState.since;
  };
  toastState.resume = run;
  run();
}

export function clearToast() {
  const root = document.getElementById("toast");
  if (toastState) clearTimeout(toastState.timer);
  toastState = null;
  if (root) {
    root.hidden = true;
    root.replaceChildren();
  }
}

document.addEventListener("visibilitychange", () => {
  if (!toastState) return;
  if (document.hidden) toastState.pause();
  else toastState.resume();
});

