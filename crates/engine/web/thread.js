// The conversation: its messages as the engine pages them (pages of one message joined, tool
// steps folded into one quiet line), the reply being written in whole words only (stream.js, the
// engine's own rule), and at the end what needs the user: a failure on the message concerned,
// the coding agent's approval. Nothing moves under the finger (AGENTS.md §3): a new turn
// anchors at the top, the bottom is followed until the user moves up, and what loads above
// keeps the line being read in place.

import { PICTURE_LARGE, S, answer, cachedPages, loadOlder, pendingSends, pictureOf, thread } from "./state.js";
import { openPicker } from "./sheet.js";
import { render as markdown } from "./md.js";
import { clean, cutTurnLine, el, fill, freshNote, icon, iconButton, isAccount, isMemoryCall, modeLabel, modelLabel, switchWhy, t } from "./ui.js";
import { atWork, changesIn, elapsed, kept, madeIn, shownIn, verbName } from "./waiting.js";
import { sentFiles } from "./sent.js";
import { readReport, reportHasBody, reportLine, reportOpen } from "./track.js";
import { answersShown, decisionsCard } from "./decisions.js";
import { drawTodos } from "./todos.js";

const { Pace, FRAME } = self.A1paStream;

/** The reply being written is drawn again at most this often (the frame its pace counts in). */
const STREAM_EVERY = FRAME;
/** "Jump to bottom" shows this long after the user left the bottom. */
const BOTTOM_AFTER = 150;
/** Lines of an approval's action shown before "more". */
const WHAT_LINES = 8;
/** Pixels from the top at which older pages load. */
const OLDER_AT = 600;

/** The thread's entries: pages joined, steps folded, as the terminal shows them. */
export function entries(th) {
  const keys = [...th.roots.keys()].sort((a, b) => a - b);
  const out = [];
  let open = null;
  const flush = () => {
    if (!open) return;
    if (open.kind === "user") out.push({ key: "u" + open.first, type: "user", first: open.first, text: open.text, images: open.images, sent: sentOf(open.first, open.text) });
    else if (open.kind === "a1pa") out.push({ key: "a" + open.first, type: "agent", first: open.first, text: open.text });
    else out.push({ key: "o" + open.first, type: "other", kind: open.kind, first: open.first, text: open.text });
    open = null;
  };
  /** A message of the user's or of the agent's: a result may go back past it. */
  const said = (e) => e.type === "user" || e.type === "agent";
  for (const k of keys) {
    const r = th.roots.get(k);
    if (r.kind === "tool" || r.kind === "echo") {
      flush();
      // A call's later pages are the same call; its first page names it.
      const before = th.roots.get(r.i - 1);
      const call = r.kind === "tool" && !(before && before.more && before.kind === "tool");
      const result = r.kind === "echo" && !(before && before.more && before.kind === "echo");
      const last = out[out.length - 1];
      // The result of a call made before a message the user sent during it (a message that
      // answered its card), or before words the agent wrote while it ran in the background,
      // stays with that call while it waits on results: no line of results alone after the
      // message (the window's and the terminal's rule).
      if (r.kind === "echo" && last && said(last)) {
        let k = out.length - 1;
        while (k >= 0 && said(out[k])) k--;
        if (k >= 0 && out[k].type === "steps" && out[k].calls > out[k].results) {
          if (result) takeResult(out[k], r.text);
          continue;
        }
      }
      if (last && last.type === "steps") {
        if (call) {
          last.calls++;
          last.memory = last.memory && isMemoryCall(r.text);
          last.names.push(callName(r.text));
          last.captions.push(captionOf(r.text));
        }
        if (result) takeResult(last, r.text);
      } else {
        out.push({
          key: "s" + r.i,
          type: "steps",
          first: r.i,
          calls: call ? 1 : 0,
          results: result ? 1 : 0,
          memory: !call || isMemoryCall(r.text),
          names: call ? [callName(r.text)] : [],
          captions: call ? [captionOf(r.text)] : [],
          images: [],
          shown: [],
        });
      }
      continue;
    }
    const prev = th.roots.get(r.i - 1);
    if (open && open.kind === r.kind && prev && prev.more) {
      open.text += r.text;
      open.images.push(...(r.images || []));
      continue;
    }
    flush();
    let text = r.text;
    // A message of the user's shows its images; another's says it had some.
    if (r.kind !== "user" && r.images && r.images.length && !text.trim()) text = `[${t("image")}]`;
    open = { kind: r.kind, first: r.i, text, images: [...(r.images || [])] };
  }
  flush();
  return out;
}

/** What a message's files were read as, by its first message and its length: the entries are
 * made again at each redraw, the files read once. */
