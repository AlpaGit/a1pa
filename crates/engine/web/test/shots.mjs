// Screenshots of the phone app against the mock PC (a dev tool, not a test): headless Chrome
// driven over the DevTools protocol, so no window ever takes the user's focus. Every state, at
// 390x844 and 360x740 (device scale 2), dark and light.
//
//   node mock-pc.mjs <bundle> --port 8790     (in another shell)
//   node shots.mjs --run [--port 8790] [--out <folder>] [--only <name>]

import fs from "node:fs";
import path from "node:path";
import { browser as open, sleep } from "./cdp.mjs";

const args = process.argv.slice(2);
if (!args.includes("--run")) {
  console.log("usage: node shots.mjs --run [--port 8790] [--out <folder>] [--only <name>]");
  process.exit(0);
}
const opt = (name, def) => {
  const k = args.indexOf(name);
  return k >= 0 ? args[k + 1] : def;
};
const PORT = Number(opt("--port", 8790));
const OUT = path.resolve(opt("--out", "D:\\AlpaaChat\\target\\phone-shots"));
const ONLY = opt("--only", null);
/** One combination only, as `dark-390`. */
const COMBO = opt("--combo", null);
const BASE = `http://127.0.0.1:${PORT}`;

fs.mkdirSync(OUT, { recursive: true });

async function mock(params) {
  const q = new URLSearchParams(params).toString();
  await fetch(`${BASE}/__mock?${q}`);
}

const row = (title) => `[...document.querySelectorAll('.row')].find((n) => n.textContent.includes(${JSON.stringify(title)}))`;
const back = `history.back()`;

