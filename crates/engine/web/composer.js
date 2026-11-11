// The composer: the field, one main button that changes its role in place (Send; Stop while a
// turn works and the field is empty; Queue while it works and the field holds text), the
// queue above it (each message with Edit and Send now), what the conversation does in one calm
// line, and what it runs on (model, account, the agent's mode), picked from here.

import { S, answersByMessage, attachFiles, call, calling, draft, filesOf, joinFiles, pickOf, pictureOf, removeFile as dropFile, rename, saveDraftNow, send, sendQueued, setMode, setPick, setSettled, stop, thread, typed, unqueue } from "./state.js";
import { cliOf as cliCommands, completed, offered, pickFor, runs, typed as slashTyped } from "./slash.js";
import { makeMentionList } from "./mention-list.js";
import { entries } from "./thread.js";
import { openPanel } from "./panel.js";
import { modeOf, modesFor, openModes, openPicker, toast } from "./sheet.js";
import { openAdd } from "./add.js";
import { drawGoalLine, goalOf, openGoal } from "./goal.js";
import { drawLineage, drawTrack } from "./track.js";
import { drawWakes } from "./wake.js";
import { drawJobs } from "./jobs.js";
import { MODES, capitalized, catalog, duration, effortInForce, el, fill, fold, icon, isAccount, language, modeLabel, modelLabel, speedIcon, speedsOf, t } from "./ui.js";

/** What the page can do of a1pa's `/` commands: the rest opens on the PC. */
const HERE = new Set(["Model", "Effort", "Fast", "Ultrafast", "Normal", "Mode", "New", "Attach", "Quote", "Rename", "Settle", "Stop", "Goal", "Help"]);
/** The engine's one registry: every command is read as one (never sent), the list offers those
 * the page runs. */
const ALL = (self.A1PA_BOOT && self.A1PA_BOOT.slash) || [];
const REG = ALL.filter((c) => HERE.has(c.cmd));

/** Queued messages shown at most; the others are counted. */
const QUEUE_SHOWN = 3;
/** The field grows up to this many pixels, then scrolls. */
const FIELD_MAX = 168;

