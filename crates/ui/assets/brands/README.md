# Brand marks

The providers' own marks, drawn beside their names in the connectors' list, the first launch
and the model picker's groups (AGENTS.md §4). They are not part of the icon set: one muted color,
at an icon's size, never in the brands' colors.

- Source: Simple Icons 16.37.0 (https://simpleicons.org), files `icons/<name>.svg` of the npm
  package `simple-icons`, unchanged.
- Licence: CC0 1.0 (Simple Icons' own). Each mark stays its owner's trademark: it only names the
  provider, as its name does.
- `openai.svg` is the exception: Simple Icons no longer carries OpenAI's mark (removed at OpenAI's
  request), so it is OpenAI's own logo, the path it publishes, unchanged, drawn monochrome like
  the others. It only names the provider (its API and the ChatGPT account), as its name does.
- A provider with no mark (Groq, xAI, among others) gets a neutral icon of the set (a server, a
  terminal), never a lookalike.
- To add one: copy its file here under its Simple Icons name, add it to `brands!` in
  `crates/ui/src/brand.rs`, and map its preset in `alpaa_engine::providers::catalog::mark_of`.
