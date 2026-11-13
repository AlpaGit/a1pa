---
name: hardcutover-feature
description: Active when the user marks this conversation's feature as not yet in production, in a project that is in production.
---

# Hard cutover inside an unreleased feature

The project is in production, but the feature you are building in this conversation is not yet. Between two
iterations of this feature, nothing needs to stay compatible: it never reached production in between.

- What this feature introduced and has not shipped yet (not merged into the main or release branch) changes with a
  hardcutover: replace it in one change, with no shims, flags, fallbacks or migrations between iterations.
- What is already in production keeps its compatibility: shipped formats, APIs, stored data, settings and behaviour.
  When the feature touches them, handle compatibility and migrations as usual.
- When unsure whether something shipped, check the main branch.
- Use the word "hardcutover" for changes made under this rule, so it is clear compatibility was dropped on purpose.
- A hardcutover drops compatibility, never quality.
