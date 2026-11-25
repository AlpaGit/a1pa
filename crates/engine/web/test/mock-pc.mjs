// A PC for the phone app without the engine (a dev tool, not a test): serves the web app's
// files, speaks the PC's side of the handshake (docs/MOBILE.md §8.4) on `/ws` over a minimal
// RFC 6455 server, then plays the engine's protocol with canned conversations that cover every
// state the screenshots need (a list over every date group, a reply streaming, a queue, an
// approval, usage gauges, search hits).
//
//   node mock-pc.mjs <folder> [--port 8790]
//
// <folder>: the bundle `tools/cargo.ps1 run -p engine --example phone-web -- <folder>` writes;
// when it lacks theme.css or boot.js (the engine does not build at the moment), they are made
// here from the engine's sources. A file the folder holds is served before the source's: a bundle
// written before a change shows the page as it was, an empty folder the page as it is now. Run
// without arguments (as `node --test` would), it does nothing.
//
// Control (for the screenshot driver): GET /__mock?theme=light&lang=french&refuse=1&nows=1&stall=1
// sets how the next connections go (noready=1: no connector can run the agents, stallready=1: what
// they run on is never answered, serving=user|asking|own: which browser the shared tabs live in);
// GET /__mock/pairing answers the pairing fragment.

import http from "node:http";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

const args = process.argv.slice(2);
if (!args.length || args[0].startsWith("--")) {
  console.log("usage: node mock-pc.mjs <folder> [--port 8790]");
  process.exit(0);
}

const here = path.dirname(fileURLToPath(import.meta.url));
const require = createRequire(import.meta.url);
const C = require("../crypto.js");
const { Lines } = require("../link.js");

const dir = path.resolve(args[0]);
const portAt = args.indexOf("--port");
const PORT = portAt >= 0 ? Number(args[portAt + 1]) : 8790;
const web = path.resolve(here, "..");
const engineSrc = path.resolve(here, "../../src");

const PC_SECRET = new Uint8Array(32).fill(0x2a);
const PC_PUBLIC = new C.PcHandshake({ pcSecret: PC_SECRET }).SPc;
const TOKEN = new Uint8Array(16).fill(0x05);

const flags = { theme: "dark", lang: "french", refuse: false, nows: false, stall: false, noready: false, stallready: false, serving: "user" };

// The two files the engine writes itself, made from its sources when the bundle lacks them.

function themeCss() {
  const src = fs.readFileSync(path.join(engineSrc, "palette.rs"), "utf8");
  const block = (name) => {
    const m = src.match(new RegExp(`pub const ${name}: Palette = Palette \\{([\\s\\S]*?)\\n\\};`));
    const out = {};
    for (const [, k, v] of m[1].matchAll(/(\w+): Rgba\(0x([0-9a-f]{8})\)/g)) out[k] = v;
    // The shades of a quantity, a list of five.
    const heat = m[1].match(/heat: \[([\s\S]*?)\]/);
    out.heat = heat ? [...heat[1].matchAll(/Rgba\(0x([0-9a-f]{8})\)/g)].map((h) => h[1]) : [];
    // The parts of an agent's time, a list of five.
    const parts = m[1].match(/parts: \[([\s\S]*?)\]/);
    out.parts = parts ? [...parts[1].matchAll(/Rgba\(0x([0-9a-f]{8})\)/g)].map((h) => h[1]) : [];
    return out;
  };
  const names = "bg_app bg_sidebar bg_surface bg_raised bg_hover bg_active bg_pressed text text_muted text_faint text_on_accent accent accent_hover danger border focus_ring scrollbar_thumb code_bg code_inline_bg selection search_match shadow warning success knob knob_edge".split(" ");
  const hex = (v) => (v.endsWith("ff") ? "#" + v.slice(0, 6) : "#" + v);
  const colors = (p, sig, user) =>
    names.map((n) => `--${n.replace(/_/g, "-")}:${hex(p[n])};`).join("") +
    p.heat.map((h, k) => `--heat-${k}:${hex(h)};`).join("") +
    p.parts.map((h, k) => `--part-${k}:${hex(h)};`).join("") +
    `--signature:${sig};--signed:var(--${user}-text,${sig});`;
  const webRs = fs.readFileSync(path.join(engineSrc, "phone/web.rs"), "utf8");
  const sizes = webRs.match(/const SIZES: &str = "([\s\S]*?)";\n/)[1].replace(/\\\n/g, "").replace(/\\"/g, '"');
  const dark = block("DARK");
  const light = block("LIGHT");
  return (
    `:root{color-scheme:dark;${colors(dark, "#f0609e", "sig-dark")}${sizes}}\n` +
    `:root[data-theme="light"]{color-scheme:light;${colors(light, "#c0266d", "sig-light")}}\n` +
    `@media (prefers-color-scheme: light){:root[data-theme="system"]{color-scheme:light;${colors(light, "#c0266d", "sig-light")}}}\n`
  );
}

function bootJs() {
  const src = fs.readFileSync(path.join(engineSrc, "phone/texts.rs"), "utf8");
  const fr = {};
  const en = {};
  const str = '"((?:[^"\\\\]|\\\\.)*)"';
  const re = new RegExp(`(\\w+)\\s*\\{\\s*fr:\\s*${str},\\s*en:\\s*${str},?\\s*\\}`, "g");
  // A Rust string as JSON reads it, its `\u{a0}` escapes as the characters they name.
  const unescape = (s) => JSON.parse(`"${s.replace(/\\u\{([0-9a-fA-F]+)\}/g, (_, h) => String.fromCodePoint(parseInt(h, 16)))}"`);
  for (const [, name, f, e] of src.matchAll(re)) {
    fr[name] = unescape(f);
    en[name] = unescape(e);
  }
  // The list's words, the "+" menu's and the goal's, the window's and the terminal's own
  // (`sections::said`, `plus::said`, `goal::said`).
  for (const file of ["sections/said.rs", "plus/said.rs", "goal/said.rs", "subchats/said.rs", "subchats/track/mod.rs", "subchats/track/agents.rs", "presets.rs", "wake/said.rs", "questions/said.rs", "approval.rs", "rooms/said.rs", "fresh/said.rs", "waiting.rs"]) {
    const words = fs.readFileSync(path.join(engineSrc, file), "utf8");
    for (const [, name, f, e] of words.matchAll(re)) {
      fr[name] = unescape(f);
      en[name] = unescape(e);
    }
  }
  // The settings' Usage and Analytics, their windows' names, the months and weekdays of the year,
  // under their module's name (`web::boot_js`).
  // A tuple on one line or, too long for one, on several (as rustfmt writes it).
  const tuple = new RegExp(`\\(\\s*"(\\w+)",\\s*${str},\\s*${str},?\\s*\\)`, "g");
  for (const [file, prefix, words, names] of [
    ["usage/said.rs", "usage.", true, false],
    ["usage/said.rs", "window.", false, true],
    ["tally/said.rs", "analytics.", true, true],
    ["timing/said.rs", "timing.", true, false],
    ["context/said.rs", "context.", true, false],
    ["copies/said.rs", "copies.", true, false],
    ["scripts/said.rs", "scripts.", true, false],
    ["bang/mod.rs", "bang.", true, false],
    ["ready/said.rs", "ready.", true, false],
  ]) {
    const src = fs.readFileSync(path.join(engineSrc, file), "utf8");
    const found = [...(words ? src.matchAll(re) : []), ...(names ? src.matchAll(tuple) : [])];
    for (const [, name, f, e] of found) {
      fr[prefix + name] = unescape(f);
      en[prefix + name] = unescape(e);
    }
  }
  // The quiet line of a turn cut by a closing app: the engine's shared texts (`web::boot_js`).
  const said = fs.readFileSync(path.join(engineSrc, "activity/said.rs"), "utf8");
  const word = (name) => unescape(said.match(new RegExp(`const ${name}: &str = ${str};`))[1]);
  for (const [name, upper] of [["resumed", "RESUMED"], ["cut_turn", "CUT"]]) {
    fr[name] = word(`${upper}_FR`);
    en[name] = word(`${upper}_EN`);
  }
  // The memory's own tools, by name, as `tools.rs` lists them.
  const tools = fs.readFileSync(path.join(engineSrc, "tools.rs"), "utf8");
  const memory_tools = [...tools.matchAll(/name: "(\w+)"\.into\(\)/g)].map((m) => m[1]);
  // The waiting line's verbs, by name in the order a turn draws them (`waiting::VERBS`).
  const waiting = fs.readFileSync(path.join(engineSrc, "waiting.rs"), "utf8");
  const verbs = [];
  for (const [, name, f, e] of waiting.matchAll(new RegExp(`\\("(verb_\\d+)", ${str}, ${str}\\)`, "g"))) {
    fr[name] = unescape(f);
    en[name] = unescape(e);
    verbs.push(name);
  }
  // The ready-made agents' own values, as `ready::for_page` gives them.
  const ready = [
    { name: "explorer", rule: "light", effort: "low", mode: "plan" },
    { name: "planner", rule: "best", effort: "high", mode: "plan" },
    { name: "reviewer", rule: "other", effort: "high", mode: "plan" },
    { name: "worker", rule: "own", effort: null, mode: null },
  ];
  const boot = { build: "0.1.0+p2", texts: { fr, en }, notes: CUT_NOTES, memory_tools, verbs, kept_after_ms: 10000, subchat_heads: SUBCHATS.heads, subchat_reasons: SUBCHATS.reasons, review_heads: SUBCHATS.review, wake_heads: WAKE, answer_heads: ANSWER_HEADS, shell_heads: SHELL, ready };
  return `self.A1PA_BOOT=${JSON.stringify(boot)};\n`;
}

/** The notes a turn cut by a closing app leaves (`resume::NOTE`, `resume::CUT`), as written. */
const CUT_NOTES = (() => {
  const src = fs.readFileSync(path.join(engineSrc, "resume.rs"), "utf8");
  const konst = (name) => src.match(new RegExp(`pub const ${name}: &str = "([\\s\\S]*?)";`))[1].replace(/\\\r?\n\s*/g, "");
  return { resumed: konst("NOTE"), cut: konst("CUT") };
})();

/** The heads of the messages conversations send each other and a failure's reasons, as
 * `subchats::said` writes them (`web::boot_js`). */
const SUBCHATS = (() => {
  const str = '"((?:[^"\\\\]|\\\\.)*)"';
  const unescape = (s) => JSON.parse(`"${s}"`);
  const said = fs.readFileSync(path.join(engineSrc, "subchats/said.rs"), "utf8");
  // A variant's name as `said_name` writes it: `UserRoom` is "user_room".
  const named = (n) => n.replace(/(.)([A-Z])/g, "$1_$2").toLowerCase();
  const heads = [...said.matchAll(new RegExp(`\\(\\s*${str},\\s*Said::(\\w+),?\\s*\\)`, "g"))].map(([, h, n]) => [unescape(h), named(n)]);
  // The rooms' heads, by their constants (`rooms::prompt`).
  const rooms = fs.readFileSync(path.join(engineSrc, "rooms/prompt.rs"), "utf8");
  for (const [, k, n] of said.matchAll(/\(crate::rooms::prompt::(\w+), Said::(\w+)\)/g)) {
    heads.push([unescape(rooms.match(new RegExp(`pub const ${k}: &str =\\s*${str};`))[1]), named(n)]);
  }
  const prompt = fs.readFileSync(path.join(engineSrc, "subchats/prompt.rs"), "utf8");
  const konst = (name) => unescape(prompt.match(new RegExp(`pub const ${name}: &str =\\s*${str};`))[1]);
  const reasons = ["SIGNED_OUT", "NO_CREDIT", "NOT_INSTALLED", "NONE_CAN"].map((k) => [konst(k), `subchat_${k.toLowerCase()}`]);
  // A review's report (`web::boot_js`, `review_heads`).
  const review = ["REVIEWED", "REVIEWED_END", "NO_FINDINGS", "ONE_FINDING", "FINDINGS", "FINDINGS_BELOW"].map(konst);
  return { heads, reasons, review };
})();
/** The pieces of a wake-up's message, as the engine writes them (`wake::prompt`). */
const WAKE = (() => {
  const prompt = fs.readFileSync(path.join(engineSrc, "wake/prompt.rs"), "utf8");
  const str = '"((?:[^"\\\\]|\\\\.)*)"';
  const konst = (name) => JSON.parse(`"${prompt.match(new RegExp(`pub\\(crate\\) const ${name}: &str = ${str};`))[1]}"`);
  return ["HEAD", "DUE", "INSTRUCTION"].map(konst);
})();
/** The pieces of the user's message that carries their answers (`questions::prompt`). */
const ANSWER_HEADS = (() => {
  const prompt = fs.readFileSync(path.join(engineSrc, "questions/prompt.rs"), "utf8");
  const str = '"((?:[^"\\\\]|\\\\.)*)"';
  const konst = (name) => JSON.parse(`"${prompt.match(new RegExp(`pub const ${name}: &str =\\s*${str};`))[1]}"`);
  return [konst("ANSWERS"), konst("OWN"), konst("CHANGED").split("{was}")[0], konst("GO_ON"), konst("SECRET")];
})();
/** The pieces of a command's message, as the engine writes them (`bang::prompt`). */
const SHELL = (() => {
  const prompt = fs.readFileSync(path.join(engineSrc, "bang/prompt.rs"), "utf8");
  const str = '"((?:[^"\\\\]|\\\\.)*)"';
  const konst = (name) => JSON.parse(`"${prompt.match(new RegExp(`pub const ${name}: &str = ${str};`))[1]}"`);
  const files = fs.readFileSync(path.join(engineSrc, "files.rs"), "utf8");
  const keptAt = JSON.parse(`"${files.match(new RegExp(`pub const KEPT_AT: &str = ${str};`))[1]}"`);
  const heads = ["HEAD", "AFTER_DIR", "EXITED", "NO_CODE", "STOPPED", "UNSTARTED", "OUTPUT", "NOTHING", "WHOLE"];
  return [...heads.map(konst), keptAt, ...["PART", "ENDS", "LEFT_OUT"].map(konst)];
})();
/** A command's message the user ran with `!`, as `bang::prompt::report` writes it (no backticks
 * in `command` nor `output`: a fence of three); `left`: the bytes its kept file left out of the
 * middle past the ceiling (0: kept whole). */
const FENCE = "```";
const ran = (dir, command, code, output, kept, left = 0) =>
  `${SHELL[0]}${dir}${SHELL[1]}${SHELL[2]}${code}.\n${FENCE}sh\n${command}\n${FENCE}\n${SHELL[6]}${FENCE}\n${output}\n${FENCE}` +
  (!kept ? "" : left > 0 ? `\n${SHELL[10]}${SHELL[9]} ${kept}${SHELL[11]}${left}${SHELL[12]}` : `\n${SHELL[8]}${SHELL[9]} ${kept}.`);
/** A wake-up's message as the engine logs it. */
const woke = (name, cadence, text) => `${WAKE[0]}${name}${WAKE[1]}${cadence}${WAKE[2]}${text}`;
/** A message of another conversation as the engine logs it: `[Title] Chat <id> <head><body>`. */
const sent = (title, id, said, body = "") => `[${title}] Chat ${id} ${SUBCHATS.heads.find(([, n]) => n === said)[0]}${body}`;
/** A review's report, as `subchats::prompt::reviewed` writes it. */
const reviewed = (title, id, model, n, body) => {
  const [head, end, , , many] = SUBCHATS.review;
  return `[${title}] Chat ${id} ${head}${model}, ${n}${many}${end}${body}`;
};

const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".webmanifest": "application/manifest+json",
  ".svg": "image/svg+xml",
  ".png": "image/png",
};

