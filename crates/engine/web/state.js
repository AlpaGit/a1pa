// What the phone knows and how it speaks to the PC's engine: the same protocol as the terminal
// (`crates/engine/src/host`), one JSON value per line. The list as the welcome gave it, then as
// it changes; each conversation's pages, what streams, its turn, its approvals; the drafts as
// this phone last had them (the engine keeps the same, per front end); the commands sent and not
// answered yet, sent again under the same number to the next engine (a call runs once), and
// kept on the phone while no PC takes them.

import * as store from "./store.js";
import { build, debounce, setLanguage, setModels, t } from "./ui.js";
import { asideLine, failure, madeLine, preparedLine } from "./copies.js";
import { cancelSave, draft, givenBack, putBefore, saveDraftNow, saveDraftSoon, saveDrafts, takeDrafts } from "./drafts.js";
import { follow, hosted, received, trust } from "./hosted.js";

export { draft, noteTyping, saveDraftNow, typed } from "./drafts.js";

/** Messages loaded at a time. */
export const PAGE = 100;
/** The user typed this recently: what comes on its own waits (AGENTS.md §3, "Focus"). */
export const TYPING = 1500;
/** Pages kept on the phone per conversation, for reading offline. */
const KEPT_PAGES = 200;
/** Conversations whose pages stay on the phone. */
const KEPT_THREADS = 30;

/** Commands whose effect lasts: kept on the phone until a PC answers them. */
const LASTING = new Set(["create_as", "create_in", "set_snoozed", "set_settled", "set_project", "set_project_dev", "set_unreleased", "seen", "send", "send_answer", "send_now", "rename", "set_draft", "attach", "set_pick", "set_mode", "set_profile", "set_ready_agent", "trash", "restore", "goal"]);
/** The commands that send the user's message. */
const SENDS = new Set(["send", "send_answer", "send_now"]);
LASTING.add("set_subagents");
LASTING.add("continue_with_python");
LASTING.add("apply_setting");
LASTING.add("set_review");
/** Commands that belong to their moment: a new engine is not asked them again. */
const MOMENT = new Set(["open", "load", "search", "stop", "conversations", "connectors", "config", "check_accounts"]);
MOMENT.add("browser_action");
MOMENT.add("browser_state");
MOMENT.add("browser_installing");
MOMENT.add("browser_serving");
MOMENT.add("browser_profiles");
MOMENT.add("browser_import_profile");
MOMENT.add("bench");

export const S = {
  pairing: null,
  link: "idle",
  /** This phone spent the PC's code and waits for the user's click there (`"Asking"`). */
  asking: false,
  /** The PC runs another build: the page reloads to follow it. */
  other: null,
  /** The PC runs another build that the relay's host does not serve yet: said, no reload. */
  otherMissing: false,
  /** The user's signature color, `[dark, light]`, as the PC last gave it (look.js paints it first). */
  sig: rememberedSig(),
  /** The engine's welcome came on this link: commands go. */
  welcomed: false,
  /** Conversations whose turn ended while this phone showed another (`"finished"`, `"failed"`),
   * until opened (kept in memory only, as each interface keeps its own). */
  unseen: new Map(),
  /** Last branch the user chose per family (family root to branch id), kept for this run so
   * opening a family row returns to that branch instead of a sibling updated in the background. */
  chosenBranches: new Map(),
  /** The conversations at work when the link went, until the next link's catch-up. */
  away: new Set(),
  /** The run of the engine that welcomed this phone last (`Welcome.engine`). */
  engine: null,
  /** Whether the PC ever answered (else the first start shows a calm wait). */
  everLinked: false,
  config: null,
  connectors: [],
  /** The work lists, as the engine tells them (`worklists.js`). */
  worklists: [],
  /** The projects' scripts as they run, as the engine tells them (`scripts.js`). */
  scriptRuns: [],
  /** What came of "Work in a copy" in a conversation, for the line under its composer
   * (`copies.js`): `{ id, text }`. */
  copyLine: null,
  list: new Map(),
  threads: new Map(),
  drafts: new Map(),
  /** Drafts another front end saved, waiting for the user to pause. */
  drafted: new Map(),
  waiting: new Map(),
  nextN: 0,
  current: null,
  screen: "list",
  /** Conversations made on the phone that no engine knows yet. */
  local: new Set(),
  typedAt: 0,
  search: { query: "", found: null, asked: "" },
  /** The models of each connector, by its id, as the PC lists them. */
  models: {},
  /** Files being kept for a conversation's draft, by its id; the conversation where one could
   * not be, until the next files or message; a message waiting for its files ({ id, now }). */
  joining: new Map(),
  joinFailed: null,
  /** The conversation where the context of another one asked last had nothing summarized yet. */
  contextEmpty: null,
  sendWhenJoined: null,
  /** Kept files' pictures, by file id, as addresses the page shows; those asked of the engine. */
  pictures: new Map(),
  asked: new Map(),
  /** The list's projects as the PC finds and names them: `{ keys, states }` (`projects.rs`). */
  projects: { keys: {}, states: {} },
  /** This link told the projects: what is said of one may be set from here. */
  projectsKnown: false,
  /** The folders a CLI last worked in on the PC, newest first (`import::worked`): read once by the
   * engine for every front end. */
  worked: [],
  /** The list's sections opened or closed on this phone, by name (else as each starts). */
  sideOpen: {},
  // The projects whose "Show more" is open, while the page lives (`sections::SHOWN`).
  sideMore: new Set(),
};

let link = null;

export function setLink(l) {
  link = l;
}

// What changed, told to the views once per frame.
const listeners = new Set();
let dirty = new Set();
let scheduled = false;

export function onChange(fn) {
  listeners.add(fn);
}

export function changed(...what) {
  for (const w of what) dirty.add(w);
  if (scheduled) return;
  scheduled = true;
  requestAnimationFrame(() => {
    scheduled = false;
    const d = dirty;
    dirty = new Set();
    for (const fn of listeners) fn(d);
  });
}

export function thread(id) {
  let th = S.threads.get(id);
  if (!th) {
    th = {
      id,
      roots: new Map(),
      count: null,
      loadedFrom: Infinity,
      history: false,
      loadingOlder: false,
      streaming: "",
      thinking: "",
      streamGen: 0,
      turn: null,
      failure: null,
      asks: [],
      switched: null,
      ranIn: null,
      elsewhere: false,
      reveal: null,
      cached: false,
      /** When the engine began each turn this phone saw at work, in order (`began`), so a turn
       *  that ended keeps its exact duration (`waiting.kept`). In memory only. */
      begans: [],
      /** Where the context of the last call of each kind went (`EngineEvent::Context`), in
       *  memory only (`context.js`). */
      spreads: [],
      /** Its CLI's own subagents (`EngineEvent::CliAgent`), and those kept beside it once read
       *  (`cli_agents`); in memory only. */
      agents: [],
      agentsRead: false,
      /** Entries of a running subagent's thread, for its sheet (`track.js`). */
      onAgentEntry: null,
    };
    S.threads.set(id, th);
  }
  return th;
}

// Commands.

function seed() {
  return Math.max(S.nextN, Date.now() * 1000);
}

/**
 * Asks the engine: `{"n":N,"command":{name:args}}`. N grows for as long as this phone exists
 * (the engine knows a call by this phone's number and N): a command sent again after a lost
 * link runs once.
 */
