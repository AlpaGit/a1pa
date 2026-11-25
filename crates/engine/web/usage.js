// The Usage and Analytics pages on the phone, in one sheet from the list's header: what each
// account and key has left (its windows, its next reset, a key's spending), a ChatGPT account's
// banked resets ("Use a reset": a 5 s countdown with "Undo" first, never spent on its own), the
// ready-made agents (the phone's part of the settings, `ready.js`), then the year's days, darker with
// use, where the agents' time went, and the conversations that used the most or built and tested
// longest, each with its agents' time as a small bar (a tap opens one). Read from the PC's
// engine: nothing is computed here but the drawing.

import { el, fill, t, count, cost, duration, dollars, language, modelLabel, tokens } from "./ui.js";
import { S, call } from "./state.js";
import { openSheet, closeSheet, toast } from "./sheet.js";
import { readyBlock } from "./ready.js";
import { limitsBlock } from "./subagent_limits.js";

const DAY = 86400000;

/** A window's name, in full ("5 hours", "Opus, 7 days"), as the window says it
 *  (`usage::said::window`): a name it knows, a model's week or limit, a length. */
function windowName(name) {
  const named = t("window." + name);
  if (named !== "window." + name) return named;
  const week = name.match(/^seven_day_overage_included:(.+)$/);
  if (week) return t("usage.window_week", { model: modelLabel(week[1]) });
  const limit = name.match(/^limit:(.+)$/);
  if (limit) return t("usage.window_limit", { model: modelLabel(limit[1]) });
  const mins = name.match(/^(\d+)_minutes$/);
  if (mins) {
    const m = Number(mins[1]);
    if (m % 1440 === 0) return t("usage.window_days", { n: m / 1440 });
    if (m % 60 === 0) return t("usage.window_hours", { n: m / 60 });
    return t("usage.window_minutes", { n: m });
  }
  return name.replace(/_/g, " ");
}

/** A plan as the window says it: its first letter up ("max", "Max"). */
function planName(plan) {
  return plan ? plan.charAt(0).toUpperCase() + plan.slice(1) : plan;
}

/** The period's headline cost, mirroring `tally::said::period_cost`. */
function periodCost(a) {
  const total = (a.total && a.total.micros) || 0;
  const paid = a.paid_micros || 0;
  if (total > 0) {
    const amount = cost(total);
    return paid < total ? t("analytics.at_api_prices", { cost: amount }) : amount;
  }
  return a.unpriced ? t("analytics.unpriced") : null;
}

/** The calm secondary line under the period's cost, mirroring `tally::said::period_cost_detail`. */
function periodCostDetail(a) {
  const total = (a.total && a.total.micros) || 0;
  const paid = a.paid_micros || 0;
  const accounts = total > 0 && paid < total;
  const partial = total > 0 && Boolean(a.unpriced);
  if (!accounts && !partial) return null;
  let out = accounts ? (paid > 0 ? t("analytics.paid_by_key", { cost: cost(paid) }) : t("analytics.none_paid_by_key")) : "";
  if (partial) out += (out ? ", " : "") + t("analytics.excluding_unpriced");
  return out;
}

/** The groups of models a plan meters apart (a Google account's, `usage::rank`). */
const GROUPS = ["gemini", "3p"];

/** Where window `name` comes among an account's, as every front end lists them
 *  (`usage::rank`): the account's own first, then each group's in its plan's order, then a
 *  family's or a model's; the shorter first within each. */
function windowRank(name) {
  const tail = name.slice(name.lastIndexOf("_") + 1);
  const group = name.includes(":") ? -1 : GROUPS.indexOf(tail);
  const own = /^(five_hour|seven_day|overage|\d+_minutes)$/.test(name);
  const kind = own ? 0 : group >= 0 ? 1 : 2;
  const mins = name.match(/^(\d+)_minutes$/);
  const length = name.startsWith("five_hour") ? 300 : name.startsWith("seven_day") ? 10080 : mins ? Number(mins[1]) : 0;
  return [kind, Math.max(group, 0), length];
}

