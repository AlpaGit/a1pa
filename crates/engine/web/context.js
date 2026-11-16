// Where the context goes, on the phone (item 41), as the window's inspector and the terminal's
// dialog say it: the kinds of call told (a turn, a compaction, a title...), one chosen; its parts
// in one bar against the model's window, a row a part with its bytes, its tokens in the last call
// and the average of this run's calls, the skills, the memory's levels and the instruction files
// under theirs, the room left, then what the provider counted and the rate the bytes were made
// tokens at. Told by the PC's engine (`EngineEvent::Context`): nothing is weighed here. The words
// are the engine's (`context::said`), its lines written the same (`said::under`, `said::summary`).
// At its head, what the conversation took since it began (`tally::said::used`), read once the
// sheet opens.

import { S, call, onChange } from "./state.js";
import { openSheet } from "./sheet.js";
import { bytes, dollars, el, fill, hundredths, language, t, tokens } from "./ui.js";

/** The parts in the order a request carries them (`said::ORDER`). */
const ORDER = ["system", "skills", "tools", "instructions", "agent", "rules", "subjects", "memory", "state", "messages", "files", "changes", "source", "task"];
/** The kinds of call, in the order they are offered (`Call::ALL`). */
const CALLS = ["turn", "compaction", "summary", "title", "commit", "side", "review", "resolve"];

/** A part's step of the theme's ramp (`said::step`). */
function step(p) {
  if (p === "memory") return 0;
  if (["messages", "files", "source", "changes"].includes(p)) return 1;
  if (p === "instructions" || p === "rules") return 2;
  if (p === "agent" || p === "subjects") return 3;
  return 4;
}

/** The last spread of each kind told for conversation `id`. */
function spreadsOf(id) {
  const th = S.threads.get(id);
  return (th && th.spreads) || [];
}

const share = (s, p) => s.shares.find((x) => x.part === p) || { bytes: 0, tokens: 0 };
const weighed = (s) => s.shares.filter((x) => x.part !== "agent").reduce((n, x) => n + x.tokens, 0);
const used = (s) => (s.counted ? s.counted.first : weighed(s));

/** The one line over the model: the turn's context (`said::summary`). */
export function contextLine(id) {
  const s = spreadsOf(id).find((x) => x.call === "turn");
  if (!s) return null;
  const memory = share(s, "memory").tokens;
  const vars = { used: tokens(used(s)), window: tokens(s.window), memory: tokens(memory), messages: tokens(share(s, "messages").tokens) };
  // Without a view of the memory (Smart-Compact off), the history is in the messages.
  const key = "context.line" + (memory > 0 ? "" : "_no_memory") + (s.window > 0 ? "" : "_no_window");
  return t(key, vars);
}

/** The line under the table: what was counted, else that the figures are estimates, then the
 *  rate (`said::under`). */
function under(s) {
  let line;
  if (!s.counted) line = t("context.estimated");
  else {
    const c = s.counted;
    // Nothing written to the cache said as nothing: an implicit cache never writes it.
    line = t(c.wrote > 0 ? "context.counted" : "context.counted_read", { all: tokens(c.first), read: tokens(c.read), wrote: tokens(c.wrote) });
    if (c.last > c.first) line += " " + t("context.steps", { n: tokens(c.last - c.first) });
    line += " " + t("context.last_context", { n: tokens(c.last) });
    if (c.traffic) line += " " + t("context.main_traffic", { traffic: trafficLine(c.traffic) });
    if (c.reported_only) line += " " + t("context.reported_only");
    if (share(s, "agent").tokens === 0) line += " " + t("context.weighed_was", { n: tokens(weighed(s)) });
  }
  const rate = s.rate || { centi: 330, learned: false };
  return line + " " + t(rate.learned ? "context.rate_learned" : "context.rate_start", { n: hundredths(rate.centi) });
}

/** Observed request volume (`context::said::traffic_line`), never a quota estimate. */
export function trafficLine(totals) {
  const u = totals.usage;
  const input = u.input + u.cache_read + u.cache_write;
  let line = t("context.traffic", {
    requests: totals.requests,
    input: tokens(u.input), read: tokens(u.cache_read), write: tokens(u.cache_write), output: tokens(u.output),
    percent: input ? Math.floor(u.cache_read * 100 / input) : 0, peak: tokens(totals.peak),
  });
  if (totals.incomplete > 0) line += " " + t("context.incomplete_output", { n: totals.incomplete });
  return line;
}

/** A level's name (`said::level_name`). */
function levelName(l) {
  return l === 0 ? t("context.level_one") : t("context.level", { n: 2 ** l });
}

/** A row: its name, its bytes, its tokens in the last call, their average. */
function row(name, figures, cls) {
  return el("div.context-row" + (cls || ""), null, name, ...figures.map((f) => el("span.context-figure", { text: f })));
}