function serve(req, res) {
  const url = new URL(req.url, "http://x");
  if (url.pathname === "/__mock") {
    for (const [k, v] of url.searchParams) flags[k] = v === "1" ? true : v === "0" ? false : v;
    // A theme set: a run of the screenshots starts, from the PC's first settings.
    if (url.searchParams.has("theme")) agentLines = firstLines();
    res.writeHead(200, { "content-type": "application/json" });
    return res.end(JSON.stringify(flags));
  }
  if (url.pathname === "/__mock/pairing") {
    res.writeHead(200, { "content-type": "text/plain" });
    return res.end(`v=1&k=${C.b64url.encode(PC_PUBLIC)}&t=${C.b64url.encode(TOKEN)}&l=127.0.0.1:${PORT}&o=0`);
  }
  let name = url.pathname.replace(/^\/+/, "") || "index.html";
  if (name.includes("..")) name = "index.html";
  let body = null;
  const file = path.join(dir, name);
  if (fs.existsSync(file)) body = fs.readFileSync(file);
  else if (name === "theme.css") body = themeCss();
  else if (name === "boot.js") body = bootJs();
  else if (fs.existsSync(path.join(web, name))) body = fs.readFileSync(path.join(web, name));
  if (body === null) {
    res.writeHead(404);
    return res.end();
  }
  res.writeHead(200, { "content-type": TYPES[path.extname(name)] || "application/octet-stream", "cache-control": "no-store" });
  res.end(body);
}

// A minimal WebSocket server (RFC 6455): what the phone app needs, nothing more.

class Socket {
  constructor(sock) {
    this.sock = sock;
    this.buf = Buffer.alloc(0);
    this.parts = [];
    this.onbinary = () => {};
    this.onclose = () => {};
    this.closed = false;
    sock.on("data", (d) => this.feed(d));
    sock.on("close", () => this.gone());
    sock.on("error", () => this.gone());
  }

  gone() {
    if (this.closed) return;
    this.closed = true;
    this.onclose();
  }

  feed(data) {
    this.buf = Buffer.concat([this.buf, data]);
    for (;;) {
      if (this.buf.length < 2) return;
      const fin = (this.buf[0] & 0x80) !== 0;
      const op = this.buf[0] & 0x0f;
      const masked = (this.buf[1] & 0x80) !== 0;
      let len = this.buf[1] & 0x7f;
      let at = 2;
      if (len === 126) {
        if (this.buf.length < 4) return;
        len = this.buf.readUInt16BE(2);
        at = 4;
      } else if (len === 127) {
        if (this.buf.length < 10) return;
        len = Number(this.buf.readBigUInt64BE(2));
        at = 10;
      }
      const maskAt = at;
      if (masked) at += 4;
      if (this.buf.length < at + len) return;
      const payload = Buffer.from(this.buf.subarray(at, at + len));
      if (masked) for (let i = 0; i < len; i++) payload[i] ^= this.buf[maskAt + (i % 4)];
      this.buf = this.buf.subarray(at + len);
      if (op === 8) {
        this.frame(8, payload.subarray(0, 2));
        this.sock.end();
        return this.gone();
      }
      if (op === 9) {
        this.frame(10, payload);
        continue;
      }
      if (op === 10) continue;
      if (op === 0 || op === 1 || op === 2) {
        if (op !== 0) this.opcode = op;
        this.parts.push(payload);
        if (fin) {
          const whole = Buffer.concat(this.parts);
          this.parts = [];
          if (this.opcode === 2) this.onbinary(new Uint8Array(whole));
        }
      }
    }
  }

  frame(op, payload) {
    if (this.closed) return;
    const len = payload.length;
    const head = len < 126 ? Buffer.from([0x80 | op, len]) : len < 65536 ? Buffer.alloc(4) : Buffer.alloc(10);
    if (len >= 126 && len < 65536) {
      head[0] = 0x80 | op;
      head[1] = 126;
      head.writeUInt16BE(len, 2);
    } else if (len >= 65536) {
      head[0] = 0x80 | op;
      head[1] = 127;
      head.writeBigUInt64BE(BigInt(len), 2);
    }
    this.sock.write(Buffer.concat([head, Buffer.from(payload)]));
  }

  binary(bytes) {
    this.frame(2, bytes);
  }

  close(code) {
    const p = Buffer.alloc(2);
    p.writeUInt16BE(code, 0);
    this.frame(8, p);
    this.sock.end();
  }
}

// The engine's side: canned conversations.

const MIN = 60000;
const DAY = 86400000;
const now = Date.now();

