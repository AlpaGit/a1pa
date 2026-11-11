---
name: testing
description: Use when writing, changing, reviewing or running automated tests, or when deciding how to verify code.
---

# Testing

Tests exist to catch real regressions fast. Keep the suite quick, stable and worth running.

- Test behaviour through the code's public surface: given inputs, expected outputs and effects.
- Never write smoke tests: a test that only checks that something starts, runs or returns, without asserting real
  behaviour, is not a test.
- Never write a test that checks a line of code or the content of a file (source, docs, config). Enforce such rules
  with a linter, a check script or review.
- No slow tests: each test runs well under a second. No real sleeps or timeouts (use a fake clock), no real network
  or external services (use recorded responses and fakes).
- Every test is deterministic. A flaky test is worse than none: fix it at once or delete it.
- Delete superfluous tests: duplicates, tests of trivial code, tests that pin implementation details instead of
  behaviour.
- A removal adds no tests. When you remove something (a feature, function, type, setting, file, text, element),
  delete the tests that covered it and write none in their place. Never write a test that asserts something is gone
  or "can't come back": absence is not behaviour, and such tests only pin the past. A removed behaviour that must
  never return is a rule for review or a check script, not a test.
- Keep tests in proportion to the change: a small change gets a few focused tests, never hundreds of lines.
- A bug fix comes with the test that reproduces the bug.
- Keep the suite usable: anyone can run all of it often, locally, and trust a red result.
- A result restored from a build cache (UP-TO-DATE, FROM-CACHE) is not a run: rerun the tests you changed before you
  call them green, and say which results came from the cache.
- Measure the suite the same way every time (wall clock, fixed number of workers) and report the number; a time
  budget checked on a noisy measure only produces churn.
