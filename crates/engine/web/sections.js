// The list's sections, the same as the window's and the terminal's (`crates/engine/src/sections.rs`),
// rule for rule. The rooms at hand come right after the pinned, in their own section. By project (the default): Pinned; Projects, one entry per project holding its
// active conversations (the pinned projects first, and kept, quieter, when nothing in them is
// active); Conversations, those with no folder; then Snoozed and Settled, folded. Without any
// project, the pinned, then the others by recency (where the list puts its date groups), then
// Snoozed and Settled. Flat: Pinned, Active, Working (folded), Snoozed, Settled. An empty section
// does not show. A snoozed conversation stays hidden until its time unless it waits for the user;
// a settled one was settled by hand or has been inactive for the settings' days.
(function (root, make) {
  if (typeof module === "object" && module.exports) module.exports = make();
  else root.A1paSections = make();
})(typeof self !== "undefined" ? self : this, function () {
  "use strict";

  const DAY = 86400000;
  const FOLDED_AT_FIRST = new Set(["Working", "Snoozed", "Settled"]);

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
   * The rows for `families` (each `{ project, pinned, updated, working, waiting, snoozed, settled, room }`):
   * `{ section, count, open }`, `{ project, count, open, waiting }`, or `{ family: k }` (its index).
   * `choices`: `section(name)` (open or closed, else undefined), `project(key)` (open), `pinned`
   * (`[[key, at]]`, the projects pinned).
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
    section("Pinned", by.pinned, true);
    section("Rooms", recent(by.rooms), true);
    if (grouping === "flat") {
      section("Active", recent(by.active), true);
      section("Working", recent(by.working), true);
    } else {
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
    // Stable: the unpinned keep their order by activity.
    groups.sort((a, b) => (pin(b.key) || 0) - (pin(a.key) || 0));
    const idle = choices.pinned.filter(([key]) => !groups.some((g) => g.key === key)).sort((a, b) => b[1] - a[1]);
    out.push({ section: "Projects", count: groups.length + idle.length, open });
    if (!open) return;
    for (const g of groups) {
      const shown = choices.project(g.key);
      out.push({ project: g.key, count: g.members.length, open: shown, waiting: g.members.filter((k) => families[k].waiting).length });
      if (shown) for (const k of g.members) out.push({ family: k });
    }
    for (const [key] of idle) out.push({ project: key, count: 0, open: choices.project(key), waiting: 0 });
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

  /** Whether project `key`'s row holds a family, by project: one of its active or working ones
   * (a pinned, snoozed or settled one shows in its own section), for a folded project's mark. */
  function heldBy(p, key, days, now) {
    const at = place(p, days, now);
    return p.project === key && (at === "working" || at === "active");
  }

  /** The project of a first folder: found by the PC, or (until it is) the folder itself. */
  function projectOf(projects, folder) {
    return (projects && projects.keys && projects.keys[folder]) || folder;
  }

  return { rows, settled, heldBy, snoozeUntil, projectName, projectOf, SNOOZES: ["Hour", "Evening", "Morning", "Monday"] };
});