export function call(name, args, onReply) {
  if (name === "set_draft" && !S.welcomed) {
    // Offline, only the latest draft of a conversation still means something.
    for (const [m, w] of S.waiting) {
      if (w.name === "set_draft" && w.args.id === args.id && !w.sent) {
        S.waiting.delete(m);
        store.del("outbox", m);
      }
    }
  }
  S.nextN = seed() + 1;
  saveN();
  const w = { n: S.nextN, name, args, command: { [name]: args }, onReply, sent: false };
  S.waiting.set(w.n, w);
  if (LASTING.has(name)) store.put("outbox", w.n, { n: w.n, command: w.command });
  transmit(w);
  if (SENDS.has(name)) changed("thread:" + args.id, "list");
  return w.n;
}

const saveN = debounce(() => store.put("kv", "nextN", S.nextN), 500);

/**
 * A call to the engine. One that went before (to an engine that may have run it, then went) says
 * when it first went, as the window and the terminal say it (`wire::Call::again`): the engine runs
 * it once (a message found by its call, a queued message named by another engine's id left alone).
 */
function transmit(w) {
  if (!S.welcomed || !link) return;
  const out = { n: w.n, command: w.command };
  // To the run it first went to, as it was: that engine runs a call once by its number, and one
  // lost on the way runs now. To another, as sent again.
  if (w.first && (w.to == null || w.to !== S.engine)) out.again = w.first;
  // Kept once it went, or failed to: the engine may have read it all the same, with its run.
  if (!w.first) w.to = S.engine;
  w.first = w.first || Date.now();
  if (link.send(JSON.stringify(out))) w.sent = true;
}

function replied(n, value) {
  const w = S.waiting.get(n);
  if (!w) return;
  S.waiting.delete(n);
  if (LASTING.has(w.name)) store.del("outbox", n);
  if (w.onReply) w.onReply(value);
  if (SENDS.has(w.name)) changed("thread:" + w.args.id, "list");
}

/** Messages this phone sent to `id` that no engine took yet: shown as waiting. */
/** Whether a line sent is a command the PC runs (`bang::line`, after its leading blank lines as
 * it is sent): one `!` then words; `!!` sends a line that starts with `!`. */
export function isCommand(text) {
  const s = String(text || "").replace(/^(?:[ \t\r]*\n)+/, "");
  return s.startsWith("!") && !s.startsWith("!!") && s.slice(1).trim() !== "";
}

export function pendingSends(id) {
  const out = [];
  for (const w of S.waiting.values()) {
    // A command the PC took runs there: its end comes as a line of the thread, not as a message.
    const ran = w.sent && isCommand(w.args.text) && !(w.args.files || []).length;
    if (SENDS.has(w.name) && w.args.id === id && !w.logged && !ran) out.push(w);
  }
  return out;
}

export function hasPending(id) {
  for (const w of S.waiting.values()) if (w.args && w.args.id === id && LASTING.has(w.name) && !w.sent) return true;
  return false;
}

// The link.

export function linkState(state) {
  // Another PC's offer that leads nowhere changes nothing: back to the pairing kept.
  if ((state === "refused" || state === "rescan") && S.pairing && S.pairing.pending) return backToKept();
  S.link = state;
  if (state !== "linked") {
    S.welcomed = false;
    S.asking = false;
  }
  // Removed on the PC (an authenticated refusal): the copies this phone kept of the
  // conversations go too. Removing a phone is how a lost one is cut off.
  if (state === "refused") forgetKept().then(() => changed("list", "link"));
  changed("link", "composer");
}

/** A new link: the phone introduces itself (with its bundle, when the relay's host served it). */
export async function linked() {
  S.welcomed = false;
  let keep = false;
  if (S.pairing && S.pairing.pending) {
    // Another PC let this phone in: the pairing changes for good, what the former one kept goes.
    await forgetKept();
    delete S.pairing.pending;
    keep = true;
    changed("list", "link");
  }
  const hello = { a1pa: 1, as: "phone", build, name: await deviceName() };
  if (hosted) hello.bundle = hosted.id;
  link.send(JSON.stringify(hello));
  if (S.pairing && S.pairing.token) {
    // READY came: this phone counts as paired, the token is spent.
    S.pairing.token = null;
    keep = true;
  }
  if (keep) store.put("kv", "pairing", S.pairing);
}

/** What this phone calls itself, for the card on the PC that asks the user ("iPhone", "Pixel 8"):
 *  the model when the browser says it, else the kind of device. */
async function deviceName() {
  const ua = navigator.userAgent || "";
  if (/iPhone/.test(ua)) return "iPhone";
  if (/iPad/.test(ua)) return "iPad";
  try {
    const data = navigator.userAgentData && (await navigator.userAgentData.getHighEntropyValues(["model"]));
    if (data && data.model) return data.model;
  } catch (_) {
    // The browser keeps it to itself: the kind of device says enough.
  }
  const android = /Android [\d.]+; ([^;)]+)[;)]/.exec(ua);
  if (android && android[1].trim() !== "K") return android[1].trim();
  if (/Android/.test(ua)) return "Android";
  return "";
}

/** How long another PC's offer has to let this phone in before the page goes back to its own. */
const PENDING_WAIT = 30000;

/** Another PC's offer is tried: if it leads nowhere in time (its PC away), back to the pairing kept. */
export function tryingOffer() {
  if (!S.pairing || !S.pairing.pending) return;
  setTimeout(() => {
    if (S.pairing && S.pairing.pending) backToKept();
  }, PENDING_WAIT);
}

/** The pairing kept, and what it kept, as if another PC's offer had never been opened. */
async function backToKept() {
  S.pairing = (await store.get("kv", "pairing")) || null;
  S.link = "idle";
  await restoreKept();
  changed("list", "link", "screen", "composer");
  if (S.pairing && link) link.restart();
}

/** One line from the PC. */
export function line(text) {
  let v;
  try {
    v = JSON.parse(text);
  } catch (_) {
    return;
  }
  if (v === "Beat") return;
  if (v === "Asking") {
    if (!S.asking) {
      S.asking = true;
      changed("screen", "link");
    }
    return;
  }
  if (v === "HandingOver") return link && link.handingOver();
  if (v === "CaughtUp") return caughtUp();
  if (!v || typeof v !== "object") return;
  const [kind] = Object.keys(v);
  const body = v[kind];
  switch (kind) {
    case "Phone":
      return routesKnown(body);
    case "OtherBuild":
      return otherBuild(body.build, body.bundle);
    case "App":
      return received(body);
    case "Welcome":
      return welcome(body.config, body.engine);
    case "List":
      return listed(body);
    case "Metas":
      return metas(body.set || [], body.gone || []);
    case "Config":
      return configured(body);
    case "Event":
      return event(body);
    case "Reply":
      return replied(body.n, body.value);
    case "Failed":
      return replied(body.n, null);
    default:
  }
}

function routesKnown({ lan, relay, models, bundle, sig }) {
  if (sig) signature(sig);
  // The PC's app is another bundle of the same build: the worker takes it now, quietly, and the
  // next start opens it (this page speaks with the PC all the same).
  if (hosted && bundle && bundle !== hosted.id) trust(bundle);
  if (models) {
    S.models = models;
    setModels(models);
    saveSnapshot();
  }
  if (!S.pairing) return;
  S.pairing.lan = Array.isArray(lan) ? lan : S.pairing.lan;
  if (relay && relay.r && relay.s) {
    S.pairing.relay = { r: relay.r, s: relay.s };
    S.pairing.relayOn = true;
  } else if (relay === null) {
    S.pairing.relayOn = false;
  }
  store.put("kv", "pairing", S.pairing);
}

