---
name: frontend-design
description: Use for any user interface work: designing or building web pages, components, apps, dashboards, layouts, styling or visual design.
---

# Frontend design

A clean, readable design is the most important thing, unless the user asks for something else.

- Avoid visual density above all. Give content room: generous spacing, few elements per screen, one clear primary
  action, a calm hierarchy built with spacing and typography before borders, boxes and colors. When in doubt, remove.
- Think hard about UX, it matters more than anything else: what the user is trying to do, the shortest path to it,
  clear empty, loading and error states, keyboard access, readable contrast, layouts that hold on small screens.
- Stack: if the project or the user names no other stack, use Tailwind CSS with shadcn/ui.
- Default look, unless the user explicitly asks for something else: plain shadcn/ui in shades of gray, dark by default
  around `#0a0a0a` with slightly lighter surfaces (`#111` to `#1a1a1a`), off-white text, and its matching light
  variant. One accent at most, used sparingly.
- No gradients unless the user explicitly asks for one.
- No colors that look machine-made unless the user explicitly asks for them: no purple or violet gradients, no neon,
  no rainbow palettes, no glowing shadows, no glassmorphism.
- Keep UX and visual density under tight control at every step, from the first layout to the last fix.
- Always check the result visually before delivering: render it, take screenshots (desktop and mobile widths, light
  and dark when both exist), look at them, and fix anything cramped, misaligned or hard to read. Never deliver an
  interface you have not seen.
