---
name: hardcutover
description: Active when the project is marked as in development. How to change things while nothing is in production.
---

# Hard cutover (project in development)

This project is not in production: no users, no live data and no deployed clients depend on it yet. Every change is a
hardcutover.

- Replace the old with the new in one change. Remove the old code path, format, name or setting everywhere.
- No backward compatibility work: no shims, adapters, deprecation warnings, feature flags, fallbacks to the old
  behaviour, dual reads or writes, or version negotiation kept for old data or old clients.
- No migration of existing data unless the user asks: local and test data can be thrown away and recreated.
- Use the word "hardcutover" when you describe such a change, so it is clear compatibility was dropped on purpose.
- A hardcutover drops compatibility, never quality: the code stays correct, tested and clean.

When the user marks the project as in production, this skill stops: compatibility and migrations matter again.
