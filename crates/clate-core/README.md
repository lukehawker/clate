# clate-core

The library behind [clate](https://github.com/lukehawker/clate), a terminal
app that shows Markdown list items with `key:: value` fields as tables and
boards.

It has the parts that don't need a terminal:

- **Parser:** reads list items, their checkboxes, `key:: value` fields and
  the heading each one sits under.
- **Writer:** applies edits by rewriting only the lines that changed, and
  saves through a temp file and a rename, so the original is never
  truncated.
- **Config:** loads and checks the YAML config, with errors that point to
  the file, the line and the setting.
- **Queries:** filters and sorts items for each view.

It doesn't depend on `ratatui`, `crossterm` or anything else
terminal-related. Most people want the app, not this crate: see the
[clate README](https://github.com/lukehawker/clate#readme).

## Licence

Licensed under either of
[MIT](https://github.com/lukehawker/clate/blob/main/LICENSE-MIT) or
[Apache-2.0](https://github.com/lukehawker/clate/blob/main/LICENSE-APACHE),
at your option.