async function run(theme, [w, h]) {
  const tag = `${theme}-${w}`;
  const profile = path.join(OUT, "tmp", `profile-${tag}`);
  const pairing = await (await fetch(`${BASE}/__mock/pairing`)).text();
  const want = (name) => !ONLY || name.includes(ONLY);

  // Paired, linked: the list, the threads, the picker, an approval, search.
  await mock({ theme, lang: "french", refuse: 0, nows: 0, stall: 0 });
  let b = await open(profile, OUT);
  await b.size(w, h);
  await b.go(`${BASE}/#${pairing}`);
  await b.until(`document.querySelectorAll('.row').length >= 5`);
  if (want("list")) await b.shot(`list-${tag}`);

  // The usage sheet from the list's header: what each account has left, its banked resets, then
  // the year's days and the conversations that used the most.
  if (want("usage")) {
    await b.click(`document.querySelector('.icon-btn[aria-label="Usage"]')`);
    await b.until(`!!document.querySelector('#overlay.open .sheet .year-grid')`);
    await sleep(300);
    await b.shot(`usage-${tag}`);
    await b.eval(`(() => { const s = document.querySelector('#overlay.open .sheet .year-grid'); s.scrollIntoView({ block: "start" }); })()`);
    await sleep(300);
    await b.shot(`usage-year-${tag}`);
    // A day tapped: told in the line under the year.
    await b.click(`document.querySelectorAll('.year-grid .cell.heat-4')[2]`);
    await sleep(200);
    await b.shot(`usage-day-${tag}`);
    // The agents' time of the period, and the ranking with its bars, then by build and tests.
    await b.eval(`(() => { const s = document.querySelector('#overlay.open .sheet .rank-head'); s.scrollIntoView({ block: "center" }); })()`);
    await sleep(300);
    await b.shot(`usage-time-${tag}`);
    await b.click(`document.querySelectorAll('.rank-head .order')[1]`);
    await b.until(`!!document.querySelector('.rank-head .order.on') && document.querySelectorAll('.rank-head .order')[1].classList.contains('on')`);
    await b.eval(`(() => { const s = document.querySelector('#overlay.open .sheet .rank-head'); s.scrollIntoView({ block: "center" }); })()`);
    await sleep(300);
    await b.shot(`usage-build-${tag}`);
    // a1pa's reviews of the period, at the end of the sheet.
    await b.eval(`(() => { const p = [...document.querySelectorAll('#overlay.open .sheet .usage-period')].pop(); p.scrollIntoView({ block: "end" }); })()`);
    await sleep(300);
    await b.shot(`usage-reviews-${tag}`);
    // "Use a reset": the sheet closes, a countdown with Undo; undone, nothing is spent.
    await b.click(`[...document.querySelectorAll('.usage-resets button')][0]`);
    await b.until(`!!document.querySelector('#toast .toast-action')`);
    await b.shot(`usage-reset-${tag}`);
    await b.click(`document.querySelector('#toast .toast-action')`);
    await sleep(400);
  }

  // The ready-made agents in the same sheet: a row each; one opened, its lines; its models.
  if (want("ready")) {
    // Before the PC says what they run on: Automatic alone, never a model guessed.
    await mock({ stallready: 1 });
    await b.click(`document.querySelector('.icon-btn[aria-label="Usage"]')`);
    await b.until(`!!document.querySelector('#overlay.open .sheet .usage-block .picker')`);
    await b.eval(`document.querySelector('#overlay.open .usage-block .picker').scrollIntoView({ block: "center" })`);
    await sleep(300);
    await b.shot(`ready-waiting-${tag}`);
    await b.click(`document.querySelector('#overlay.open .usage-block .picker .picker-row')`);
    await b.until(`!!document.querySelector('#overlay.open .sheet .ready-note')`);
    await sleep(300);
    await b.shot(`ready-waiting-agent-${tag}`);
    await b.eval(`history.back()`);
    await sleep(400);
    await mock({ stallready: 0 });
    await b.click(`document.querySelector('.icon-btn[aria-label="Usage"]')`);
    await b.until(`!!document.querySelector('#overlay.open .sheet .usage-block .picker')`);
    await b.eval(`document.querySelector('#overlay.open .usage-block .picker').scrollIntoView({ block: "center" })`);
    await sleep(300);
    await b.shot(`ready-${tag}`);
    await b.click(`document.querySelector('#overlay.open .usage-block .picker .picker-row')`);
    await b.until(`!!document.querySelector('#overlay.open .sheet .ready-note')`);
    await sleep(300);
    await b.shot(`ready-agent-${tag}`);
    await b.click(`document.querySelector('#overlay.open .sheet .picker .picker-row')`);
    await b.until(`document.querySelectorAll('#overlay.open .sheet .picker-group').length > 1`);
    await sleep(300);
    await b.shot(`ready-models-${tag}`);
    // A model chosen: the agent's sheet again, its model fixed and "Back to default" under it.
    await b.click(`[...document.querySelectorAll('#overlay.open .sheet .picker-row')][2]`);
    await b.until(`!!document.querySelector('#overlay.open .sheet .goal-acts')`);
    await sleep(300);
    await b.shot(`ready-changed-${tag}`);
    // Its modes: the four that bound it, then the conversation's; the one in force taken again.
    await b.click(`[...document.querySelectorAll('#overlay.open .sheet .picker-row')][2]`);
    await b.until(`!document.querySelector('#overlay.open .sheet .goal-acts')`);
    await sleep(300);
    await b.shot(`ready-modes-${tag}`);
    await b.click(`document.querySelector('#overlay.open .sheet .picker-row.on')`);
    await b.until(`!!document.querySelector('#overlay.open .sheet .goal-acts')`);
    await b.click(`document.querySelector('#overlay.open .sheet .goal-acts button')`);
    await b.until(`!!document.querySelector('#toast .toast-action')`);
    await b.shot(`ready-back-${tag}`);
    await b.click(`document.querySelector('#toast .toast-action')`);
    await sleep(400);
    // No connector can run them: each row says so, and an agent's effort line stays in place.
    await mock({ noready: 1 });
    await b.eval(`history.back()`);
    await sleep(400);
    await b.click(`document.querySelector('.icon-btn[aria-label="Usage"]')`);
    await b.until(`!!document.querySelector('#overlay.open .sheet .usage-block .picker')`);
    await b.eval(`document.querySelector('#overlay.open .usage-block .picker').scrollIntoView({ block: "center" })`);
    await sleep(500);
    await b.shot(`ready-none-${tag}`);
    // The Planner, on Automatic: nothing to run it on.
    await b.click(`document.querySelectorAll('#overlay.open .usage-block .picker .picker-row')[1]`);
    await b.until(`!!document.querySelector('#overlay.open .sheet .ready-note')`);
    await sleep(300);
    await b.shot(`ready-none-agent-${tag}`);
    await mock({ noready: 0 });
    await b.eval(`history.back()`);
    await sleep(400);
  }

  // A project's actions, a conversation's (snooze, settle), and the snooze's presets.
  if (want("project")) {
    const press = (sel) => `${sel}.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }))`;
    await b.eval(press(`document.querySelector('.row.project')`));
    await b.until(`!!document.querySelector('#overlay.open .sheet')`);
    await b.shot(`project-actions-${tag}`);
    await b.eval(back);
    await sleep(300);
    await b.eval(press(row("Plan de migration")));
    await b.until(`!!document.querySelector('#overlay.open .sheet')`);
    await b.shot(`row-actions-${tag}`);
    // Its room's row comes first, then Rename, then Snooze.
    await b.click(`[...document.querySelectorAll('.action-row')][2]`);
    await sleep(400);
    await b.shot(`snooze-presets-${tag}`);
    // Its own sheet took the row's place: closed by its backdrop, the history as it was.
    await b.click(`document.querySelector('#overlay .backdrop')`);
    await sleep(600);
  }

  // A room, reached from a member's actions (it is no row of the list): its members' posts,
  // its field without a model, a mode or "+".
  if (want("room")) {
    const press = (sel) => `${sel}.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }))`;
    await b.eval(press(row("Plan de migration")));
    await b.until(`!!document.querySelector('#overlay.open .sheet .actions')`);
    await b.shot(`room-entry-${tag}`);
    await b.click(`document.querySelector('.action-row')`);
    await b.until(`!!document.querySelector('.composer .field-input[placeholder*="@"]')`);
    await sleep(400);
    await b.shot(`room-${tag}`);
  }

  // The agent's questions: their cards at the end of the thread, the answers given before.
  if (want("decisions")) {
    await b.click(row("Publication de la 2.4"));
    await b.until(`!!document.querySelector('.decisions')`);
    await sleep(400);
    await b.shot(`decisions-${tag}`);
    // "Always" on the answer taken on its own: the rule written, offered back.
    await b.eval(`[...document.querySelectorAll('.decision-taken .text-btn')].find((x) => x.textContent === ${JSON.stringify("Toujours")}).click()`);
    await b.until(`!document.getElementById('toast').hidden`);
    await b.shot(`decisions-always-${tag}`);
    await b.eval(`document.querySelector('.msg.user .bubble.md') && document.querySelector('.msg.user .bubble.md').scrollIntoView({ block: "center" })`);
    await sleep(300);
    await b.shot(`decisions-answered-${tag}`);
  }
  await b.click(row("Refactor du module"));
  await b.until(`!!document.querySelector('.live .md')`);
  if (want("streaming")) await b.shot(`thread-streaming-queue-${tag}`);
  // A wake-up that came back: one quiet line in the thread, its instruction folded under it.
  if (want("wake")) {
    await b.eval(`(() => { const r = [...document.querySelectorAll('.thread-screen .report')].pop(); r && r.scrollIntoView({ block: "center" }); })()`);
    await sleep(300);
    await b.shot(`wake-step-${tag}`);
  }
  // The goal's line above the queue, and its sheet on a tap.
  if (want("goal")) {
    // The goal's own line: the lineage, track and wake-up lines share its look.
    await b.click(`document.querySelector('button.goal-line:not(.lineage-line):not(.track-line)')`);
    await sleep(600);
    await b.shot(`goal-${tag}`);
    await b.click(`document.querySelector('#overlay .backdrop')`);
    await sleep(600);
  }

  await b.eval(back);
  await sleep(300);
  // A conversation that started others: their reports in its thread, its track above the
  // composer and its sheet; a child, who started it above its composer.
  if (want("track")) {
    await b.click(row("Revue avant la mise"));
    await b.until(`!!document.querySelector('.track-line:not([hidden])')`);
    await sleep(300);
    await b.shot(`track-thread-${tag}`);
    // a1pa's review of a turn: one quiet line with its model and its points, unfolded on a tap.
    await b.eval(`(() => { const r = [...document.querySelectorAll('.thread-screen .report')].pop(); r && r.scrollIntoView({ block: "center" }); })()`);
    await sleep(300);
    await b.shot(`review-line-${tag}`);
    await b.click(`[...document.querySelectorAll('.thread-screen .report summary')].pop()`);
    await sleep(400);
    await b.shot(`review-open-${tag}`);
    await b.click(`document.querySelector('.track-line')`);
    await sleep(600);
    await b.shot(`track-sheet-${tag}`);
    await b.click(`document.querySelector('.track-row .action-row')`);
    await b.until(`!!document.querySelector('.lineage-line:not([hidden])')`);
    await sleep(300);
    await b.shot(`track-child-${tag}`);
    await b.eval(back);
    await sleep(300);
    await b.eval(back);
    await sleep(300);
  }
  // A turn that started subagents of Codex: the track's line, its sheet (after the children,
  // none here), one's thread read only.
  if (want("agents")) {
    await b.click(row("Parseur et fichiers vides"));
    await b.until(`!!document.querySelector('.track-line:not([hidden])')`);
    await sleep(300);
    await b.shot(`agents-line-${tag}`);
    await b.click(`document.querySelector('.track-line')`);
    await sleep(600);
    await b.shot(`agents-sheet-${tag}`);
    await b.click(`document.querySelector('.track-row .action-row')`);
    await b.until(`!!document.querySelector('.agent-thread .agent-task')`);
    await sleep(400);
    await b.shot(`agents-thread-${tag}`);
    await b.eval(back);
    await sleep(300);
    await b.eval(back);
    await sleep(300);
  }
  // Started fresh with the key points: the note in the page's words, the link to the original,
  // then the original's link to its continuation.
  if (want("fresh")) {
    await b.click(row("Icônes, la suite"));
    await b.until(`!!document.querySelector('.lineage-line:not([hidden])')`);
    await sleep(300);
    await b.shot(`fresh-${tag}`);
    await b.click(`[...document.querySelectorAll('.lineage-line:not([hidden])')][0]`);
    await sleep(400);
    await b.shot(`fresh-old-${tag}`);
    await b.eval(back);
    await sleep(300);
    await b.eval(back);
    await sleep(300);
  }
  await b.click(row("Plan de migration"));
  await b.until(`document.querySelectorAll('.msg.agent .md').length >= 2`);
  if (want("thread")) await b.shot(`thread-${tag}`);
  await b.eval(`document.querySelector('.scroll:not([hidden]) ') && (document.querySelectorAll('.thread-screen .scroll')[0].scrollTop = 0)`);
  await b.eval(`document.querySelector('.thread-screen .scroll').dispatchEvent(new WheelEvent('wheel', { deltaY: -100 }))`);
  await b.eval(`document.querySelector('.thread-screen .scroll').scrollTop = 0`);
  if (want("thread")) await b.shot(`thread-top-${tag}`);

  // The `/` commands: the whole list at `/`, then filtered while the word is typed.
  if (want("slash")) {
    const clear = `(() => { const f = document.querySelector('.field-input'); f.focus(); f.value = ""; f.dispatchEvent(new Event("input", { bubbles: true })); })()`;
    await b.eval(clear);
    await b.type("/");
    await b.until(`!document.querySelector('.slash').hidden`);
    await sleep(300);
    await b.shot(`slash-${tag}`);
    await b.type("re");
    await sleep(200);
    await b.shot(`slash-filtered-${tag}`);
    await b.eval(clear);
  }

  // `@`: the other conversations, then filtered, then one named and its key points joined.
  if (want("mention")) {
    const clear = `(() => { const f = document.querySelector('.field-input'); f.focus(); f.value = ""; f.dispatchEvent(new Event("input", { bubbles: true })); })()`;
    await b.eval(clear);
    await b.type("Reprends @");
    await b.until(`[...document.querySelectorAll('.slash')].some((n) => !n.hidden)`);
    await sleep(300);
    await b.shot(`mention-${tag}`);
    await b.type("refac");
    await sleep(200);
    await b.shot(`mention-filtered-${tag}`);
    await b.click(`[...document.querySelectorAll('.slash-row')].find((n) => n.textContent.includes("Refactor"))`);
    await b.until(`document.querySelectorAll('.files .file').length >= 1`);
    await sleep(300);
    await b.shot(`mention-joined-${tag}`);
    await b.eval(`[...document.querySelectorAll('.files .file .icon-btn')].forEach((n) => n.click())`);
    await b.eval(clear);
  }

  // `@` in a conversation tied to a folder: its files over the conversations, then one picked
  // with a range, joined as a text file.
  if (want("mention-files")) {
    const clear = `(() => { const f = document.querySelector('.field-input'); f.focus(); f.value = ""; f.dispatchEvent(new Event("input", { bubbles: true })); })()`;
    // A conversation tied to the shop's folder, then back to the one the next steps show.
    await b.eval(back);
    await sleep(300);
    await b.click(row("Revue avant la mise en production"));
    await b.until(`!!document.querySelector('.field-input')`);
    await sleep(300);
    await b.eval(clear);
    await b.type("Regarde @cart");
    await b.until(`[...document.querySelectorAll('.slash-row')].some((n) => n.textContent.includes("cart.ts"))`);
    await sleep(300);
    await b.shot(`mention-files-${tag}`);
    await b.type("#12-40");
    await sleep(300);
    await b.click(`[...document.querySelectorAll('.slash-row')].find((n) => n.textContent.includes("cart.ts"))`);
    await b.until(`document.querySelectorAll('.files .file').length >= 1`);
    await sleep(300);
    await b.shot(`mention-files-joined-${tag}`);
    await b.eval(`[...document.querySelectorAll('.files .file .icon-btn')].forEach((n) => n.click())`);
    await b.eval(clear);
    await b.eval(back);
    await sleep(300);
    await b.click(row("Plan de migration"));
    await b.until(`document.querySelectorAll('.msg.agent .md').length >= 2`);
  }

  // An image pasted, and a file picked: their chips above the field.
  if (want("files")) {
    await b.eval(`(() => {
      const c = document.createElement("canvas");
      c.width = 96; c.height = 96;
      const g = c.getContext("2d");
      const grad = g.createLinearGradient(0, 0, 96, 96);
      grad.addColorStop(0, "#ee7848"); grad.addColorStop(1, "#462878");
      g.fillStyle = grad; g.fillRect(0, 0, 96, 96);
      c.toBlob((blob) => {
        const dt = new DataTransfer();
        dt.items.add(new File([blob], "capture.png", { type: "image/png" }));
        dt.items.add(new File(["# Notes"], "notes.md", { type: "text/markdown" }));
        document.querySelector(".field-input").dispatchEvent(new ClipboardEvent("paste", { clipboardData: dt, bubbles: true }));
      });
    })()`);
    await b.until(`document.querySelectorAll('.files .file').length >= 2 && !document.querySelector('.file.adding')`);
    // Each pass (theme, size) starts from an empty field: the draft stays from one to the next.
    await b.eval(`(() => { const f = document.querySelector('.field-input'); f.focus(); f.value = ""; f.dispatchEvent(new Event("input", { bubbles: true })); })()`);
    await b.type("Que montre cette capture ?");
    await b.shot(`files-${tag}`);
    // One taken out: gone at once, the notice brings it back.
    await b.click(`document.querySelector('.files .file .icon-btn')`);
    await b.until(`!!document.querySelector('#toast .toast-action')`);
    await b.shot(`files-removed-${tag}`);
    await b.click(`document.querySelector('#toast .toast-action')`);
    await b.until(`document.querySelectorAll('.files .file').length >= 2`);
  }

  // The model's panel, then the list it opens.
  await b.click(`document.querySelector('.chip')`);
  await b.until(`!!document.querySelector('#overlay.open .sheet .panel')`);
  if (want("panel")) await b.shot(`panel-${tag}`);
  // A model that searches its memory on its own from some effort only: the panel says from
  // which, under the slider; then back to the conversation's model.
  if (want("panel-recall")) {
    await b.click(`document.querySelector('#overlay.open .panel-model')`);
    await b.until(`[...document.querySelectorAll('#overlay.open .picker-row')].some((n) => n.textContent.includes("GPT-6 Luna"))`);
    await b.click(`[...document.querySelectorAll('#overlay.open .picker-row')].find((n) => n.textContent.includes("GPT-6 Luna"))`);
    await sleep(400);
    await b.click(`document.querySelector('.chip')`);
    await b.until(`!!document.querySelector('#overlay.open .panel-recall')`);
    await sleep(300);
    await b.shot(`panel-recall-${tag}`);
    await b.click(`document.querySelector('#overlay.open .panel-model')`);
    await b.until(`[...document.querySelectorAll('#overlay.open .picker-row')].some((n) => n.textContent.includes("Opus 5.5"))`);
    await b.click(`[...document.querySelectorAll('#overlay.open .picker-row')].find((n) => n.textContent.includes("Opus 5.5"))`);
    await sleep(400);
    await b.click(`document.querySelector('.chip')`);
    await b.until(`!!document.querySelector('#overlay.open .sheet .panel')`);
  }
  // Where the context goes, from the panel's last line: the turn's, then a compaction's.
  if (want("context")) {
    await b.click(`document.querySelector('.panel-context')`);
    await b.until(`!!document.querySelector('#overlay.open .sheet .context-rows')`);
    await b.shot(`context-${tag}`);
    await b.click(`[...document.querySelectorAll('.context-calls .order')].find((n) => !n.classList.contains('on'))`);
    await sleep(200);
    await b.shot(`context-compaction-${tag}`);
    await b.eval(back);
    await sleep(300);
    await b.click(`document.querySelector('.chip')`);
    await b.until(`!!document.querySelector('#overlay.open .sheet .panel')`);
  }
  await b.click(`document.querySelector('.panel-model')`);
  await b.until(`!!document.querySelector('#overlay.open .sheet .picker')`);
  if (want("picker")) await b.shot(`picker-${tag}`);
  await b.eval(back);
  await sleep(300);
  await b.eval(back);
  await sleep(300);

  // An agent's profile beside the model on the panel, then its list.
  if (want("profile")) {
    await b.click(row("Benchmark du parseur"));
    await b.until(`!!document.querySelector('.chip')`);
    await b.click(`document.querySelector('.chip')`);
    await b.until(`!!document.querySelector('#overlay.open .sheet .panel-profile')`);
    await b.shot(`profile-panel-${tag}`);
    await b.click(`document.querySelector('.panel-profile')`);
    await b.until(`!!document.querySelector('#overlay.open .sheet .picker')`);
    await b.shot(`profile-list-${tag}`);
    await b.eval(back);
    await sleep(300);
    await b.eval(back);
    await sleep(300);
  }

  // "Work in a copy": the folder sheet of a conversation with nothing said yet, the copy made with
  // its setup's failing step under the composer; a pull request from a fork, its setup held.
  if (want("copy")) {
    await b.click(row("Nouvelle page produit"));
    await b.until(`!!document.querySelector('.composer-row .icon-btn')`);
    await b.click(`document.querySelector('.composer-row .icon-btn')`);
    await b.until(`!!document.querySelector('#overlay.open .sheet .actions')`);
    await b.click(`[...document.querySelectorAll('#overlay .action-row')].find((n) => n.querySelector('.picker-about'))`);
    await sleep(300);
    await b.shot(`copy-folders-${tag}`);
    await b.click(`[...document.querySelectorAll('#overlay .action-row')].find((n) => n.textContent.includes("Travailler dans une copie"))`);
    await sleep(150);
    await b.shot(`copy-making-${tag}`);
    await b.until(`(document.querySelector('.status-text') || {}).textContent.includes("sortie 1")`);
    await sleep(200);
    await b.shot(`copy-failed-${tag}`);
    await b.eval(back);
    await sleep(300);
    await b.click(row("Revue de la PR 7"));
    await b.until(`!!document.querySelector('.status-action')`);
    await sleep(300);
    await b.shot(`copy-held-${tag}`);
    await b.eval(back);
    await sleep(300);
  }

  // The shared browser's sheet from the "+" menu: which browser serves, the user's Brave, then
  // the same asking the user to let a1pa in.
  if (want("browser")) {
    for (const serving of ["user", "asking"]) {
      await mock({ serving });
      await b.click(row("Refactor du module"));
      await b.until(`!!document.querySelector('.composer-row .icon-btn')`);
      await b.click(`document.querySelector('.composer-row .icon-btn')`);
      await b.until(`!!document.querySelector('#overlay.open .sheet .actions')`);
      await b.click(`[...document.querySelectorAll('#overlay .action-row')].find((n) => /^(Navigateur|Browser)$/.test(n.textContent.trim()))`);
      await b.until(`!!document.querySelector('#overlay.open .browser-serving:not([hidden])')`);
      await sleep(400);
      await b.shot(`browser-${serving}-${tag}`);
      await b.eval(back);
      await sleep(300);
      await b.eval(back);
      await sleep(300);
    }
    await mock({ serving: "user" });
  }

  // The "+" menu, another conversation's context and its forms, the context joined, the folder
  // sheet, the modes' sheet, in a conversation tied to a folder.
  if (want("plus")) {
    await b.click(row("Refactor du module"));
    await b.until(`!!document.querySelector('.composer-row .icon-btn')`);
    await b.click(`document.querySelector('.composer-row .icon-btn')`);
    await b.until(`!!document.querySelector('#overlay.open .sheet .actions')`);
    await b.shot(`plus-${tag}`);
    await b.click(`[...document.querySelectorAll('#overlay .action-row')][1]`);
    await b.until(`!!document.querySelector('#overlay.open .sheet .picker input')`);
    await sleep(300);
    await b.shot(`plus-context-${tag}`);
    await b.click(`[...document.querySelectorAll('#overlay .action-row')].find((n) => n.textContent.includes("Plan de migration"))`);
    await sleep(300);
    await b.shot(`plus-forms-${tag}`);
    await b.click(`[...document.querySelectorAll('#overlay .action-row')][0]`);
    await b.until(`document.querySelectorAll('.files .file').length >= 1`);
    await sleep(300);
    await b.shot(`plus-joined-${tag}`);
    await b.click(`document.querySelector('.composer-row .icon-btn')`);
    await b.until(`!!document.querySelector('#overlay.open .sheet .actions')`);
    await b.click(`[...document.querySelectorAll('#overlay .action-row')][2]`);
    await sleep(300);
    await b.shot(`plus-folders-${tag}`);
    await b.eval(back);
    await sleep(300);
    await b.click(`document.querySelector('.composer-row .chip.quiet')`);
    await b.until(`!!document.querySelector('#overlay.open .sheet .picker')`);
    await sleep(300);
    await b.shot(`modes-${tag}`);
    await b.eval(back);
    await sleep(300);
    await b.eval(back);
    await sleep(300);
  }

  // The work lists' sheet from the "+" menu: the project's list, its items and their states.
  if (want("worklists")) {
    await b.click(row("Refactor du module"));
    await b.until(`!!document.querySelector('.composer-row .icon-btn')`);
    await b.click(`document.querySelector('.composer-row .icon-btn')`);
    await b.until(`!!document.querySelector('#overlay.open .sheet .actions')`);
    await b.click(`[...document.querySelectorAll('#overlay .action-row')].find((n) => n.textContent.includes("Chantiers"))`);
    await b.until(`!!document.querySelector('#overlay.open .sheet .track-row')`);
    await sleep(300);
    await b.shot(`worklists-${tag}`);
    await b.eval(back);
    await sleep(300);
    await b.eval(back);
    await sleep(300);
  }

  // The project's scripts from the "+" menu: each with where it stands, the failed one's output
  // open under it.
  if (want("scripts")) {
    await b.click(row("Refactor du module"));
    await b.until(`!!document.querySelector('.composer-row .icon-btn')`);
    await b.click(`document.querySelector('.composer-row .icon-btn')`);
    await b.until(`!!document.querySelector('#overlay.open .sheet .actions')`);
    await b.click(`[...document.querySelectorAll('#overlay .action-row')].find((n) => n.textContent.includes("Scripts"))`);
    await b.until(`!!document.querySelector('#overlay.open .sheet .script-row')`);
    await sleep(300);
    await b.shot(`scripts-${tag}`);
    await b.click(`document.querySelector('#overlay .script-row')`);
    await b.until(`!!document.querySelector('#overlay .script-output:not(.faint)')`);
    await sleep(300);
    await b.shot(`scripts-output-${tag}`);
    await b.eval(back);
    await sleep(300);
    await b.eval(back);
    await sleep(300);
  }

  // An image a1pa had made, under its steps (`image_gen`).
  if (want("image-made")) {
    await b.click(row("Logo du site"));
    await b.until(`!!document.querySelector('.made img')`);
    await sleep(600);
    await b.shot(`image-made-${tag}`);
    await b.eval(back);
    await sleep(300);
  }
  // Images an agent showed (`show_image`), then one opened large on a tap.
  if (want("image-shown")) {
    await b.click(row("Vérifier la page d'accueil"));
    await b.until(`document.querySelectorAll('.shown img[src]').length === 4`);
    await sleep(600);
    await b.shot(`image-shown-${tag}`);
    await b.click(`document.querySelectorAll('.shown-picture')[2]`);
    await b.until(`!!document.querySelector('.viewer img[src]')`);
    await sleep(600);
    await b.shot(`image-shown-viewer-${tag}`);
    await b.click(`document.querySelector('.viewer-close')`);
    await sleep(300);
    await b.eval(back);
    await sleep(300);
  }
  // A command that failed, and one at work over the composer (`bang`, `jobs.js`).
  if (want("shell-states")) {
    await b.click(row("Publier le site"));
    await b.until(`!!document.querySelector('.thread-screen .report')`);
    await sleep(400);
    await b.shot(`shell-states-${tag}`);
    await b.eval(back);
    await sleep(300);
  }

  await b.click(row("Nettoyage des branches"));
  await b.until(`!!document.querySelector('.card.approval')`);
  if (want("approval")) await b.shot(`approval-${tag}`);
  // A command the user ran with `!`: one quiet line, its output under it.
  if (want("shell")) {
    await b.eval(`(() => { const r = [...document.querySelectorAll('.thread-screen .report')].find((n) => n.textContent.includes("git branch")); r && r.scrollIntoView({ block: "center" }); })()`);
    await sleep(300);
    await b.shot(`shell-${tag}`);
    await b.eval(`document.querySelector('.card.approval').scrollIntoView({ block: "end" })`);
    await sleep(200);
  }
  // Words typed while the card waits, past the focus guard: the main button answers by them.
  if (want("approval-typed")) {
    await sleep(1600);
    await b.eval(`document.querySelector('.field-input').focus()`);
    await b.type("Non, garde la branche main");
    await sleep(300);
    await b.shot(`approval-typed-${tag}`);
    await b.eval(`(() => { const f = document.querySelector('.field-input'); f.value = ""; f.dispatchEvent(new Event("input", { bubbles: true })); })()`);
  }
  await b.eval(back);
  await sleep(300);

  // A turn at work between two steps, before its first word: its verb and timer.
  if (want("waiting")) {
    await b.click(row("Tests de la file"));
    await b.until(`!!document.querySelector('.live .waiting')`);
    await b.shot(`waiting-${tag}`);
    await b.eval(back);
    await sleep(300);
  }

  // A turn waiting for its folder, a drive unplugged: the line under the thread names it.
  if (want("folder-wait")) {
    await b.click(row("Serveur de bulles"));
    await b.until(`!!document.querySelector('.composer .status:not([hidden])')`);
    await b.shot(`folder-wait-${tag}`);
    await b.eval(back);
    await sleep(300);
  }

  // That wait stopped: the failure card names the folder.
  if (want("folder-stopped")) {
    await b.click(row("Serveur de bulles, arrêté"));
    await b.until(`!!document.querySelector('.card.failure')`);
    await b.shot(`folder-stopped-${tag}`);
    await b.eval(back);
    await sleep(300);
  }

  // A turn cut when a1pa closed: resumed after its note, then one left cut.
  if (want("resumed")) {
    await b.click(row("Mise à jour des dépendances"));
    await b.until(`document.querySelectorAll('.quiet').length >= 3`);
    await b.shot(`resumed-${tag}`);
    await b.eval(back);
    await sleep(300);
  }

  // What is in production, from the folder sheet: the feature marked, its reminder under the
  // composer; the project in development, its reminder and the sheet without the feature's row.
  // Everything is set back as it was after.
  if (want("cutover")) {
    const folders = async () => {
      await b.click(`document.querySelector('.composer-row .icon-btn')`);
      await b.until(`!!document.querySelector('#overlay.open .sheet .actions')`);
      await b.click(`[...document.querySelectorAll('#overlay .action-row')].find((n) => n.querySelector('.picker-about'))`);
      await sleep(300);
      await b.eval(`(() => { const r = [...document.querySelectorAll('#overlay .action-row')].pop(); r.scrollIntoView({ block: "end" }); })()`);
      await sleep(200);
    };
    const tap = (words) => b.click(`[...document.querySelectorAll('#overlay .action-row')].find((n) => n.textContent.trim() === ${JSON.stringify(words)})`);
    await b.click(row("Mise à jour des dépendances"));
    await b.until(`!!document.querySelector('.composer-row .icon-btn')`);
    await folders();
    await b.shot(`cutover-folders-${tag}`);
    await tap("Feature pas encore en production");
    await b.until(`(document.querySelector('.status-text') || {}).textContent?.includes("hardcutover")`);
    await sleep(300);
    await b.shot(`cutover-feature-${tag}`);
    await folders();
    await tap("En développement");
    await sleep(300);
    await b.shot(`cutover-dev-${tag}`);
    await folders();
    await b.shot(`cutover-dev-folders-${tag}`);
    await tap("En production");
    await sleep(200);
    await folders();
    await tap("Feature pas encore en production");
    await sleep(200);
    await b.eval(back);
    await sleep(300);
  }

  // The agent's own list in its turn at work, then folded to its step at work.
  if (want("todos")) {
    await b.click(row("Tests de la file hors ligne"));
    await b.until(`!!document.querySelector('.todos-head')`);
    await sleep(300);
    await b.shot(`todos-${tag}`);
    await b.click(`document.querySelector('.todos-head')`);
    await b.until(`document.querySelectorAll('.todo').length === 1`);
    await sleep(200);
    await b.shot(`todos-folded-${tag}`);
    await b.click(`document.querySelector('.todos-head')`);
    await b.eval(back);
    await sleep(300);
  }

  // Work the agent left running: its lines over the composer, then a job's output above its line.
  if (want("jobs")) {
    await b.click(row("Mise à jour des dépendances"));
    await b.until(`document.querySelectorAll('.job-line').length >= 2`);
    await sleep(300);
    await b.shot(`jobs-${tag}`);
    await b.click(`document.querySelector('.job-line')`);
    await b.until(`!!document.querySelector('.job-output:not(.faint)')`);
    await sleep(300);
    await b.shot(`jobs-output-${tag}`);
    await b.eval(back);
    await sleep(300);
  }

  // A turn that ends while the list shows: its row's mark (an icon with its words, never a button
  // inside the row's own) until the conversation opens.
  if (want("marks")) {
    await b.click(row("Plan de migration"));
    await b.until(`document.querySelectorAll('.msg.agent .md').length >= 2`);
    await b.eval(`document.querySelector('.field-input').focus()`);
    await b.type("Et la bascule ?");
    await b.click(`document.querySelector('.main-btn')`);
    await sleep(200);
    await b.eval(back);
    await b.until(`!!${row("Plan de migration")}.querySelector('.row-mark[role="img"]')`, 8000);
    await sleep(300);
    await b.shot(`marks-${tag}`);
    // A turn that fails while the list shows, and the project folded: the failure's mark, and the
    // folded project's, the most important of what it holds.
    await b.click(row("week-end"));
    await b.until(`document.querySelectorAll('.msg.agent .md').length >= 1`);
    await b.eval(`document.querySelector('.field-input').focus()`);
    await b.type("Et s'il pleut ? #refus");
    await b.click(`document.querySelector('.main-btn')`);
    await sleep(200);
    await b.eval(back);
    await b.until(`!!${row("week-end")}.querySelector('.row-mark[role="img"]')`, 8000);
    await sleep(300);
    await b.shot(`marks-failed-${tag}`);
    await b.click(row("shop"));
    await sleep(300);
    await b.shot(`marks-project-${tag}`);
  }

  // The search, the second of the header's buttons (Usage comes first).
  await b.click(`document.querySelectorAll('.list-screen .bar .icon-btn')[1]`);
  await b.until(`!!document.querySelector('.search-screen:not([hidden]) .search-input')`);
  await b.eval(`document.querySelector('.search-input').focus()`);
  await b.type("migration");
  await b.until(`document.querySelectorAll('.row.hit').length >= 2`);
  if (want("search")) await b.shot(`search-${tag}`);
  await b.eval(back);
  await sleep(300);

  // The same phone, the PC out of reach: what it kept, and a message typed that waits.
  await mock({ nows: 1 });
  await b.go(`${BASE}/`);
  await b.until(`document.querySelectorAll('.row').length >= 5`);
  await sleep(2500);
  if (want("offline")) await b.shot(`offline-list-${tag}`);
  await b.click(row("Plan de migration"));
  await b.until(`document.querySelectorAll('.msg.agent .md').length >= 2`);
  await b.eval(`document.querySelector('.field-input').focus()`);
  await b.type("Et pour les séquences, on les recale comment après la bascule ?");
  await b.click(`document.querySelector('.main-btn')`);
  await b.until(`!!document.querySelector('.msg.pending')`);
  if (want("offline")) await b.shot(`offline-thread-${tag}`);
  await b.close();
  await sleep(500);

  // A first start: the PC out of reach, then still answering, nothing kept yet.
  await mock({ nows: 1, stall: 0 });
  b = await open(profile + "-first", OUT);
  await b.size(w, h);
  await b.go(`${BASE}/#${pairing}`);
  await sleep(3500);
  if (want("first")) await b.shot(`first-offline-${tag}`);
  await mock({ nows: 0, stall: 1 });
  await b.go(`${BASE}/`);
  await sleep(800);
  if (want("connecting")) await b.shot(`connecting-${tag}`);
  await b.close();
  await sleep(500);

  // Refused: the PC no longer knows this phone.
  await mock({ nows: 0, stall: 0, refuse: 1 });
  b = await open(profile + "-refused", OUT);
  await b.size(w, h);
  await b.go(`${BASE}/#${pairing}`);
  await b.until(`!!document.querySelector('.state-title')`);
  await sleep(600);
  if (want("refused")) await b.shot(`refused-${tag}`);
  await b.close();
  await sleep(500);

  // Never paired: what to do, in a sentence.
  await mock({ refuse: 0 });
  b = await open(profile + "-unpaired", OUT);
  await b.size(w, h);
  await b.go(`${BASE}/`);
  await b.until(`!!document.querySelector('.state-title')`);
  if (want("unpaired")) await b.shot(`unpaired-${tag}`);
  await b.close();
  await sleep(500);
}

for (const theme of ["dark", "light"]) {
  for (const size of [
    [390, 844],
    [360, 740],
  ]) {
    if (COMBO && COMBO !== `${theme}-${size[0]}`) continue;
    console.log(theme, size.join("x"));
    await run(theme, size);
  }
}
await mock({ theme: "dark", nows: 0, stall: 0, refuse: 0 });
process.exit(0);