function otherBuild(theirs, bundle) {
  S.other = theirs;
  S.otherMissing = false;
  if (link) link.stop();
  changed("link", "screen");
  let reloaded = null;
  try {
    reloaded = sessionStorage.getItem("a1pa.reloaded-for");
  } catch (_) {}
  // Once per build the PC runs: a page that still comes back old does not loop.
  const mark = bundle || theirs;
  if (reloaded === mark) return;
  try {
    sessionStorage.setItem("a1pa.reloaded-for", mark);
  } catch (_) {}
  if (!hosted || !bundle) {
    setTimeout(() => location.reload(), 1200);
    return;
  }
  // Served by the relay's host: the PC's bundle, checked by the worker, then opened.
  follow(bundle).then((moving) => {
    if (moving) return;
    // Neither handed over nor on the relay: said, and a reload tries again.
    try {
      sessionStorage.removeItem("a1pa.reloaded-for");
    } catch (_) {}
    S.otherMissing = true;
    changed("link", "screen");
  });
}

function welcome(config, engine) {
  // The same run of the engine as before: its catch-up says which turn ended while the link was
  // down. Another run cut them, and resumes them or says so: nothing to mark.
  const sameRun = S.engine != null && S.engine === (engine || null);
  if (!sameRun) S.away.clear();
  S.engine = engine || null;
  S.welcomed = true;
  // The projects as this link tells them come right after: until then, none is offered to set.
  S.projectsKnown = false;
  S.asking = false;
  S.everLinked = true;
  // What the former engine streamed is void; its events follow. What was at work waits for the
  // catch-up that ends them ("CaughtUp"), with that of a link lost before its own came.
  for (const [id, th] of S.threads) {
    if (th.turn && sameRun) S.away.add(id);
    th.streaming = "";
    th.thinking = "";
    th.turn = null;
    th.failure = null;
    th.asks = [];
    th.elsewhere = false;
    // The former engine's held processes went with it; the catch-up tells what runs.
    th.jobs = [];
    th.todos = [];
    // So did its word on the subagents at work: the catch-up tells those that still run, the
    // next opening reads those that ended meanwhile.
    th.agents = th.agents.filter((a) => a.ended != null);
    th.agentsRead = false;
  }
  configured(config);
  // The drafts as this phone had them, for an engine that may be new; then what waited.
  for (const [id, d] of S.drafts) {
    if (d.known && !S.local.has(id)) call("seen", { id, base: d.base });
  }
  const again = [...S.waiting.values()].sort((a, b) => a.n - b.n);
  for (const w of again) {
    // What belongs to its moment means something only to the run it first went to.
    if (MOMENT.has(w.name) && !(w.first && w.to != null && w.to === S.engine)) {
      S.waiting.delete(w.n);
      if (w.onReply) w.onReply(null);
      continue;
    }
    w.sent = false;
    transmit(w);
  }
  if (S.current && !S.local.has(S.current)) openOnEngine(S.current);
  if (S.screen === "search" && S.search.query) askSearch(S.search.query);
  changed("link", "list", "composer", "screen", "thread:" + S.current);
}

function configured(config) {
  if (!config) return;
  S.config = config;
  look();
  saveSnapshot();
  changed("config", "composer", "list", "screen");
}

/** Theme and language as the settings say, remembered for an offline start. */
export function look() {
  // Before any settings are known, the look remembered stays (look.js).
  if (S.config) {
    const theme = S.config.theme || "dark";
    const language = S.config.language || "system";
    document.documentElement.dataset.theme = theme;
    setLanguage(language);
    store.rememberLook({ theme, language, sig: S.sig });
  }
  const css = getComputedStyle(document.documentElement);
  document.documentElement.classList.toggle("no-sig", css.getPropertyValue("--signature").trim() === "transparent");
  const meta = document.querySelector('meta[name="theme-color"]');
  const bg = css.getPropertyValue("--bg-app").trim();
  if (meta && bg) meta.setAttribute("content", bg);
}