export function makeComposer({ onSent, onResize, onNew, onOpen }) {
  let id = null;
  const field = el("textarea.field-input", {
    rows: "1",
    enterkeyhint: "send",
    autocomplete: "off",
    "aria-label": t("composer_placeholder"),
  });
  const main = el("button.main-btn", { type: "button" });
  const modelChip = el("button.chip", { type: "button", onclick: () => id && openPanel(id) });
  // A tap opens the modes' sheet, never steps to the next mode.
  const modeChip = el("button.chip.quiet", { type: "button", onclick: () => id && openModes(id) });
  const queueBox = el("div.queue", { hidden: true });
  // The conversation's goal, one line above what waits to go (`goal.js`): a blocked one resumes
  // on the user's next message, written in the field.
  const goalBox = el("button.goal-line", { type: "button", hidden: true });
  const goalHooks = { onReply: () => field.focus({ preventScroll: true }), onEdit: () => goalEdit() };
  // Who started the conversation, and its own children's track (`track.js`): one line each.
  const lineageBox = el("button.goal-line.lineage-line", { type: "button", hidden: true });
  const trackBox = el("button.goal-line.track-line", { type: "button", hidden: true });
  // Its wake-ups (`wake.js`): one line each, with Stop.
  const wakeBox = el("div.wake-lines", { hidden: true });
  const jobsBox = el("div.wake-lines.job-lines", { hidden: true });
  // The `/` commands' list, above the field while a command's first word is typed.
  const slashBox = el("div.slash", { hidden: true, role: "listbox", "aria-label": t("slash_title") });
  let slashSel = 0;
  let slashHidden = null;
  let templates = [];
  let slashOpen = false;
  // The `@` list, above the field while the caret types after an `@` (`mention-list.js`).
  const mentions = makeMentionList({ field, idOf: () => id, onWritten: () => { resize(); setRole(); } });
  const status = el("div.status", { hidden: true, role: "status" });
  // A photo or a file joined: the system's picker, from the "+" menu.
  const picker = el("input", { type: "file", multiple: true, hidden: true });
  picker.addEventListener("change", () => {
    if (id && picker.files.length) joinFiles(id, [...picker.files]);
    picker.value = "";
  });
  // The "+" menu: files, another conversation's context, the folder, Plan mode (`add.js`).
  const attach = el("button.icon-btn", { type: "button", "aria-label": t("plus_title"), title: t("plus_title"), onclick: () => id && openAdd(id, () => picker.click(), onOpen) }, icon("plus"));
  attach.addEventListener("pointerdown", (e) => e.preventDefault());
  const filesBox = el("div.files", { hidden: true });
  const card = el("div.composer-card", null, filesBox, field, el("div.composer-row", null, attach, picker, modelChip, modeChip, el("span.grow"), main));
  const root = el("div.composer", null, slashBox, mentions.box, lineageBox, trackBox, goalBox, wakeBox, jobsBox, queueBox, status, card);

  let role = "send";

  const resize = () => {
    // Hidden, it measures nothing: it is sized once shown.
    if (!field.offsetParent) return;
    field.style.height = "auto";
    field.style.height = Math.min(field.scrollHeight, FIELD_MAX) + "px";
    field.style.overflowY = field.scrollHeight > FIELD_MAX ? "auto" : "hidden";
  };

  field.addEventListener("input", () => {
    if (!id) return;
    typed(id, field.value);
    slashTypedNow();
    mentions.changed();
    resize();
    setRole();
    onResize();
  });
  // The caret moved without a key that types (a tap, an arrow): the `@` list follows it.
  for (const ev of ["keyup", "click"]) field.addEventListener(ev, () => mentions.draw());
  field.addEventListener("keydown", (e) => {
    if (slashKey(e) || mentions.key(e)) return;
    // A hardware keyboard: Enter sends, Shift+Enter is a new line. A touch keyboard's Enter is
    // a new line; its send is the button.
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing && matchMedia("(pointer: fine)").matches) {
      e.preventDefault();
      act(e.ctrlKey || e.metaKey);
    }
    if (e.key === "Escape" && id && calling(thread(id))) stop(id);
  });
  field.addEventListener("blur", () => id && saveDraftNow(id));
  // An image pasted joins the draft; text stays the field's.
  field.addEventListener("paste", (e) => {
    const list = e.clipboardData ? [...e.clipboardData.files] : [];
    if (!id || !list.length) return;
    e.preventDefault();
    joinFiles(id, list);
  });
  // The button never takes the focus from the field: the keyboard stays.
  main.addEventListener("pointerdown", (e) => e.preventDefault());
  main.addEventListener("click", () => act(false));

  function act(now) {
    if (!id) return;
    let text = field.value;
    if (role === "stop") return stop(id);
    // The list open: the main button does what Enter does (the half typed word never goes).
    const shown = slashList();
    if (shown) return slashChoose(shown[slashSel], true);
    if (mentions.pick()) return;
    // A `/` command of a1pa's runs instead, a template goes expanded, a command of the CLI is
    // told to the PC first (`slash`).
    const asked = slashTyped(text.trim(), ALL, templates);
    // One the page cannot run: said, the field kept, nothing sent.
    if (asked.run && !HERE.has(asked.run.cmd)) return toast(t("slash_on_pc"));
    if (asked.run) {
      field.value = "";
      slashOpen = false;
      typed(id, "");
      resize();
      setRole();
      runCommand(asked.run.cmd, asked.run.words);
      return;
    }
    if (asked.template) {
      text = asked.template.text;
      if (asked.template.model) pickTemplateModel(asked.template.model);
    } else if (asked.send !== text.trim()) {
      text = asked.send;
    } else if (runs(cliOf(id), text.trim())) {
      call("command_next", { id, text: text.trim() });
    }
    // What goes, as in every interface (`conversations::as_sent`): the blank lines at the start and
    // the whitespace at the end left out, the rest word for word; whitespace as Rust's White_Space.
    text = text.replace(/[\t\n\v\f\r \u0085\u00a0\u1680\u2000-\u200a\u2028\u2029\u202f\u205f\u3000]+$/u, "").replace(/^[\t\n\v\f\r \u0085\u00a0\u1680\u2000-\u200a\u2028\u2029\u202f\u205f\u3000]*\n/u, "");
    if (!text && !filesOf(id).length && !S.joining.get(id)) return;
    // Files still being added: the message waits for them, its text in the field (`send`).
    if (S.joining.get(id)) return send(id, text, now && calling(thread(id)));
    send(id, text, now && calling(thread(id)));
    field.value = "";
    slashOpen = false;
    resize();
    setRole();
    onSent(id);
  }

  /** The commands of the conversation's CLI, as the list offers them. */
  function cliOf(conv) {
    const pick = pickOf(conv);
    const view = pick && S.connectors.find((c) => c.config.id === pick.connector);
    const m = S.list.get(conv);
    const on = m && m.smart && typeof m.smart.on === "boolean" ? m.smart.on : !(S.config && S.config.smart_compact === false);
    if (!view || !isAccount(view.config.kind)) return { name: "", commands: [], smart: on };
    const name = view.config.kind === "chatgpt-account" ? "Codex" : "Claude Code";
    return cliCommands(view, on, (m && m.folders) || [], name);
  }

  /** The list for the field, or null. */
  function slashList() {
    if (!id || slashHidden === field.value) return null;
    const list = offered(field.value, REG, language(), t, templates, cliOf(id));
    return list && list.length ? list : null;
  }

  /** The field typed: the list starts at its top; opened now (typed or pasted), the PC reads the
   * templates. */
  function slashTypedNow() {
    slashSel = 0;
    const open = field.value.startsWith("/") && !/\s/.test(field.value);
    const opens = open && !slashOpen;
    slashOpen = open;
    if (opens) {
      slashHidden = null;
      const m = S.list.get(id);
      call("templates", { folders: (m && m.folders) || [] }, (list) => {
        templates = Array.isArray(list) ? list : [];
        slashDraw();
      });
    }
    slashDraw();
  }

  /** The keys the list takes while it shows: true when it took one. */
  function slashKey(e) {
    const list = slashList();
    if (!list || e.isComposing) return false;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      slashSel = (slashSel + (e.key === "ArrowDown" ? 1 : list.length - 1)) % list.length;
    } else if (e.key === "Tab") {
      slashChoose(list[slashSel], false);
    } else if (e.key === "Enter" && !e.shiftKey && matchMedia("(pointer: fine)").matches) {
      slashChoose(list[slashSel], true);
    } else if (e.key === "Escape") {
      slashHidden = field.value;
    } else {
      return false;
    }
    e.preventDefault();
    slashDraw();
    return true;
  }

  /** Line `o` completed in the field, and run when it takes no words (`run`). */
  function slashChoose(o, run) {
    const line = completed(o);
    field.value = line;
    typed(id, line);
    slashSel = 0;
    resize();
    setRole();
    // The list stays away for the line it sends.
    if (run && !line.endsWith(" ")) {
      slashHidden = line;
      act(false);
    }
    else field.focus({ preventScroll: true });
    slashDraw();
  }

  let slashDrawn = "";
  function slashDraw() {
    const list = slashList();
    // Drawn again only when its lines or the one chosen change: a tap is never lost to a
    // redraw while a reply streams.
    const drawn = list ? JSON.stringify([slashSel, list.map((o) => [o.kind, o.name])]) : "";
    if (drawn === slashDrawn) return;
    slashDrawn = drawn;
    slashBox.hidden = !list;
    if (!list) {
      slashBox.replaceChildren();
    } else {
      slashSel = Math.min(slashSel, list.length - 1);
      const tag = (o) => (o.kind === "cli" ? o.cli : o.kind === "template" ? t("saved_prompt") : "");
      const rows = list.map((o, k) => {
        const row = el(
          "button.slash-row",
          { type: "button", role: "option", "aria-selected": String(k === slashSel), onclick: () => slashChoose(o, true) },
          el("span.slash-name", { text: "/" + o.name }),
          el("span.slash-about", { text: o.about }),
          tag(o) ? el("span.slash-tag", { text: tag(o) }) : null,
        );
        row.addEventListener("pointerdown", (e) => e.preventDefault());
        return row;
      });
      fill(slashBox, rows);
      // The row chosen stays in view as the arrows move.
      rows[slashSel].scrollIntoView({ block: "nearest" });
    }
  }

  /** The model a template asks for, picked for the conversation where a connector offers it. */
  function pickTemplateModel(model) {
    const ids = S.connectors.map((c) => c.config.id);
    const pick = pickFor(model, pickOf(id), ids, (c) => catalog(c, []).map((m) => m.id));
    if (pick) setPick(id, pick);
  }

  /** What one of a1pa's commands does on the page, with the words typed after it. */
  function runCommand(cmd, words) {
    const pick = pickOf(id);
    switch (cmd) {
      case "Model":
      case "Effort":
        return openPanel(id);
      case "Fast":
      case "Ultrafast":
      case "Normal": {
        const speed = cmd === "Normal" ? null : cmd.toLowerCase();
        if (pick && (!speed || speedsOf(pick.connector, pick.model).some((s) => s.id === speed))) setPick(id, { ...pick, speed });
        return;
      }
      case "Mode": {
        const w = fold(words);
        const mode = MODES.find((m) => m === w || fold(modeLabel(m)) === w);
        return mode ? setMode(id, mode) : openPicker(id);
      }
      case "New":
        return onNew();
      case "Attach":
        return picker.click();
      case "Quote": {
        const reply = entries(thread(id)).reverse().find((e) => e.type === "agent");
        if (!reply) return;
        const quoted = reply.text.trim().split("\n").map((l) => "> " + l).join("\n");
        field.value = quoted + "\n\n";
        typed(id, field.value);
        resize();
        setRole();
        return field.focus({ preventScroll: true });
      }
      case "Rename": {
        if (words) return rename(id, words);
        // Without a title: the command waits in the field with the title now, to be changed.
        const c = REG.find((x) => x.cmd === "Rename");
        const m = S.list.get(id);
        field.value = `/${language() === "fr" ? c.fr : c.en} ${(m && m.title) || ""}`;
        typed(id, field.value);
        slashTypedNow();
        resize();
        setRole();
        return field.focus({ preventScroll: true });
      }
      case "Settle":
        return setSettled(id, true);
      case "Stop":
        return stop(id);
      case "Goal": {
        // The engine reads the words (pause, resume, clear, or a new objective); alone, the
        // goal's sheet; with "edit" (or no goal yet), the objective waits in the field.
        const w = fold(words);
        if (w && w !== "edit" && w !== "modifier") return call("goal", { id, words });
        if (!w && goalOf(id)) return openGoal(id, goalHooks);
        return goalEdit();
      }
      case "Help":
        field.value = "/";
        typed(id, "/");
        slashTypedNow();
        return field.focus({ preventScroll: true });
    }
  }

  function setRole() {
    const th = id ? thread(id) : null;
    const busy = !!(th && th.turn);
    const hasText = field.value.trim() !== "" || (id && filesOf(id).length > 0);
    // A card waiting on the user takes the message as its answer: the button says so.
    const answers = hasText && calling(th) && answersByMessage(th);
    const next = hasText ? (answers ? "answer_by_message" : calling(th) ? "queue" : "send") : busy ? "stop" : "send";
    main.disabled = next === "send" && !hasText;
    if (next === role && main.firstChild) return;
    role = next;
    const icons = { send: "arrow-up", stop: "stop", queue: "list-plus", answer_by_message: "arrow-up" };
    fill(main, icon(icons[role]));
    main.dataset.role = role;
    main.setAttribute("aria-label", t(role));
    main.title = t(role);
  }

  function update() {
    if (!id) return;
    const d = draft(id);
    if (document.activeElement !== field || field.value !== d.field) {
      if (field.value !== d.field) {
        field.value = d.field;
        resize();
      }
    }
    // A room's field says how to speak to its members; no turn runs there.
    field.placeholder = t(inRoom() ? "room_hint" : "composer_placeholder");
    resize();
    setRole();
    chips();
    files();
    queue();
    goalLine();
    line();
    slashDraw();
    mentions.draw();
  }

  /** Whether the conversation shown is a room: no model, mode nor "+" (no turn runs there). */
  function inRoom() {
    const m = id && S.list.get(id);
    return !!(m && m.room);
  }

  function goalLine() {
    drawLineage(lineageBox, id, onOpen);
    drawTrack(trackBox, id, onOpen);
    drawGoalLine(goalBox, id, goalHooks);
    drawWakes(wakeBox, id, S.list.get(id));
    drawJobs(jobsBox, id);
  }

  /** The objective back in the field as `/goal ...`, to change it. */
  function goalEdit() {
    const c = REG.find((x) => x.cmd === "Goal");
    const m = S.list.get(id);
    const now = (m && m.goal && m.goal.text) || "";
    field.value = `/${language() === "fr" ? c.fr : c.en} ${now}`;
    typed(id, field.value);
    slashTypedNow();
    resize();
    setRole();
    field.focus({ preventScroll: true });
  }

  function files() {
    const list = filesOf(id);
    const adding = S.joining.get(id) || 0;
    const was = !filesBox.hidden;
    filesBox.hidden = !list.length && !adding;
    const items = list.map(([fileId, name]) => {
      const url = /\.(png|jpe?g|gif|webp|bmp|tiff?)$/i.test(name) ? pictureOf(fileId, update) : null;
      const shown = url ? el("img.file-pic", { src: url, alt: name }) : el("span.file-name", { text: name });
      const remove = el("button.icon-btn.small", { type: "button", "aria-label": `${t("file_remove")}: ${name}`, title: t("file_remove"), onclick: () => removeFile(fileId) }, icon("x"));
      return el("div.file", null, shown, remove);
    });
    for (let k = 0; k < adding; k++) items.push(el("div.file.adding", { text: t("file_adding") }));
    fill(filesBox, items);
    if (was !== !filesBox.hidden) onResize();
  }

  /** A file out of the draft at once; the notice brings it back at its place, a moment. */
  function removeFile(fileId) {
    const conv = id;
    const list = filesOf(conv);
    const at = list.findIndex((f) => f[0] === fileId);
    if (at < 0) return;
    const gone = list[at];
    dropFile(conv, fileId);
    toast(t("file_removed"), t("undo"), () => {
      const now = filesOf(conv);
      if (now.some((f) => f[0] === fileId)) return;
      attachFiles(conv, [...now.slice(0, at), gone, ...now.slice(at)]);
    });
  }

  function chips() {
    const pick = pickOf(id);
    const view = pick && S.connectors.find((c) => c.config.id === pick.connector);
    const label = pick ? modelLabel(pick.model) : t("pick_model");
    const account = view && S.connectors.length > 1 ? view.config.name : "";
    // The effort in force, always a real level, in a quieter word after the name.
    const effort = pick ? effortInForce(pick.connector, pick.model, pick.effort) : null;
    // Its speed when it is not the normal one: a quiet bolt, said in words too.
    const speed = pick && pick.speed ? speedsOf(pick.connector, pick.model).find((s) => s.id === pick.speed) : null;
    const glyph = speed ? speedIcon(speed.id) : null;
    fill(
      modelChip,
      el("span.chip-label", { text: label }),
      effort ? el("span.chip-effort", { text: capitalized(effort.label) }) : null,
      glyph ? icon(glyph, "chip-speed") : null,
      icon("chevron-down", "chip-caret"),
    );
    const said = [label + (account ? " " + account : ""), effort ? effort.label : null, speed ? speed.label : null].filter(Boolean).join(", ");
    modelChip.setAttribute("aria-label", `${t("pick_model")}: ${said}`);
    const room = inRoom();
    modelChip.hidden = room || (!pick && !S.connectors.length);
    attach.hidden = room;
    const modes = room ? [] : modesFor(id);
    modeChip.hidden = !modes.length;
    if (modes.length) fill(modeChip, el("span.chip-label", { text: modeLabel(modeOf(id)) }));
  }

  function queue() {
    const m = S.list.get(id);
    const items = (m && m.queue) || [];
    queueBox.hidden = items.length === 0;
    if (!items.length) return queueBox.replaceChildren();
    const rows = items.slice(0, QUEUE_SHOWN).map((q) =>
      el(
        "div.queue-row",
        null,
        icon("corner-down-right", "queue-mark"),
        el("span.queue-text", { text: q.text }),
        el("button.icon-btn.small", { type: "button", "aria-label": t("queue_edit"), title: t("queue_edit"), onclick: () => unqueue(id, q.id) }, icon("pencil")),
        el("button.icon-btn.small", { type: "button", "aria-label": t("queue_send_now"), title: t("queue_send_now"), onclick: () => sendQueued(id, q.id) }, icon("arrow-up")),
      ),
    );
    if (items.length > QUEUE_SHOWN) rows.push(el("div.queue-more", { text: t("more_queued", { n: items.length - QUEUE_SHOWN }) }));
    fill(queueBox, rows);
  }

  function line() {
    const th = thread(id);
    const now = Date.now();
    let mark = null;
    let text = "";
    let tone = "";
    if (S.link === "offline" || S.link === "away" || S.link === "rescan") {
      mark = icon("wifi-off");
      text = t("link_offline_body");
    } else if (S.sendWhenJoined && S.sendWhenJoined.id === id) {
      mark = icon("clock");
      text = t("send_after_files");
    } else if (S.joinFailed === id) {
      mark = icon("alert-triangle");
      text = t("join_failed");
      tone = "warning";
    } else if (S.contextEmpty === id) {
      // The conversation picked had nothing summarized to give yet.
      text = t("context_empty");
    } else if (th.elsewhere) {
      mark = icon("clock");
      text = t("elsewhere");
    } else if (th.turn === "Running" && th.asks.length) {
      mark = icon("alert-triangle");
      text = t("waiting_you");
      tone = "warning";
    } else if (th.turn === "Running") {
      mark = el("span.pulse");
      text = t("running");
    } else if (th.turn === "Settling") {
      mark = el("span.pulse.faint");
      text = t("settling");
    } else if (th.turn && th.turn.Waiting && th.turn.Waiting.limit) {
      const until = th.turn.Waiting.until;
      mark = icon("clock");
      text = until && until > now ? t("limit_wait", { in: duration(until - now) }) : t("limit_wait_soon");
      tone = "warning";
    } else if (th.turn && th.turn.Waiting) {
      mark = icon("refresh-cw");
      text = t("retrying");
      tone = "warning";
    }
    const was = !status.hidden;
    status.hidden = !text;
    status.dataset.tone = tone;
    if (text) fill(status, mark, el("span.status-text", { text }));
    if (was !== !status.hidden) onResize();
  }

  return {
    root,
    field,
    bind(next) {
      if (id && id !== next) saveDraftNow(id);
      id = next;
      field.value = id ? draft(id).field : "";
      resize();
      role = "";
      update();
    },
    update,
    focus() {
      field.focus({ preventScroll: true });
    },
  };
}
