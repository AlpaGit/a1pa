---
name: unfinished-work
description: Always on. How to leave work that cannot be finished yet.
---

# Unfinished work

Finish what you start. Leave something unfinished only when it truly cannot be done yet because it waits for
something else: another change, a decision, an external service, a missing piece. Never for work you could do now.

When that happens, mark the exact spot with a comment that starts with `TEMP:`, says what is left and what it waits
for, for example `// TEMP: retry on 429 once the rate-limit headers are parsed (waits for: header parser)`. Use the
comment syntax of the file's language. Mention every new `TEMP:` in your final report.

Before you start, look at the open `TEMP:` markers you were given: when what one waits for is now there, do the work
and remove the marker.
