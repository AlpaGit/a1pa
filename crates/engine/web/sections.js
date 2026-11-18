// The list's sections, the same as the window's and the terminal's (`crates/engine/src/sections.rs`),
// rule for rule. By project (the default): Pinned; Rooms; Projects, one entry per project holding
// its active conversations (the pinned projects first, and kept, quieter, when nothing in them is
// active), its latest `SHOWN`, then only those still to see and the one shown, "Show more" for the
// others, those sharing a working copy under the copy's line; Conversations, those with no
// folder; then Snoozed and Settled, folded. Without any project, the pinned, then the others by
// recency (where the list puts its date groups), then Snoozed and Settled. By status: Needs you,
// Failed, To review, Working, Done (the pinned first in each), Rooms, Snoozed, Settled. An empty
// section does not show. A snoozed conversation stays hidden until its time unless it waits for
// the user; a settled one was settled by hand or has been inactive for the settings' days.
(function (root, make) {
  if (typeof module === "object" && module.exports) module.exports = make();
  else root.A1paSections = make();
})(typeof self !== "undefined" ? self : this, function () {
  "use strict";

  const DAY = 86400000;
  const FOLDED_AT_FIRST = new Set(["Snoozed", "Settled"]);
  /** The conversations a project shows before "Show more" (`sections::SHOWN`). */
  const SHOWN = 7;
  /** The most pressing of what a conversation brings, the most pressing first (`Urgent`). */
  const URGENT = ["Waiting", "Failed", "Working", "Unseen"];

  /** Whether it is still to see: at work, waiting for the user, a turn not seen yet. */
  const pending = (p) => !!(p.working || p.waiting || p.failedUnseen || p.doneUnseen);

  /** What one conversation brings to its project's corner (`Urgent::of`). */
  function urgentOf(p) {
    if (p.waiting) return "Waiting";
    if (p.failedUnseen) return "Failed";
    if (p.working) return "Working";
    if (p.doneUnseen) return "Unseen";
    return null;
  }

  /** Whether a family last active at `updated` is put away at `now` (`pins::put_away`). */
  function putAway(updated, pinned, days, now) {
    return !pinned && days > 0 && updated < now - days * DAY;
  }

  // What waits for the user is never out of sight; what works is never settled for its
  // inactivity; one brought back counts its inactivity from then.
  function place(p, days, now) {
    const idle = !p.working && !p.waiting;
    const since = Math.max(p.updated, p.back || 0);
    if (p.snoozed && p.snoozed > now && !p.waiting) return "snoozed";
    if (!p.waiting && (p.settled || (idle && putAway(since, p.pinned, days, now)))) return "settled";
    if (p.pinned) return "pinned";
    if (p.working && !p.waiting) return "working";
    return "active";
  }

  /** Whether a conversation shows among the settled ones (its menu offers to bring it back). */
  function settled(p, days, now) {
    return place(p, days, now) === "settled";
  }

  /**
   * The rows for `families` (each `{ project, pinned, updated, working, waiting, snoozed, settled,
   * room, failedUnseen, doneUnseen, copy, shown }`): `{ section, count, open }`, `{ project,
   * count, open, waiting, urgent }`, `{ copy, count }`, `{ family: k }` (its index), `{ inCopy: k }`
   * (under a copy's line), `{ more, hidden, open }`. `choices`: `section(name)` (open or closed,
   * else undefined), `project(key)` (open), `pinned` (`[[key, at]]`, the projects pinned),
   * `more(key)` (its "Show more" open). "flat" is read as "status", which took its place.
   */
  function rows(families, grouping, days, now, choices) {
    const by = { snoozed: [], settled: [], pinned: [], working: [], active: [], rooms: [] };
    families.forEach((p, k) => {
      const at = place(p, days, now);
      (p.room && (at === "working" || at === "active") ? by.rooms : by[at]).push(k);
    });
    const recent = (v) => v.sort((a, b) => families[b].updated - families[a].updated);
    by.pinned.sort((a, b) => (families[b].pinned || 0) - (families[a].pinned || 0));
    by.snoozed.sort((a, b) => families[a].snoozed - families[b].snoozed);
    recent(by.settled);
    recent(by.rooms);
    const open = (s) => {
      const chosen = choices.section(s);
      return chosen === undefined ? !FOLDED_AT_FIRST.has(s) : chosen;
    };
    const out = [];
    const section = (s, ks, heading) => {
      if (!ks.length) return;
      const o = open(s);
      if (heading) out.push({ section: s, count: ks.length, open: o });
      if (o || !heading) for (const k of ks) out.push({ family: k });
    };
    if (grouping === "status" || grouping === "flat") {
      const all = recent(by.pinned.concat(by.working, by.active));
      // Stable: the pinned first, each kept in its order by activity.
      all.sort((a, b) => (families[b].pinned ? 1 : 0) - (families[a].pinned ? 1 : 0));
      const status = [[], [], [], [], []];
      for (const k of all) {
        const p = families[k];
        // The row's own mark decides (`Urgent::of`): at work before a finish unseen.
        const at = { Waiting: 0, Failed: 1, Unseen: 2, Working: 3 }[urgentOf(p)];
        status[at === undefined ? 4 : at].push(k);
      }
      section("Yours", status[0], true);
      section("Failed", status[1], true);
      section("Review", status[2], true);
      section("Working", status[3], true);
      section("Done", status[4], true);
      section("Rooms", by.rooms, true);
    } else {
      section("Pinned", by.pinned, true);
      section("Rooms", by.rooms, true);
      const rest = recent(by.active.concat(by.working));
      const inProjects = rest.filter((k) => families[k].project);
      const loose = rest.filter((k) => !families[k].project);
      if (!inProjects.length && !choices.pinned.length) {
        for (const k of loose) out.push({ family: k });
      } else {
        projects(out, families, inProjects, open("Projects"), choices);
        section("Conversations", loose, true);
      }
    }
    section("Snoozed", by.snoozed, true);
    section("Settled", by.settled, true);
    return out;
  }

  function projects(out, families, ks, open, choices) {
    const pin = (key) => {
      const p = choices.pinned.find(([k]) => k === key);
      return p ? p[1] : null;
    };
    const groups = [];
    for (const k of ks) {
      const key = families[k].project;
      const g = groups.find((g) => g.key === key);
      if (g) g.members.push(k);
      else groups.push({ key, members: [k] });
    }
    // When each project was made: the birth of its oldest conversation among all of them
    // (settled and snoozed ones too).
    const born = new Map(groups.map((g) => [g.key, Math.min(...families.filter((p) => p.project === g.key).map((p) => p.created || 0))]));
    // Projects born at the same moment take the order of their paths, never that of their
    // activity, which the groups came in.
    const byPath = (a, b) => (a.key < b.key ? -1 : a.key > b.key ? 1 : 0);
    groups.sort((a, b) => (pin(b.key) || 0) - (pin(a.key) || 0) || born.get(a.key) - born.get(b.key) || byPath(a, b));
    const idle = choices.pinned.filter(([key]) => !groups.some((g) => g.key === key)).sort((a, b) => b[1] - a[1]);
    out.push({ section: "Projects", count: groups.length + idle.length, open });
    if (!open) return;
    for (const g of groups) {
      const shown = choices.project(g.key);
      const urgents = g.members.map((k) => urgentOf(families[k])).filter(Boolean);
      const urgent = urgents.length ? URGENT.find((u) => urgents.includes(u)) : null;
      out.push({ project: g.key, count: g.members.length, open: shown, urgent });
      if (shown) projectRows(out, families, g.key, g.members, !!(choices.more && choices.more(g.key)));
    }
    for (const [key] of idle) out.push({ project: key, count: 0, open: choices.project(key), urgent: null });
  }

  /** An open project's rows (`sections::project_rows`). */
  function projectRows(out, families, key, members, more) {
    const behind = (i, k) => i >= SHOWN && !pending(families[k]) && !families[k].shown;
    const hidden = members.filter((k, i) => behind(i, k)).length;
    const seen = (i, k) => more || !behind(i, k);
    const shared = (copy) => members.filter((k) => families[k].copy === copy).length > 1;
    const drawn = [];
    const after = [];
    members.forEach((k, i) => {
      const copy = families[k].copy && shared(families[k].copy) ? families[k].copy : null;
      if (copy && drawn.includes(copy)) return;
      if (copy) {
        drawn.push(copy);
        const under = members.filter((m, j) => families[m].copy === copy && seen(j, m));
        if (!under.length) return;
        out.push({ copy, count: under.length });
        for (const m of under) out.push({ inCopy: m });
      } else if (more && behind(i, k)) after.push(k);
      else if (seen(i, k)) out.push({ family: k });
    });
    if (hidden > 0) out.push({ more: key, hidden, open: more });
    for (const k of after) out.push({ family: k });
  }

  /** When a snooze of `preset` taken at `now` (a Date) ends, in ms: an hour later; the next 18:00,
   * the next 9:00, the next Monday at 9:00, in the phone's time zone (`sections::snooze_until`). */
  function snoozeUntil(preset, now) {
    const hour = now.getTime() + 3600000;
    const next = (h, monday) => {
      for (let d = 0; d < 8; d++) {
        const t = new Date(now.getFullYear(), now.getMonth(), now.getDate() + d, h, 0, 0, 0);
        if (monday && t.getDay() !== 1) continue;
        if (t.getTime() > now.getTime()) return t.getTime();
      }
      return hour;
    };
    if (preset === "Evening") return next(18, false);
    if (preset === "Morning") return next(9, false);
    if (preset === "Monday") return next(9, true);
    return hour;
  }

  /** The name a project shows: the one given, else its folder's. */
  function projectName(projects, key) {
    const s = projects && projects.states && projects.states[key];
    if (s && s.name) return s.name;
    const parts = key.split(/[\\/]/).filter(Boolean);
    return parts.length ? parts[parts.length - 1] : key;
  }

  /** The project of a first folder: found by the PC, or (until it is) the folder itself. */
  function projectOf(projects, folder) {
    return (projects && projects.keys && projects.keys[folder]) || folder;
  }

  return { rows, settled, snoozeUntil, projectName, projectOf, SHOWN, SNOOZES: ["Hour", "Evening", "Morning", "Monday"] };
});