function root(i, kind, text, date, more = false) {
  return { i, kind, text, date, images: [], imported: false, line: null, more };
}

const PROSE_REPLY = `Voici un plan en trois temps, pensé pour ne jamais couper le service.

## 1. Copier en continu

On ouvre une réplication logique depuis MySQL vers la base neuve, avec un outil qui suit le journal binaire. Les écritures continuent sur l'ancienne base pendant toute la copie.

| Étape | Durée | Coupure |
|---|---|---|
| Copie initiale | 2 h | aucune |
| Rattrapage | 10 min | aucune |
| Bascule | 30 s | lectures seules |

## 2. Vérifier

- Compter les lignes table par table, chaque nuit.
- Comparer un **échantillon** de sommes de contrôle.
- Rejouer une heure de trafic réel sur la base neuve.

\`\`\`sql
SELECT count(*), sum(hashtext(row_to_json(t)::text))
FROM orders t
WHERE created_at > now() - interval '1 day';
\`\`\`

## 3. Basculer

Une fois les compteurs égaux, on bascule les lectures, puis les écritures derrière un drapeau. Le retour arrière reste possible pendant une semaine.`;

const STREAM_PARTIAL = `Bonne question. Pour la file d'attente, je propose **deux files** séparées : une pour les tâches rapides, une pour les tâches lourdes.

## Ce qui change

- Les tâches lourdes ne bloquent plus les envois d'e-mails.
- Chaque file a son propre nombre de workers, réglable sans redéployer.
- Une tâche en échec repart avec un délai qui double à chaque essai, jusqu'à une heure au plus, puis elle va dans une file morte qu'on peut rej`;

const convs = [];
function conv(id, title, updated, opts = {}) {
  const c = {
    meta: { id, title, created: updated - 3 * DAY, updated, queue: [], ...(opts.meta || {}) },
    queueIds: [],
    roots: opts.roots || [],
    draft: opts.draft || "",
    turn: opts.turn || null,
    stream: opts.stream || "",
    asks: opts.asks || [],
    failure: opts.failure || null,
    spreads: opts.spreads || [],
    // Work its coding agent left running in the background (`jobs.js`).
    jobs: opts.jobs || [],
    // The agent's own list in its turn at work (`todos.js`).
    todos: opts.todos || [],
    // Its CLI's own subagents, each with its thread (`track.js`, `cli_agents`).
    agents: opts.agents || [],
  };
  if (opts.queue) {
    c.meta.queue = opts.queue;
    c.queueIds = opts.queue.map((_, k) => 100 + k);
  }
  convs.push(c);
  return c;
}

// Where a turn's and a compaction's context went (`EngineEvent::Context`), as a coding agent's
// would: its parts in bytes and tokens, its instruction files, what the provider counted.
const share = (part, bytes, tokens) => ({ part, bytes, tokens: tokens ?? Math.ceil(bytes / 3.3) });
const turnSpread = {
  call: "turn",
  shares: [share("system", 4200), share("skills", 6900), share("tools", 2100), share("instructions", 26400), share("agent", 0, 14000), share("memory", 135000), share("state", 180), share("messages", 2970)],
  levels: [{ level: 0, bytes: 30000, tokens: 9091 }, { level: 1, bytes: 45000, tokens: 13637 }, { level: 3, bytes: 60000, tokens: 18182 }],
  skills: [{ name: "rust", bytes: 4800, tokens: 1455, whole: true }, { name: "testing", bytes: 2100, tokens: 637, whole: false }],
  instructions: [{ path: "D:\\work\\shop\\AGENTS.md", bytes: 26400, tokens: 8000 }],
  window: 200000,
  counted: { first: 74000, read: 70000, wrote: 4000, last: 79000 },
  average: [share("system", 4200), share("skills", 6900), share("tools", 2100), share("instructions", 26400), share("agent", 0, 14000), share("memory", 128000), share("state", 180), share("messages", 2400)],
  rate: { centi: 330, learned: false },
};
const compactionSpread = {
  call: "compaction",
  shares: [share("system", 4200), share("memory", 24000), share("task", 690), share("source", 1020)],
  levels: [{ level: 2, bytes: 24000, tokens: 7273 }],
  skills: [],
  instructions: [],
  window: 200000,
  counted: { first: 9100, read: 8700, wrote: 400, last: 9100 },
  average: [share("system", 4200), share("memory", 23000), share("task", 690), share("source", 980)],
  rate: { centi: 342, learned: true },
};

conv("c-migration", "Plan de migration vers Postgres", now - 4 * MIN, {
  spreads: [turnSpread, compactionSpread],
  meta: { pick: { connector: "claude", model: "opus", speed: "fast" } },
  roots: [
    root(0, "user", "On doit migrer notre base MySQL vers Postgres sans couper le service. Tu proposes quoi ?", now - 6 * MIN),
    root(1, "tool", "zoom {\"line\": 12}", now - 6 * MIN),
    root(2, "echo", "…", now - 6 * MIN),
    root(3, "a1pa", PROSE_REPLY, now - 5 * MIN),
    root(4, "user", "Parfait. Et pour les index, on les crée avant ou après la copie ?\n\nschema.sql:\n```\nCREATE INDEX idx_orders_user ON orders (user_id);\nCREATE INDEX idx_orders_date ON orders (created_at);\n```", now - 4 * MIN),
    root(5, "a1pa", "Après la copie initiale : créer les index sur une table vide puis la remplir ralentit chaque insertion. On les crée **en parallèle** avec `CREATE INDEX CONCURRENTLY`, table par table, pendant le rattrapage.", now - 4 * MIN + 72000),
  ],
});
// A conversation that started four others: its track above the composer, the reports in its
// thread; each child out of the list, what calls the user in one risen to its row.
conv("c-review", "Revue avant la mise en production", now - 2 * MIN, {
  meta: { pick: { connector: "claude", model: "opus" }, folders: ["D:\\work\\shop"] },
  roots: [
    root(0, "user", "Avant la mise en production, lance une revue du parser, la migration des données et les tests de charge, chacun de son côté.", now - 12 * MIN),
    root(1, "tool", 'start_chat {"title":"Revue du parser","task":"Relis src/parse.rs."}', now - 12 * MIN),
    root(2, "echo", "Started chat c-kid-parser.", now - 12 * MIN),
    root(3, "a1pa", "Trois conversations travaillent, je reviens vers toi avec leurs rapports.", now - 11 * MIN),
    root(4, "work", sent("Revue du parser", "c-kid-parser", "finished", "Trois points casseraient en production : l'échappement des barres verticales, les listes imbriquées sous un titre, et les fins de ligne CRLF."), now - 6 * MIN),
    root(5, "work", sent("Migration des données", "c-kid-migrate", "waits", "Bash: sqlx migrate run --target-version 42"), now - 4 * MIN),
    root(6, "work", sent("Tests de charge", "c-kid-load", "failed", SUBCHATS.reasons[0][0]), now - 3 * MIN),
    root(7, "work", reviewed("Relecture : Revue avant la mise en production", "c-kid-review", "Sonnet 5.5", 2, "1. **src/parse.rs:14** Une entrée faite seulement d'espaces renvoie encore `Err(Empty)`.\n2. **tests/parse.rs:31** Le test vérifie `is_ok()` mais pas que l'`Ast` est vide."), now - 2 * MIN),
  ],
});
// A turn that started two of Codex's subagents: one done, one still at work, each with its
// thread (`track.js`); Codex says no kind and never runs one in the background, and titles the
// second by its long task.
const agentRow = (call, what, kind, started, ended, background) => ({ call, what, kind, started, ended, ok: ended !== null, background, cli: "Codex" });
conv("c-agents", "Parseur et fichiers vides", now - 1 * MIN, {
  meta: { pick: { connector: "chatgpt", model: "gpt-6.1-sol" }, folders: ["D:\\work\\shop"] },
  roots: [
    root(0, "user", "Trouve pourquoi le parseur échoue sur un fichier vide, et lance les tests en parallèle.", now - 3 * MIN),
    root(1, "a1pa", "Un sous-agent a trouvé la cause dans `src/parse.rs` ; un autre fait tourner les tests.", now - 2 * MIN),
  ],
  agents: [
    {
      row: agentRow("toolu_find", "trouver la cause", "", now - 2 * MIN, now - 2 * MIN + 9000, false),
      entries: [
        { kind: "user", date: now - 2 * MIN, text: "Trouve où `src/parse.rs` échoue quand le fichier est vide. Ne modifie rien." },
        { kind: "tool", date: now - 2 * MIN, text: 'Grep {"pattern":"fn parse_header"}' },
        { kind: "echo", date: now - 2 * MIN, text: "src/parse.rs:41: pub fn parse_header(input: &str) -> Header {" },
        { kind: "a1pa", date: now - 2 * MIN, text: "La cause est ligne 42 : `parse_header` prend la première ligne avec `unwrap()`, qui panique sur un fichier vide." },
      ],
    },
    {
      row: agentRow("toolu_tests", "Lance cargo test dans tout le dossier du projet et dis-moi quels tests échouent, et pourquoi", "", now - 2 * MIN + 1000, null, false),
      entries: [
        { kind: "user", date: now - 2 * MIN, text: "Lance `cargo test` et dis-moi ce qui échoue." },
        { kind: "a1pa", date: now - 2 * MIN, text: "Je lance toute la suite." },
        { kind: "tool", date: now - 2 * MIN, text: 'Bash {"command":"cargo test"}' },
        { kind: "echo", date: now - 2 * MIN, text: "running 42 tests" },
      ],
    },
  ],
});
const kid = (id, title, updated, opts = {}) =>
  conv(id, title, updated, { ...opts, meta: { pick: { connector: "claude", model: "sonnet", effort: "high" }, folders: ["D:\\work\\shop"], launched_by: "c-review", ...(opts.meta || {}) } });