function byRank([a], [b]) {
  const [x, y] = [windowRank(a), windowRank(b)];
  return x[0] - y[0] || x[1] - y[1] || x[2] - y[2] || a.localeCompare(b);
}

/** An account's, a key's, or an agent's at its limit lines. */
function connectorBlock(v, now) {
  const u = v.usage || {};
  const facts = [u.identity, planName(u.plan)].filter(Boolean).join(", ");
  const head = el("div.usage-head", null, el("span.strong", { text: v.config.name }), facts ? el("span.faint", { text: facts }) : null);
  const kids = [head];
  if (v.limited && v.limited > now) kids.push(el("p.usage-warn", { text: t("limited_until", { in: duration(v.limited - now) }) }));
  const account = ["anthropic-account", "chatgpt-account", "google-account"].includes(v.config.kind);
  if (account) {
    const windows = Object.entries(u.windows || {})
      .filter(([n, w]) => n !== "limit" && !n.startsWith("limit:") && (!w.resets_at || w.resets_at > now))
      .sort(byRank);
    if (!windows.length) kids.push(el("p.faint", { text: t("usage.unread") }));
    for (const [name, w] of windows) {
      const used = Math.max(0, Math.min(1, w.used));
      const left = t("usage.left", { left: Math.round((1 - used) * 100) });
      // Each part whole on its line: "3 j 23 h" never split.
      const back = w.resets_at && t("usage.resets_in", { in: duration(w.resets_at - now) });
      const right = back ? [el("span.whole", { text: left + "," }), " ", el("span.whole", { text: back })] : left;
      kids.push(
        el(
          "div.usage-window",
          null,
          el("div.usage-line", null, el("span", { text: windowName(name) }), el("span.faint", null, right)),
          el("div.gauge", null, el("div.gauge-fill" + (used >= 0.9 ? ".full" : ""), { style: `width:${(used * 100).toFixed(1)}%` })),
        ),
      );
    }
    const resets = v.config.kind === "chatgpt-account" ? u.resets || 0 : 0;
    if (resets > 0) {
      kids.push(
        el(
          "div.usage-resets",
          null,
          el("span.faint", { text: resets === 1 ? t("usage.resets_one") : t("usage.resets_many", { n: resets }) }),
          el("button.secondary-btn", { type: "button", onclick: () => askReset(v) }, t("usage.use_reset")),
        ),
      );
    }
  } else if (v.config.kind !== "agent") {
    // An agent shows only its limit: it spends nothing a1pa counts.
    const fast = (m) => Object.values(m || {}).reduce((a, b) => a + b, 0);
    const line = (what, micros, speeds) => {
      const quick = fast(speeds) > 0 ? ", " + t("usage.fast_share", { fast: dollars(fast(speeds)) }) : "";
      return el("div.usage-line", null, el("span.faint", { text: what }), el("span", { text: dollars(micros) + quick }));
    };
    const month = u.month || {};
    if ((u.today_micros || 0) > 0 || (month.micros || 0) > 0) {
      kids.push(line(t("usage.today"), u.today_micros || 0, u.today_speed_micros));
      kids.push(line(t("usage.month"), month.micros || 0, month.speeds));
    } else {
      kids.push(el("p.faint", { text: t("usage.nothing_today") }));
    }
  }
  return el("section.usage-block", null, kids);
}

/** The resets this page counts down, by account (each spends itself at its end, whatever toast
 *  shows meanwhile), and those it asked the PC for (only their result is told here). */
const pending = new Map();
const asked = new Set();

/** "Use a reset": 5 s with Undo in a toast, then the PC spends one; asked again meanwhile, the
 *  countdown goes on as it was. */
function askReset(v) {
  closeSheet();
  const id = v.config.id;
  if (pending.has(id)) return;
  const spend = () => {
    pending.delete(id);
    asked.add(id);
    call("use_reset", { connector: id });
  };
  pending.set(id, setTimeout(spend, 5000));
  toast(t("usage.reset_soon", { name: v.config.name }), t("undo"), () => {
    clearTimeout(pending.get(id));
    pending.delete(id);
  });
}

