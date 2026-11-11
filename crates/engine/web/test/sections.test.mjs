// The list's sections as the page lays them out, against the engine's own cases
// (`crates/engine/src/sections/tests.rs`), one for one.
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const { rows, heldBy, snoozeUntil } = require("../sections.js");

const DAY = 86400000;
const NOW = 100 * DAY;
const at = (updated, more = {}) => ({ project: null, pinned: null, updated, working: false, waiting: false, snoozed: null, settled: false, ...more });
const laid = (families, grouping, pinned = [], project = () => true) =>
  rows(families, grouping, 7, NOW, { section: () => undefined, project, pinned });
const heading = (section, count, open) => ({ section, count, open });
const fam = (family) => ({ family });

test("without a project the list stays as it was", () => {
  const families = [at(NOW - DAY), at(NOW - 30 * DAY, { pinned: 5 }), at(NOW - 2 * DAY), at(NOW - 20 * DAY)];
  assert.deepEqual(laid(families, "projects"), [heading("Pinned", 1, true), fam(1), fam(0), fam(2), heading("Settled", 1, false)]);
});

test("rooms have their own section", () => {
  const room = (updated, more = {}) => at(updated, { room: true, ...more });
  const families = [at(NOW - DAY), room(NOW - 2 * DAY), room(NOW), room(NOW - 3 * DAY, { pinned: 5 })];
  const rooms = [heading("Pinned", 1, true), fam(3), heading("Rooms", 2, true), fam(2), fam(1)];
  assert.deepEqual(laid(families, "projects"), [...rooms, fam(0)]);
  assert.deepEqual(laid(families, "flat"), [...rooms, heading("Active", 1, true), fam(0)]);
});

test("conversations go under their project", () => {
  const families = [
    at(NOW - 3 * DAY, { project: "C:/work/app" }),
    at(NOW - DAY, { project: "C:/work/site", working: true }),
    at(NOW - 2 * DAY),
    at(NOW - 4 * DAY, { project: "C:/work/app", waiting: true }),
    at(NOW, { project: "C:/work/app", snoozed: NOW + DAY }),
  ];
  assert.deepEqual(laid(families, "projects"), [
    heading("Projects", 2, true),
    { project: "C:/work/site", count: 1, open: true, waiting: 0 },
    fam(1),
    { project: "C:/work/app", count: 2, open: true, waiting: 1 },
    fam(0),
    fam(3),
    heading("Conversations", 1, true),
    fam(2),
    heading("Snoozed", 1, false),
  ]);
  const closed = laid(families, "projects", [], (k) => k !== "C:/work/app");
  const k = closed.findIndex((r) => r.project === "C:/work/app");
  assert.deepEqual(closed[k], { project: "C:/work/app", count: 2, open: false, waiting: 1 });
  assert.deepEqual(closed[k + 1], heading("Conversations", 1, true));
  // What it holds, for its mark: its active and working ones, not the snoozed one.
  assert.deepEqual(families.flatMap((p, k) => (heldBy(p, "C:/work/app", 7, NOW) ? [k] : [])), [0, 3]);
});

test("pinned projects come first and stay", () => {
  const families = [at(NOW - DAY, { project: "C:/work/site" }), at(NOW - 2 * DAY, { project: "C:/work/app" }), at(NOW - 30 * DAY, { project: "C:/work/old" })];
  const pinned = [["C:/work/app", 1], ["C:/work/old", 2]];
  assert.deepEqual(laid(families, "projects", pinned), [
    heading("Projects", 3, true),
    { project: "C:/work/app", count: 1, open: true, waiting: 0 },
    fam(1),
    { project: "C:/work/site", count: 1, open: true, waiting: 0 },
    fam(0),
    { project: "C:/work/old", count: 0, open: true, waiting: 0 },
    heading("Settled", 1, false),
  ]);
  assert.deepEqual(laid([families[2]], "projects", pinned)[0], heading("Projects", 2, true));
});

test("the flat list has the working and waiting sections", () => {
  const families = [
    at(NOW - DAY),
    at(NOW, { working: true }),
    at(NOW - 3 * DAY, { snoozed: NOW + DAY, waiting: true }),
    at(NOW - 2 * DAY, { snoozed: NOW - 1 }),
    at(NOW, { settled: true }),
    at(NOW, { snoozed: NOW + 2 * DAY }),
  ];
  assert.deepEqual(laid(families, "flat"), [
    heading("Active", 3, true),
    fam(0),
    fam(3),
    fam(2),
    heading("Working", 1, false),
    heading("Snoozed", 1, false),
    heading("Settled", 1, false),
  ]);
});

test("what waits or works stays in sight", () => {
  const families = [
    at(NOW, { working: true, waiting: true }),
    at(NOW - 30 * DAY, { working: true }),
    at(NOW - 30 * DAY, { waiting: true, settled: true }),
    at(NOW - 30 * DAY, { back: NOW - DAY }),
    at(NOW - 30 * DAY),
  ];
  assert.deepEqual(laid(families, "flat"), [
    heading("Active", 3, true),
    fam(0),
    fam(2),
    fam(3),
    heading("Working", 1, false),
    heading("Settled", 1, false),
  ]);
});

test("a snooze ends at its preset's moment", () => {
  // Wednesday 2026-11-11, 10:30 on the phone's clock.
  const now = new Date(2026, 10, 11, 10, 30);
  const t = (d, h) => new Date(2026, 10, d, h).getTime();
  assert.equal(snoozeUntil("Hour", now), now.getTime() + 3600000);
  assert.equal(snoozeUntil("Evening", now), t(11, 18));
  assert.equal(snoozeUntil("Morning", now), t(12, 9));
  assert.equal(snoozeUntil("Monday", now), t(16, 9));
  assert.equal(snoozeUntil("Evening", new Date(2026, 10, 11, 20)), t(12, 18));
  assert.equal(snoozeUntil("Morning", new Date(2026, 10, 11, 7)), t(11, 9));
  assert.equal(snoozeUntil("Monday", new Date(2026, 10, 16, 12)), t(23, 9));
});