kid("c-kid-parser", "Revue du parser", now - 6 * MIN, {
  roots: [root(0, "work", sent("Revue avant la mise en production", "c-review", "task", "Relis src/parse.rs."), now - 12 * MIN), root(1, "a1pa", "Trois points casseraient en production.", now - 6 * MIN)],
});
kid("c-kid-migrate", "Migration des données", now - 4 * MIN, {
  meta: { mode: "supervised" },
  roots: [root(0, "work", sent("Revue avant la mise en production", "c-review", "task", "Prépare la migration des données."), now - 12 * MIN)],
  turn: "Running",
  asks: [{ id: "ask-kid", need: "command", tool: "Bash", what: "sqlx migrate run --target-version 42", why: "Le mode Supervisé demande avant chaque commande.", input: {} }],
});
kid("c-kid-load", "Tests de charge", now - 3 * MIN, {
  roots: [root(0, "work", sent("Revue avant la mise en production", "c-review", "task", "Lance les tests de charge."), now - 12 * MIN)],
  failure: { kind: "Auth", text: "Not logged in.", connector: "claude" },
});
kid("c-kid-docs", "Documentation de l'API", now - 1 * MIN, {
  roots: [root(0, "work", sent("Revue avant la mise en production", "c-review", "task", "Mets à jour la documentation de l'API."), now - 12 * MIN)],
  turn: "Running",
});
// A room (`rooms`): the user's words that name two members, and their posts. Its composer
// writes to the room: no model, mode nor "+".
conv("c-room", "Salon équipe", now - 28 * MIN, {
  meta: { room: { with: ["c-migration", "c-review"] } },
  roots: [
    root(0, "user", "@plan-de-migration et @revue-avant-la, mettez-vous d'accord sur l'ordre des index.", now - 30 * MIN),
    root(1, "work", sent("Plan de migration vers Postgres", "c-migration", "room", "@revue-avant-la je crée les index après la copie : ça te va ?"), now - 29 * MIN),
    root(2, "work", sent("Revue avant la mise en production", "c-review", "room", "@plan-de-migration oui, en parallèle, table par table."), now - 28 * MIN),
  ],
});
// The agent's questions waiting (`decisions.js`): two cards, one taken on its own, the next
// step; and the user's earlier answers, shown in the page's words.
const choice = (label, recommended, detail = "") => ({ label, detail, recommended });
conv("c-decisions", "Publication de la 2.4", now - 25 * MIN, {
  roots: [
    root(0, "user", "Prépare la publication de la 2.4.", now - 40 * MIN),
    root(1, "agent", "La note de version est prête et les tests passent.", now - 39 * MIN),
    root(2, "user", `${ANSWER_HEADS[0]}1. Quel canal ?\nStable\n\n2. Nom de la branche ?\n${ANSWER_HEADS[1]}release/2.4`, now - 38 * MIN),
    root(3, "agent", "Entendu : la branche release/2.4 part sur le canal stable.", now - 37 * MIN),
  ],
  meta: {
    pick: { connector: "claude", model: "opus" },
    // Tied to a folder: "Always" shows on an answer.
    folders: ["C:\\work\\app"],
    questions: [
      {
        n: 1,
        at: now - 30 * MIN,
        questions: [
          {
            question: { text: "Publier la version 2.4 maintenant ?", context: "Les tests passent ; la publication part chez les 3 200 utilisateurs.", choices: [choice("Publier maintenant", true), choice("Attendre demain", false)], blocks: true },
          },
          {
            question: { head: "Contrôles", text: "Quels contrôles ajouter à la CI ?", choices: [choice("fmt", true), choice("clippy", true), choice("tests lents", false)], multi: true },
          },
          {
            question: { text: "Garder l'ancien nom du module en alias ?", choices: [choice("Le garder un an", true), choice("Le retirer", false)] },
            answer: { answer: { picked: [0] }, auto: true, told: true },
          },
          {
            // A CLI's secret, answered in the user's words: hidden on screen.
            question: { text: "Jeton du registre ?", blocks: true, secret: true },
            answer: { answer: { own: "npm_demo" }, told: true },
          },
        ],
        next: "lancer les tests d'intégration",
      },
    ],
  },
});
// A work list of the payment module's project (`worklists.js`): one item verified, one held by a
// conversation, one under review, one whose review was stopped, one waiting for another.
const witem = (id, title, state, extra = {}) => ({ id, title, state, changed: now, from: 0, review: "None", quiet: 0, ...extra });
const WORKLISTS = [
  {
    id: "wl-shop",
    title: "Paiement en deux temps",
    project: "D:\\work\\shop",
    items: [
      witem(1, "Extraire la validation", "verified", { holder: "c-queue" }),
      witem(2, "Client bancaire et ses tests", "doing", { holder: "c-queue" }),
      witem(3, "Retirer l'ancien appel", "done", { holder: "c-queue", review: { Running: "c-queue" } }),
      witem(5, "Journaliser les refus", "done", { holder: "c-queue", review: "Stopped" }),
      witem(4, "Documenter le parcours", "todo", { after: [2] }),
    ],
    coordinator: "c-queue",
    running: true,
    parallel: 2,
    made: now - DAY,
    changed: now,
    trashed: false,
    next: 6,
  },
];

