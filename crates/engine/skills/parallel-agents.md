---
name: parallel-agents
description: Use when you start, coordinate or merge several agents or subagents working on the same project at once.
---

# Parallel agents

Parallel agents save time when each one owns its work and the merge stays clean.

- Delegate a bounded task with the files or domain it owns, the expected deliverable, and the evidence that makes
  it complete. Include the applicable rules and references, not the whole parent conversation by default.
- Each implementation agent owns a distinct set of files. Follow the project's workspace policy: use an isolated
  worktree when the user or that policy calls for one, not automatically for every task. Two agents never edit
  the same file at once. Give shared files (instructions, decision indexes, totals) one owner.
- Heavy builds and test runs share one machine: run them in a sensible number at once, and stop build daemons a worker
  no longer needs.
- Use the project's existing task state and recorded results to resume an interrupted agent. Keep a short state
  file when that workflow needs one (done, next, commands and results), without duplicating an existing record.
- Every report says what was actually executed (command, result, duration) and what was only read. A result restored
  from a build cache is not a run.
- Let a1pa deliver a child or background command's result. When only that result remains, end your turn: do not
  keep calling tools to sleep, read the same log or ask for unchanged status. New evidence or a user message can
  start the next step. Before repeating work after an interruption, check its existing artifacts and results.
- Integrate verified work when it is ready, respecting the project's rules for commits and branches. Remove an
  isolated worktree only once its changes are retained and nobody needs it.
- Scratch files, copies and logs go in the system temp folder, never in the repository.
