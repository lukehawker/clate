# clate

Markdown list items as tables and boards in your terminal, like a Notion
database, with edits written back to the file.

The name: the colons in `key:: value` collate your Markdown files into
tables.

```markdown
## Website
- [ ] Redesign landing page status:: doing priority:: high due:: 2026-12-05
- [ ] Fix booking form status:: todo priority:: low
- [x] Update opening hours status:: done priority:: medium
```

```text
 All │ Board │ Due soon

title                 done status priority ▼ due    section
Redesign landing page [ ]  doing  high       05 Dec Website
Update opening hours  [x]  done   medium            Website
Fix booking form      [ ]  todo   low               Website

 projects › All   3 of 3 rows                                  esc back · ? help
```

```text
 All │ Board │ Due soon

todo 1                     doing 1                    done 1
────────────────────────── ────────────────────────── ──────────────────────────
 Fix booking form           Redesign landing page      Update opening hours
 priority low               priority high              priority medium
                            due 05 Dec

 projects › Board   3 of 3 cards                               esc back · ? help
```

These are the file above, with the config from [Quick start](#quick-start).

- **Your data stays in plain Markdown.** There's no database, and nothing
  is stored anywhere else. The file stays readable and editable in any
  editor, and clate reloads it when it changes.
- **Saving never damages the file.** Only the lines you edit are
  rewritten; headings, prose, code and spacing are kept exactly as they
  were.
- **One YAML file sets everything else:** fields and their types, views,
  filters, sorting, keys and themes. clate also works without one.
- **Config mistakes get clear errors**, with the file, the line, and what's
  allowed.

## Install

There's no release yet. To build it, you need
[Rust](https://www.rust-lang.org/tools/install) 1.89 or later:

```sh
git clone https://github.com/lukehawker/clate
cd clate
cargo install --path crates/clate
```

## Quick start

```sh
clate                           # choose a database or Markdown file from this folder
clate notes.md                  # open a Markdown file as a table
clate config init notes.md      # write clate.yaml, with fields guessed from the file
clate notes.md --view Board     # open a view from the config
```

Each list item is a row. `key:: value` on the item's line are its fields,
`[ ]` or `[x]` is its checkbox, and the heading above it is its section.
For notes with more to say, a database can read `###` headings with
`key:: value` lines under them instead, each with its own text: see
[Entries](docs/config.md#entries).

A small `clate.yaml`:

```yaml
databases:
  projects:
    source: notes.md
    fields:
      status:
        type: select
        options:
          - { value: todo,  color: gray }
          - { value: doing, color: blue }
          - { value: done,  color: green }
      priority: { type: select, strict: true, options: [low, medium, high] }
      due: { type: date, format: "%d %b" }
    views:
      - { name: All, sort: [-priority] }
      - { name: Board, type: board, group_by: status, card: [priority, due] }
      - name: Due soon
        filter: { status: { not: done }, due: { before: +14d } }
        sort: [due]
```

The app reloads the config when you save it.

A database can also be every file a glob matches, such as a folder of
notes: `source: { glob: "notes/**/*.md" }`. Its items are shown together,
with a `file` column, and each edit is saved to the item's own file.

You can also add databases without writing YAML: **New database…** on the
start screen asks for a file or glob and a name, and adds it to
`clate.yaml`. `,` opens the config in your editor.

## Keys

| Key | Does |
|---|---|
| arrows, or `h` `j` `k` `l` | Move |
| `tab` / `shift+tab`, `v` | Next or previous view, or choose one |
| `V` | Save the view, with your filter, sort and columns, as a new one |
| Enter | Edit the selected cell |
| `tab`, while editing | Fill in a value the field already uses |
| `space` | Check off, and set fields like `status:: done` if you've asked for it |
| `n` / `a` / `d` | Add an item, add a field, delete |
| `H` / `L` | Move a card to the next column, on a board |
| `/` | Filter: `status: todo, due: {before: +7d}` |
| `s` / `c` | Sort, or show and hide columns |
| `z` | Show the selected cell's whole value |
| `u` / ctrl+r | Undo, redo |
| Esc | Back to the start screen, to open another file (clears the filter first) |
| `e` / `,` | Open the file, or the config, in your editor |
| `?` | The keys for the screen you're on |
| `q` | Quit |

Every key can be changed in the config.

## Documentation

- [Using clate](docs/guide.md): the start screen, views, filtering,
  editing, boards, several files as one database, saving, and the other
  commands.
- [Markdown syntax](docs/markdown.md): how items and attributes are read,
  and exactly what saving changes.
- [Config reference](docs/config.md): every setting.
- [`examples/`](examples/): a sample file, a folder of notes read as one
  database, and the config for them. Try `cargo run -- examples/sample.md`,
  or `cargo run -- --config examples/clate.yaml --db notes`.

## Building

```sh
cargo test                                  # all tests
cargo clippy --all-targets -- -D warnings   # lints
cargo run -- examples/sample.md             # run the app
```

The code is in two crates: `clate-core` (the parser, writer, config and
queries, with no terminal code) and `clate` (the app).

## Licence

Licensed under either of [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE),
at your option.