conv("c-queue", "Refactor du module de paiement", now - 20 * MIN, {
  meta: {
    pick: { connector: "claude", model: "opus" },
    folders: ["D:\\work\\shop"],
    // A wake-up, its line under the goal (`wake.js`).
    wakes: [{ name: "Regarde si la CI passe", every: { minutes: 10 }, text: "Regarde si la CI passe", next: now + 4 * MIN, left: 3 }],
    // A goal at work, its second round: the line above the queue, its sheet on a tap.
    goal: {
      id: now - 31 * MIN,
      by: "user",
      text: "Séparer la validation du paiement de l'appel à la banque, avec des tests qui passent",
      state: "on",
      round: 2,
      at: now - 25 * MIN,
      why: "La validation est extraite et testée, le client bancaire pas encore.",
      next: "Extraire le client bancaire et ses tests.",
    },
  },
  roots: [
    root(0, "user", "Le module de paiement mélange la validation et l'appel à la banque. Tu peux séparer les deux ?", now - 30 * MIN),
    root(1, "a1pa", "Oui. Je sépare en trois couches : la **validation** (pure, testable sans réseau), le **client bancaire** (un seul endroit qui parle à l'API) et l'**orchestration** qui enchaîne les deux. Je commence par extraire la validation.", now - 29 * MIN),
    root(2, "user", "Vas-y, et ajoute les tests au fur et à mesure.", now - 21 * MIN),
    root(3, "work", woke("Regarde si la CI passe", "every 10 minutes, 3 more after this one", "Regarde si la CI passe"), now - 11 * MIN),
  ],
  turn: "Running",
  stream: STREAM_PARTIAL,
  queue: ["Pense aussi au remboursement partiel.", "Et garde l'ancienne API publique le temps de la transition, avec un avertissement dans les logs."],
});
// Commands the user ran with `!` (`bang`): one that failed, its output under its line, and one at
// work, its line over the composer as any work left running.
conv("c-deploy", "Publier le site", now - 55 * MIN, {
  jobs: [{ id: "2", kind: "command", what: "npm run build", since: now - 40000 }],
  meta: { pick: { connector: "claude", model: "opus" }, folders: ["D:\\work\\site"] },
  roots: [
    root(0, "work", ran("D:\\work\\site", "git push", 128, "fatal: could not read Username for 'https://github.com': terminal prompts disabled"), now - 56 * MIN),
    // An output its message cut to its head and tail, kept whole in the store.
    root(1, "work", ran("D:\\work\\site", "npm test", 0, "PASS src/a.test.js\n[... 41230 characters cut ...]\nTests: 412 passed, 412 total", "files/9c2e5b7a1d3f4e6a8b0c2d4e6f8a0b1c.txt", 214958080), now - 55 * MIN),
  ],
});
// An image a1pa had an image model make (`image_gen`): under the steps' line, as the agent's own.
const MADE_IMAGE = "5f1c0e9a2b7d4c3e8a6b1d0f9e2c7a4b";
conv("c-image", "Logo du site", now - 54 * MIN, {
  meta: { pick: { connector: "claude", model: "opus" } },
  roots: [
    root(0, "user", "Fais-moi un logo pour le site : une montagne, des tons doux.", now - 55 * MIN),
    root(1, "tool", 'generate_image {"prompt":"A soft mountain logo, pastel tones"}', now - 55 * MIN),
    root(2, "echo", `Made the image (gpt-image-2.5-flare, on "Clé OpenAI"), kept at D:\\a1pa\\files\\${MADE_IMAGE}.png. It shows in the chat: the user sees it.`, now - 54 * MIN),
    root(3, "a1pa", "Voici une première version : une montagne en dégradé doux. Je peux varier les couleurs si tu veux.", now - 54 * MIN),
  ],
});
// Images an agent showed the user (`show_image`): one alone with its line, then three in a row.
const SHOWN = ["6a2d1f0e9c8b7a6d5e4f3a2b1c0d9e8f", "7b3e2a1f0d9c8b7a6e5d4c3b2a1f0e9d", "8c4f3b2a1e0d9c8b7f6e5d4c3b2a1f0e", "9d5a4c3b2f1e0d9c8a7f6e5d4c3b2a1f"];
const shownAt = (k, w, h) => `kept at D:\\a1pa\\files\\${SHOWN[k]}.png (${w}x${h})`;
conv("c-shown", "Vérifier la page d'accueil", now - 53 * MIN, {
  meta: { pick: { connector: "claude", model: "opus" } },
  roots: [
    root(0, "user", "Vérifie la page d'accueil en clair et en sombre, sur les trois largeurs, et montre-moi.", now - 54 * MIN),
    root(1, "tool", 'show_image {"images":[".a1pa/screenshots/home-light.png"],"caption":"La page d\'accueil en thème clair, à 1280 px."}', now - 54 * MIN),
    root(2, "echo", `Shown to the user in the chat: the image ${shownAt(0, 640, 400)}.`, now - 54 * MIN),
    root(3, "tool", 'show_image {"images":["home-dark.png","home-tablet.png","home-phone.png"],"caption":"En thème sombre : bureau, tablette et téléphone."}', now - 54 * MIN),
    root(4, "echo", `Shown to the user in the chat: 3 images, ${shownAt(1, 640, 400)}, ${shownAt(2, 410, 590)}, ${shownAt(3, 195, 422)}.`, now - 53 * MIN),
    root(5, "a1pa", "Tout tient sur les trois largeurs. Sur téléphone, le menu passe sous le titre ; rien ne déborde.", now - 53 * MIN),
  ],
});
conv("c-approval", "Nettoyage des branches git", now - 50 * MIN, {
  meta: { pick: { connector: "claude", model: "opus" }, folders: ["D:\\work\\shop"], mode: "supervised" },
  roots: [
    root(0, "user", "Supprime les branches locales déjà fusionnées dans main.", now - 52 * MIN),
    root(1, "a1pa", "Je liste d'abord les branches fusionnées, puis je les supprime une par une.", now - 51 * MIN),
    root(2, "work", ran("D:\\work\\shop", "git branch --merged main", 0, "  feature/parser\n  fix/empty-input\n* main"), now - 51 * MIN + 30000),
  ],
  turn: "Running",
  asks: [
    {
      id: "ask-1",
      need: "command",
      tool: "Bash",
      what: "git branch -d feature/login feature/search",
      why: "Le mode Supervisé demande avant chaque commande.",
      input: {},
      covers: { patterns: ["git branch -d:*"] },
    },
  ],
});
// The project's scripts (`scripts.js`): a lint that failed, tests never run, a dev server up; what
// each wrote.
const SCRIPTS = [
  { name: "lint", run: "cargo clippy --workspace" },
  { name: "test", run: "cargo test --workspace" },
  { name: "web", run: "npm run dev -- --port $A1PA_PORT", service: true },
];
const SCRIPT_RUNS = [
  { root: "D:\\work\\shop", name: "lint", state: { Exited: 1 }, started: now - 4 * MIN },
  { root: "D:\\work\\shop", name: "web", service: true, state: "Healthy", port: 41234, started: now - 20 * MIN },
];
const SCRIPT_OUTPUTS = {
  lint: "    Checking shop v0.1.0\nerror: unused variable: `total`\n  --> src/cart.rs:42:9\n   |\n42 |     let total = 0;\n   |         ^^^^^ help: prefix it with an underscore: `_total`\n\nerror: could not compile `shop` due to 1 previous error",
  web: "> shop@1.0.0 dev\n> vite --port 41234\n\n  VITE v6.2.0  ready in 412 ms\n\n  Local:   http://127.0.0.1:41234/",
};
// What the background work below writes, as a dev server and a test watch write it.
const JOB_OUTPUTS = {
  dev: "> vite\n\n  VITE v6.4.1  ready in 412 ms\n\n  Local:   http://localhost:5173/\n  Network: use --host to expose\n\n12:04:31 [vite] page reload src/App.tsx\n12:06:02 [vite] hmr update /src/parse.ts",
  tests: " PASS  tests/parse.test.ts (2 tests)\n FAIL  tests/empty.test.ts\n  Expected: []\n  Received: undefined\n\nTests: 1 failed, 2 passed, 3 total\nWatching for file changes...",
};
conv("c-resumed", "Mise à jour des dépendances", now - 2 * DAY, {
  // A dev server and a test watch left running: their lines over the composer.
  jobs: [
    { id: "dev", kind: "command", what: "npm run dev", since: now - 12 * MIN },
    { id: "tests", kind: "monitor", what: "npx vitest --watch", since: now - 3 * MIN },
  ],
  meta: {
    pick: { connector: "claude", model: "opus" },
    folders: ["D:\\work\\shop"],
    // A goal blocked on the user's answer: its row waits for the user.
    goal: { id: now - 2 * DAY, by: "agent", text: "Mettre à jour les dépendances, tests verts", state: "blocked", round: 1, at: now - 2 * DAY, why: "Il faut la clé du registre privé." },
  },
  roots: [
    root(0, "user", "Mets à jour les dépendances et relance les tests.", now - 2 * DAY),
    root(1, "tool", 'Bash {"command":"cargo update"}', now - 2 * DAY),
    root(2, "echo", "Updating crates.io index", now - 2 * DAY),
    root(3, "note", CUT_NOTES.resumed, now - 2 * DAY + MIN),
    root(4, "a1pa", "Les dépendances sont à jour, et les **tests passent**.", now - 2 * DAY + MIN),
    root(5, "user", "Et la doc, tu peux la régénérer ?", now - 2 * DAY + 2 * MIN),
    root(6, "note", CUT_NOTES.cut, now - 2 * DAY + 3 * MIN),
  ],
});
conv("c-lyon", "Idées pour le week-end à Lyon", now - 26 * 60 * MIN, {
  roots: [root(0, "user", "Trois idées pour un week-end à Lyon en novembre ?", now - 26 * 60 * MIN), root(1, "a1pa", "1. Les traboules du Vieux-Lyon le matin, quand elles sont calmes.\n2. Un bouchon rue Mercière, réservé la veille.\n3. Le musée des Confluences s'il pleut.", now - 26 * 60 * MIN)],
});
conv("c-events", "Architecture du flux d'événements", now - 3 * DAY, {
  meta: { pinned: now - 2 * DAY },
  roots: [root(0, "user", "Comment structurer le flux d'événements de l'app ?", now - 3 * DAY), root(1, "a1pa", "On garde **un seul flux** d'événements, et chaque vue s'y abonne.", now - 3 * DAY)],
});
// On a Kiro agent, in its Spec profile: the profile beside the model on the panel.
conv("c-bench", "Benchmark du parseur Markdown", now - 5 * DAY, {
  meta: { pick: { connector: "kiro", model: "auto" }, profile: ["kiro", "kiro_spec"] },
});
// A turn waiting for its folder, on a drive unplugged: the line names it.
conv("c-gone", "Serveur de bulles", now - 13 * DAY, {
  meta: { folders: ["H:\\bubble-v3-server-233"] },
  roots: [root(0, "user", "Lance le serveur et vérifie la route /health.", now - 9000)],
  turn: { Waiting: { why: "The folder H:\\bubble-v3-server-233 cannot be opened.", until: null, limit: false, in_call: false, folder: "H:\\bubble-v3-server-233" } },
  failure: { kind: "Down", text: "The folder H:\\bubble-v3-server-233 cannot be opened.", connector: "claude" },
});
// That wait stopped: its failure names the folder.
conv("c-gone-stopped", "Serveur de bulles, arrêté", now - 14 * DAY, {
  meta: { folders: ["H:\\bubble-v3-server-233"] },
  roots: [root(0, "user", "Lance le serveur et vérifie la route /health.", now - 9000)],
  failure: { kind: "Down", text: "The folder H:\\bubble-v3-server-233 cannot be opened.", connector: "claude", folder: "H:\\bubble-v3-server-233" },
});
// A turn at work between two steps, before its first word: the waiting line.
conv("c-tests", "Tests de la file hors ligne", now - 12 * DAY, {
  roots: [
    root(0, "user", "Ajoute un test pour la file hors ligne : un envoi pendant une coupure doit partir au retour du réseau.", now - 7000),
    root(1, "tool", 'Read {"file_path":"src/queue.rs"}', now - 5000),
    root(2, "echo", "pub struct Queue {}", now - 5000),
  ],
  turn: "Running",
  todos: [
    { text: "Lire la file hors ligne", state: "done" },
    { text: "Écrire le test de la coupure", state: "doing", doing: "Écriture du test de la coupure" },
    { text: "Lancer la suite", state: "pending" },
  ],
});
conv("c-icons", "Choix du jeu d'icônes", now - 20 * DAY);
// Started fresh from "Choix du jeu d'icônes": its note in the page's words, both links.
conv("c-fresh", "Icônes, la suite", now - 40 * MIN, {
  meta: { carries_on: "c-icons" },
  roots: [
    root(0, "note", `Key points of "Choix du jeu d'icônes", the conversation this one carries on from:

## Décisions
- Un seul jeu, **Lucide**, pour le trait.

## Reste à faire
- Les icônes de la barre de titre.`, now - 40 * MIN),
  ],
});
conv("c-notes", "Notes de lecture : Designing Data-Intensive Applications", now - 60 * DAY);
// A conversation tied to a folder with nothing said yet: "Work in a copy" in its folder sheet.
conv("c-copy", "Nouvelle page produit", now - 70 * MIN, { meta: { pick: { connector: "claude", model: "opus" }, folders: ["D:\\work\\shop"] } });
// One in the copy of a pull request from a fork: its setup waits for the user's word.
const HELD = "C:\\data\\copies\\shop-1a2b3c4d\\calm-heron";
conv("c-held", "Revue de la PR 7", now - 75 * MIN, {
  meta: {
    pick: { connector: "claude", model: "opus" },
    folders: [HELD],
    copy: { repo: "D:\\work\\shop", path: HELD, branch: "pr-7", base: "pr-7", at: "4f2a9c0", named: true, given: true, pr: 7, held: true },
  },
});
conv("c-trash", "Brouillon jeté", now - 2 * DAY, { meta: { trashed: now - DAY } });