/** The spread `s`, and the kinds told to choose between. */
function body(s, kinds, choose) {
  const avg = (p) => (s.average.find((x) => x.part === p) || { tokens: 0 }).tokens;
  // No average yet (a first call not counted): its column says nothing.
  const averaged = s.average.length > 0;
  // The track is the window, or what was counted or weighed (with what the CLI adds) when more.
  const whole = Math.max(s.window, used(s), s.shares.reduce((n, x) => n + x.tokens, 0), 1);
  const choice =
    kinds.length > 1
      ? el(
          "div.orders.context-calls",
          null,
          kinds.map((c) =>
            el(
              "button.secondary-btn.order" + (c === s.call ? ".on" : ""),
              { type: "button", "aria-pressed": c === s.call ? "true" : "false", onclick: () => choose(c) },
              t("context.call_" + c),
            ),
          ),
        )
      : null;
  // The parts against the window: each as wide as its share, the rest the track's.
  const bar = el(
    "div.context-bar",
    null,
    ORDER.filter((p) => share(s, p).tokens > 0).map((p) => el("span.part.part-" + step(p), { style: `width:${((share(s, p).tokens / whole) * 100).toFixed(2)}%` })),
  );
  const rows = [row(el("span"), [t("context.bytes_head"), t(s.call === "turn" ? "context.last_turn" : "context.last_call"), t("context.on_average")], ".head")];
  for (const p of ORDER) {
    const sh = share(s, p);
    if (sh.tokens === 0 && avg(p) === 0) continue;
    const name = el("span.context-name", null, el("span.swatch.part-" + step(p)), " ", t("context.part_" + p));
    rows.push(row(name, [sh.bytes > 0 ? bytes(sh.bytes) : "", tokens(sh.tokens), averaged ? tokens(avg(p)) : ""]));
    const detail = (label, b, n) => row(el("span.context-name.detail", { text: label }), [bytes(b), tokens(n), ""], ".faint");
    if (p === "skills") for (const k of s.skills) rows.push(detail(t(k.whole ? "context.skill_whole" : "context.skill_named", { name: k.name }), k.bytes, k.tokens));
    if (p === "memory") for (const l of s.levels) rows.push(detail(levelName(l.level), l.bytes, l.tokens));
    if (p === "instructions") {
      const all = used(s);
      for (const f of s.instructions) {
        // Its end tells a file apart on a narrow screen: its folder and its name.
        const path = f.path.split(/[\\/]/).slice(-2).join("/");
        const name = all > 0 ? t("context.file_share", { name: path, p: Math.min(100, Math.ceil((f.tokens * 100) / all)) }) : path;
        rows.push(detail(name, f.bytes, f.tokens));
      }
    }
  }
  const left = s.window - used(s);
  if (left > 0) rows.push(row(el("span.context-name", { text: t("context.free") }), ["", tokens(left), ""], ".faint"));
  return [choice, bar, el("div.context-rows", null, rows), el("p.faint.context-under", { text: under(s) })];
}

/** The sheet open, to draw again as what it shows changes. */
let open = null;

onChange((dirty) => {
  if (open && open.box.isConnected && dirty.has("context:" + open.id)) {
    open.draw();
    open.readUsed();
  }
});

/** What each conversation used, as last read: shown at once when its sheet opens again. */
const usedOf = new Map();

/** What a conversation used, in one line (`tally::said::used`). */
function usedLine(u) {
  const k = u.total.tokens;
  const input = k.input + k.cache_read + k.cache_write;
  if (input + k.output === 0 && u.total.micros === 0) return t("analytics.used_none");
  let out = t("analytics.used_tokens", { n: tokens(input + k.output) });
  if (input > 0 && k.cache_read + k.cache_write > 0) {
    const share = t("analytics.percent", { n: Math.floor((k.cache_read * 100) / input) });
    out += ", " + t("analytics.used_cached", { n: share });
  }
  if (u.priced) {
    const cost = dollars(u.total.micros);
    out += ", " + (u.unpriced ? t("analytics.some_unpriced", { cost }) : cost);
  }
  return out;
}

/** Where its tokens went, past its turns (`tally::said::used_parts`); empty for turns alone. */
function usedParts(u) {
  const total = (s) => s.tokens.input + s.tokens.cache_read + s.tokens.cache_write + s.tokens.output;
  // The conversations it started and its reviews, in its total (a newer PC's fields).
  const zero = { tokens: { input: 0, cache_read: 0, cache_write: 0, output: 0 } };
  const subs = u.subchats || zero;
  const reviews = u.reviewers || zero;
  if (!total(u.summaries) && !total(u.other) && !total(subs) && !total(reviews)) return "";
  const sep = language() === "fr" ? " : " : ": ";
  return [
    ["analytics.purpose_turns", u.turns],
    ["analytics.used_summaries", u.summaries],
    ["analytics.purpose_other", u.other],
    ["analytics.used_subchats", subs],
    ["analytics.used_reviews", reviews],
  ]
    .filter(([, s]) => total(s) > 0)
    .map(([name, s]) => t(name) + sep + tokens(total(s)))
    .join(", ");
}

/** Opens where conversation `id`'s context goes. */
export function openContext(id) {
  const box = el("div.context");
  let chosen = "turn";
  const head = () => {
    const used = usedOf.get(id);
    if (!used) return [];
    const parts = usedParts(used);
    return [el("div.context-used", el("p", { text: usedLine(used) }), parts ? el("p.faint", { text: parts }) : null)];
  };
  // Read now, and again when a call of the conversation ends while the sheet shows.
  const readUsed = () =>
    call("used", { id }, (u) => {
      if (!u) return;
      usedOf.set(id, u);
      if (open && open.box === box) draw();
    });
  const draw = () => {
    const all = spreadsOf(id);
    const kinds = CALLS.filter((c) => all.some((s) => s.call === c));
    const s = all.find((x) => x.call === chosen) || all.find((x) => x.call === "turn") || all.find((x) => x.call === kinds[0]);
    if (!s) return fill(box, ...head(), el("p.faint", { text: t("context.nothing") }));
    fill(box, ...head(), ...body(s, kinds, (c) => {
      chosen = c;
      draw();
    }));
  };
  open = { id, box, draw, readUsed };
  draw();
  openSheet(t("context.title"), box);
  readUsed();
}