// Declarations, not constants: `S` reads the remembered color as the module starts.
function isSig(sig) {
  return Array.isArray(sig) && sig.length === 2 && sig.every((c) => /^(#[0-9a-f]{6}|transparent)$/.test(c));
}

function rememberedSig() {
  try {
    const kept = JSON.parse(localStorage.getItem("a1pa.look") || "null");
    return kept && isSig(kept.sig) ? kept.sig : null;
  } catch (_) {
    return null;
  }
}

/** The user's signature color, `[dark, light]` (`#rrggbb` or `transparent`), over the default one. */
function signature(sig) {
  if (!isSig(sig)) return;
  S.sig = sig;
  const root = document.documentElement.style;
  root.setProperty("--sig-dark", sig[0]);
  root.setProperty("--sig-light", sig[1]);
  // The signed text (the model panel's level, the slider's fill): the text's color for none.
  root.setProperty("--sig-dark-text", sig[0] === "transparent" ? "var(--text)" : sig[0]);
  root.setProperty("--sig-light-text", sig[1] === "transparent" ? "var(--text)" : sig[1]);
  look();
}

function unlisted([meta, ids]) {
  const m = { ...meta };
  // An entry is its text, or [text, files] with files, or [text, files, call] while a client's
  // call that sent it may be asked again: the text first in each.
  m.queue = (meta.queue || []).map((q, k) => ({ id: ids && ids[k] !== undefined ? ids[k] : -1 - k, text: Array.isArray(q) ? q[0] : q }));
  return m;
}

/** Topmost existing ancestor of `id` through its branch chain, bounded against a cycle. */
export function familyRoot(id) {
  let at = S.list.get(id);
  if (!at) return null;
  for (let k = 0; k < S.list.size; k++) {
    const p = at.parent && S.list.get(at.parent.id);
    if (!p) break;
    at = p;
  }
  return at.id;
}

/** Remembers `id` as the active branch of its family for this run. */
export function rememberBranch(id) {
  const root = familyRoot(id);
  if (root) S.chosenBranches.set(root, id);
}

/** A command's returned metadata uses the disk shape, as list events do before normalization. */
export function acceptMeta(meta) {
  const ids = S.list.get(meta.id)?.queue?.map((queued) => queued.id);
  const normalized = unlisted([meta, ids]);
  S.list.set(normalized.id, normalized);
  S.local.delete(normalized.id);
  if (S.current) rememberBranch(S.current);
  saveSnapshot();
  changed("list", "composer");
}

function listed(all) {
  const next = new Map();
  for (const l of all) {
    const m = unlisted(l);
    next.set(m.id, m);
  }
  // Conversations made here that the engine does not list yet stay.
  for (const id of S.local) if (S.list.has(id)) next.set(id, S.list.get(id));
  for (const [id, m] of S.list) if (!next.has(id) && hasPending(id)) next.set(id, m);
  S.list = next;
  if (S.current) rememberBranch(S.current);
  saveSnapshot();
  changed("list", "composer", "screen");
}

function metas(set, gone) {
  for (const l of set) {
    const m = unlisted(l);
    S.list.set(m.id, m);
    S.local.delete(m.id);
  }
  for (const id of gone) S.list.delete(id);
  if (S.current) rememberBranch(S.current);
  saveSnapshot();
  changed("list", "composer", ...set.map((l) => "thread:" + l[0].id));
}

function event(ev) {
  const [kind] = Object.keys(ev);
  const e = ev[kind];
  switch (kind) {
    case "Projects":
      S.projects = { keys: e.keys || {}, states: e.states || {} };
      S.projectsKnown = true;
      changed("list", "composer");
      return;
    case "Worked":
      S.worked = Array.isArray(e) ? e : [];
      return;
    case "CopyAside": {
      // A copy's work nobody asked for (Undo, the start): said in the line of the conversation
      // shown among those in the copy, else of the first while the line says nothing (one line
      // kept: another conversation's copy never takes its place).
      const ids = e.ids || [];
      const id = ids.includes(S.current) ? S.current : S.copyLine ? null : ids[0];
      if (id) {
        S.copyLine = { id, text: asideLine(e.aside) };
        changed("composer");
      }
      return;
    }
    case "Conversations": {
      const next = new Map();
      for (const meta of e) next.set(meta.id, unlisted([meta, (S.list.get(meta.id) || {}).queue?.map((q) => q.id)]));
      S.list = next;
      if (S.current) rememberBranch(S.current);
      changed("list");
      return;
    }
    case "Opened":
      return opened(e.id, e.count);
    case "Unopened": {
      const th = thread(e.id);
      th.loadingOlder = false;
      return changed("thread:" + e.id);
    }
    case "Messages": {
      const th = thread(e.id);
      th.loadingOlder = false;
      for (const r of e.roots) th.roots.set(r.i, r);
      th.loadedFrom = Math.min(th.loadedFrom, e.from);
      th.history = true;
      keepPages(e.id);
      return changed("thread:" + e.id);
    }
    case "Logged": {
      const th = thread(e.id);
      const replies = e.roots.some((r) => r.kind !== "user");
      for (const r of e.roots) {
        th.count = Math.max(th.count || 0, r.i + 1);
        if (th.history || th.roots.size) th.roots.set(r.i, r);
        if (r.kind === "user") markLogged(e.id, r.text);
      }
      if (th.loadedFrom === Infinity && e.roots.length) th.loadedFrom = e.roots[0].i;
      if (replies) clearStream(th);
      keepPages(e.id);
      return changed("thread:" + e.id, "list");
    }
    case "Delta": {
      const th = thread(e.id);
      if (e.thought) th.thinking += e.text;
      else th.streaming += e.text;
      return changed("stream:" + e.id);
    }
    case "Restream":
      clearStream(thread(e.id));
      return changed("stream:" + e.id);
    case "Turn": {
      const th = thread(e.id);
      const idle = e.state === "Idle";
      if (idle) {
        clearStream(th);
        th.asks = [];
        // The agent's list is the turn's.
        th.todos = [];
      }
      if (e.state === "Running") th.failure = null;
      if (e.state && e.state.Waiting && !e.state.Waiting.in_call) th.asks = [];
      // A turn at work that ends where the phone did not look: marked in the list.
      if (idle && th.turn) endedUnseen(e.id, !!th.failure);
      th.turn = idle ? null : e.state;
      // When the turn began; an idle turn that says none ended keeps the last one's.
      if (e.began) {
        th.began = e.began;
        // Each turn seen at work, once: its duration stays exact when the next one begins.
        const last = th.begans[th.begans.length - 1];
        if (!last || last.at !== e.began.at || last.opener !== e.began.opener) th.begans.push(e.began);
      }
      return changed("thread:" + e.id, "composer", "list");
    }
    case "Failure": {
      const th = thread(e.id);
      const locked = e.failure.kind === "Disk" && e.failure.text === "another a1pa process has this conversation open";
      if (locked) {
        th.elsewhere = true;
        th.failure = null;
      } else {
        th.failure = e.failure;
        // Said after its turn ended unseen: the mark becomes a failure's.
        if (S.unseen.has(e.id)) S.unseen.set(e.id, "failed");
      }
      return changed("thread:" + e.id, "list");
    }
    case "Draft":
      return givenBack(e.id, e.text);
    case "Drafted": {
      const m = S.list.get(e.id);
      if (m) m.draft = e.text;
      S.drafted.set(e.id, e.text);
      return takeDrafts();
    }
    case "Switched": {
      const th = thread(e.id);
      th.switched = { at: th.count || 0, from: e.from, to: e.to, why: e.why };
      return changed("thread:" + e.id);
    }
    case "Connectors":
      S.connectors = e;
      saveSnapshot();
      return changed("connectors", "composer");
    case "Approval": {
      const th = thread(e.id);
      if (!th.asks.some((a) => a.id === e.approval.id)) {
        // When it came: shown a moment, a message sent answers it (`answersByMessage`), and the
        // main button says so then.
        th.asks.push({ ...e.approval, came: Date.now() });
        setTimeout(() => changed("composer"), TYPING + 50);
      }
      return changed("thread:" + e.id, "composer", "list");
    }
    case "Approved": {
      const th = thread(e.id);
      th.asks = th.asks.filter((a) => a.id !== e.approval);
      return changed("thread:" + e.id, "composer", "list");
    }
    case "Jobs": {
      const th = thread(e.id);
      th.jobs = e.jobs;
      if (th.onAgentRow) th.onAgentRow();
      return changed("thread:" + e.id, "composer");
    }
    case "CliAgent": {
      const th = thread(e.id);
      const k = th.agents.findIndex((a) => a.call === e.agent.call);
      if (k >= 0) th.agents[k] = e.agent;
      else th.agents.push(e.agent);
      if (th.onAgentRow) th.onAgentRow();
      return changed("thread:" + e.id, "composer");
    }
    case "CliAgentEntry": {
      const th = thread(e.id);
      if (th.onAgentEntry) th.onAgentEntry(e.call, e.n, e.entry);
      return;
    }
    case "Todos":
      thread(e.id).todos = e.todos;
      return changed("thread:" + e.id);
    case "Worklists":
      S.worklists = e;
      return changed("worklists");
    case "Scripts":
      S.scriptRuns = Array.isArray(e) ? e : [];
      return changed("scripts");
    case "RanIn": {
      const th = thread(e.id);
      th.ranIn = { at: th.count || 0, mode: e.mode };
      return changed("thread:" + e.id);
    }
    case "Context": {
      const th = thread(e.id);
      th.spreads = th.spreads.filter((s) => s.call !== e.spread.call).concat([e.spread]);
      return changed("context:" + e.id);
    }
    // A banked reset spent, or not: the app says it in a toast (usage.js).
    case "ResetSpent":
      S.resetSaid = e;
      return changed("reset");
    default:
  }
}

function clearStream(th) {
  th.streaming = "";
  th.thinking = "";
  th.streamGen++;
}

/** A message the engine logged: the waiting copy of it goes. */
function markLogged(id, text) {
  for (const w of S.waiting.values()) {
    if (SENDS.has(w.name) && w.args.id === id && w.args.text === text && !w.logged) {
      w.logged = true;
      return;
    }
  }
}

// Opening a conversation and its pages.

export function openOnEngine(id) {
  call("open", { id }, (base) => {
    if (typeof base !== "string") return;
    const d = draft(id);
    d.base = base;
    d.known = true;
    if (!d.field.trim()) {
      d.field = base;
      changed("composer");
    } else if (d.field !== base) {
      saveDraftNow(id);
    }
    saveDrafts();
  });
}

function opened(id, count) {
  const th = thread(id);
  th.elsewhere = false;
  // Its subagents kept beside it, once (those told since keep their place).
  if (!th.agentsRead && id === S.current) {
    th.agentsRead = true;
    call("cli_agents", { id }, (rows) => {
      if (!Array.isArray(rows)) return;
      for (const r of rows) if (!th.agents.some((a) => a.call === r.call)) th.agents.push(r);
      changed("thread:" + id, "composer");
    });
  }
  const known = Math.max(th.count || 0, th.roots.size ? Math.max(...th.roots.keys()) + 1 : 0);
  th.count = Math.max(count, th.count || 0);
  if (id !== S.current) return changed("thread:" + id);
  const reveal = th.reveal;
  if (reveal !== null && reveal < th.loadedFrom) {
    // A message far back: the pages from a little before it to the end.
    th.roots.clear();
    const from = Math.max(0, Math.min(reveal - 20, count - PAGE), count - 2000);
    th.loadedFrom = from;
    th.history = true;
    if (count > 0) call("load", { id, from, to: count });
  } else if (!th.history || count - known > PAGE) {
    th.roots.clear();
    const from = Math.max(0, count - PAGE);
    th.loadedFrom = from;
    th.history = true;
    if (count > 0) call("load", { id, from, to: count });
  } else if (count > known) {
    call("load", { id, from: known, to: count });
  }
  changed("thread:" + id);
}

/** The pages before the first one shown. */
export function loadOlder(id) {
  const th = thread(id);
  if (th.loadingOlder || !(th.loadedFrom > 0) || th.loadedFrom === Infinity || !S.welcomed) return;
  th.loadingOlder = true;
  const to = th.loadedFrom;
  const from = Math.max(0, to - PAGE);
  call("load", { id, from, to });
  changed("thread:" + id);
}

const savePagesSoon = new Map();

function keepPages(id) {
  let run = savePagesSoon.get(id);
  if (!run) {
    run = debounce(() => {
      const th = S.threads.get(id);
      if (!th || !th.roots.size) return;
      const keys = [...th.roots.keys()].sort((a, b) => a - b);
      const last = keys.slice(-KEPT_PAGES);
      store.put("pages", id, {
        roots: last.map((k) => th.roots.get(k)),
        count: th.count,
        from: last[0],
        at: Date.now(),
      });
      prunePages();
    }, 1500);
    savePagesSoon.set(id, run);
  }
  run();
}

const prunePages = debounce(async () => {
  const all = await store.entries("pages");
  if (all.length <= KEPT_THREADS) return;
  all.sort((a, b) => (b[1].at || 0) - (a[1].at || 0));
  for (const [id] of all.slice(KEPT_THREADS)) store.del("pages", id);
}, 5000);

/** The pages kept on the phone, shown before the engine answers (or while it can't). */
export async function cachedPages(id) {
  const th = thread(id);
  if (th.roots.size || th.cached) return;
  th.cached = true;
  const kept = await store.get("pages", id);
  if (!kept || th.roots.size) return;
  for (const r of kept.roots) th.roots.set(r.i, r);
  th.count = Math.max(th.count || 0, kept.count || 0);
  th.loadedFrom = kept.from;
  th.history = true;
  changed("thread:" + id);
}

// What the user does.

/** A new conversation, on the phone only until something is written in it; tied to `folders`
 * (a project's) when given. */
export function newConversation(folders) {
  const id = newId();
  const now = Date.now();
  const pick = defaultPick();
  const meta = { id, title: "", created: now, updated: now, queue: [] };
  if (pick) meta.pick = pick;
  if (folders && folders.length) meta.folders = folders;
  S.list.set(id, meta);
  S.local.add(id);
  // Nothing in it yet: what is logged in it shows as it comes.
  const th = thread(id);
  th.history = true;
  th.count = 0;
  th.loadedFrom = 0;
  return id;
}

/** The engine makes it, under the id the phone showed it with. */
export function ensureCreated(id) {
  if (!S.local.has(id)) return;
  S.local.delete(id);
  const m = S.list.get(id);
  if (m && m.folders && m.folders.length) call("create_in", { id, folders: m.folders });
  else call("create_as", { id });
  if (m && m.pick && m.pickedHere) call("set_pick", { id, pick: m.pick });
  // A mode picked before the PC knew it (Plan from the "+" sheet): the agent works in it.
  if (m && m.mode) call("set_mode", { id, mode: m.mode });
  // A profile picked before the PC knew it: the first turn runs in it.
  if (m && m.profile) call("set_profile", { id, profile: m.profile[1] });
  // Its feature marked not yet in production before the PC knew it: its first turn follows.
  if (m && m.unreleased) call("set_unreleased", { id, on: true });
}

/** A conversation made here and left empty: forgotten. */
export function forgetIfEmpty(id) {
  if (!S.local.has(id)) return;
  const d = S.drafts.get(id);
  if (d && d.field.trim()) return;
  S.local.delete(id);
  S.list.delete(id);
  S.drafts.delete(id);
  store.del("drafts", id);
  changed("list");
}

/** A message: sent, or queued by the engine while a turn works; `now`: to the turn at work;
 *  `decided`: the cards it answers, decided when a send held back for its files was asked. */
export function send(id, text, now, decided) {
  const files = filesOf(id);
  const adding = S.joining.get(id) || 0;
  if (!text.trim() && !files.length && !adding) return;
  // Files still being added: it waits for them, the text in the field, and goes with them.
  if (adding) {
    // The cards it answers are decided now, as the button was pressed.
    S.sendWhenJoined = { id, now, cards: armedCards(S.threads.get(id)) };
    changed("composer");
    return;
  }
  if (S.joinFailed === id) S.joinFailed = null;
  // What the line said of a copy is done with once a message goes, as in the other interfaces.
  if (S.copyLine && S.copyLine.id === id) S.copyLine = null;
  ensureCreated(id);
  const d = draft(id);
  d.field = "";
  cancelSave(id);
  saveDrafts();
  // The draft's files go with it, and leave it (the engine takes them out of its own copy too).
  const m0 = S.list.get(id);
  if (m0) m0.files = [];
  // A card that takes the message is named, the message its answer; one that takes no message
  // yet stays, the message waiting behind it in the queue.
  const th = S.threads.get(id);
  const cards = decided || armedCards(th);
  const beside = !!th && th.asks.length > 0;
  const done = () => {
    d.base = "";
    saveDrafts();
  };
  if (cards.length) call("send_answer", { id, text, files, cards }, done);
  else call(beside || !now ? "send" : "send_now", { id, text, files }, done);
  const m = S.list.get(id);
  if (m) m.updated = Date.now();
}

export function sendQueued(id, q) {
  call("send_queued", { id, q });
}

/** A queued message back in the field (before what it holds). */
export function unqueue(id, q) {
  call("unqueue", { id, q }, (out) => {
    if (!out || typeof out.text !== "string") return;
    const text = out.text;
    // Its files come back before the draft's.
    if (out.files && out.files.length) {
      const known = new Set(filesOf(id).map((f) => f[0]));
      attachFiles(id, [...out.files.filter((f) => !known.has(f[0])), ...filesOf(id)]);
    }
    const d = draft(id);
    d.field = putBefore(text, d.field);
    saveDrafts();
    saveDraftSoon(id);
    changed("composer");
  });
}

export function stop(id) {
  call("stop", { id });
}

/** The files joined to a conversation's draft, as `[id, name]`. */
export function filesOf(id) {
  const m = S.list.get(id);
  return (m && m.files) || [];
}

/** The files joined to the draft from now on: shown at once, kept by the engine. */
export function attachFiles(id, files) {
  ensureCreated(id);
  const m = S.list.get(id);
  if (m) m.files = files;
  call("attach", { id, files });
  changed("composer");
}

/** File `fileId` out of the draft: shown at once, told to the engine. */
export function removeFile(id, fileId) {
  const m = S.list.get(id);
  if (m) m.files = filesOf(id).filter((f) => f[0] !== fileId);
  call("remove_file", { id, file: fileId });
  changed("composer");
}

/** Files joined on this phone (picked, pasted): each read, kept by the engine, then listed. */
export function joinFiles(id, list) {
  if (list.length) S.joinFailed = null;
  for (const file of list) {
    S.joining.set(id, (S.joining.get(id) || 0) + 1);
    changed("composer");
    file
      .arrayBuffer()
      .then((buf) => {
        const name = file.name || "image." + ((file.type || "image/png").split("/")[1] || "png");
        call("put_file", { name, data: toBase64(new Uint8Array(buf)) }, (a) => {
          if (Array.isArray(a) && !filesOf(id).some((f) => f[0] === a[0])) {
            // Its picture is at hand: shown without asking the engine for it.
            S.pictures.set(a[0], URL.createObjectURL(file));
            // Added to the engine's list, never in place of it: another front end may add some
            // at once.
            const m = S.list.get(id);
            if (m) m.files = [...filesOf(id), a];
            call("add_files", { id, files: [a] });
          } else if (!Array.isArray(a)) S.joinFailed = id;
          joined(id);
        });
      })
      .catch(() => {
        // Unreadable on the phone (moved, no longer allowed): said under the composer.
        S.joinFailed = id;
        joined(id);
      });
  }
}

/** One file of conversation `id` kept, or not: the last one sends a message that waited. */
function joined(id) {
  const left = Math.max(0, (S.joining.get(id) || 1) - 1);
  S.joining.set(id, left);
  const held = S.sendWhenJoined;
  if (!left && held && held.id === id) {
    S.sendWhenJoined = null;
    // A context it waited for that had nothing: the message stays in the field, the line says
    // why, and the user sends it as it is or not.
    if (S.contextEmpty !== id) send(id, draft(id).field, held.now, held.cards);
  }
  changed("composer");
}

/** The longest side of a picture asked of the PC: twice what the page draws, for a sharp screen. */
const PICTURE_SIDE = 480;

/** The longest side of an image opened large: the most the PC makes (`Engine::picture`). */
export const PICTURE_LARGE = 1024;

/** A kept file's picture, as an address the page can show; asked of the engine once for each
 * side (`side`: its longest side, a thumbnail's by default). */
export function pictureOf(fileId, onReady, side = PICTURE_SIDE) {
  const key = side === PICTURE_SIDE ? fileId : `${fileId}@${side}`;
  const known = S.pictures.get(key);
  if (known) return known;
  const waiting = S.asked.get(key);
  if (waiting) {
    waiting.push(onReady);
    return null;
  }
  S.asked.set(key, [onReady]);
  // Small, made by the PC: a thumbnail never brings the whole original across the relay.
  call("picture", { id: fileId, side }, (data) => {
    const told = S.asked.get(key) || [];
    // Not had (a link that dropped): asked again the next time it shows.
    S.asked.delete(key);
    if (typeof data !== "string") return;
    S.pictures.set(key, URL.createObjectURL(new Blob([fromBase64(data)])));
    for (const f of told) f();
  });
  return null;
}

function toBase64(bytes) {
  let s = "";
  for (let k = 0; k < bytes.length; k += 0x8000) s += String.fromCharCode.apply(null, bytes.subarray(k, k + 0x8000));
  return btoa(s);
}

export function fromBase64(text) {
  const s = atob(text);
  const out = new Uint8Array(s.length);
  for (let k = 0; k < s.length; k++) out[k] = s.charCodeAt(k);
  return out;
}

export function answer(id, approval, decision) {
  const th = thread(id);
  th.asks = th.asks.filter((a) => a.id !== approval);
  call("answer", { id, approval, decision });
  changed("thread:" + id, "composer");
}

export function setPick(id, pick) {
  const m = S.list.get(id);
  if (m) {
    m.pick = pick;
    m.pickedHere = true;
  }
  // A conversation the PC does not have yet: its pick waits, the model chosen is told now.
  if (!S.local.has(id)) call("set_pick", { id, pick });
  else modelsTouched(pick.connector);
  changed("composer", "thread:" + id);
}

/** The folders conversation `id` works in from now on: shown at once, kept by the engine. */
export function setFolders(id, folders) {
  const m = S.list.get(id);
  if (m) m.folders = folders;
  if (!S.local.has(id)) call("set_folders", { id, folders });
  changed("composer", "list");
}

/** Unties `folder` from conversation `id` at once (the folder itself is left as it is). */
export function removeFolder(id, folder) {
  const m = S.list.get(id);
  if (m && m.folders) m.folders = m.folders.filter((f) => f !== folder);
  if (!S.local.has(id)) call("remove_folder", { id, folder });
  changed("composer", "list");
}

/**
 * Undo of a folder untied or replaced: `gone` back at its place in `before`, in the list as it is
 * now (what was added meanwhile stays); `by`, the folder that took its place, out while it is
 * still the first.
 */
export function putFolderBack(id, before, gone, by) {
  const m = S.list.get(id);
  let now = [...((m && m.folders) || [])];
  if (by && now[0] === by && !before.includes(by)) now = now.slice(1);
  if (!now.includes(gone)) {
    const at = Math.min(Math.max(before.indexOf(gone), 0), now.length);
    now.splice(at, 0, gone);
  }
  setFolders(id, now);
}

/**
 * Conversation `from`'s memory, its key points or its whole view (`shape`), read by the PC and
 * joined to conversation `id`'s draft as a text file; nothing summarized there yet is said under
 * the composer.
 */
export function joinContext(id, from, shape) {
  ensureCreated(id);
  S.contextEmpty = null;
  S.joining.set(id, (S.joining.get(id) || 0) + 1);
  changed("composer");
  call("context", { from, shape }, (taken) => {
    if (!taken || !taken.name) {
      S.contextEmpty = id;
      joined(id);
      return;
    }
    const data = toBase64(new TextEncoder().encode(taken.text));
    call("put_file", { name: taken.name, data }, (a) => {
      if (Array.isArray(a) && !filesOf(id).some((f) => f[0] === a[0])) {
        const m = S.list.get(id);
        if (m) m.files = [...filesOf(id), a];
        call("add_files", { id, files: [a] });
      } else if (!Array.isArray(a)) S.joinFailed = id;
      joined(id);
    });
  });
}

/**
 * A file of conversation `id`'s folders picked under the `@` (`plus::files`), its `lines` when a
 * range names them: told to the PC, which notes it and, when `join`, reads and keeps it for the
 * draft as a text file named by its path (a send waits for it).
 */
export function joinPicked(id, path, lines, join) {
  ensureCreated(id);
  if (!join) {
    call("file_picked", { id, path, lines, join });
    return;
  }
  S.joinFailed = null;
  S.joining.set(id, (S.joining.get(id) || 0) + 1);
  changed("composer");
  call("file_picked", { id, path, lines, join }, (a) => {
    if (Array.isArray(a) && !filesOf(id).some((f) => f[0] === a[0])) {
      const m = S.list.get(id);
      if (m) m.files = [...filesOf(id), a];
      call("add_files", { id, files: [a] });
    } else if (!Array.isArray(a)) S.joinFailed = id;
    joined(id);
  });
}

/** Conversation `id` works in a copy of its repository from now on, made on the PC as `from`
 * says (`copies::CopyFrom`); the line under its composer says what came of it. */
export function workInCopy(id, from) {
  ensureCreated(id);
  S.copyLine = { id, text: t("copies.making") };
  changed("composer");
  call("work_in_copy", { id, from }, (r) => {
    S.copyLine = { id, text: r && r.Ok ? madeLine(r.Ok) : failure(r && r.Err) };
    changed("composer");
  });
}

/** The setup conversation `id`'s copy held for the user's word runs now ("Prepare"). */
export function prepareCopy(id) {
  S.copyLine = { id, text: t("copies.preparing") };
  changed("composer");
  call("prepare_copy", { id }, (r) => {
    S.copyLine = { id, text: preparedLine(r) };
    changed("composer");
  });
}

export function setMode(id, mode) {
  const m = S.list.get(id);
  if (m?.python_only) return;
  const was = (m && m.mode) || null;
  // Plan's record follows on the list's copy, as the PC keeps it: [the mode it goes back to,
  // the plan's message]; one the settings' Plan made (no mode of its own) stays the same Plan.
  if (m && mode === "plan" && was !== "plan" && !(was === null && m.plan)) m.plan = [was, null];
  else if (m && mode !== "plan") delete m.plan;
  if (m) m.mode = mode || undefined;
  if (!S.local.has(id)) call("set_mode", { id, mode: mode || null });
  changed("composer");
}

/** The model's panel or list opened on `connector`: a key its provider refused its list is read
 * again on the PC (once a minute at most that way). */
export function modelsTouched(connector) {
  if (connector) call("models_touched", { id: connector });
}

/** The agent's own profile for conversation `id` on the connector it runs on (null: the agent's
 * default), shown at once; the PC keeps none for the agent's default. */
export function setProfile(id, profile) {
  const m = S.list.get(id);
  const pick = pickOf(id);
  if (m && pick) m.profile = profile ? [pick.connector, profile] : undefined;
  if (!S.local.has(id)) call("set_profile", { id, profile: profile || null });
  changed("composer");
}

/** A conversation snoozed until then (null: woken), shown at once. */
export function setSnoozed(id, until) {
  const m = S.list.get(id);
  if (m) {
    if (until) m.snoozed = until;
    else delete m.snoozed;
  }
  if (!S.local.has(id)) call("set_snoozed", { id, until: until || null });
  changed("list");
}

/** A conversation settled, or brought back, shown at once. */
export function setSettled(id, settled) {
  const m = S.list.get(id);
  if (m) {
    if (settled) {
      m.settled = true;
      delete m.back;
    } else {
      // Brought back: its inactive delay counts from now (the engine says the same).
      delete m.settled;
      m.back = Date.now();
    }
  }
  if (!S.local.has(id)) call("set_settled", { id, settled });
  changed("list");
}

/** The live room conversation `m` is in, found as the PC finds it (`rooms::room_of`): one the
 * user put it in, else the one of the conversation that started it, else its project's, unless
 * it was taken out of it. Null: in none, none made yet, or a room itself. */
export function roomOf(m) {
  const rooms = [...S.list.values()].filter((r) => r.room && !r.trashed);
  const found = placeOf(rooms, m, 16);
  return (found && found.room) || null;
}

/** Where the room of `m` is among the live `rooms` (`rooms::place`), `steps` launches up at
 * most: `{ room }` with the room made, or null when none is made yet; null: in none. */
function placeOf(rooms, m, steps) {
  if (!m || m.room || m.trashed) return null;
  const held = rooms.find((r) => (r.room.with || []).includes(m.id));
  if (held) return { room: held };
  // Its launcher's, wherever that one is; its own project's when that one is in none. The
  // launch is kept by the conversation its branches grew from (`rooms::launcher_of`).
  let first = m;
  for (let k = 0; k < 64; k++) {
    const parent = first.parent && S.list.get(first.parent.id);
    if (!parent) break;
    first = parent;
  }
  const by = steps > 0 && first.launched_by ? S.list.get(first.launched_by) : null;
  let found = by ? placeOf(rooms, by, steps - 1) : null;
  if (!found) {
    const folder = (m.folders || [])[0];
    if (!folder) return null;
    const project = self.A1paSections.projectOf(S.projects, folder);
    found = { room: rooms.find((r) => (r.room.projects || []).includes(project)) || null };
  }
  return found.room && (found.room.room.without || []).includes(m.id) ? null : found;
}

/** What is said of a project (its name, closed, pinned...), shown at once; every interface
 * follows. The PC takes the state whole: every field said goes back as it is (none at its
 * default), whatever a newer PC added. */
export function setProject(key, state) {
  const clean = {};
  for (const [k, v] of Object.entries(state)) if (v) clean[k] = v;
  if (Object.keys(clean).length) S.projects.states[key] = clean;
  else delete S.projects.states[key];
  call("set_project", { key, state: clean });
  changed("list", "composer");
}

/** Project `key` in development (`dev`), or in production, shown at once; the PC keeps the rest
 * of what was said of it as it has it (`cutover`). */
export function setProjectDev(key, dev) {
  const state = { ...(S.projects.states[key] || {}) };
  if (dev) state.dev = true;
  else delete state.dev;
  if (Object.keys(state).length) S.projects.states[key] = state;
  else delete S.projects.states[key];
  call("set_project_dev", { key, dev });
  changed("list", "composer");
}

/** Conversation `id`'s feature not yet in production (`on`), or as its project, shown at once. */
export function setUnreleased(id, on) {
  const m = S.list.get(id);
  if (m) {
    if (on) m.unreleased = true;
    else delete m.unreleased;
  }
  if (!S.local.has(id)) call("set_unreleased", { id, on });
  changed("composer");
}

/** Whether conversation `m` or one that launched it, up its chain, is marked as a feature not yet
 * in production (`cutover::unreleased_in`, as the PC's skills go by it). */
function unreleasedIn(m) {
  // A few steps at most: a chain of launches is short, and a loop never runs forever.
  for (let k = 0; k < 16 && m; k++) {
    if (m.unreleased) return true;
    m = m.launched_by ? S.list.get(m.launched_by) : null;
  }
  return false;
}

/** What is in production for conversation `m` (`cutover::production`): its distinct projects
 * (`[key, dev]`), what holds ("project" when every folder's project is in development, "feature"
 * when its feature, or that of one that launched it, is not yet in production, else null; nothing
 * without a folder), its own mark, and whether a mark comes from one that launched it. */
export function productionOf(m) {
  const folders = (m && m.folders) || [];
  const { projectOf } = self.A1paSections;
  const projects = [];
  for (const f of folders) {
    const key = projectOf(S.projects, f);
    if (!projects.some(([k]) => k === key)) projects.push([key, !!(S.projects.states[key] || {}).dev]);
  }
  const unreleased = !!m && unreleasedIn(m);
  let cut = null;
  if (folders.length) cut = projects.every(([, dev]) => dev) ? "project" : unreleased ? "feature" : null;
  const own = !!(m && m.unreleased);
  return { projects, cut, own, inherited: unreleased && !own };
}

/** What is in production for conversation `m`, as `productionOf` says it. */
export function cutoverOf(m) {
  return productionOf(m).cut;
}

export function rename(id, title) {
  const m = S.list.get(id);
  if (m) m.title = title;
  if (!S.local.has(id)) call("rename", { id, title });
  changed("list", "screen");
}

export function trash(id) {
  const m = S.list.get(id);
  if (m) m.trashed = Date.now();
  if (S.local.has(id)) {
    forgetIfEmpty(id);
    return;
  }
  call("trash", { id });
  changed("list");
}

export function restore(id) {
  const m = S.list.get(id);
  if (m) delete m.trashed;
  call("restore", { id });
  changed("list");
}

export function search(query) {
  S.search.query = query;
  if (!query.trim()) {
    S.search.found = null;
    S.search.asked = "";
    changed("search");
    return;
  }
  askSearchSoon(query);
  changed("search");
}

const askSearchSoon = debounce((q) => askSearch(q), 150);

function askSearch(query) {
  if (!S.welcomed) return;
  S.search.asked = query;
  call("search", { query, limit: 40 }, (found) => {
    if (S.search.query !== query || !found) return;
    S.search.found = found;
    changed("search");
  });
}

// What a conversation runs on.

export function defaultPick() {
  const c = S.config;
  if (c && c.default_pick) return c.default_pick;
  return null;
}

export function pickOf(id) {
  const m = S.list.get(id);
  return (m && m.pick) || defaultPick();
}

/** Whether conversation `id` summarizes, as the PC decides it (`alpaa_engine::smart::state`):
 *  its own choice, else the settings' switch, off on a GPT model, which manages its own context
 *  (`gpt-...`, also behind a provider's prefix). */
export function compactsOf(id) {
  const m = S.list.get(id);
  if (m?.python_only) return true;
  if (typeof m?.smart?.on === "boolean") return m.smart.on;
  if (S.config?.smart_compact === false) return false;
  const model = pickOf(id)?.model;
  return !(typeof model === "string" && /^gpt-/i.test(model.split("/").pop()));
}

/** Whether a message sent now answers a card of the thread: one showed a moment without a
 *  keystroke since it came (the engine declines it for the user, and the message goes to the same
 *  call; AGENTS.md §3, "Focus"). The main button sends then; else the message waits in the queue
 *  and the card stays. */
export function answersByMessage(th) {
  return armedCards(th).length > 0;
}

/** The cards a message sent now answers (`answersByMessage`), named to the PC: a card that came
 *  since takes it not. */
export function armedCards(th) {
  const now = Date.now();
  if (!th) return [];
  // The card shown alone (the others wait behind "+N"): a message never declines one unseen.
  return th.asks.slice(0, 1).filter((a) => a.armed || quiet(a.came, S.typedAt, now)).map((a) => a.id);
}

/** Conversation `id` shows now: a card that waits and takes no message yet counts its 1.5 s
 *  from here, so that one the user never saw does not take the first words they type. */
export function cardsShown(id) {
  const th = S.threads.get(id);
  if (!th) return;
  const now = Date.now();
  for (const a of th.asks) if (!a.armed) a.came = now;
}

/** Whether `TYPING` went by without a keystroke from a card's coming (or the last keystroke after
 *  it, at `typedAt`) to `now`. */
function quiet(came, typedAt, now) {
  return now - Math.max(came, typedAt || 0) >= TYPING;
}

/** A keystroke at `now`: each card that showed `TYPING` without one up to now takes the user's
 *  message from then on; one still waiting for that pause redraws the main button once it ends. */
export function armCards(now) {
  let waiting = false;
  for (const th of S.threads.values()) {
    for (const a of th.asks) {
      if (!a.armed) a.armed = quiet(a.came, S.typedAt, now);
      if (!a.armed) waiting = true;
    }
  }
  // Typed since a send was held back: it decides anew when it goes.
  if (S.sendWhenJoined) S.sendWhenJoined.cards = null;
  if (waiting) redrawAfterPause();
}

const redrawAfterPause = debounce(() => changed("composer"), TYPING + 50);

/** Tests: the redraw a pause waits for is not waited for. */
export function stopRedrawForTests() {
  redrawAfterPause.cancel();
}

/** Whether a turn is at work: a message typed then waits in the queue. */

export function calling(th) {
  const s = th && th.turn;
  if (!s) return false;
  if (s === "Running" || s === "Settling") return true;
  return !!(s.Waiting && s.Waiting.in_call);
}

/** A new id: sortable by creation, unique without coordination (as the engine makes them). */
function newId() {
  const ms = Date.now().toString(16).padStart(12, "0");
  const r = Math.floor(Math.random() * 0x10000)
    .toString(16)
    .padStart(4, "0");
  return ms + r;
}

// What stays on the phone between visits.

export const saveSnapshot = debounce(() => {
  const list = [...S.list.values()].filter((m) => !S.local.has(m.id)).map((m) => [{ ...m, queue: m.queue.map((q) => q.text) }, m.queue.map((q) => q.id)]);
  store.put("kv", "snapshot", { config: S.config, connectors: S.connectors, list, models: S.models });
}, 800);

/** What the phone kept: shown at once, before (or without) the PC. */
export async function restoreKept() {
  const [snapshot, nextN, drafts, outbox] = await Promise.all([
    store.get("kv", "snapshot"),
    store.get("kv", "nextN"),
    store.entries("drafts"),
    store.entries("outbox"),
  ]);
  if (nextN) S.nextN = Math.max(S.nextN, nextN);
  if (snapshot) {
    S.config = snapshot.config || null;
    S.connectors = snapshot.connectors || [];
    S.models = snapshot.models || {};
    setModels(S.models);
    for (const l of snapshot.list || []) {
      const m = unlisted(l);
      S.list.set(m.id, m);
    }
  }
  for (const [id, d] of drafts) S.drafts.set(id, { field: d.field || "", base: d.base || "", known: !!d.known });
  for (const [n, { command }] of outbox.sort((a, b) => a[0] - b[0])) {
    const [name] = Object.keys(command);
    S.waiting.set(n, { n, name, args: command[name], command, sent: false });
    S.nextN = Math.max(S.nextN, n);
  }
}

/** A new pairing with another PC: what the phone kept of the former one goes. */
export async function forgetKept() {
  await Promise.all(["pages", "drafts", "outbox"].map((s) => store.clear(s)));
  await store.del("kv", "snapshot");
  S.list.clear();
  S.threads.clear();
  S.drafts.clear();
  S.waiting.clear();
  S.unseen.clear();
  S.chosenBranches.clear();
  S.away.clear();
  S.connectors = [];
  S.config = null;
}

/** The conversation the user looks at: the one shown, on the thread's screen, page visible. */
function lookingAt() {
  const hidden = typeof document !== "undefined" && document.visibilityState === "hidden";
  return S.screen === "thread" && !hidden ? S.current : null;
}

/** What streamed at the welcome has all come: what worked before the link and does not now
 *  ended while it was down (`alpaa_engine::unseen::Seen::caught_up`). */
function caughtUp() {
  for (const id of S.away) {
    const th = S.threads.get(id);
    if (th && !th.turn) endedUnseen(id, !!th.failure);
  }
  S.away.clear();
  changed("list");
}

/** A turn of `id` ended unseen, failed or not: a failure stays one until seen. */
function endedUnseen(id, failed) {
  if (lookingAt() === id) return;
  S.unseen.set(id, failed || S.unseen.get(id) === "failed" ? "failed" : "finished");
}

/** Conversation `id` is seen: opened, or shown again once the page is. */
export function seen(id) {
  if (S.unseen.delete(id)) changed("list");
}
