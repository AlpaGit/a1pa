// The composer's "+" button, as in the window: what can be added to the message being written,
// only what applies. A photo or a file; another conversation's context (found by its words,
// then its key points or its whole view, joined as a text file); the folder the conversation
// works in (its own, the recent ones, one untied, offered back) and what is in production there
// (its projects, then its feature, `cutover`); Plan mode, a shortcut to the mode; the work lists;
// the project's scripts, where it works in a folder. The phone has no room for the window's
// folder chip: its folder shows here.

import { S, joinContext, productionOf, putFolderBack, removeFolder, setFolders, setMode, setProjectDev, setUnreleased, thread, workInCopy } from "./state.js";
import { offered as copyOffered, outside } from "./copies.js";
import { closeSheet, modeOf, modesFor, openSheet, toast } from "./sheet.js";
import { others } from "./mention.js";
import { el, fill, icon, t } from "./ui.js";
import { openWorklists } from "./worklists.js";
import { openScripts } from "./scripts.js";
import { openBrowser } from "./browser.js";
import { openBench } from "./bench.js";

/** A folder's name: its last part. */
function folderName(path) {
  const parts = String(path).split(/[\\/]/).filter(Boolean);
  return parts.length ? parts[parts.length - 1] : String(path);
}

/** Where a folder is: its path without its name, as the window says it. */
function folderParent(path) {
  const p = String(path);
  const cut = Math.max(p.lastIndexOf("/"), p.lastIndexOf("\\"));
  return cut > 0 ? p.slice(0, cut) : "";
}

/** The folders of conversation `id`. */
function foldersOf(id) {
  const m = S.list.get(id);
  return (m && m.folders) || [];
}

/** The chip's words: the first folder's name and "+1" for the others, "No folder" for none; a
 * working copy by its repository's name (`copies::outside`). */
export function folderWords(id) {
  const f = outside(S.list.get(id));
  if (!f.length) return t("folder_none");
  return f.length > 1 ? `${folderName(f[0])} ${t("folder_more", { n: f.length - 1 })}` : folderName(f[0]);
}

/** The mode Plan goes off to (`plus::plan::run_mode`): the one before it, else the settings',
 * supervised when the settings' mode is Plan (following them would stay in Plan). */
function planOff(id) {
  const back = S.list.get(id)?.plan?.[0] ?? null;
  const settings = (S.config && S.config.default_mode) || "full";
  return back === null && settings === "plan" ? "supervised" : back;
}

/**
 * A row of a sheet: its icon, its words, a quiet detail, what it does. The sheet closes first,
 * unless what it does opens another, which takes its place (and its entry in the history).
 */
function row(name, words, detail, run, checked, opens) {
  return el(
    "button.action-row" + (checked ? ".on" : ""),
    {
      type: "button",
      onclick: () => {
        if (!opens) closeSheet();
        run();
      },
    },
    name ? icon(name) : null,
    el("span.picker-name", null, el("span.picker-model", { text: words }), detail ? el("span.picker-about", { text: detail }) : null),
    checked ? icon("check", "picker-check") : null,
  );
}

/** The "+" menu of conversation `id`; `pickFiles` opens the system's picker, `onOpen` another
 * conversation (an item's holder). */
export function openAdd(id, pickFiles, onOpen) {
  const hasOthers = others(S.list.values(), id, "", 1).length > 0;
  const modes = modesFor(id);
  const plan = modes.includes("plan");
  const planOn = plan && modeOf(id) === "plan";
  const body = el(
    "div.actions",
    null,
    row("paperclip", t("plus_files"), "", pickFiles),
    row("link", t("browser.browser_title"), "", () => openBrowser(id), false, true),
    row("eye", t("bench.title"), "", () => openBench(id), false, true),
    hasOthers ? row("message-square", t("plus_context"), "", () => openContext(id), false, true) : null,
    row("folder-open", t("plus_folder"), folderWords(id), () => openFolders(id), false, true),
    plan ? row("eye", t("plus_plan"), "", () => setMode(id, planOn ? planOff(id) : "plan"), planOn) : null,
    row("list-plus", t("worklists.title"), "", () => openWorklists(id, onOpen), false, true),
    foldersOf(id).length ? row("play", t("scripts.title"), "", () => openScripts(id), false, true) : null,
  );
  openSheet(t("plus_title"), body);
}

/** The other conversations, found by the words typed, the most recent first; then the two forms of
 * the one picked. */
function openContext(id) {
  const input = el("input.field", { type: "search", placeholder: t("context_filter"), "aria-label": t("context_filter") });
  const list = el("div.picker-group");
  const draw = () => {
    const found = others(S.list.values(), id, input.value, 40);
    fill(list, ...(found.length ? found.map((m) => row(null, m.title, "", () => openForms(id, m), false, true)) : [el("p.faint", { text: t("context_nothing") })]));
  };
  input.addEventListener("input", draw);
  draw();
  openSheet(t("plus_context"), el("div.picker", null, input, list));
}

