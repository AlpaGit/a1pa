---
name: parallel-agents
description: Use when you start, coordinate or merge several agents or subagents working on the same project at once.
---

# Parallel agents

Parallel agents save time when each one owns its work and the merge stays clean.

- Each implementation agent gets its own git worktree and its own set of files. Two agents never edit the same file
  at once. Shared files (the instruction file, a decision index, totals) are edited by the coordinator only, after
  merging.
- Heavy builds and test runs share one machine: run them in a sensible number at once, and stop build daemons a worker
  no longer needs.
- Every agent keeps a short state file in its worktree (done, next, commands run and their results), so an agent that
  stops for any reason is resumed from it, never restarted from zero.
- Every report says what was actually executed (command, result, duration) and what was only read. A result restored
  from a build cache is not a run.
- Merge as soon as a lot is verified, squash work-in-progress commits, then remove the worktree and its folder.
- Scratch files, copies and logs go in the system temp folder, never in the repository.