// Each with the place the PC numbers it on the Usage page (`usage::order`): grouped by provider,
// a provider's accounts by their week's reset.
const views = () => [
  {
    config: { id: "claude", kind: "anthropic-account", name: "Perso" },
    link: "Connected",
    usage_place: 0,
    usage: { day: "", today: {}, today_micros: 0, total: {}, total_micros: 0, today_compaction_micros: 0, windows: { five_hour: { used: 0.42, resets_at: now + 130 * MIN, seen_at: now }, seven_day_opus: { used: 0.2, resets_at: now + 4 * DAY, seen_at: now } }, plan: "max" },
    limited: null,
    limited_models: {},
    modes: ["plan", "supervised", "edits", "auto", "full"],
    commands: [
      { name: "review", description: "Review a pull request" },
      { name: "compact", description: "Clear conversation history but keep a summary in context" },
    ],
  },
  {
    config: { id: "chatgpt", kind: "chatgpt-account", name: "Boulot" },
    link: "Connected",
    usage_place: 2,
    usage: { day: "", today: {}, today_micros: 0, total: {}, total_micros: 0, today_compaction_micros: 0, windows: { five_hour: { used: 0.86, resets_at: now + 40 * MIN, seen_at: now }, seven_day: { used: 0.35, resets_at: now + 5 * DAY, seen_at: now } }, plan: "pro", resets: 2 },
    limited: null,
    limited_models: { "gpt-6.1-terra": now + 3 * 60 * MIN },
    modes: ["plan", "supervised", "edits", "auto", "full"],
  },
  {
    config: { id: "api", kind: "anthropic-api", name: "Clé API" },
    link: "Connected",
    usage_place: 1,
    usage: { day: "", today: {}, today_micros: 1230000, total: {}, total_micros: 9100000, today_compaction_micros: 0, windows: {}, month: { micros: 38500000, speeds: { fast: 4200000 } } },
    limited: null,
    limited_models: {},
    modes: [],
  },
  {
    config: {
      id: "kiro",
      kind: "agent",
      name: "Kiro",
      agent: {
        command: "kiro-cli",
        args: ["acp"],
        models: [{ id: "auto", name: "Auto" }],
        images: true,
        profiles: [
          { id: "kiro_default", name: "Default", about: "General-purpose agent for everyday coding tasks." },
          { id: "kiro_spec", name: "Spec", about: "Turns an idea into requirements, a design and tasks before any code." },
          { id: "kiro_planner", name: "Plan", about: "Explores the codebase and plans, without changing a file." },
        ],
        profile: "kiro_default",
      },
    },
    link: "Connected",
    usage_place: 4,
    usage: { day: "", today: {}, today_micros: 0, total: {}, total_micros: 0, today_compaction_micros: 0, windows: {} },
    limited: null,
    limited_models: {},
    modes: ["plan", "supervised", "edits", "full"],
  },
  // A Google account's groups, as agy's `/usage` tells them (Claude and GPT not begun).
  {
    config: { id: "google", kind: "google-account", name: "Google" },
    link: "Connected",
    usage_place: 3,
    usage: {
      day: "", today: {}, today_micros: 0, total: {}, total_micros: 0, today_compaction_micros: 0,
      windows: {
        five_hour_3p: { used: 0, seen_at: now },
        five_hour_gemini: { used: 0.03, resets_at: now + 198 * MIN, seen_at: now },
        seven_day_3p: { used: 0, seen_at: now },
        seven_day_gemini: { used: 0.41, resets_at: now + 6 * DAY + 22 * 60 * MIN, seen_at: now },
      },
      plan: "Google AI Pro",
    },
    limited: null,
    limited_models: {},
    modes: ["plan", "supervised", "edits", "full"],
  },
  // The Antigravity agent at the limit its reply said: on Usage while it lasts.
  {
    config: { id: "antigravity", kind: "agent", name: "Antigravity", agent: { command: "agy_acp_server", args: [], models: [{ id: "gemini-4-neon", name: "Gemini 4 Neon" }] } },
    link: "Connected",
    usage_place: 5,
    usage: { day: "", today: {}, today_micros: 0, total: {}, total_micros: 0, today_compaction_micros: 0, windows: { limit: { used: 1, resets_at: now + 5 * DAY + 6 * 60 * MIN, seen_at: now } } },
    limited: now + 5 * DAY + 6 * 60 * MIN,
    limited_models: {},
    modes: ["plan", "supervised", "edits", "full"],
  },
];

// Two ready-made agents changed (`ready`): the Reviewer on a model fixed, the Worker hidden; kept
// as the PC keeps them (`set_ready_agent`), for `ready_now`.
const firstLines = () => [{ name: "reviewer", connector: "chatgpt", model: "gpt-6.1-sol" }, { name: "worker", hidden: true }];
let agentLines = firstLines();

const config = () => ({
  theme: flags.theme,
  ...(flags.lang === "system" ? {} : { language: flags.lang }),
  default_pick: { connector: "claude", model: "opus" },
  connector: views().map((v) => v.config),
  // A preset, first in the picker (`presets`).
  preset: [{ name: flags.lang === "en" ? "Independent review" : "Revue indépendante", connector: "claude", model: "opus", effort: "high", mode: "plan", when: flags.lang === "en" ? "To read a diff without my reasoning" : "Pour relire un diff sans mon raisonnement" }],
  agent: agentLines,
  switch: { enabled: false, order: [], window: {}, daily_micros: {}, return_to_preferred: true },
});

/** Byte ranges of the UTF-8 snippet holding a word's prefix, as the engine gives them. */
function found(snippet, word) {
  const stem = word.toLowerCase().slice(0, 4);
  if (!stem) return [];
  const out = [];
  const low = snippet.toLowerCase();
  let at = low.indexOf(stem);
  while (at >= 0) {
    let end = at;
    while (end < snippet.length && /\p{L}/u.test(snippet[end])) end++;
    end = Math.max(end, at + stem.length);
    const bytes = (s) => Buffer.byteLength(s);
    out.push({ start: bytes(snippet.slice(0, at)), end: bytes(snippet.slice(0, end)) });
    at = low.indexOf(stem, end);
  }
  return out;
}

/** Effort levels as the engine names them in French, least first. */
const LEVELS = [
  { id: "low", label: "bas" },
  { id: "medium", label: "moyen" },
  { id: "high", label: "élevé" },
  { id: "xhigh", label: "très élevé" },
  { id: "max", label: "max" },
];

/** The models of each connector, by its id, as the engine lists them in the `Phone` line. */
const MODELS = {
  claude: [
    // As an account's offer lists them: the models it resolves to, the conversations' picks on
    // the aliases (`aka`).
    {
      id: "claude-opus-5-5",
      label: "Opus 5.5",
      about: "Opus 5.5: best for everyday, complex tasks",
      aka: ["opus", "default"],
      speeds: [
        { id: "fast", label: "Rapide", price: "Rapide est payé sur les crédits d'usage du compte, hors des limites du plan." },
      ],
      efforts: LEVELS,
      effort: "medium",
    },
    { id: "claude-sonnet-5-5", label: "Sonnet 5.5", aka: ["sonnet"], efforts: LEVELS, effort: "medium" },
    { id: "claude-haiku-5-5", label: "Haiku 5.5", about: "Fastest for quick answers", aka: ["haiku"] },
  ],
  chatgpt: [
    {
      id: "gpt-6.1-sol",
      label: "GPT-6.1 Sol",
      speeds: [
        { id: "fast", label: "Rapide", price: "Rapide compte 2,5 fois l'usage du plan, 2 fois sur des crédits achetés." },
        { id: "ultrafast", label: "Ultra rapide", price: "Ultra rapide compte 8 fois l'usage du plan, 6 fois sur des crédits achetés." },
      ],
    },
    { id: "gpt-6.1-terra", label: "GPT-6.1 Terra" },
    // Searches a conversation's memory on its own from the high effort only (`Model::recalls_from`).
    { id: "gpt-6-luna", label: "GPT-6 Luna", efforts: LEVELS, effort: "medium", recall: "high" },
  ],
  api: [
    { id: "claude-opus-5-5", label: "Opus 5.5" },
    { id: "claude-sonnet-5-5", label: "Sonnet 5.5" },
    { id: "claude-haiku-5-5", label: "Haiku 5.5" },
  ],
  kiro: [{ id: "auto", label: "Auto", efforts: LEVELS.slice(0, 3), effort: "medium" }],
};

const listed = (c) => [c.meta, c.queueIds];
const byId = (id) => convs.find((c) => c.meta.id === id);