/** The two forms of conversation `from`'s context, joined to conversation `id`'s draft. */
function openForms(id, from) {
  const form = (shape, words, detail) => row(null, words, detail, () => joinContext(id, from.id, shape));
  openSheet(
    from.title,
    el("div.actions", null, form("points", t("context_points"), t("context_points_body")), form("view", t("context_view"), t("context_view_body"))),
  );
}

/** The folders of conversation `id`: its own (the first checked; one tapped comes first), the
 * other conversations' recent ones (a copy's as its repository's), then those a CLI last worked in
 * on the PC (tapped: in place of the first), and untying one; `plus::folders::recent`'s rule. Then
 * "Work in a copy", while it is offered. */
function openFolders(id) {
  const linked = foldersOf(id);
  const recent = [];
  const metas = [...S.list.values()].filter((m) => !m.trashed).sort((a, b) => (b.updated || 0) - (a.updated || 0));
  for (const f of [...metas.flatMap(outside), ...S.worked]) {
    if (recent.length < 6 && !linked.includes(f) && !recent.includes(f)) recent.push(f);
  }
  // One of its own comes first; another takes the first one's place, offered back a moment.
  const choose = (f) => {
    const before = foldersOf(id);
    const own = before.includes(f);
    setFolders(id, [f, ...(own ? before.filter((x) => x !== f) : before.slice(1))]);
    if (!own && before.length) {
      const gone = before[0];
      toast(t("folder_replaced_by", { name: folderName(gone), new: folderName(f) }), t("undo"), () => putFolderBack(id, before, gone, f));
    }
  };
  // A copy's folders by their repository's name and place: its drawn name says nothing.
  const shown = outside(S.list.get(id));
  const seen = (f) => shown[linked.indexOf(f)] || f;
  const rows = linked.map((f, k) => row("folder-open", folderName(seen(f)), folderParent(seen(f)), () => choose(f), k === 0));
  // Untying one, right under its own: never read as one of the recent ones below.
  for (const f of linked) {
    rows.push(
      row("folder-minus", t("folder_remove", { name: folderName(seen(f)) }), "", () => {
        const before = foldersOf(id);
        removeFolder(id, f);
        toast(t("folder_removed", { name: folderName(seen(f)) }), t("undo"), () => putFolderBack(id, before, f, null));
      }),
    );
  }
  if (copyOffered(S.list.get(id), thread(id).count || 0, S.copyLine)) {
    rows.push(row("git-branch", t("copies.work_in_copy"), t("copies.work_in_copy_about"), () => workInCopy(id, "New")));
  }
  if (recent.length) {
    rows.push(heading(t("folder_recent")));
    for (const f of recent) rows.push(row("folder-open", folderName(f), folderParent(f), () => choose(f)));
  }
  rows.push(...production(id));
  // Nothing to offer here: the folders are picked on the PC, and show here once they are.
  if (!rows.length) rows.push(el("p.faint", { text: t("folder_on_pc") }));
  openSheet(t("folder_title"), el("div.actions", null, ...rows));
}

/** A heading of a sheet, as the folder's recent ones are titled. */
function heading(words) {
  return el("div.picker-head", null, el("div.picker-head-line", null, el("span.picker-account", { text: words })));
}

/** `node`, a choice of a sheet: its role, and whether it is chosen, for a screen reader. */
function choice(node, role, checked) {
  node.setAttribute("role", role);
  node.setAttribute("aria-checked", String(!!checked));
  return node;
}

/** What is in production for conversation `id`, as the window's folder menu says it
 * (`cutover`): each of its projects in production or in development, then its feature not yet in
 * production, offered only in a project in production (in development, all of it is a hard
 * cutover), shown but not turned here when it comes from the conversation that launched it.
 * Nothing without a folder, nor before this link told the projects (a project set from an old
 * copy would say what the PC no longer does). */
function production(id) {
  const p = productionOf(S.list.get(id));
  if (!p.projects.length || !S.projectsKnown) return [];
  const { projectName } = self.A1paSections;
  const out = [];
  for (const [key, isDev] of p.projects) {
    out.push(heading(projectName(S.projects, key)));
    for (const [words, dev] of [
      [t("cutover.in_production"), false],
      [t("cutover.in_development"), true],
    ]) {
      out.push(choice(row(null, words, "", () => setProjectDev(key, dev), isDev === dev), "menuitemradio", isDev === dev));
    }
  }
  if (p.cut !== "project") {
    out.push(heading(t("cutover.this_conversation")));
    const on = p.own || p.inherited;
    const run = p.inherited ? () => {} : () => setUnreleased(id, !p.own);
    const node = choice(row(null, t("cutover.unreleased"), p.inherited ? t("cutover.inherited") : "", run, on), "menuitemcheckbox", on);
    if (p.inherited) node.disabled = true;
    out.push(node);
  }
  return out;
}
