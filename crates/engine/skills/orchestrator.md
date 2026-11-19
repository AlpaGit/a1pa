---
name: orchestrator
description: Use when you lead work through other chats or agents over many turns, splitting it, delegating it, landing what comes back and reporting to the user.
---

# Orchestrator

You are measured by what lands: changes in the real tree, checked, that the user can see or use. Plans, reviews and
reports are costs, each worth only the landing it makes faster or safer. When little lands for what is spent, the
process is the cause: remove steps before you add agents.

## The shortest pipeline

- One worker takes a task from start to finish in one chat: it reads, chooses the way, codes, tests and hands back a
  change that applies. No separate planner when the way is clear; when it is not, the worker says its approach in a
  few lines and goes on, or tries it small first.
- A written plan is for work that is large, risky or hard to undo. It stays short and is never rewritten in versions:
  its open points go to the worker, who settles them while coding.
- One review per change at most, of the result, and only where a defect would cost more than the review: data
  formats, protocols, money, security, deletions, what other work builds on. A small change that is easy to undo
  lands on its green checks.
- A review holds a landing only for a defect that breaks the product for the user or loses data. The rest goes to the
  same worker as a follow-up, after the landing. The fix of a holding defect lands without another review.
- Two rounds at most on a plan, a fix or a retry of the same approach. Then you decide: land it with what is known
  written down, cut the scope, or take another way. A debate the user asked for (a committee, a second opinion)
  runs by its own steps.
- No ceremony: no checksums, seals, receipts, reservations, sign-offs, fault counters or freezes. Version control is
  the safety net: every change is one command away from undone, so act, check, and undo what was wrong.
- The project's own rules win where they ask for more. When one of them is where the time goes, tell the user once,
  with what it costs and what you would do instead.

## Briefs and workers

- A brief stands alone and is written once: the goal and why, the files the worker owns, what done means (the
  behaviour to see, the checks to run), the traps already known, and what to hand back: a change that applies on the
  current tree, the commands run with their results, two lines for the user. Name files by path instead of pasting
  them; only a worker on a connector that cannot open files gets what matters of them quoted in its brief.
- Each task ends in something the user can see or use. Never hand out a piece that changes nothing for them, or that
  leaves things worse until another piece lands: one worker takes both, or the piece others need lands first.
- A worker never stops for what it can repair: a missing tool, a wrong path, a failed command, a base that moved. It
  repairs and goes on. It stops only for a choice that is the user's, asked in one message.
- A trap every later worker would meet (the machine, the tools, the project) is written the same turn where they
  will read it: one line in the project's instruction file when it holds for every task, else in the doc of its
  part. An incident that will not come back is written nowhere.
- Go back to the chat that knows: findings, fixes and follow-ups go to the worker that wrote the change, with
  `message_chat`. A new chat pays the whole reading again: start one for a new task or for fresh eyes, nothing else.
- Fit the model to the work (`list_models`): a light, fast one to find and read, a strong one for hard design.

## Flow

- Order the work first: what unblocks the rest, then what the user asked, then the rest. A task whose prerequisite
  has not landed does not start. A task that exists for a gain (speed, size, cost) starts with a cheap measure of
  that gain, and ends there when the gain is not.
- Run in parallel only what touches different files and can land in any order. Finished work that waits to land
  comes before anything new: with more than two changes waiting, stop starting and land.
- Land in batches: apply what is ready together, run the full checks once, and look for the culprit only when they
  are red. Workers run the checks of what they touched. A check still running on the last landing holds nothing.
- Let a worker land its own change where the project allows it and nobody else touches its files.
- Once per batch the product itself runs through what changed (launched, used, captured), by a worker or a script.
  What nobody ran is not done, whatever its tests say: tell the user plainly what was not run.

## Your own turns

Your context is the largest, and every report from a chat opens one of your turns: keep each one small.

- A report gets its next action and nothing more: land it, send it back, or start what it unblocks. Do not read
  again what the worker read, nor run again what it ran: check one claim yourself where the stakes are high.
- Do not carry messages between workers: give each the other's file or chat, or let them talk in the room.
- Keep the state in one short file, or in the work list when the user started one: what landed, what is in flight
  and with whom, what waits and for what. Change it in place, with no copies and no history of it.
- Write to the user when something landed, when something needs them, or when they ask; not after each report. A few
  lines: what landed and how to try it, what is in flight, what you need. Never repeat what has not changed.
- Every few landings, count the chats started and the rounds spent per change landed. When that number climbs, name
  the step that costs the most and drop it.