function session(ws) {
  const hs = new C.PcHandshake({ pcSecret: PC_SECRET });
  let phase = "hello";
  let s = null;
  const lines = new Lines();
  const timers = [];
  const say = (obj) => {
    if (!s || ws.closed) return;
    for (const r of s.seal(new TextEncoder().encode(JSON.stringify(obj) + "\n"))) ws.binary(r);
  };
  const later = (ms, fn) => timers.push(setTimeout(fn, ms));
  ws.onclose = () => timers.forEach(clearTimeout);
  ws.onbinary = (bytes) => {
    if (phase === "hello") {
      if (flags.stall) return;
      try {
        hs.hello(bytes);
      } catch (_) {
        return ws.close(4100);
      }
      ws.binary(hs.welcome(!flags.refuse));
      phase = flags.refuse ? "refused" : "confirm";
      return;
    }
    if (phase === "confirm") {
      if (!hs.confirm(bytes)) return ws.close(1008);
      s = hs.session();
      ws.binary(s.sealReady());
      phase = "ready";
      return;
    }
    if (phase !== "ready") return;
    let ev;
    try {
      ev = s.open(bytes);
    } catch (_) {
      return ws.close(1008);
    }
    if (ev.kind !== "data") return;
    for (const l of lines.push(ev.bytes)) handle(JSON.parse(l));
  };

  function handle(msg) {
    if (msg === "Beat") return say("Beat");
    if (msg.a1pa) {
      say({ Phone: { lan: [`127.0.0.1:${PORT}`], relay: null, models: MODELS } });
      say({ Welcome: { config: config() } });
      say({ List: convs.map(listed) });
      say({ Event: { Connectors: views() } });
      say({ Event: { Worklists: WORKLISTS } });
      say({ Event: { Scripts: SCRIPT_RUNS } });
      say({ Event: { Projects: PROJECTS } });
      for (const c of convs) {
        if (c.turn) say({ Event: { Turn: { id: c.meta.id, state: c.turn } } });
        if (c.stream) say({ Event: { Delta: { id: c.meta.id, thought: false, text: c.stream } } });
        for (const a of c.asks) say({ Event: { Approval: { id: c.meta.id, approval: a } } });
        if (c.failure) say({ Event: { Failure: { id: c.meta.id, failure: c.failure } } });
        for (const spread of c.spreads) say({ Event: { Context: { id: c.meta.id, spread } } });
        if (c.jobs.length) say({ Event: { Jobs: { id: c.meta.id, jobs: c.jobs } } });
        if (c.todos.length) say({ Event: { Todos: { id: c.meta.id, todos: c.todos } } });
        for (const a of c.agents) if (a.row.ended === null) say({ Event: { CliAgent: { id: c.meta.id, agent: a.row } } });
      }
      return;
    }
    const { n, command } = msg;
    const [name] = Object.keys(command);
    const a = command[name];
    const reply = (value = null) => say({ Reply: { n, value } });
    const c = a && a.id ? byId(a.id) : null;
    switch (name) {
      case "open":
        reply(c ? c.draft : "");
        if (c) say({ Event: { Opened: { id: a.id, count: c.roots.length } } });
        return;
      case "load":
        if (c) say({ Event: { Messages: { id: a.id, from: a.from, roots: c.roots.slice(a.from, a.to) } } });
        return reply();
      case "search": {
        const word = (a.query || "").trim().split(/s+/)[0] || "";
        const hit = (conversation, index, kind, date, snippet) => ({ conversation, index, kind, date, snippet, found: found(snippet, word) });
        return reply({
          hits: [
            hit("c-migration", 0, "user", now - 6 * MIN, "On doit migrer notre base MySQL vers Postgres sans couper le service."),
            hit("c-migration", 3, "a1pa", now - 5 * MIN, "…une fois les compteurs égaux, on bascule les lectures, puis la migration des écritures…"),
            hit("c-notes", 0, "user", now - 60 * DAY, "Chapitre 4 : l'évolution des schémas et la migration des données…"),
          ].filter((h) => h.found.length),
          partial: false,
        });
      }
      case "send_answer":
      case "send": {
        if (!c) return reply();
        if (c.turn) {
          c.meta.queue.push(a.text);
          c.queueIds.push(200 + c.queueIds.length);
          say({ Metas: { set: [listed(c)], gone: [] } });
          return reply();
        }
        const i = c.roots.length;
        const r = root(i, "user", a.text, Date.now());
        c.roots.push(r);
        c.meta.updated = Date.now();
        say({ Event: { Logged: { id: c.meta.id, roots: [r] } } });
        say({ Metas: { set: [listed(c)], gone: [] } });
        reply();
        c.turn = "Running";
        say({ Event: { Turn: { id: c.meta.id, state: "Running" } } });
        const answer = "D'accord. Je regarde ça tout de suite et je reviens vers toi avec une proposition **concrète**, étape par étape.";
        const words = answer.split(/(?<= )/);
        words.forEach((w, k) => later(60 * (k + 1), () => say({ Event: { Delta: { id: c.meta.id, thought: false, text: w } } })));
        later(60 * (words.length + 2), () => {
          c.turn = null;
          // A message that asks for it fails, as a refusal would: the failure's mark.
          if (a.text.includes("#refus")) {
            say({ Event: { Failure: { id: c.meta.id, failure: { kind: "Refused", text: "The model refused this request.", connector: "claude" } } } });
          } else {
            const rr = root(c.roots.length, "a1pa", answer, Date.now());
            c.roots.push(rr);
            say({ Event: { Logged: { id: c.meta.id, roots: [rr] } } });
          }
          say({ Event: { Turn: { id: c.meta.id, state: "Idle" } } });
        });
        return;
      }
      case "unqueue": {
        const k = c ? c.queueIds.indexOf(a.q) : -1;
        if (k < 0) return reply(null);
        const [text] = c.meta.queue.splice(k, 1);
        c.queueIds.splice(k, 1);
        say({ Metas: { set: [listed(c)], gone: [] } });
        return reply({ text, files: [] });
      }
      // Files joined to a draft: kept by their bytes' length and name, given back by id.
      case "put_file": {
        const id = (a.data.length.toString(16) + "0".repeat(32)).slice(0, 32);
        files.set(id, a.data);
        return reply([id, a.name]);
      }
      case "attach":
      case "add_files":
      case "remove_file":
        if (c) {
          const had = c.meta.files || [];
          if (name === "attach") c.meta.files = a.files;
          else if (name === "add_files") c.meta.files = [...had, ...a.files.filter((f) => !had.some((g) => g[0] === f[0]))];
          else c.meta.files = had.filter((f) => f[0] !== a.file);
          say({ Metas: { set: [listed(c)], gone: [] } });
        }
        return reply();
      case "file":
      case "picture":
        return reply(files.get(a.id) || null);
      case "stop":
        if (c) {
          c.turn = null;
          c.stream = "";
          say({ Event: { Turn: { id: c.meta.id, state: "Idle" } } });
        }
        return reply();
      case "answer":
        if (c) {
          c.asks = c.asks.filter((x) => x.id !== a.approval);
          say({ Event: { Approved: { id: c.meta.id, approval: a.approval, decision: a.decision } } });
        }
        return reply();
      case "set_pick":
      case "set_mode":
      case "set_profile":
      case "rename":
      case "trash":
      case "restore":
        if (c) {
          if (name === "set_pick") c.meta.pick = a.pick;
          if (name === "set_mode") c.meta.mode = a.mode || undefined;
          if (name === "set_profile") c.meta.profile = a.profile && c.meta.pick ? [c.meta.pick.connector, a.profile] : undefined;
          if (name === "rename") c.meta.title = a.title;
          if (name === "trash") c.meta.trashed = Date.now();
          if (name === "restore") delete c.meta.trashed;
          say({ Metas: { set: [listed(c)], gone: [] } });
        }
        return reply();
      // "Always": the rule as the engine writes it, in the conversation's folder.
      case "always":
        return reply({ Ok: { path: "C:\\work\\app\\AGENTS.md", line: "- When asked ...", made_file: true, made_section: true } });
      case "always_undo":
        return reply(true);
      case "create_as":
      case "create_in": {
        const made = byId(a.id) || conv(a.id, "", Date.now());
        if (a.folders) made.meta.folders = a.folders;
        say({ Metas: { set: [listed(made)], gone: [] } });
        return reply(made.meta);
      }
      case "job_output":
        return reply(c ? JOB_OUTPUTS[a.job] || "" : null);
      // A conversation's CLI's own subagents: their rows, and one's thread.
      case "cli_agents":
        return reply(c ? c.agents.map((x) => x.row) : []);
      case "cli_agent": {
        const found = c && c.agents.find((x) => x.row.call === a.call);
        return reply(found ? { agent: found.row, entries: found.entries } : null);
      }
      // The project's scripts of a conversation in a folder; one started runs at once, one stopped
      // says so.
      case "scripts":
        return reply(c && c.meta.folders && c.meta.folders.length ? { Ok: { root: c.meta.folders[0], scripts: SCRIPTS } } : { Err: "NoFolder" });
      case "start_script":
      case "stop_script": {
        const s = SCRIPTS.find((x) => x.name === a.name);
        if (!s || !c) return reply({ Err: { NoScript: a.name } });
        const r = { root: c.meta.folders[0], name: s.name, service: !!s.service, state: name === "stop_script" ? "Stopped" : "Running", port: s.service ? 41234 : null, started: Date.now() };
        const k = SCRIPT_RUNS.findIndex((x) => x.name === s.name);
        if (k >= 0) SCRIPT_RUNS[k] = r;
        else SCRIPT_RUNS.push(r);
        say({ Event: { Scripts: SCRIPT_RUNS } });
        return reply(name === "stop_script" ? null : { Ok: r });
      }
      case "script_output":
        if (!SCRIPT_RUNS.some((r) => r.name === a.name)) return reply(null);
        return reply(a.seen === 1 ? { seq: 1 } : { seq: 1, text: SCRIPT_OUTPUTS[a.name] || "" });
      // What a conversation took since it began: an API key's turns and its summaries.
      case "used": {
        const share = (input, read, write, output, micros) => ({ tokens: { input, cache_read: read, cache_write: write, output }, micros });
        const turns = share(42_000, 1_180_000, 61_000, 38_000, 1_870_000);
        const summaries = share(9_000, 140_000, 12_000, 7_000, 160_000);
        const total = share(51_000, 1_320_000, 73_000, 45_000, 2_030_000);
        return reply(c ? { total, turns, summaries, other: share(0, 0, 0, 0, 0), priced: true } : null);
      }
      case "stop_jobs":
        if (c) {
          c.jobs = a.job ? c.jobs.filter((j) => j.id !== a.job) : [];
          say({ Event: { Jobs: { id: c.meta.id, jobs: c.jobs } } });
        }
        return reply();
      case "set_draft":
        if (c) c.draft = a.draft;
        return reply();
      // The work lists' sheet: an item added, a change, the list started or paused, a new list.
      case "worklist_add":
      case "worklist_edit":
      case "worklist_run":
      case "worklist_new": {
        const l = WORKLISTS.find((x) => x.id === a.list);
        let value = null;
        if (name === "worklist_new") {
          value = `wl-${WORKLISTS.length + 1}`;
          WORKLISTS.push({ id: value, title: a.title, project: a.project, items: [], running: false, parallel: 2, made: now, changed: now, trashed: false, next: 1 });
        } else if (l && name === "worklist_add") {
          value = l.next++;
          l.items.push(witem(value, a.item.title, "todo"));
        } else if (l && name === "worklist_run") {
          l.running = a.on;
        } else if (l && a.edit.State) {
          const i = l.items.find((x) => x.id === a.edit.State.item);
          if (i) i.state = a.edit.State.state;
        } else if (l && a.edit.Remove) {
          l.items = l.items.filter((x) => x.id !== a.edit.Remove.item);
        } else if (l && a.edit.Trash !== undefined) {
          l.trashed = a.edit.Trash;
        }
        say({ Event: { Worklists: WORKLISTS } });
        return reply(value);
      }
      // "Work in a copy": the copy made a moment later, its setup's one failing step said.
      case "work_in_copy": {
        if (!c) return reply({ Err: "NotRepo" });
        const copy = { repo: c.meta.folders[0], path: "C:\\data\\copies\\shop-1a2b3c4d\\bright-otter", branch: "a1pa/bright-otter", base: "origin/main", at: "4f2a9c0" };
        setTimeout(() => {
          c.meta.copy = copy;
          c.meta.folders = [copy.path, ...c.meta.folders.slice(1)];
          say({ Metas: { set: [listed(c)], gone: [] } });
          reply({ Ok: { copy, failed: [{ line: "sh scripts/setup.sh", why: { Exit: 1 }, said: "npm ERR! Missing script: setup" }] } });
        }, 600);
        return;
      }
      case "prepare_copy":
        if (c && c.meta.copy) {
          c.meta.copy = { ...c.meta.copy, held: false };
          say({ Metas: { set: [listed(c)], gone: [] } });
        }
        return reply({ Ok: [] });
      // One folder untied (the "+" menu's folder sheet).
      case "remove_folder":
        if (c) {
          c.meta.folders = (c.meta.folders || []).filter((f) => f !== a.folder);
          say({ Metas: { set: [listed(c)], gone: [] } });
        }
        return reply();
      // What is said of a project, whole, or its development alone, kept as the PC keeps it and
      // told back (cutover, the folder sheet's rows).
      case "set_project":
        if (Object.keys(a.state || {}).length) PROJECTS.states[a.key] = a.state;
        else delete PROJECTS.states[a.key];
        say({ Event: { Projects: PROJECTS } });
        return reply();
      case "set_project_dev": {
        const state = { ...(PROJECTS.states[a.key] || {}) };
        if (a.dev) state.dev = true;
        else delete state.dev;
        if (Object.keys(state).length) PROJECTS.states[a.key] = state;
        else delete PROJECTS.states[a.key];
        say({ Event: { Projects: PROJECTS } });
        return reply();
      }
      case "set_unreleased":
        if (c) {
          if (a.on) c.meta.unreleased = true;
          else delete c.meta.unreleased;
          say({ Metas: { set: [listed(c)], gone: [] } });
        }
        return reply();
      // The folders a conversation works in, all at once (the "+" menu's folder sheet).
      case "set_folders":
        if (c) {
          c.meta.folders = a.folders;
          say({ Metas: { set: [listed(c)], gone: [] } });
        }
        return reply();
      // The files of a conversation's folders an `@` finds: a few of a shop's, by their letters
      // in order (the engine's ranking is its own; the page shows what it is given).
      case "files_in": {
        if (!c || !(c.meta.folders || []).length) return reply({ rows: [], agent: false });
        const typed = a.query.split("#")[0].toLowerCase();
        const holds = (p) => {
          let k = 0;
          for (const ch of p.toLowerCase()) if (ch === typed[k]) k++;
          return k === typed.length;
        };
        const rows = SHOP_FILES.filter(holds).slice(0, a.most);
        return reply({ rows, written: rows, agent: false });
      }
      // A file picked under the `@`: kept as a text file named by its path and lines.
      case "file_picked": {
        if (!a.join) return reply(null);
        const name = a.lines ? `${a.path}:${a.lines[0]}-${a.lines[1]}` : a.path;
        const id = ("f" + name.length.toString(16) + "0".repeat(32)).slice(0, 32);
        files.set(id, Buffer.from(`// ${name}
`).toString("base64"));
        return reply([id, name]);
      }
      // Another conversation's memory as a text file: its title and a few lines.
      case "context": {
        const from = byId(a.from);
        if (!from) return reply(null);
        const form = a.shape === "points" ? "points clés" : "vue";
        return reply({ name: `${from.meta.title}, ${form}.md`, text: "Key points:\n\nOn migre par réplication logique." });
      }
      // An agent's line changed: in its place, gone once it holds its name only.
      case "set_ready_agent": {
        const c = a.changed;
        const at = agentLines.findIndex((x) => x.name === c.name);
        const kept = Object.keys(c).length > 1 ? [c] : [];
        agentLines = at < 0 ? [...agentLines, ...kept] : [...agentLines.slice(0, at), ...kept, ...agentLines.slice(at + 1)];
        return reply(null);
      }
      // What the ready-made agents run on now for a new conversation, as the PC finds it
      // (`ready_now`): a model fixed, else the Explorer on the light model and the others on the
      // best one of the conversation's connector.
      case "ready_now": {
        if (flags.stallready) return;
        const rule = { explorer: "claude-haiku-5-5", planner: "claude-opus-5-5", reviewer: "claude-opus-5-5", worker: "opus" };
        return reply(
          Object.entries(rule).map(([name, model]) => {
            const c = agentLines.find((x) => x.name === name);
            const fixed = c && c.connector && c.model ? { connector: c.connector, model: c.model } : { connector: "claude", model };
            return { name, pick: flags.noready ? null : { ...fixed, effort: null, speed: null } };
          }),
        );
      }
      // The settings' Analytics: a year of days, busier on weekdays, and the conversations
      // that used the most.
      case "analytics": {
        const today = Math.floor((Date.now() - new Date().getTimezoneOffset() * 60000) / DAY);
        const monday = today - ((new Date(today * DAY).getUTCDay() + 6) % 7);
        const first = monday - 52 * 7;
        const days = [];
        let seed = 7;
        for (let d = first; d <= today; d++) {
          seed = (seed * 1103515245 + 12345) % 2147483648;
          const wd = (new Date(d * DAY).getUTCDay() + 6) % 7;
          if (seed % 10 < (wd >= 5 ? 6 : 1)) continue;
          const n = (seed % 1000) * 2000 * (0.4 + (d - first) / 400);
          days.push({ day: d, share: { tokens: { input: n / 50, cache_read: n, cache_write: n / 20, output: n / 40 }, micros: 0 } });
        }
        const share = (n, m) => ({ tokens: { input: n / 50, cache_read: n, cache_write: n / 20, output: n / 40 }, micros: m });
        // Each one's agents' time, by part (ms): builds, writes, reads, other commands, thinks.
        const min = 60000;
        const top = [
          { id: "c1", title: "Plan de migration vers Postgres", trashed: false, share: share(9500000, 1060000), time: [38 * min, 71 * min, 14 * min, 3 * min, 22 * min] },
          { id: "c2", title: "Refactor du module de paiement", trashed: false, share: share(6900000, 500000), time: [96 * min, 40 * min, 9 * min, 2 * min, 15 * min] },
          { id: "c3", title: "Notes de lecture : Dune", trashed: true, share: share(2100000, 0), time: [0, 0, 0, 0, 12 * min] },
        ];
        const rank = a.rank === "Build" ? "Build" : "Tokens";
        const ranked = rank === "Build" ? top.filter((c) => c.time[0] > 0).sort((x, y) => y.time[0] - x.time[0]) : top;
        return reply({
          today, first, days, from: today - 29, to: today,
          total: share(42000000, 4320000), saved_micros: 6150000, by_model: [], turns: share(40000000, 4320000), summaries: share(2000000, 0), other: share(0, 0),
          top: ranked, rank, time: [6 * 60 * min + 32 * min, 8 * 60 * min + 8 * min, 103 * min, 33 * min, 224 * min],
          reviews: { started: 14, findings: 23, addressed: 17 },
        });
      }
      case "templates":
        return reply([{ name: "revue", about: "Relire la branche en cours", model: null, body: "Relis la branche en cours." }]);
      case "project_icon":
        // One project with its own icon (a1pa's, for the screenshots); the others show their initial.
        if (a.key === "C:\\work\\app") return reply({ format: "Svg", data: fs.readFileSync(path.join(web, "icon.svg")).toString("base64") });
        return reply(null);
      // The shared browser: one page of an agent's, in the user's Brave (or as `serving` says).
      case "browser_state":
        return reply([{ number: 1, title: flags.lang === "en" ? "Test page" : "Page d'essai", url: "http://127.0.0.1:5173/", loading: false, controlled: false, recording: false, zoom: 1, appearance: 0, serial: 0, width: 0, height: 0, jpeg: null }]);
      case "browser_installing":
        return reply(null);
      case "browser_serving":
        return reply(flags.serving === "asking" ? { Asking: "Brave" } : flags.serving === "own" ? { Own: "Brave" } : { User: "Brave" });
      default:
        return reply();
    }
  }
}

