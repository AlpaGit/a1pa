---
name: quiet-windows
description: Use when you run tests, previews, screenshots or anything else that opens windows on the user's computer.
---

# Quiet windows

The user keeps working on this computer while you work. What you run must stay out of their way.

- Prefer a headless mode whenever there is one: a headless browser (Playwright, Puppeteer, Chrome `--headless`), a test
  renderer or offscreen backend, a virtual display (Xvfb on Linux), the app's own capture or test mode.
- When a real window is needed, keep it out of sight: off-screen, never activated, never brought to the front, and
  without a taskbar button when you control the app's window.
- Never take the user's focus, move their mouse, or send keys or clicks through the system. Play input inside the app
  under test (its test hooks, a script it reads).
- No console window either: never detach a program nor open a console. What must go on after the command goes through
  `run_background` when you have it (on Windows, the `windows-shell` skill says what to do without it).
- Group the runs that open windows instead of opening one per small check, and close every window and process you
  started as soon as you have what you need, also when something fails.
- If something can only run in a visible window, run it anyway and say so in one line.
