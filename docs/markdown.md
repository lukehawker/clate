# Markdown syntax

clate reads ordinary Markdown lists. Each list item is a row, and
`key:: value` pairs on the item's line are its fields. Everything else in
the file, like headings, prose, code and tables, is left alone.

```markdown
# Projects

Some notes that clate ignores.

## Website

- [ ] Redesign landing page status:: doing priority:: high due:: 2026-12-05
- [ ] Fix booking form status:: todo priority:: low
- [x] Update opening hours status:: done
- Write FAQ section status:: in progress owner:: sam
  - Sub-items stay with their item
- Plain item with no attributes yet

## Admin

1. Renew domain status:: todo due:: 2026-12-31 cost:: 18.50
2. Order supplies status:: waiting
```

## Items

| Part | Rule |
|---|---|
| Item | A line starting with `-`, `*`, `+`, `1.` or `1)`, then a space or tab. It can be indented. |
| Checkbox | `[ ]` or `[x]` (or `[X]`) right after the bullet. It's the built-in `done` field. An item without one isn't done. |
| Title | The text before the first attribute. It's the built-in `title` field, and can be empty. |
| Attribute | `key:: value`. The value runs to the next attribute or the end of the line, so it can contain spaces. |
| Section | The nearest heading above the item. It's the built-in `section` field. |

Only the item's own line is read. Lines that are more indented below it,
like sub-items and text that continues the item, belong to it: they move
and get deleted with it, but aren't read as fields.

## Attributes

- A key starts with a letter, and contains only letters, digits, `_` and
  `-`. Keys are case-sensitive: `Status` and `status` are different fields.
- A key must come after a space (or start the line), and the separator must
  be followed by a space or the end of the line. So `std::vector` and
  `https://example.com` are just text.
- A value can be empty: `owner::` at the end of a line has no value.
- If a line has the same key twice, the first one counts.
- The separator is `::` by default, and can be changed with
  `syntax.separator`. It's the same syntax that Logseq and Obsidian's
  Dataview use.

## Which items are rows

Set by `syntax.rows`:

- `top-level` (the default): items that aren't inside another item.
- `tagged`: items at any depth that have at least one attribute.
- `marked`: items at any depth that have a checkbox or at least one
  attribute.
- `all`: every item, at any depth.

In a file that no database is set up for, like a README, it's
`syntax.rows_without_database` instead, which is `marked`: tasks and items
with fields are rows, and bullets of prose aren't. `A` shows every list
item. A file with none opens as a page to read, and `r` switches between
the page and the table.

An item is inside the one above it if it's indented further. Tabs count as
four spaces.

## Formatting in titles

A title's inline Markdown is shown as formatting, without its marks:
`**bold**` is bold, `*italic*` italic, `~~struck~~` struck out, `` `code` ``
in the accent colour, and `[a link](url)` and `[[a wiki link]]` as their
underlined text. The file isn't changed, and editing the title shows it as
it's written. A title is the item's first line: if more lines belong to
it, it ends with a muted `¶`, and `z` or the reading pane (`p`) shows them.

## Values

Attributes that aren't given a type in the config get one from their
values:

| If every value looks like | The field is a |
|---|---|
| `2026-12-05` (`YYYY-MM-DD`) | date |
| `12`, `-3`, `18.50` (plain numbers, not `1e5`) | number |
| `true` or `false` | bool |
| anything else | text |

See [Fields](config.md#fields) for setting types yourself. A `multi`
field's values are separated by `,` (or its `separator`): `tags:: home,
work`.

## What's skipped

- **Fenced code blocks** (```` ``` ```` or `~~~`, of any length) are never
  read as items.
- **Front matter**, a `---` block at the very top of the file, is skipped.
- **Headings** are lines starting with `#` and a space. Underlined
  headings (`===` or `---` under a line) aren't headings to clate.
- **Indented code blocks** (four spaces after a blank line) aren't
  recognised: a list-like line in one is read as an item. Use a fenced
  block for code that looks like a list.

## Sections

An item's `section` is the text of the nearest heading above it, at any
level. A database's source can be just one section:

```yaml
source: { file: notes.md, section: Admin }
```