const SENT = new Map();
/** The bytes of a file drawn at most when it opens: the rest is counted, as in the window. */
const DRAWN = 256 * 1024;

function sentOf(first, text) {
  const key = `${first}:${text.length}`;
  if (!SENT.has(key)) {
    if (SENT.size > 400) SENT.clear();
    SENT.set(key, sentFiles(text));
  }
  return SENT.get(key);
}

/** A file's words as a code block (a fence longer than any run of backticks in them), at most
 * `DRAWN` of them, and how many lines are left out. */
function codeOf(words) {
  let shown = words;
  let more = 0;
  if (words.length > DRAWN) {
    const cut = words.lastIndexOf("\n", DRAWN);
    shown = words.slice(0, cut > 0 ? cut : DRAWN);
    more = words.slice(shown.length).split("\n").filter((l, k) => k > 0 || l).length;
  }
  let run = 2;
  for (const r of shown.match(/`+/g) || []) run = Math.max(run, r.length);
  const fence = "`".repeat(run + 1);
  return { source: `${fence}\n${shown.replace(/\r\n/g, "\n")}\n${fence}`, more };
}

/** The files that end a message, as chips above its bubble: a text file's words open under
 * them on a tap (again: they close), another file is named, one that could not be read says so. */
function sentChips(sent) {
  if (!sent) return null;
  const words = el("div.sent-words", { hidden: true });
  let shown = null;
  const chips = sent.files.map((f) => {
    const end = f.name.includes("/") ? f.name.slice(f.name.lastIndexOf("/") + 1) : f.name;
    if (f.kind !== "text") {
      const lost = f.kind === "lost";
      const label = el("span.file-name", { text: lost ? t("file_lost", { name: end }) : end });
      return el("div.file.sent" + (lost ? ".lost" : ""), { title: lost ? f.name : `${f.name}, ${f.size}` }, icon(lost ? "alert-circle" : "file-text"), label);
    }
    const chip = el("button.file.sent", { type: "button", title: f.name }, icon("file-text"), el("span.file-name", { text: end }));
    chip.onclick = () => {
      const open = shown !== f;
      shown = open ? f : null;
      if (open) {
        const { source, more } = codeOf(f.words);
        const rest = more ? el("div.took", { text: more === 1 ? t("file_more_line") : t("file_more_lines", { n: more }) }) : null;
        fill(words, el("div.md", null, markdown(source)), rest);
      }
      words.hidden = !open;
    };
    return chip;
  });
  return el("div.sent-files", null, el("div.files.sent-row", null, chips), words);
}

/** The tool by which a1pa makes an image (`image_gen::TOOL`). */
const IMAGE_TOOL = "generate_image";

/** The tool by which an agent shows the user images (`show_image::TOOL`). */
const SHOW_TOOL = "show_image";

/** A result (its first page) closing the oldest call of `steps` still waiting: the images its
 * call made or showed, kept under the steps' line. */
function takeResult(steps, text) {
  steps.results++;
  const name = steps.names[steps.results - 1];
  if (name === IMAGE_TOOL) steps.images.push(...madeIn(text));
  if (name === SHOW_TOOL) {
    const images = shownIn(text);
    if (images.length) steps.shown.push({ caption: steps.captions[steps.results - 1] || "", images });
  }
}

/** A logged call's input, or null (none, or cut short). */
function inputOf(text) {
  const at = text.search(/[\s{]/);
  if (at < 0) return null;
  try {
    return JSON.parse(text.slice(at));
  } catch {
    return null;
  }
}

/** A logged call's tool name: what comes before its input. An agent of the Agent Client Protocol
 * logs a call under its kind (`other {"tool":"mcp__a1pa__show_image",…}`): one of a1pa's image
 * tools is read by the name its input carries, past a server's prefix (`activity::act`). */
function callName(text) {
  const first = text.split(/[\s{]/, 1)[0];
  if (first === IMAGE_TOOL || first === SHOW_TOOL || !text.includes('"tool"')) return first;
  const tool = inputOf(text)?.tool;
  if (typeof tool !== "string") return first;
  const bare = tool.split(/[/:.]/).pop().split("__").pop().trim();
  return bare === IMAGE_TOOL || bare === SHOW_TOOL ? bare : first;
}

/** The line a `show_image` call says under its images (`caption`), or "" (another call, an input
 * cut short). */
function captionOf(text) {
  if (callName(text) !== SHOW_TOOL) return "";
  const caption = inputOf(text)?.caption;
  // The agent's words in the page's own line: in plain words (`words::plain`, AGENTS.md section 4).
  return typeof caption === "string" ? clean(caption.trim()) : "";
}

/** The proportions a thumbnail of a row keeps at least and at most (the window's rule). */
const ROW_RATIO = [0.5, 2.5];

/** The images each `show_image` call of a turn's steps showed, under their line: one alone large,
 * several in a row that wraps, each in the place its size gives it before it loads; the call's
 * line under them, muted. A tap opens one large among the others of its call. */
function shownGroups(groups) {
  return groups.map((g) => {
    const alone = g.images.length === 1;
    const ids = g.images.map((i) => i.id);
    const thumbs = g.images.map((image, k) => {
      const ratio = image.w && image.h ? image.w / image.h : 1;
      // Its proportions and its own width (data, not a size of the theme): the style sheet draws
      // the box from them. Set through the element's style object, which the page's policy takes.
      const shape = alone
        ? `--ratio: ${ratio};${image.w ? ` --natural: ${image.w}px;` : ""}`
        : `--ratio: ${Math.min(Math.max(ratio, ROW_RATIO[0]), ROW_RATIO[1])};`;
      const img = el("img.shown-img", { alt: "" });
      const show = () => {
        const url = pictureOf(image.id, show);
        if (url) img.src = url;
      };
      show();
      const button = el("button.shown-picture" + (alone ? ".alone" : ""), { type: "button", "aria-label": t("image_open"), style: shape }, img);
      button.onclick = () => openViewer(ids, k, button);
      return button;
    });
    return el("div.shown", null, el("div.shown-pictures", null, thumbs), g.caption ? el("div.shown-caption", { text: g.caption }) : null);
  });
}

/** Image `at` of `ids` opened large over the page: fitted to it, its neighbours a tap or an arrow
 * key away, closed by its button, a tap beside it or Escape; the focus goes back to `from`. */
function openViewer(ids, at, from) {
  const img = el("img.viewer-img", { alt: t("image") });
  const count = ids.length;
  let shownAt = at;
  const go = (to) => {
    if (to < 0 || to >= count) return;
    shownAt = to;
    const id = ids[to];
    // The thumbnail meanwhile, then the large picture once the PC made it; an image left since
    // takes neither.
    let large = false;
    const showLarge = () => {
      const url = pictureOf(id, showLarge, PICTURE_LARGE);
      if (url && shownAt === to) {
        large = true;
        img.src = url;
      }
    };
    const showSmall = () => {
      const url = pictureOf(id, showSmall);
      if (url && shownAt === to && !large) img.src = url;
    };
    img.removeAttribute("src");
    showSmall();
    showLarge();
    if (count > 1) {
      previous.disabled = to === 0;
      next.disabled = to === count - 1;
    }
  };
  const close = () => {
    document.removeEventListener("keydown", keys, true);
    viewer.remove();
    if (from && from.isConnected) from.focus();
  };
  const keys = (e) => {
    if (e.key === "Escape") close();
    else if (e.key === "ArrowLeft") go(shownAt - 1);
    else if (e.key === "ArrowRight") go(shownAt + 1);
    else return;
    e.preventDefault();
    e.stopPropagation();
  };
  const step = (by) => (e) => {
    e.stopPropagation();
    go(shownAt + by);
  };
  const previous = iconButton("chevron-left", t("image_previous"), step(-1), "viewer-step.viewer-previous");
  const next = iconButton("chevron-right", t("image_next"), step(1), "viewer-step.viewer-next");
  const shut = iconButton("x", t("image_close"), (e) => {
    e.stopPropagation();
    close();
  }, "viewer-close");
  const viewer = el("div.viewer", { role: "dialog", "aria-modal": "true", "aria-label": t("image"), tabindex: "-1", onclick: close }, img, count > 1 ? [previous, next] : null, shut);
  document.body.append(viewer);
  document.addEventListener("keydown", keys, true);
  go(at);
  // The dialog itself takes the focus: its buttons are a Tab away, none ringed for a tap.
  viewer.focus();
}

/** A message's images, as squares above its bubble: each one asked of the PC once. */
function pictures(images) {
  if (!images || !images.length) return null;
  return squares(images.map((bytes) => bytes.map((b) => b.toString(16).padStart(2, "0")).join("")));
}

/** Images by their ids in the PC's store, as squares: each one asked of the PC once. */
function squares(ids) {
  return el(
    "div.pictures",
    null,
    ids.map((hex) => {
      const img = el("img.picture", { alt: t("image") });
      const show = () => {
        const url = pictureOf(hex, show);
        if (url) img.src = url;
      };
      show();
      return img;
    }),
  );
}

export function makeThread({ onBack, onMore, onOpen }) {
  let id = null;
  const title = el("div.bar-title");
  const header = el(
    "header.bar",
    null,
    iconButton("chevron-left", t("action_back"), () => onBack()),
    title,
    iconButton("more-horizontal", t("action_more"), () => id && onMore(id)),
  );
  const older = el("div.older", { hidden: true });
  const items = el("div.items");
  const live = el("div.msg.agent.live");
  // The agent's own list of the turn at work, under what it writes.
  const todos = el("div.todos", { hidden: true });
  const tail = el("div.tail");
  const empty = el("div.empty", { hidden: true });
  const spacer = el("div.spacer", { "aria-hidden": "true" });
  const column = el("div.column", null, older, empty, items, live, todos, tail, spacer);
  const scroller = el("div.scroll", { tabindex: "-1" }, column);
  const toBottom = el("button.to-bottom", { type: "button", hidden: true, onclick: () => goBottom(true) }, icon("arrow-down"), el("span", { text: t("to_bottom") }));
  const body = el("div.thread-body", null, scroller, toBottom);

  const nodes = new Map();
  let follow = true;
  let anchored = false;
  let bottomTimer = null;
  let liveShown = { gen: -1, len: -1, wait: -1 };
  // The pace the reply being written shows at, its source's rhythm learned for the conversation,
  // and the run it paces.
  let pace = new Pace();
  let pacedGen = -1;
  let liveTimer = null;
  let waitTick = null;
  let lastLive = 0;
  let touchY = null;
  const saved = new Map();

  // Only a gesture of the user's up lets the bottom go, never a mere change of position.
  scroller.addEventListener("touchstart", (e) => (touchY = e.touches[0].clientY), { passive: true });
  scroller.addEventListener(
    "touchmove",
    (e) => {
      const y = e.touches[0].clientY;
      if (touchY !== null && y > touchY + 4) leaveBottom();
      touchY = y;
    },
    { passive: true },
  );
  scroller.addEventListener("wheel", (e) => e.deltaY < 0 && leaveBottom(), { passive: true });
  scroller.addEventListener("keydown", (e) => {
    if (["ArrowUp", "PageUp", "Home"].includes(e.key)) leaveBottom();
  });
  scroller.addEventListener("scroll", () => {
    const atBottom = scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 4;
    if (atBottom) {
      follow = true;
      showBottom(false);
    } else if (!follow) {
      showBottom(true);
    }
    if (id && scroller.scrollTop < OLDER_AT) loadOlder(id);
  });

  function leaveBottom() {
    if (!follow) return;
    follow = false;
    showBottom(true);
  }

  function showBottom(on) {
    clearTimeout(bottomTimer);
    if (!on) {
      toBottom.hidden = true;
      return;
    }
    if (!toBottom.hidden) return;
    bottomTimer = setTimeout(() => {
      if (!follow) toBottom.hidden = false;
    }, BOTTOM_AFTER);
  }

  function goBottom(smooth) {
    follow = true;
    showBottom(false);
    scroller.scrollTo({ top: scroller.scrollHeight, behavior: smooth && !matchMedia("(prefers-reduced-motion: reduce)").matches ? "smooth" : "auto" });
  }

  /** The line being read, kept in place while what is above it changes. */
  function holdReading() {
    if (follow) return null;
    const top = scroller.scrollTop;
    for (const node of items.children) {
      if (node.offsetTop + node.offsetHeight > top) return { node, at: node.offsetTop - top };
    }
    return null;
  }

  function restoreReading(held) {
    if (!held || !held.node.isConnected) return;
    scroller.scrollTop = held.node.offsetTop - held.at;
  }

  /** The spacer under a new turn: its message stays at the top while the reply is short. */
  function placeSpacer() {
    let need = 0;
    if (anchored) {
      const users = column.querySelectorAll(".msg.user");
      const a = users[users.length - 1];
      if (a) need = scroller.clientHeight - (spacer.offsetTop - a.offsetTop + 16);
    }
    spacer.style.height = Math.max(0, Math.round(need)) + "px";
  }

  function item(e) {
    const sig = e.type === "steps" ? `${e.calls}${e.memory}${e.images.length}:${e.shown.length}` : `${e.text.length}:${e.took || ""}`;
    const had = nodes.get(e.key);
    if (had && had.sig === sig) return had.node;
    let node, fresh;
    if (e.type === "user") {
      // Its images, the files that end it as chips, then its own words, if any.
      const words = e.sent ? e.sent.words : e.text.replace(/\s+$/, "");
      // The answers to the agent's questions, as a1pa made the message: in the page's words.
      const answers = words ? answersShown(words) : null;
      const bubble = answers ? el("div.bubble.md", null, markdown(answers)) : words ? el("div.bubble", { text: words }) : null;
      node = el("div.msg.user", { "data-first": e.first }, pictures(e.images), sentChips(e.sent), bubble);
    } else if (e.type === "agent") {
      // A long turn this reply ended keeps its duration under it.
      node = el("div.msg.agent", { "data-first": e.first }, el("div.md", null, markdown(e.text)), e.took ? el("div.took", { text: elapsed(e.took) }) : null);
    } else if (e.type === "steps") {
      // Steps that only opened the memory say so, steps that only made or showed images count
      // the images (a call makes one, shows one or several); others say how many calls they made.
      const shownCount = e.shown.reduce((n, g) => n + g.images.length, 0);
      const imageCalls = e.names.every((n) => n === IMAGE_TOOL || n === SHOW_TOOL);
      const onlyImages = e.calls > 0 && imageCalls && e.images.length + e.shown.length === e.calls;
      const count = onlyImages ? e.images.length + shownCount : e.calls;
      const [one, many] = e.memory ? ["steps_one", "steps_many"] : onlyImages ? ["images_one", "images_many"] : ["calls_one", "calls_many"];
      const line = el("div.quiet", { "data-first": e.first }, icon(onlyImages ? "image" : "search"), el("span", { text: count > 1 ? t(many, { n: count }) : t(one) }));
      // The images its calls made or showed, under the line, as the agent's own.
      const pictured = e.images.length || e.shown.length;
      node = pictured ? el("div.made", { "data-first": e.first }, line, e.images.length ? squares(e.images) : null, shownGroups(e.shown)) : line;
    } else if (e.kind === "work" && readReport("work", e.text)) {
      // A report or a message of another conversation: one quiet line that names who sent it,
      // its words under it (a task, a message open; a reply, an approval folded), and a way to it.
      node = report(e, readReport("work", e.text));
    } else if (e.kind === "note" && cutTurnLine(e.text)) {
      // A turn cut when a1pa closed goes on after its note, or stays cut: one quiet line, never
      // the words the model got.
      node = el("div.quiet", { "data-first": e.first }, icon("clock"), el("span", { text: cutTurnLine(e.text) }));
    } else if (e.kind === "note" && (fresh = freshNote(e.text))) {
      // The note that opens a fresh start: its head in the page's language, the brief under it.
      const n = fresh;
      const head = t("fresh_note_head", { title: n.title ? clean(n.title) : t("fresh_untitled") });
      node = el("div.msg.agent.other", { "data-first": e.first }, el("div.kind", { text: head }), el("div.md", null, markdown(n.brief)));
    } else {
      const label = { note: "note_kind", ai: "ai_kind", work: "work_kind" }[e.kind];
      node = el("div.msg.agent.other", { "data-first": e.first }, label ? el("div.kind", { text: t(label) }) : null, el("div.md", null, markdown(e.text)));
    }
    nodes.set(e.key, { node, sig });
    return node;
  }

  function report(e, r) {
    const line = el("span", { text: reportLine(r) });
    // A wake-up comes from the conversation itself: a bell, and no other conversation to open.
    const mark = r.said === "wake" ? "bell" : r.said === "shell" ? "terminal" : "message-square";
    const body = reportHasBody(r.said) && r.body.trim() ? r.body : "";
    if (!body) return el("div.quiet.report", { "data-first": e.first }, icon(mark), line);
    const words = r.said === "waits" ? el("pre.report-code", { text: body }) : el("div.md", null, markdown(body));
    const open = r.id ? el("button.link-btn", { type: "button", onclick: () => onOpen && onOpen(r.id) }, t("subchat_open")) : null;
    return el(
      "details.report",
      { "data-first": e.first, open: reportOpen(r.said) },
      el("summary.quiet", null, icon(mark), line),
      el("div.report-body", null, words, open),
    );
  }

  function name(connector) {
    const v = S.connectors.find((c) => c.config.id === connector);
    return v ? v.config.name : connector;
  }

  /** Quiet lines where the conversation changed model or account, or its agent's mode. */
  function notes(th) {
    const m = S.list.get(id);
    const out = [];
    for (const mark of (m && m.marks) || []) {
      const [at, fromConn, fromModel, toConn, toModel, why] = mark;
      let text;
      if (why === "model redirect") {
        const same = fromConn === toConn;
        const fromText = same ? modelLabel(fromModel) : t("pick_label", { model: modelLabel(fromModel), account: name(fromConn) });
        const toText = same ? modelLabel(toModel) : t("pick_label", { model: modelLabel(toModel), account: name(toConn) });
        text = t("switched", { from: fromText, to: toText, why: switchWhy(why) });
      } else {
        text = t("pick_label", { model: modelLabel(toModel), account: name(toConn) }) + (why && why !== "asked again" ? ` (${switchWhy(why)})` : "");
      }
      out.push({ key: `m${at}:${toConn}:${toModel}`, at, type: "note", text });
    }
    if (th.switched) {
      const s = th.switched;
      const dup = s.why === "model redirect" && ((m && m.marks) || []).some((mk) => mk[0] === s.at && mk[5] === s.why);
      if (!dup) {
        out.push({ key: `w${s.at}`, at: s.at, type: "note", text: t("switched", { to: name(s.to), from: name(s.from), why: switchWhy(s.why) }) });
      }
    }
    if (th.ranIn) out.push({ key: `r${th.ranIn.at}`, at: th.ranIn.at, type: "note", text: t("ran_in", { mode: modeLabel(th.ranIn.mode) }) });
    return out;
  }

  function noteNode(n) {
    const had = nodes.get(n.key);
    if (had && had.sig === n.text) return had.node;
    const node = el("div.quiet", null, icon("sparkles"), el("span", { text: n.text }));
    nodes.set(n.key, { node, sig: n.text });
    return node;
  }

  function renderItems(th) {
    const list = entries(th);
    const marks = notes(th).sort((a, b) => a.at - b.at);
    const wanted = [];
    let k = 0;
    for (const e of list) if (e.type === "agent") e.took = kept(th.roots, e.first, !th.turn, th.begans);
    for (const e of list) {
      while (k < marks.length && marks[k].at <= e.first) wanted.push(noteNode(marks[k++]));
      wanted.push(item(e));
    }
    while (k < marks.length) wanted.push(noteNode(marks[k++]));
    // In place: only what changed moves.
    let cursor = items.firstChild;
    for (const node of wanted) {
      if (node === cursor) {
        cursor = cursor.nextSibling;
      } else {
        items.insertBefore(node, cursor);
      }
    }
    while (cursor) {
      const next = cursor.nextSibling;
      cursor.remove();
      cursor = next;
    }
    const keep = new Set(wanted);
    for (const [key, v] of nodes) if (!keep.has(v.node)) nodes.delete(key);
    return list.length;
  }

  function renderLive(th, force) {
    const text = th.streaming;
    const now = performance.now();
    // At most a frame apart: the next one takes what came meanwhile (a burst may come in pieces).
    if (!force && now - lastLive < STREAM_EVERY) {
      clearTimeout(liveTimer);
      liveTimer = setTimeout(() => update(new Set(["stream:" + id])), STREAM_EVERY - (now - lastLive));
      return;
    }
    if (pacedGen !== th.streamGen) {
      pace.restart();
      pacedGen = th.streamGen;
    }
    const ready = pace.show(text || "", now);
    // What arrived is still being revealed: drawn again a frame from now, though nothing comes.
    if (pace.nextFrame(now) !== null) {
      clearTimeout(liveTimer);
      liveTimer = setTimeout(() => update(new Set(["stream:" + id])), STREAM_EVERY);
    }
    // Until the reply's first whole words, the turn's verb and timer (not while its agent waits
    // on the user: the card says so).
    const working = th.turn === "Running";
    const from = ready === 0 && working && !(th.asks && th.asks.length) ? atWork(th.began, th.roots) : null;
    const wait = from ? from.i : -1;
    const since = from ? from.at : null;
    const same = liveShown.gen === th.streamGen && liveShown.len === ready && liveShown.wait === wait && liveShown.since === since;
    // The waiting line stays as it is while its turn is the same: drawn again, its mark and its
    // light would start over at every update.
    if (same && (wait >= 0 || (!force && !(th.thinking && !text)))) return;
    lastLive = now;
    liveShown = { gen: th.streamGen, len: ready, wait, since };
    clearTimeout(waitTick);
    if (ready > 0) {
      fill(live, el("div.md", null, markdown(text.slice(0, ready))));
      live.hidden = false;
    } else if (from) {
      const timer = el("span.timer", { text: elapsed(Date.now() - from.at) });
      fill(live, el("div.quiet.waiting", null, icon("asterisk", "waiting-mark"), el("span.verb", { text: t(verbName(id, from.i)) }), timer));
      live.hidden = false;
      // The timer is drawn again only when its text changes.
      const tick = () => {
        const ms = Date.now() - from.at;
        timer.textContent = elapsed(ms);
        waitTick = setTimeout(tick, changesIn(ms) + 5);
      };
      waitTick = setTimeout(tick, changesIn(Date.now() - from.at) + 5);
    } else if (th.thinking && th.turn) {
      fill(live, el("div.quiet.thinking", null, el("span.pulse.faint"), el("span", { text: t("thinking") })));
      live.hidden = false;
    } else {
      live.replaceChildren();
      live.hidden = true;
    }
  }

  function failureCard(f) {
    const several = S.connectors.length > 1;
    const view = f.connector && S.connectors.find((c) => c.config.id === f.connector);
    const account = view && isAccount(view.config.kind);
    const pick = [t("pick_model"), () => openPicker(id)];
    const table = {
      Auth: [account ? "failure_auth_account" : "failure_auth", pick],
      Limit: ["failure_limit", several ? pick : null],
      Credit: ["failure_credit", several ? pick : null],
      Down: ["failure_down", null],
      Unknown: ["failure_unknown", null],
      Cut: ["failure_cut", null],
      Refused: ["failure_refused", pick],
      NoConnector: ["failure_no_connector", S.connectors.length ? pick : null],
      Disk: ["failure_disk", null],
      Unreadable: ["failure_unreadable", null],
      Missing: ["failure_missing", several ? pick : null],
    };
    const [text, action] = table[f.kind] || ["failure_down", null];
    const words = clean((f.text || "").trim());
    return el(
      "div.card.failure",
      { role: "alert" },
      el("div.card-head", null, icon("alert-circle", "danger"), el("span.strong", { text: t(text) })),
      words ? el("p.card-words", { text: words }) : null,
      f.kind === "NoConnector" && !S.connectors.length ? el("p.card-words", { text: t("hint_add_connector") }) : null,
      action ? el("div.card-actions", null, el("button.secondary-btn", { type: "button", onclick: action[1] }, icon("sparkles"), action[0])) : null,
    );
  }

  /** What allowing `a` for the turn covers (`approval::covers`, the same words). */
  function covers(a) {
    // Not known to a1pa (or not said, by an older host): the card claims nothing.
    const c = a.covers || "unknown";
    if (c === "unknown") return null;
    if (c.patterns) return t("approval_turn_patterns", { patterns: c.patterns.join(", ") });
    if (c === "tool") return t("approval_turn_tool", { tool: a.tool });
    const needs = { command: "approval_turn_command", edit: "approval_turn_edit", read: "approval_turn_read" };
    return t(needs[a.need] || "approval_turn_other");
  }

  function approvalCard(a, waiting, answers) {
    const titles = { command: "approval_command", edit: "approval_edit", read: "approval_read", other: "approval_other" };
    const lines = String(a.what || "").replace(/\s+$/, "").split("\n");
    const what = el("pre.what", { text: lines.slice(0, WHAT_LINES).join("\n") });
    const more =
      lines.length > WHAT_LINES
        ? el(
            "button.text-btn",
            {
              type: "button",
              onclick: (e) => {
                what.textContent = lines.join("\n");
                e.currentTarget.remove();
              },
            },
            t("more_lines", { n: lines.length - WHAT_LINES }),
          )
        : null;
    const decide = (d) => () => answer(id, a.id, d);
    return el(
      "div.card.approval",
      { role: "group", "aria-label": t(titles[a.need] || "approval_other") },
      el(
        "div.card-head",
        null,
        icon("alert-triangle", "warning"),
        el("span.strong", { text: t(titles[a.need] || "approval_other") }),
        el("span.grow"),
        el("span.card-tool", { text: [a.tool, waiting ? t("approval_more", { n: waiting }) : ""].filter(Boolean).join("   ") }),
      ),
      a.what ? what : null,
      more,
      a.why ? el("p.card-words", { text: clean(a.why) }) : null,
      // What its turn's leave would cover when a1pa knows it, then, while its call runs, that a
      // message written now answers it too, declined.
      covers(a) ? el("p.card-words.faint", { text: covers(a) }) : null,
      answers ? el("p.card-words.faint", { text: t("approval_instead") }) : null,
      el(
        "div.answers",
        null,
        el("button.primary-btn", { type: "button", onclick: decide("allow") }, t("answer_allow")),
        el("button.secondary-btn", { type: "button", onclick: decide("deny") }, t("answer_deny")),
        el("button.text-btn.wide", { type: "button", onclick: decide("allow_turn") }, t("answer_turn")),
      ),
    );
  }

  let tailSig = "";

  function renderTail(th) {
    const pending = pendingSends(id);
    const offline = !S.welcomed;
    const m = S.list.get(id);
    const auto = !!(S.config && S.config.auto_answers);
    // A passing failure with nothing to act on, while the turn waits to ask again on its own: the
    // line under the thread says what it waits for, as in the window and the terminal. A limit's
    // card keeps its action.
    const retried = !!(th.failure && th.turn && th.turn.Waiting && (th.failure.kind === "Down" || th.failure.kind === "Unknown"));
    const sig = JSON.stringify([pending.map((w) => [w.n, w.sent]), offline, th.failure, retried, th.asks.map((a) => a.id), th.asks.length, S.connectors.length, m && m.questions, m && m.auto_answers, auto]);
    if (sig === tailSig) return;
    tailSig = sig;
    const kids = [];
    for (const w of pending) {
      kids.push(
        el(
          "div.msg.user.pending",
          null,
          el("div.bubble", { text: w.args.text.replace(/\s+$/, "") }),
          offline || !w.sent ? el("div.pending-note", null, icon("clock"), el("span", { text: t("waiting_pc") })) : null,
        ),
      );
    }
    if (th.failure && !retried) kids.push(failureCard(th.failure));
    // A message declines the card shown while its call runs (one kept for background work, or
    // posed again after a restart, has none).
    const answers = th.turn === "Running";
    if (th.asks.length) kids.push(approvalCard(th.asks[0], th.asks.length - 1, answers));
    const decisions = decisionsCard(id, m, auto);
    if (decisions) kids.push(decisions);
    fill(tail, kids);
  }

  function renderEmpty(th, n) {
    const nothing = n === 0 && !th.streaming && !pendingSends(id).length;
    const loading = nothing && th.count === null && S.welcomed && !S.local.has(id);
    empty.hidden = !nothing;
    if (!nothing) return;
    if (loading) {
      fill(empty, el("p.faint", { text: t("loading") }));
    } else if (!S.connectors.length && S.config) {
      fill(empty, el("p.empty-title", { text: t("no_connector_title") }), el("p.faint", { text: t("no_connector_body") }));
    } else {
      fill(empty, el("p.empty-title", { text: t("empty_title") }), el("p.faint", { text: t("empty_body") }));
    }
  }

  function reveal(th) {
    if (th.reveal === null) return;
    const target = th.reveal;
    let node = null;
    for (const n of items.children) {
      const first = Number(n.dataset.first);
      if (!Number.isNaN(first) && first <= target) node = n;
    }
    if (!node || !th.roots.has(target)) return;
    th.reveal = null;
    follow = false;
    anchored = false;
    node.scrollIntoView({ block: "center" });
    node.classList.add("flash");
    setTimeout(() => node.classList.remove("flash"), 1600);
    showBottom(true);
  }

  function update(dirty) {
    if (!id) return;
    const th = thread(id);
    const all = dirty.has("thread:" + id) || dirty.has("screen") || dirty.has("link") || dirty.has("connectors") || dirty.has("list");
    const stream = dirty.has("stream:" + id);
    if (!all && !stream) return;
    const held = holdReading();
    if (all) {
      const m = S.list.get(id);
      title.textContent = (m && m.title) || t("untitled");
      older.hidden = !th.loadingOlder;
      if (th.loadingOlder) older.textContent = t("loading");
      const n = renderItems(th);
      renderTail(th);
      renderEmpty(th, n);
      drawTodos(todos, th.todos, () => update(new Set(["thread:" + id])));
    }
    renderLive(th, all);
    placeSpacer();
    if (follow) scroller.scrollTop = scroller.scrollHeight;
    else restoreReading(held);
    reveal(th);
  }

  return {
    header,
    body,
    bind(next) {
      if (id) saved.set(id, { top: scroller.scrollTop, follow });
      id = next;
      nodes.clear();
      items.replaceChildren();
      tail.replaceChildren();
      todos.replaceChildren();
      todos.hidden = true;
      tailSig = "";
      liveShown = { gen: -1, len: -1, wait: -1 };
      // Another conversation, maybe another source: its rhythm is learned anew, and the frame
      // asked for the one left goes.
      pace = new Pace();
      pacedGen = -1;
      clearTimeout(liveTimer);
      liveTimer = null;
      lastLive = 0;
      clearTimeout(waitTick);
      anchored = false;
      const s = saved.get(id);
      follow = !s || s.follow;
      showBottom(false);
      cachedPages(id);
      update(new Set(["thread:" + id]));
      if (s && !s.follow) {
        scroller.scrollTop = s.top;
        showBottom(true);
      }
    },
    update,
    /** A message sent here: its turn anchors at the top. */
    sent() {
      anchored = true;
      follow = true;
      showBottom(false);
    },
    /** The composer changed height: the bottom stays where it was followed. */
    resized() {
      placeSpacer();
      if (follow) scroller.scrollTop = scroller.scrollHeight;
    },
  };
}