/** All of a share's tokens. */
function sum(share) {
  const k = share.tokens;
  return k.input + k.cache_read + k.cache_write + k.output;
}

/** A day, short, as the window says it: "mar. 3 nov.", "Tue, Nov 3". */
function dayName(d) {
  const at = new Date(d * DAY);
  const wd = t("analytics.weekday_" + ((at.getUTCDay() + 6) % 7));
  const m = t("analytics.month_" + at.getUTCMonth());
  return language() === "fr" ? `${wd} ${at.getUTCDate()} ${m}` : `${wd}, ${m} ${at.getUTCDate()}`;
}

/** The year's days in two bands of half a year: a column per week, a row per weekday (Monday
 *  first), four shades by quartile, each month named above its first week. A tap tells the day
 *  in the line under them, which says the year's total until then. */
function yearGrid(a) {
  const byDay = new Map(a.days.map((d) => [d.day, d.share]));
  const totals = new Map(a.days.map((d) => [d.day, sum(d.share)]));
  const used = [...totals.values()].filter((n) => n > 0).sort((x, y) => x - y);
  const q = (k) => (used.length ? used[Math.min(used.length - 1, Math.floor((used.length * k) / 4))] : 1);
  const steps = [q(1), q(2), q(3)];
  const shade = (n) => (n <= 0 ? 0 : n < steps[0] ? 1 : n < steps[1] ? 2 : n < steps[2] ? 3 : 4);
  const year = used.reduce((x, y) => x + y, 0);
  const caption = el("p.faint.year-caption", { text: t("analytics.year_total", { n: tokens(year) }) });
  const weeks = Math.ceil((a.today - a.first + 1) / 7);
  const half = Math.ceil(weeks / 2);
  const columns = `grid-template-columns:repeat(${half},1fr)`;
  const band = (w0, w1) => {
    const months = [];
    const cells = [];
    for (let w = w0; w < w1; w++) {
      for (let k = 0; k < 7; k++) {
        const d = a.first + w * 7 + k;
        if (d > a.today) break;
        const at = new Date(d * DAY);
        if (at.getUTCDate() === 1) {
          const col = w - w0 + 1;
          const span = Math.min(4, half - col + 1);
          months.push(el("span.year-month", { text: t("analytics.month_" + at.getUTCMonth()), style: `grid-row:1;grid-column:${col} / span ${span}` }));
        }
        cells.push(el("span.cell.heat-" + shade(totals.get(d) || 0), { dataset: { day: d } }));
      }
    }
    return [el("div.year-months", { style: columns }, months), el("div.year-grid", { style: columns }, cells)];
  };
  let chosen = null;
  const tap = (e) => {
    const d = e.target.dataset && e.target.dataset.day;
    if (d === undefined) return;
    if (chosen) chosen.classList.remove("chosen");
    chosen = e.target;
    chosen.classList.add("chosen");
    const day = Number(d);
    const n = totals.get(day) || 0;
    const share = byDay.get(day);
    const when = dayName(day);
    if (n > 0 && share && share.micros > 0) {
      caption.textContent = t("analytics.cell_cost", { when, n: tokens(n), cost: cost(share.micros) });
    } else if (n > 0) {
      caption.textContent = t("analytics.cell_tokens", { when, n: tokens(n) });
    } else {
      caption.textContent = t("analytics.cell_none", { when });
    }
  };
  return el("div.year", { onclick: tap }, band(0, half), band(half, weeks), caption);
}

/** The parts of an agent's time, in the engine's order (`timing::Part::ALL`), by their names. */
const PARTS = ["part_build", "part_code", "part_read", "part_other", "part_think"];

/** A time as the window says it (`timing::said::duration`): "8 s", "12 min", "3 h 05". */
function spent(ms) {
  const s = Math.floor((ms + 500) / 1000);
  const m = Math.floor((s + 30) / 60);
  if (s === 0) return ms > 0 ? "< 1 s" : "0 s";
  if (s < 60) return `${s} s`;
  if (m < 60) return `${m} min`;
  return `${Math.floor(m / 60)} h ${String(m % 60).padStart(2, "0")}`;
}