That includes the items under every heading called `Admin`, and under the
headings below it, up to the next heading at the same level or higher.
With a glob, it's the items under that heading in each file:

```yaml
source: { glob: "projects/*.md", section: Tasks }
```

## Entries

A database with [`items: entries`](config.md#entries) reads headings
instead of list items. A heading at `###` or below, with `key:: value`
lines right under it, is an entry: a note with fields and its own text.

```markdown
### Fix booking form
type:: task
status:: todo

The form drops the phone number on mobile.
```

| Part | What it is |
|---|---|
| Title | The heading's text. |
| Fields | The `key:: value` lines right under the heading, after any blank lines. A line can have more than one. |
| Text | The lines after the fields, up to the first entry inside it. |
| Section | The nearest `#` or `##` heading above it. |
| Parent | For a deeper heading with fields inside an entry, that entry. |

`#` and `##` headings are sections, and a heading without fields is part
of the text it's in. Everything up to the next heading at the entry's level
or above belongs to it, and moves with it.

---

## What saving changes

**Only the lines you edit are rewritten.** Every other line is written
back exactly as it was read, including spacing, tabs, line endings (`\n` or
`\r\n`), a byte order mark, and whether the file ends with a newline.
Opening a file and saving it without edits gives back an identical file.

What each edit does to the file:

| Edit | In the file |
|---|---|
| Change a value | Only the value's text is replaced. A new attribute goes at the end of the line. |
| Clear a value | The attribute is removed from the line. |
| Change the title | Only the title's text is replaced. |
| Check off | `[ ]` becomes `[x]`. An item without a checkbox gets `[x] ` after its bullet. With [`when_done`](config.md#ticking-items), its fields are set on the same line too. |
| Archive | With [`archive`](config.md#archiving-ticked-items), a ticked item's lines move like a move to another section: under a heading named after its section, inside the archive heading, which are added if they aren't there. Unticking it moves them back below the items under its old heading, and archive headings left with nothing under them are taken out. |
| Add an item | A new line below the selected item and its sub-items, with the same indent and bullet. Numbered bullets count up (`2.` after `1.`). It has a checkbox if the item above has one. |
| Set a type | With [types](config.md#item-types), setting an item's type also writes the type's fields that have a default and that the item doesn't have yet, and a new ID for its `id` fields, at the end of its line, in the same edit. |
| Delete an item | The item's line, its sub-items, and text that continues it, are removed. |
| Move to another file | In a database of several files: the same lines are taken out of one file and put in the other, below the last item under a heading with the same text as the item's own (or, with a source `section`, under that heading, added at the end of the file if it isn't there), or else below the file's last item. Their indent changes to match the items they join, and they take the other file's line endings. Both files change, or neither. |
| Move to another section | The same lines are taken out and put below the last item under the other heading, or right below the heading, with a blank line between, if it has no items. Their indent changes to match the items they join. A new section is a heading added at the end of the file, at the level of the item's current heading (or `#` in a file without headings). Where the item was, blank lines that would end up two in a row, or at the start or end of the file, are taken out, so moving an item there and back gives the same file. |

How values are written:

- Dates as `YYYY-MM-DD`, however you typed them (`tomorrow`, `+1w`).
- Options the way the config spells them: typing `HIGH` writes `high`.
- Bools as `true` or `false`.
- `multi` values joined by the separator, with a space after `,` or `;`
  (`home, work`) and a space either side of other separators (`a / b`).

**Edits that would read back differently are refused.** For example, a
title containing ` note:: x` would turn into an attribute, and a title
starting with `[ ]` into a checkbox. The app explains why instead of
writing it.

**Files are saved safely.** The new text is written to a temporary file in
the same folder, which then replaces the original, so a crash or a full
disk can't leave half a file. The file's permissions are kept, and if the
file is a symlink, the file it points to is replaced and the link is kept.

**Other editors.** You can keep the file open in another editor, or press
`e` in clate to open it in yours. clate reloads it when it changes on
disk. If you have unsaved edits when that
happens, or if the file changed since clate last read it when it's about
to save, it asks what to do instead of overwriting it. See
[Saving](guide.md#saving).
