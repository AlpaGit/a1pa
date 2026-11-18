// The list's sections as the page lays them out, against the engine's own cases
// (`crates/engine/src/sections/tests.rs`), one for one.
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const { rows, snoozeUntil } = require("../sections.js");

const DAY = 86400000;
const NOW = 100 * DAY;
const at = (updated, more = {}) => ({ project: null, pinned: null, updated, working: false, waiting: false, snoozed: null, settled: false, ...more });
const laid = (families, grouping, pinned = [], project = () => true, more = () => false) =>
  rows(families, grouping, 7, NOW, { section: () => undefined, project, pinned, more });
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
  // By status, the rooms after the statuses; a pinned one goes by its status.
  assert.deepEqual(laid(families, "status"), [heading("Done", 2, true), fam(3), fam(0), heading("Rooms", 2, true), fam(2), fam(1)]);
});

test("conversations go under their project", () => {
  const families = [
    at(NOW - 3 * DAY, { project: "C:/work/app", created: NOW - 6 * DAY }),
    at(NOW - DAY, { project: "C:/work/site", working: true, created: NOW - 8 * DAY }),
    at(NOW - 2 * DAY),
    at(NOW - 4 * DAY, { project: "C:/work/app", waiting: true, created: NOW - 7 * DAY }),
    at(NOW, { project: "C:/work/app", snoozed: NOW + DAY, created: NOW - 20 * DAY }),
  ];
  assert.deepEqual(laid(families, "projects"), [
    heading("Projects", 2, true),
    { project: "C:/work/app", count: 2, open: true, urgent: "Waiting" },
    fam(0),
    fam(3),
    { project: "C:/work/site", count: 1, open: true, urgent: "Working" },
    fam(1),
    heading("Conversations", 1, true),
    fam(2),
    heading("Snoozed", 1, false),
  ]);
  const closed = laid(families, "projects", [], (k) => k !== "C:/work/app");
  const k = closed.findIndex((r) => r.project === "C:/work/app");
  assert.deepEqual(closed[k], { project: "C:/work/app", count: 2, open: false, urgent: "Waiting" });
  assert.equal(closed[k + 1].project, "C:/work/site");
});

test("projects born together keep their paths order", () => {
  const born = NOW - 5 * DAY;
  const families = [
    at(NOW - DAY, { project: "C:/work/b", created: born }),
    at(NOW - 2 * DAY, { project: "C:/work/a", created: born }),
  ];
  assert.deepEqual(laid(families, "projects"), [
    heading("Projects", 2, true),
    { project: "C:/work/a", count: 1, open: true, urgent: null },
    fam(1),
    { project: "C:/work/b", count: 1, open: true, urgent: null },
    fam(0),
  ]);
});

test("pinned projects come first and stay", () => {
  const families = [at(NOW - DAY, { project: "C:/work/site" }), at(NOW - 2 * DAY, { project: "C:/work/app" }), at(NOW - 30 * DAY, { project: "C:/work/old" })];
  const pinned = [["C:/work/app", 1], ["C:/work/old", 2]];
  assert.deepEqual(laid(families, "projects", pinned), [
    heading("Projects", 3, true),
    { project: "C:/work/app", count: 1, open: true, urgent: null },
    fam(1),
    { project: "C:/work/site", count: 1, open: true, urgent: null },
    fam(0),
    { project: "C:/work/old", count: 0, open: true, urgent: null },
    heading("Settled", 1, false),
  ]);
  assert.deepEqual(laid([families[2]], "projects", pinned)[0], heading("Projects", 2, true));
});

test("the list by status has its sections", () => {
  const families = [
    at(NOW - DAY),
    at(NOW, { working: true }),
    at(NOW - 3 * DAY, { snoozed: NOW + DAY, waiting: true }),
    at(NOW - 2 * DAY, { snoozed: NOW - 1 }),
    at(NOW, { settled: true }),
    at(NOW, { snoozed: NOW + 2 * DAY }),
    at(NOW - 4 * DAY, { failedUnseen: true }),
    at(NOW - 5 * DAY, { doneUnseen: true }),
    at(NOW - 6 * DAY, { pinned: 1 }),
    at(NOW - 7 * 3600000, { working: true, doneUnseen: true }),
  ];
  assert.deepEqual(laid(families, "status"), [
    heading("Yours", 1, true),
    fam(2),
    heading("Failed", 1, true),
    fam(6),
    heading("Review", 1, true),
    fam(7),
    heading("Working", 2, true),
    fam(1),
    fam(9),
    heading("Done", 3, true),
    fam(8),
    fam(0),
    fam(3),
    heading("Snoozed", 1, false),
    heading("Settled", 1, false),
  ]);
});

test("a long project shows more on demand and groups a shared copy", () => {
  const app = "C:/work/app";
  const families = Array.from({ length: 10 }, (_, k) => at(NOW - (k + 1) * 60000, { project: app }));
  families[8].working = true;
  families[9].shown = true;
  const project = (count, urgent) => ({ project: app, count, open: true, urgent });
  const folded = [heading("Projects", 1, true), project(10, "Working"), ...[0, 1, 2, 3, 4, 5, 6].map(fam), fam(8), fam(9), { more: app, hidden: 1, open: false }];
  assert.deepEqual(laid(families, "projects"), folded);
  const opened = laid(families, "projects", [], () => true, () => true);
  assert.equal(opened.length, 2 + 10 + 1);
  // Open: its button stays where it was, the row it showed comes after it.
  assert.deepEqual(opened.slice(-2), [{ more: app, hidden: 1, open: true }, fam(7)]);
  families[1].copy = "C:/data/copies/calm";
  families[2].copy = "C:/data/copies/calm";
  assert.deepEqual(laid(families.slice(0, 3), "projects"), [
    heading("Projects", 1, true),
    project(3, null),
    fam(0),
    { copy: "C:/data/copies/calm", count: 2 },
    { inCopy: 1 },
    { inCopy: 2 },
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
  assert.deepEqual(laid(families, "status"), [
    heading("Yours", 2, true),
    fam(0),
    fam(2),
    heading("Working", 1, true),
    fam(1),
    heading("Done", 1, true),
    fam(3),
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