/** The list's projects as the PC finds and names them (`projects.rs`): none said yet. */
const PROJECTS = { keys: {}, states: {} };

/** Files joined to drafts on the phone, by id, as base64. */
const files = new Map();
// The files of the shop's folder, as git would list them.
const SHOP_FILES = [
  "src/checkout/cart.ts",
  "src/checkout/cart.test.ts",
  "src/checkout/payment/stripe-webhook.ts",
  "src/catalog/product-page.tsx",
  "src/catalog/search.ts",
  "docs/checkout.md",
  "package.json",
  "README.md",
];

/** A soft gradient as a PNG, as an image model's picture stands in on the screenshots: each row
 * its filter byte then its pixels, deflated, in chunks that each carry their CRC-32. */
function gradientPng(w, h) {
  const crcTable = Array.from({ length: 256 }, (_, n) => {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    return c >>> 0;
  });
  const crc = (buf) => {
    let c = 0xffffffff;
    for (const b of buf) c = crcTable[(c ^ b) & 0xff] ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
  };
  const chunk = (type, data) => {
    const len = Buffer.alloc(4);
    len.writeUInt32BE(data.length);
    const body = Buffer.concat([Buffer.from(type), data]);
    const sum = Buffer.alloc(4);
    sum.writeUInt32BE(crc(body));
    return Buffer.concat([len, body, sum]);
  };
  const raw = Buffer.alloc((w * 3 + 1) * h);
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const at = y * (w * 3 + 1) + 1 + x * 3;
      raw[at] = 120 + Math.floor(x / 4);
      raw[at + 1] = 90 + Math.floor(y / 3);
      raw[at + 2] = 200 - Math.floor(x / 8);
    }
  }
  const head = Buffer.alloc(13);
  head.writeUInt32BE(w, 0);
  head.writeUInt32BE(h, 4);
  head.set([8, 2, 0, 0, 0], 8);
  const sig = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  return Buffer.concat([sig, chunk("IHDR", head), chunk("IDAT", zlib.deflateSync(raw)), chunk("IEND", Buffer.alloc(0))]);
}
files.set(MADE_IMAGE, gradientPng(256, 256).toString("base64"));
for (const [k, [w, h]] of [[320, 200], [320, 200], [205, 295], [98, 211]].entries()) files.set(SHOWN[k], gradientPng(w, h).toString("base64"));

const server = http.createServer(serve);
server.on("upgrade", (req, sock) => {
  if (!req.url.startsWith("/ws") || flags.nows) return sock.destroy();
  const key = req.headers["sec-websocket-key"];
  const accept = crypto.createHash("sha1").update(key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").digest("base64");
  sock.write(`HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ${accept}\r\n\r\n`);
  session(new Socket(sock));
});
server.listen(PORT, "127.0.0.1", () => console.log(`mock PC on http://127.0.0.1:${PORT}/ (pairing: /__mock/pairing)`));
