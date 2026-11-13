// The agent's own list of what it does in the turn at work (`todos` in the engine, its words
// and its rule copied faithfully): a discreet card under what it writes, its steps checked as
// they go (the step at work marked with the turn's asterisk), folded to the step at work by a
// tap on its head (and unfolded again), a long list showing a few steps and counting the others,
// gone once the turn ends.

import { el, icon, t } from "./ui.js";

/** The most steps an unfolded card shows (`todos::MOST`). */
const MOST = 6;

/** Folded: the step at work (else the next to do) stands for the list; kept for the page. */
let folded = false;

/** The steps a card shows, `[from, to)`, and how many follow unshown (`todos::shown`). */
export function shown(todos, open) {
  if (!open) {
    let at = todos.findIndex((s) => s.state === "doing");
    if (at < 0) at = todos.findIndex((s) => s.state === "pending");
    return at < 0 ? [0, 0, 0] : [at, at + 1, 0];
  }
  if (todos.length <= MOST) return [0, todos.length, 0];
  let first = todos.findIndex((s) => s.state !== "done");
  if (first < 0) first = todos.length;
  const start = Math.min(Math.max(first - 1, 0), todos.length - MOST);
  return [start, start + MOST, todos.length - start - MOST];
}

const ICONS = { done: "square-check", doing: "asterisk", pending: "square" };

/** A step's words as a card shows them (`Todo::words`): those the agent gave for it at work
 * while it is, else its own. */
export function words(s) {
  return s.state === "doing" && s.doing ? s.doing : s.text;
}

/** What `box` shows, to draw it again only when it changes (a tap keeps its focus). */
let drawn = "";

/** Draws `todos` into `box` (hidden without any); `redraw` draws it again after a tap. */
export function drawTodos(box, todos, redraw) {
  const sig = JSON.stringify([folded, todos || []]);
  if (sig === drawn && box.childNodes.length) return;
  drawn = sig;
  if (!todos || !todos.length) {
    box.replaceChildren();
    box.hidden = true;
    return;
  }
  const done = todos.filter((s) => s.state === "done").length;
  const head = el(
    "button.todos-head",
    {
      type: "button",
      "aria-expanded": String(!folded),
      title: t(folded ? "todos.todos_unfold" : "todos.todos_fold"),
      onclick: () => {
        folded = !folded;
        redraw();
        box.querySelector(".todos-head")?.focus();
      },
    },
    icon(folded ? "chevron-right" : "chevron-down"),
    el("span", { text: t("todos.todos_head", { done, all: todos.length }) }),
  );
  const [from, to, more] = shown(todos, !folded);
  const rows = todos.slice(from, to).map((s) => el("div.todo." + s.state, null, icon(ICONS[s.state] || "square"), el("span", { text: words(s) })));
  const tail = more > 0 ? [el("div.todo-more", { text: t("todos.todos_more", { n: more }) })] : [];
  box.replaceChildren(head, ...rows, ...tail);
  box.hidden = false;
}