/** The parts of a time that count, each with its time (`timing::said::parts`). */
function partsLine(time) {
  return PARTS.map((name, k) => [name, time[k]])
    .filter(([, ms]) => ms > 0)
    .map(([name, ms]) => t("timing.part_time", { part: t("timing." + name), time: spent(ms) }))
    .join(", ");
}

/** All of a time's parts. */
function whole(time) {
  return time.reduce((x, y) => x + y, 0);
}

/** A thin bar of a time's parts, each as wide as its share, `of` the row's width filled. */
function partsBar(time, of) {
  const all = Math.max(whole(time), 1);
  const parts = time.map((ms, k) => (ms > 0 ? el("span.part.part-" + k, { style: `flex:${ms / all} 1 0` }) : null));
  return el("div.parts", { style: `width:${(of * 100).toFixed(1)}%` }, parts);
}

/** The period's agents' time: its bar, its total, a line per part that took any. */
function periodTime(a) {
  const time = a.time || [0, 0, 0, 0, 0];
  const all = whole(time);
  const title = el("p.usage-line", null, el("span", { text: t("timing.title") }), all > 0 ? el("span.faint", { text: t("timing.total", { time: spent(all) }) }) : null);
  if (all === 0) return el("div.usage-period", null, title, el("p.faint", { text: t("timing.nothing") }));
  const rows = time.map((ms, k) =>
    ms > 0
      ? el(
          "p.usage-line",
          null,
          el("span", null, el("span.swatch.part-" + k), " ", t("timing." + PARTS[k])),
          el("span.faint", { text: `${spent(ms)}, ${t("analytics.percent", { n: Math.round((ms / all) * 100) })}` }),
        )
      : null,
  );
  return el("div.usage-period", null, title, partsBar(time, 1), rows);
}

/** The reviews a1pa started in the period (`tally::Reviews`): those started, their findings, those
 *  an answer addressed by changing files; nothing for a period without any. It ends the sheet: the
 *  ranking above it never moves when it comes or goes. */
function periodReviews(a) {
  const r = a.reviews;
  if (!r || (!r.started && !r.findings && !r.addressed)) return null;
  const row = (name, n, about) =>
    el(
      "p.usage-line",
      null,
      el("span", null, t("analytics." + name), about ? el("span.faint", { text: " " + t("analytics." + about) }) : null),
      el("span.faint", { text: count(n) }),
    );
  return el(
    "div.usage-period",
    null,
    el("p.faint", { text: t("analytics.reviews_title") }),
    row("reviews_started", r.started),
    row("reviews_findings", r.findings),
    row("reviews_addressed", r.addressed, "reviews_addressed_about"),
  );
}

/** The conversations that used the most, or that built and tested longest; a tap opens one,
 *  and each has its agents' time under its title (said in its name for a screen reader). */
function ranking(a, onOpen) {
  const build = a.rank === "Build";
  if (build && !a.top.length) return [el("p.faint", { text: t("timing.none_built") })];
  const longest = Math.max(0, ...a.top.map((c) => whole(c.time || [])));
  return a.top.map((c, k) => {
    const n = sum(c.share);
    const time = c.time || [0, 0, 0, 0, 0];
    const all = whole(time);
    const title = !c.title ? t("analytics.gone") : c.trashed ? `${c.title}, ${t("analytics.in_trash")}` : c.title;
    const opens = c.title && !c.trashed;
    const figure = (build ? spent(time[0]) : tokens(n)) + (c.share.micros > 0 ? ", " + cost(c.share.micros) : "");
    const said = all > 0 ? partsLine(time) : t("timing.nothing");
    return el(
      "button.row.rank" + (opens ? "" : ".gone"),
      { type: "button", disabled: !opens, "aria-label": `${title}, ${figure}. ${said}`, onclick: () => { closeSheet(); onOpen(c.id); } },
      el("span.faint", { text: String(k + 1) }),
      el("span.row-title", { text: title }),
      el("span.faint", { text: figure }),
      // Under the title and its figure, the same width on every row: bars that compare.
      longest > 0 ? el("span.rank-bar", null, partsBar(time, all / longest)) : null,
    );
  });
}

/** Opens the sheet: Usage first, then the Analytics once the PC answers; `atAgents`: on the
 *  ready-made agents (back from one of theirs). */
export function openUsage(onOpen, atAgents = false) {
  const now = Date.now();
  // An agent only while at a limit its words said (Antigravity's), with when it is back; in the
  // PC's order (`usage::order`), the same on every interface.
  const views = (S.connectors || [])
    .filter((v) => v.config.kind !== "demo" && (v.config.kind !== "agent" || (v.limited && v.limited > now)))
    .sort((a, b) => a.usage_place - b.usage_place);
  const usage = views.length ? views.map((v) => connectorBlock(v, now)) : [el("p.faint", { text: t("usage.empty") })];
  const analytics = el("div.analytics", null, el("p.faint", { text: t("analytics.reading") }));
  const agents = readyBlock(() => openUsage(onOpen, true));
  openSheet(t("usage.title"), el("div.usage", null, usage, agents, limitsBlock(), el("h3.usage-title", { text: t("analytics.title") }), analytics));
  if (atAgents) agents.scrollIntoView({ block: "center" });
  call("read_usage", {});
  const today = Math.floor((now - new Date().getTimezoneOffset() * 60000) / DAY);
  // The answer to the order asked last only: an earlier one, late, is dropped.
  let asked = 0;
  const ask = (rank) => {
    const mine = ++asked;
    call("analytics", { from: today - 29, to: today, rank }, (a) => {
      if (!a || mine !== asked) return;
      if (!a.days.length) return fill(analytics, el("p.faint", { text: t("analytics.empty") }));
      const headline = periodCost(a);
      const period = tokens(sum(a.total)) + (headline ? ", " + headline : "");
      const detailText = periodCostDetail(a);
      const detail = detailText ? el("p.faint", { text: detailText }) : null;
      // Said from a cent on, as the engine's `tally::said::SAVED_FROM`.
      const saved = a.saved_micros >= 10000 ? el("p.faint", { text: t("analytics.saved_by_cache", { cost: cost(a.saved_micros) }) }) : null;
      // The ranking's two orders, the one in force pressed.
      const order = (r, name) =>
        el(
          "button.secondary-btn.order" + (a.rank === r ? ".on" : ""),
          { type: "button", "aria-pressed": a.rank === r ? "true" : "false", onclick: () => a.rank !== r && ask(r) },
          t(name),
        );
      const head = el(
        "div.rank-head",
        null,
        el("p.faint", { text: a.rank === "Build" ? t("timing.top_build") : t("analytics.top") }),
        el("div.orders", null, order("Tokens", "timing.rank_tokens"), order("Build", "timing.rank_build")),
      );
      fill(
        analytics,
        yearGrid(a),
        el("div.usage-period", null, el("p.usage-line", null, el("span", { text: t("analytics.last_30") }), el("span.strong", { text: period })), detail, saved),
        periodTime(a),
        head,
        ranking(a, onOpen),
        periodReviews(a),
      );
    });
  };
  ask("Tokens");
}

/** What spending a reset came to, in a toast. */
export function resetSaid({ connector, said }) {
  if (!asked.delete(connector)) return;
  const v = (S.connectors || []).find((c) => c.config.id === connector);
  const name = v ? v.config.name : connector;
  const words = { Reset: "reset_done", NothingToReset: "reset_nothing", NoCredit: "reset_none", AlreadyRedeemed: "reset_already" };
  const text = said && "Ok" in said ? t("usage." + (words[said.Ok] || "reset_done"), { name }) : t("usage.reset_failed", { name, why: (said && said.Err) || "" });
  toast(text);
}
