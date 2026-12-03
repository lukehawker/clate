# Config reference

clate works without a config. A config file changes how it reads your
Markdown, which fields and views you get, and how the app looks and
behaves. This page lists every setting.

- [Where config comes from](#where-config-comes-from)
- [Checking a config](#checking-a-config)
- [Top-level settings](#top-level-settings)
- [`syntax`](#syntax)
- [`editor`](#editor)
- [`external_editor`](#external_editor)
- [`databases`](#databases)
- [Fields](#fields)
- [Views](#views)
- [Sorting](#sorting)
- [Filters](#filters)
- [Dates](#dates)
- [`keys`](#keys)
- [`home`](#home)
- [`theme` and `themes`](#theme-and-themes)
- [`defaults`](#defaults)

A full example is in [`examples/clate.yaml`](../examples/clate.yaml),
and the built-in defaults, with comments, are in
[`defaults.yaml`](../crates/clate-core/src/config/defaults.yaml).

---

## Where config comes from

Settings are read from these layers. Later layers win:

1. **Built in.** Every setting has a default, built into clate.
2. **Your user config**: `~/.config/clate/config.yaml`, or
   `$XDG_CONFIG_HOME/clate/config.yaml` if that's set. Good for your theme
   and keys, and the only file that can set
   [`external_editor`](#external_editor).
3. **The project config**: `clate.yaml`, found by looking in the Markdown
   file's folder, then the folders above it. `--config PATH` uses a
   different file instead.
4. **`--set key=value`** on the command line. It can be given several
   times.

Each file only needs the settings it changes. Settings nested under a key
are merged key by key: if your user config sets `editor: { autosave:
false }`, the other `editor` settings keep their defaults. A list replaces
the list from the layer before it instead of adding to it.

`--set` takes a dotted path and a YAML value. Numbers in the path pick an
item in a list:

```sh
clate notes.md --set editor.autosave=false
clate notes.md --set theme=nord --set "keys.quit=[q, ctrl+q]"
clate --set databases.projects.views.0.name=Everything
```

Text settings accept numbers and booleans too, so `options: [1, 2, 3]` and
`default: 5` work.

### Autocomplete in your editor

clate comes with a JSON Schema for config files,
[`schema/clate.schema.json`](../schema/clate.schema.json). Editors that
use the YAML language server (VS Code with the YAML extension, Zed, Helix,
Neovim) give completions and descriptions if the first line of your
`clate.yaml` points at it:

```yaml
# yaml-language-server: $schema=path/to/clate.schema.json
```

`clate config schema [PATH]` writes the schema to a file, or prints it
with `-`.

## Checking a config

```sh
clate config check notes.md
```

This checks the config that applies to `notes.md` and prints every setting
with the value it ends up with, after a list of the layers that were read.
Leave out the file to check the config in the current folder.

Mistakes are errors, not guesses. An error names the file and line, shows
the YAML with the problem underlined, gives the setting's full name, and
says what's allowed:

```text
  × databases.projects.fields.status.type: unknown value `selct`
   ╭─[clate.yaml:12:15]
11 │       status:
12 │         type: selct
   ·               ──┬──
   ·                 ╰── unknown value `selct`
   ╰────
  help: allowed values: `auto`, `text`, `number`, `date`, `bool`, `select`, `multi`. Did you mean `select`?
```

While the app is open, it reloads the config when you save it. If the new
config has a mistake, the app keeps using the old one and shows the error.

`clate config init notes.md` writes a starter `clate.yaml` next to the
file, with a field for every attribute in it. Attributes whose values
repeat become `select` fields, and if there's one, you also get a board
view grouped by it. `--force` replaces an existing `clate.yaml`.

Every `clate.yaml` that clate makes, with `config init`, `,`, New database
or `V`, starts with the settings people most often want, commented out:
the theme, autosave, keys, column widths, `when_done`, `archive`, and an example
database with fields and views. To use one, take out the `# ` in front of
its lines, keeping the indent:

```yaml
# theme: nord                 # clate, terminal, tokyo-night, gruvbox or nord
# editor:
#   autosave: false           # save with ctrl+s, not after every edit
...
# A database, with the settings you're most likely to want:
# databases:
#   tasks:
#     source: tasks.md        # or { glob: "notes/**/*.md", exclude: old.md }
#     fields:
#       title: { label: Task, width: 60 }   # a column's name and width
...
```

---

## Top-level settings

| Setting | Default | What it is |
|---|---|---|
| `version` | `1` | The config format's version. Only `1` exists. |
| `syntax` | | How items and attributes are written. See [`syntax`](#syntax). |
| `editor` | | Saving and reloading. See [`editor`](#editor). |
| `external_editor` | `$VISUAL`, `$EDITOR`, then `nano`, `micro` or `vi` | Your own editor, for opening the Markdown file and the config. See [`external_editor`](#external_editor). |
| `theme` | `clate` | The colour theme. See [`theme` and `themes`](#theme-and-themes). |
| `themes` | five built-in themes | Your own themes, or changes to built-in ones. |
| `keys` | | The key for every action. See [`keys`](#keys). |
| `home` | | The start screen. See [`home`](#home). |
| `pane` | closed | The reading pane, under the table or board. See [`pane`](#pane). |
| `defaults` | | What every database, field and view starts from. See [`defaults`](#defaults). |
| `types` | none | Types of item, like `task`, with the fields an item of the type has. See [Item types](#item-types). |
| `type_field` | `type` | The attribute that says what type an item is, as in `type:: task`. |
| `databases` | none | Your databases, by name. See [`databases`](#databases). |

## `syntax`

```yaml
syntax:
  separator: "::"
  rows: top-level
  rows_without_database: marked
```

| Setting | Default | What it is |
|---|---|---|
| `separator` | `"::"` | What goes between an attribute's key and its value: `status:: done`. It can't be empty, contain spaces, or start with a letter, digit, `_` or `-`. `~~` works too, but `~~x~~` is strikethrough in other Markdown tools. |
| `rows` | `top-level` | Which list items are rows. `top-level`: items that aren't inside another item. `tagged`: items at any depth that have at least one attribute. `marked`: items at any depth that have a checkbox or at least one attribute. `all`: every item, at any depth. |
| `rows_without_database` | `marked` | Which list items are rows in a file that no database is set up for, like a README or a quick note. With `marked`, bullets of prose aren't shown as rows: only tasks and items with fields. `show_all_items` (`A`) shows every list item for a while. |

See [Markdown syntax](markdown.md) for how items are read.

## `editor`

```yaml
editor:
  autosave: true
  confirm_delete: true
  reload_delay_ms: 200
```

| Setting | Default | What it is |
|---|---|---|
| `autosave` | `true` | Save the file after every edit. If `false`, edits wait until you press `save` (ctrl+s), the status bar shows `● unsaved`, and quitting asks first. |
| `confirm_delete` | `true` | Ask before deleting an item. |
| `reload_delay_ms` | `200` | How long to wait after the Markdown file or a config file changes on disk before reloading it, in milliseconds. Editors often write a file several times when saving it. |

## `external_editor`

`open_file` (`e`) opens the selected item's file in your own editor, at the
item's line, and `edit_config` (`,`) opens the config. clate hands the
terminal to the editor, and when it closes, reads the file again.

Set `external_editor` in your [user config](#where-config-comes-from) or
with `--set`. A project's `clate.yaml` can't set it, and clate stops with
an error if one tries: a `clate.yaml` can come from anyone, like a cloned
repo or a shared folder, so it mustn't choose a program for clate to run.

```yaml
external_editor:
  command: [$VISUAL, $EDITOR, nano, micro, vi]
  args: ["+{line}", "{file}"]
```

| Setting | Default | What it is |
|---|---|---|
| `command` | `[$VISUAL, $EDITOR, nano, micro, vi]` | Commands to try, in order. `$NAME` is an environment variable, used if it's set; any other command is used if it's installed. A command can have arguments, separated by spaces, like `code --wait`. |
| `args` | `["+{line}", "{file}"]` | The arguments after the command. `{file}` is the file's path, and `{line}` the line to start on. `+{line}` works for vi, Vim, Neovim, Helix, nano, Emacs and micro. |

So with `$VISUAL` and `$EDITOR` unset, files open in nano, which lists its
keys at the bottom (ctrl+o saves, ctrl+x quits), or else micro or vi. The
first time clate picks one this way, the status bar says which, and how
to choose another.

For an editor that opens a window, use its option to wait until the file is
closed, and its way of giving a line:

```yaml
external_editor:
  command: ["code --wait"]          # VS Code; `zed --wait` and `subl --wait` are alike
  args: ["--goto", "{file}:{line}"] # for Zed and Sublime Text: ["{file}:{line}"]
```

## `databases`

A database is the list items of a Markdown file, of one section of it, or
of every file a glob matches, with its fields and views. Databases have
names of your choosing:

```yaml
databases:
  projects:
    source: notes.md
    fields:
      status: { type: select, options: [todo, doing, done] }
    views:
      - { name: All, type: table }
      - { name: Board, type: board, group_by: status }

  admin:
    source: { file: notes.md, section: Admin }

  everything:
    source: { glob: "notes/**/*.md" }
```

| Setting | What it is |
|---|---|
| `source` | The Markdown file, as a path relative to the config file it's written in. Or `{ file, section }` for only the items under a heading, or `{ glob, section }` for several files. |
| `fields` | Settings for fields, by attribute name. See [Fields](#fields). Attributes that aren't listed still show up, with a guessed type. |
| `views` | The database's views. See [Views](#views). If you leave this out, you get `defaults.database.views`: one table called `Table`. |
| `new_items` | How items added with `n` are written. See [New items](#new-items). |
| `when_done`, `when_undone` | Fields to set when you tick or untick an item. See [Ticking items](#ticking-items). |
| `archive` | A heading that ticked items move under, and unticked ones move back out of. See [Archiving ticked items](#archiving-ticked-items). |
| `items` | What the rows are: `list` items (the default), or `entries`, which are headings with fields under them. See [Entries](#entries). |
| `entry_level` | For `entries`: the level of the top entry headings, `3` (`###`) by default. |

`source` as a map:

| Setting | What it is |
|---|---|
| `file` | The Markdown file. |
| `glob` | Instead of `file`: every Markdown file whose path matches this glob, relative to the config file's folder. |
| `exclude` | With `glob`: files to leave out, matched the same way: one, like `old.md`, or a list, like `[old.md, "drafts/*"]`. |
| `section` | Only the items under headings with this text, including the headings below them. With `glob`, in each file. |

### New items

```yaml
databases:
  tasks:
    source: todo.md
    new_items: { checkbox: always }   # every new item gets `[ ]`
```

| Setting | Default | What it is |
|---|---|---|
| `checkbox` | `like_above` | Whether a new item gets a checkbox: `like_above` gives it one if the item it goes below has one, `always` always does, and `never` never does. |
| `without_selection` | `top` | Where a new item goes when no row is selected, like when the filter matches nothing: `top` puts it above the first item, and `bottom` below the last. In a database of one section, that's the section's first or last item. With a row selected, it goes below that row. |

To set it for every database, put it in
[`defaults.database`](#defaults): `defaults: { database: { new_items: {
checkbox: always } } }`.

### Ticking items

`space` ticks an item's checkbox. `when_done` sets fields as well when you
tick it, and `when_undone` when you untick it:

```yaml
databases:
  tasks:
    source: todo.md
    when_done:   { status: done, completed: today }
    when_undone: { status: todo, completed: "" }   # "" removes it
```

Ticking `- [ ] Call Sam status:: doing` then gives `- [x] Call Sam
status:: done completed:: 2026-11-30`, and unticking it gives `- [ ] Call
Sam status:: todo`. The tick and the fields are one edit, so one undo puts
them all back.

| Setting | Default | What it is |
|---|---|---|
| `when_done` | `{}` | Fields to set when an item is ticked, by name. |
| `when_undone` | `{}` | Fields to set when an item is unticked. Without it, the fields `when_done` set stay as they are. |

- A field the item doesn't have is added at the end of its line, and an
  empty value (`""`) removes the field if the item has it.
- Values are written the way the field writes them: an option of a
  `select` field as it's written in `options`. A value a field can't take,
  like one that isn't an option of a `strict` field, is an error when the
  config loads.
- A date relative to today, like `today` or `-1d` (see [Dates](#dates)), is
  written as the date for a `date` field, and for a field without a `type`,
  so `completed: today` works before any item has a `completed`. A field
  set to `type: text` gets the word `today`.
- It happens however the item is ticked: with `space`, by editing the
  `done` cell, or by moving its card on a board grouped by `done`. Changing
  `status` to `done` some other way doesn't tick the item.
- `title`, `done`, `section` and `file` can't be set this way.

To set it for every database, put it in
[`defaults.database`](#defaults). A database's own `when_done` adds to it,
field by field.

Databases that clate writes for you (with `clate config init`, New
database, `,` on a file without one, and `V`) have these lines, and
[`archive`](#archiving-ticked-items), commented out, ready to turn on by
taking out the `#`. If the file has a select field with a `done` option,
they use it:

```yaml
    # Remove the # to set fields when you tick or untick an item (space):
    # when_done: { status: done, completed: today }
    # when_undone: { status: todo, completed: "" }
    # Remove the # to move ticked items under an Archive heading, and unticked ones back:
    # archive: Archive
```

### Archiving ticked items

With `archive`, ticking an item moves it under a heading with that name,
so the items you've done are out of the way, and unticking it moves it
back:

```yaml
databases:
  tasks:
    source: todo.md
    archive: Archive
```

Inside the archive, each item goes under a heading named after the
section it came from, so the file still says where it belongs:

```markdown
## Website

- [ ] Write FAQ
- [ ] Fix form
```

Ticking "Fix form" gives:

```markdown
## Website

- [ ] Write FAQ

## Archive

### Website

- [x] Fix form
```

| Setting | Default | What it is |
|---|---|---|
| `archive` | `null` | The text of the archive heading. `null` turns it off. |

- The archive is added the first time you tick an item: at the end of the
  file, one level below its only top-level heading (like `# Todo`), or
  beside its top-level headings if it has several. A database of one
  `section` keeps its archive in that section, one level below it. If
  there's already a heading with the archive's name, that's used.
- An item from the section the archive is in, or from above every
  heading, goes right under the archive heading, without one of its own.
- Unticking an item moves it back below the items under its heading. If
  that heading has gone, it's added again above the archive. Archive
  headings left with nothing under them are taken out, so ticking and
  unticking the last item of a section gives back the same file.
- Its sub-items go with it. A ticked sub-item stays with its item.
- The move, the tick and the [`when_done`](#ticking-items) fields are one
  edit, so one undo puts them all back. The selection stays where it was,
  on the next row.
- Archived items are still rows, with `done` ticked, and their `section`
  is the heading they came from (or the archive's name, for one right
  under it). To hide them, filter on `done: false`.
- New items aren't added to the archive: with nothing selected, they go
  above it.

To archive in every database, put it in [`defaults.database`](#defaults),
and set `archive: null` in a database to turn it off there.

### Entries

With `items: entries`, a database's rows are headings with `key:: value`
lines right under them, instead of list items. Each one is a note with its
own text:

```yaml
databases:
  notes:
    source: notes.md
    items: entries
```

```markdown
## Website

### Fix booking form
type:: task
status:: todo

The form drops the phone number on mobile.

#### Check Safari
status:: todo

### Ideas

A heading without fields is only a heading.
```

- **Entries start at `entry_level`**, `###` by default. Headings above it
  (`#` and `##`) are sections, never entries, even with fields under them.
- **A heading is an entry if it has fields** right under it, one or more
  to a line, after any blank lines. Other headings are part of the text.
- **An entry is a block:** its heading, its fields, its text, and any
  entries inside it, up to the next heading at its level or above.
  Moving or deleting an entry takes the whole block.
- **Child entries:** a deeper heading with fields inside an entry is a child
  entry, and a row too. The built-in `parent` column shows the entry it's
  in. Editing `parent` puts the entry inside another one, at the end of
  it and one level below, or with `(none)`, back at the end of its section
  as a `###`. Its children move with it. Markdown stops at `######`, so
  that's as deep as they go.
- **`section`** is the `#` or `##` heading an entry is under. Moving an
  entry to another section puts it at the end of that section, as a `###`.
- **Fields** are edited on their own lines. A new field goes below the
  others, and removing one removes its line. An entry keeps at least one
  field, or it would only be a heading.
- **New entries** (`n`) go below the selected entry and its children, at
  its level, so a new entry below a child is a child too. With nothing
  selected, they're `###`. A new entry with no values gets an empty field,
  like `type::`, so that it's an entry.
- **Entries have no checkbox,** so there's no `done` column. `space` writes
  [`when_done`](#ticking-items), or `when_undone` if the entry already has
  the values `when_done` writes (apart from dates like `completed: today`).
  Without `when_done`, `space` says so. `archive` doesn't move entries.
- **Their text** shows with `z`, in a pop-up, or in the [reading
  pane](#pane), which `p` shows and hides.

### Several files

With `glob`, the database's rows are the items of every file that matches,
in order of the files' paths. A glob matches paths from the config file's
folder: `*` matches any name within a folder, `**` any number of folders,
`?` one character, and `{a,b}` either `a` or `b`.

| Glob | Matches |
|---|---|
| `notes/*.md` | the `.md` files in `notes`, but not in folders inside it |
| `notes/**/*.md` | the `.md` files in `notes` and every folder inside it |
| `**/*.md` | every `.md` file in the config file's folder and below |
| `{inbox,projects/*}.md` | `inbox.md`, and the `.md` files in `projects` |

To leave some files out, list them, or globs for them, in `exclude`:

```yaml
databases:
  todo:
    source: { glob: "*.md", exclude: [README.md, "archive/*"] }
```

Hidden files and folders (whose names start with `.`, like `.obsidian`)
are skipped, and so is anything a `.gitignore` or `.ignore` file leaves
out, as on the start screen. A file that isn't UTF-8 text is left out, and
the status bar says so.

Each item is edited and saved in its own file, and only the lines that
changed are written, as with one file. Undo puts back each file as it was.
While clate is open, files that start or stop matching are added or
dropped, and the status bar says which; a file with unsaved edits is kept
until it's saved, even if it's gone from disk.

A new item goes below the selected one, in its file. If the view has no
rows, it goes at the end of the first file (or with `section`, the first
file with that heading), and the status bar says which file. On a board
grouped by `file`, it goes in the column's file.

A glob database has one more built-in field, `file`: the path of the file
each item is in, from the config file's folder, like `notes/work.md`. It
can be shown, filtered (`file: notes/work.md`), sorted and grouped by.
Editing it moves the item to another file, or a new one; so does moving a
card on a board grouped by `file`. In databases with one file, `file` is an
ordinary attribute.

An item moved to another file takes its sub-items and the lines that
continue it, and goes:

- with `section`, under that heading in the other file, which is added at
  the end of the file if it isn't there;
- otherwise under a heading with the same text as its own, if the other
  file has one;
- otherwise below the other file's last item.

A new file's name is relative to the config file's folder, gets the first
of `home.extensions` if it has none, and has to be one the glob matches.
It's made, with its folders, when it's saved.

**Which database opens:** `clate notes.md` opens the first database whose
`source` is `notes.md`. If there's none, the first database whose `glob`
matches it, with only that file, and if there's none of those either, the
file with default settings. `clate` on its own opens the [start screen](guide.md#the-start-screen),
to choose a database or file. `--db NAME` opens a database by name, and
`--view NAME` the view to start in.

---

## Fields

Every attribute in the file is a field. The built-in fields are:

- `title`: the item's text before its first attribute;
- `done`: the item's checkbox;
- `section`: the heading above the item. Editing it moves the item under
  another heading. It sorts in the order headings appear in the file.
- `file`, in a database with a [glob](#several-files): the file the item is
  in.

Fields are shown in this order: `title`, `done`, the fields in the config,
other attributes in the order they first appear in the file, then
`section`, then `file`.

```yaml
fields:
  title:    { label: Task, width: 40 }
  status:
    type: select
    default: todo
    options:
      - { value: todo,  color: gray }
      - { value: doing, color: blue }
      - { value: done,  color: green }
  priority: { type: select, strict: true, options: [low, medium, high] }
  tags:     { type: multi, options: [home, work] }
  due:      { type: date, format: "%d %b", default: +7d }
  cost:     { type: number, decimals: 2 }
  paid:     { type: bool }
  owner:    { type: text, hidden: true }
```

Field names start with a letter and contain only letters, digits, `_` and
`-`. `any`, `all` and `none` can't be field names: they combine conditions
in filters.

### Settings every field has

| Setting | Default | What it is |
|---|---|---|
| `type` | `auto` | The field's type. See below. |
| `label` | the field's name | The column header, and the name on cards. |
| `width` | fits the values | The column width, in characters. |
| `hidden` | `false` | Leave the field out of tables that don't list their `columns`. |
| `default` | none | The value new items get. For a date, a date or a relative date like `today` or `+7d`. |

The built-in fields accept `label`, `width` and `hidden`, and nothing else.

### Types

| Type | In the file | Settings |
|---|---|---|
| `auto` | anything | A type guessed from the values: `YYYY-MM-DD` is a date, a plain number (`12`, `-3`, `18.50`) is a number, `true`/`false` is a bool, and anything else is text. |
| `text` | any text | |
| `number` | `18.5` | `decimals`: how many decimals to show. Shown as written if not set. |
| `date` | `2026-12-05` | `format`: how dates are shown, strftime-style. Default `"%Y-%m-%d"`. See [Dates](#dates). |
| `bool` | `true` or `false` | |
| `select` | one value | `options`, `strict` |
| `multi` | `a, b, c` | `options`, `strict`, `separator` |
| `id` | `t7k2m9` | No `default`: see below. |

`select` and `multi` settings:

| Setting | Default | What it is |
|---|---|---|
| `options` | none | The options, in order. The order is used for sorting, for board columns, and for the lists you choose values from. An option is a value, or a map with the option's `value` and its `color`, which is a [colour](#colours): `{ value: done, color: green }`. |
| `strict` | `false` | Only allow the options. The app only offers the options, and other values in the file are shown in the theme's `warning` colour. Without `strict`, the app also offers values found in the file, and you can type a new one. |
| `separator` | `","` | `multi` only: what goes between values. When the app writes values, it puts a space after `,` and `;`, and a space either side of other separators: `a, b`, `a / b`. |

A value that doesn't fit its field's type, like `cost:: lots` in a number
field, is shown in the theme's `warning` colour, sorts after the values
that fit, and can't be typed in the app.

**`id` fields** hold a short ID, like `t7k2m9`: six lowercase letters and
digits, leaving out ones that look alike (`0`, `1`, `i`, `l`, `o`). clate
writes a new one, unused anywhere in the database, when an item is added
to a database with an `id` field, or gets an [item type](#item-types) that
has one. After that it never changes it, so you can use it to refer to the
item. You can still edit it, or write your own. An ID that two items in the
database have is shown in the `warning` colour.

---

## Item types

A type of item, like `task` or `meeting`, is a set of fields that items of
that type have. An item's type is its `type` attribute:

```markdown
- Fix booking form type:: task
```

Types are set at the top level of the config, and their fields are written
like a database's [fields](#fields):

```yaml
types:
  task:
    fields:
      status: { type: select, options: [todo, doing, done], default: todo }
      due:    { type: date, default: +7d }
  meeting:
    fields:
      date:   { type: date, default: today }
      people: { type: multi }
```

When you set an item's type in clate, it gets the type's fields that have
a `default` and that it doesn't have yet, in the same edit, and the status
bar says what was added. On 28 November, giving `- Fix booking form` the
type `task` makes it:

```markdown
- Fix booking form type:: task status:: todo due:: 2026-12-05
```

- The `type` column offers the types in a list, and takes other values
  too. Until an item has a type, the column is hidden: add a type to an
  item with `a` (add field), or show the column with `c`. A board grouped
  by `type` has a column for each type, and moving a card to one sets its
  type.
- A new item gets its type's defaults too, when it gets a type from the
  view's filter (like a view with `filter: { type: task }`) or from the
  board column it's added in. Other new items don't get them.
- Fields without a default aren't written, but they show as columns for
  items of the type, ready to fill in.
- Changing an item's type adds the new type's defaults, and keeps every
  field it has.
- A type's [`id` fields](#types) get a new ID instead of a default, once:
  changing the type keeps the ID the item has.
- Nothing is written when a file is opened: an item you give a type in
  another editor shows its type's columns, and gets its defaults only when
  you set its type in clate.
- Type names match in any case, so `type:: Task` is a `task`.
- A database's columns include the fields of every type its items have. If
  the database's own `fields` have the same field, those settings win, and
  if two types have it, the type listed first wins.

| Setting | What it is |
|---|---|
| `fields` | The type's fields, by attribute name, with the same settings as a database's fields. `title`, `done`, `section`, `file` and the type field itself can't be among them. |

If you use `type::` for something else already, `type_field` changes the
attribute that holds the type: with `type_field: kind`, it's `kind:: task`.

---

## Views

A database has one or more views, shown as tabs. You can also make one in
the app: set a filter, sort and columns, then press `V` to save them as a
new view here (see [Saving a view](guide.md#saving-a-view)). Every view
has:

| Setting | Default | What it is |
|---|---|---|
| `name` | | The tab's name. Each view in a database needs its own. |
| `type` | `table` | `table` or `board`. |
| `sort` | none | The fields to sort by. See [Sorting](#sorting). |
| `filter` | none | Only show the items that match. See [Filters](#filters). |

### Tables

| Setting | Default | What it is |
|---|---|---|
| `columns` | every field that isn't `hidden` | The columns, in order. |
| `max_column_width` | `40` | The widest a column gets when it fits its values, in characters, at least 8. Longer values are cut with `…`, and `expand` (`z`) shows the selected cell in full. A field's own `width` isn't limited by it. |
| `empty_cell` | `"·"` | What the selected row shows in its empty cells, in the muted colour, so you can see which fields the item doesn't have. `""` shows nothing. |

```yaml
- name: Due soon
  type: table
  columns: [title, due, status]
  filter: { status: { not: done }, due: { before: +14d } }
  sort: [due]
```

### Boards

A board has a column of cards for each value of a field. For a `select`
field, there's a column for every option in order, then for other values
found in the file, then `(none)` for items without a value. For other
fields, there's a column for every value, sorted. A `multi` field is
grouped by its first value.

| Setting | Default | What it is |
|---|---|---|
| `group_by` | | The field whose values are the columns. Required. |
| `card` | none | The fields shown on each card, under its title. |
| `hide_empty_groups` | `false` | Hide columns that have no cards. You can still move a card into one, which then shows again. |
| `column_width` | `26` | How wide each column is, in characters, at least 8. If the columns don't fit, the board scrolls sideways. |

```yaml
- name: Board
  type: board
  group_by: status
  card: [priority, due]
  column_width: 24
```

## Sorting

`sort` is a list of field names. A `-` in front sorts that field from
highest to lowest:

```yaml
sort: [section, -priority, due]
```

Values are compared by their field's type: numbers as numbers, dates as
dates, select options in the order of `options`, `section` in the order
headings appear, and text ignoring case. Items without a value always come
last. Items that compare the same stay in the order they're in the file.

## Filters

A filter is a map of fields to conditions. An item is shown if it matches
every one:

```yaml
filter:
  priority: high                          # the same as { eq: high }
  status: { not_in: [done, waiting] }
  due: { before: +7d }
  owner: { empty: false }
  any:                                    # at least one of these
    - section: Website
    - title: { contains: urgent }
```

| Operator | Matches items whose value |
|---|---|
| `eq` | is this. Writing the value alone means `eq`. |
| `not` | isn't this. Items without a value match. |
| `in` | is one of these: `{ in: [a, b] }`. |
| `not_in` | isn't any of these. Items without a value match. |
| `contains` | contains this text, ignoring case. For a `multi` field, one of its values contains it. |
| `gt`, `gte`, `lt`, `lte` | is greater than, at least, less than, or at most this. |
| `before`, `after` | is a date before or after this date. The date itself doesn't count. Date fields only. |
| `empty` | `true`: has no value. `false`: has one. |

Several operators on one field must all match: `due: { after: today,
before: +7d }`.

| Key | Matches if |
|---|---|
| `any` | at least one of its filters matches (OR). |
| `all` | every one of its filters matches (AND). |
| `none` | none of its filters match (NOT). |

`any`, `all` and `none` take a list of filters, or a single one.

Values are compared by the field's type, as for [sorting](#sorting): `cost:
{ gt: 10 }` compares numbers, and `due: { lt: 2026-12-01 }` compares dates.
Text and options are compared ignoring case, and `done: true` matches
checked items. On a `multi` field, `eq` matches if any of the values is
equal.

**Filters that can't match are errors.** That covers a value that isn't
one of a `strict` field's options, a value of the wrong type (`cost: { gt:
lots }`), and `before` or `after` on a field that isn't a date. A view's
filter is checked when the config loads, against the fields in the config.
The app's filter bar checks against every field, so it also catches a
field name that doesn't exist.

The app's `/` filter bar takes the same filters written on one line:
`status: doing, due: {before: +7d}`.

## Dates

Dates are written `YYYY-MM-DD` in the file. In filters and `default`, you
can also write a date relative to today:

| Written | Means |
|---|---|
| `today`, `yesterday`, `tomorrow` | that day |
| `+3d`, `-3d` | 3 days from today, 3 days ago |
| `+2w`, `-2w` | weeks |
| `+1m`, `-1m` | months. Adding a month to the 31st gives the last day of a shorter month. |
| `+1y`, `-1y` | years |
| `2026-12-31` | that date |

`format` sets how a date field is shown. It uses strftime codes:

| Code | Shows | Code | Shows |
|---|---|---|---|
| `%Y` | `2026` | `%y` | `26` |
| `%m` | `12` | `%b` / `%B` | `Dec` / `December` |
| `%d` | `05` | `%e` | ` 5` |
| `%a` / `%A` | `Sat` / `Saturday` | `%%` | `%` |

So `"%d %b"` shows `05 Dec`, and `"%a %e %b %Y"` shows `Sat  5 Dec 2026`.
The full list is in the
[jiff documentation](https://docs.rs/jiff/latest/jiff/fmt/strtime/index.html).
The format only changes how dates are shown: the file always has
`YYYY-MM-DD`.

---

## `keys`

Every action has a key, or a list of keys:

```yaml
keys:
  toggle_done: [space, x]
  quit: [q, ctrl+q]
```

A key is one character (`x`, `G`, `/`, `?`), or one of `enter`, `esc`,
`tab`, `backspace`, `delete`, `insert`, `home`, `end`, `pageup`, `pagedown`,
`up`, `down`, `left`, `right`, `space` and `f1` to `f24`. Put `ctrl+`,
`alt+` or `shift+` in front for modifiers: `ctrl+r`, `shift+tab`,
`alt+left`. An upper-case letter is the same as `shift+` that letter, so
`G` and `shift+g` both mean Shift and G. Quote keys that YAML would read
differently: `help: "?"`, `edit_config: ","`.

| Action | Default | What it does |
|---|---|---|
| `move_up` | `up`, `k` | Previous row or card. |
| `move_down` | `down`, `j` | Next row or card. |
| `move_left` | `left`, `h` | Previous column. |
| `move_right` | `right`, `l` | Next column. |
| `first_row` | `home`, `g` | First row, or first card in the column. |
| `last_row` | `end`, `G` | Last row, or last card in the column. |
| `page_up` | `pageup`, `ctrl+u` | Up a screen. |
| `page_down` | `pagedown`, `ctrl+d` | Down a screen. |
| `edit` | `enter` | Edit the selected cell. On a board, choose a field of the card to edit. |
| `toggle_done` | `space` | Check or uncheck the item, set the fields in [`when_done` or `when_undone`](#ticking-items), and move it into or out of the [`archive`](#archiving-ticked-items). In a list of `multi` values, turn the selected value on or off. |
| `new_item` | `n` | Add an item below the selected one. |
| `delete_item` | `d` | Delete the selected item. |
| `add_field` | `a` | Add a field to the selected item. |
| `sort` | `s` | Sort by a field, until you quit. |
| `filter` | `/` | Open the filter bar. |
| `columns` | `c` | Show or hide columns, or on a board, choose the fields on cards, until you quit. |
| `expand` | `z` | In a table, show the selected cell's whole value in a pop-up, for one that's cut short with `…`. On an [entry](#entries), show its text. |
| `toggle_pane` | `p` | Show or hide the [reading pane](#pane). |
| `toggle_page` | `r` | Read the file as a page, with its Markdown rendered: headings, lists, tables, code and formatting without the marks. Again to go back to the table or board. A file with no tasks or fields opens this way. |
| `show_all_items` | `A` | In a file that no database is set up for, show every list item, not only tasks and items with fields (see [`rows_without_database`](#syntax)). Again to go back. |
| `move_card_left` | `H`, `shift+left` | Move the card to the column on its left. |
| `move_card_right` | `L`, `shift+right` | Move the card to the column on its right. |
| `back` | `esc`, `backspace` | Back out one step: close an error message, then clear the filter, then go to the start screen, to open another file or database. |
| `open_file` | `e` | Open the selected item's file in your editor, at its line. On the start screen, the selected file. See [`external_editor`](#external_editor). |
| `edit_config` | `,` | Open the config in your editor: the file the database is in, at its line. For a file with default settings, a database for it is added to the folder's `clate.yaml` first, which is made if there isn't one. In a config error, opens the file at the mistake. |
| `new_database` | `N` | On the start screen: add a database to the folder's `clate.yaml`. |
| `next_view` | `tab` | Next view. |
| `prev_view` | `shift+tab` | Previous view. |
| `pick_view` | `v` | Choose a view from a list. |
| `save_view` | `V` | Save the view, with the filter, sort and columns you set in the app, as a new view in the config file the database is in. See [Saving a view](guide.md#saving-a-view). |
| `undo` | `u` | Undo the last edit. |
| `redo` | `ctrl+r` | Redo what was undone. |
| `save` | `ctrl+s` | Save, when `autosave` is off. |
| `confirm` | `enter` | Choose in a list or question, or apply what's typed. |
| `cancel` | `esc` | Close a list, question or bar without changing anything. |
| `complete` | `tab` | In the edit bar, fill in the first suggested value; press it again for the next. See [Editing](guide.md#editing). |
| `help` | `?` | List the keys that work on the screen you're on, what they do, and their names here. |
| `quit` | `q`, `ctrl+c` | Quit. Closes a list or question first. |

Actions can share a key if they're used in different places: `enter` is
`edit` in the table and `confirm` in lists, questions and bars, and `esc`
is `back` in the table and `cancel` in them. While you're
typing in a bar, every plain character types itself, so `q` types a `q`;
`confirm`, `cancel` and `quit` only work there with keys that aren't plain
characters, like `enter`, `esc` and `ctrl+c`.

---

## `pane`

The reading pane shows the selected item's text under the table or board:
an [entry](#entries)'s text, or the lines that continue a list item and its
sub-items. `p` (`toggle_pane`) shows and hides it.

```yaml
pane:
  open: true     # show it from the start
  height: 12
```

| Setting | Default | What it is |
|---|---|---|
| `open` | `false` | Whether it's showing when clate starts. |
| `height` | `10` | How many lines high it is, at most. It never takes more than half the screen. |

---

## `home`

The start screen, which you get when you run `clate` without a file. It
lists the databases in the configs it finds, and the Markdown files in the
current folder and the folders below it. Hidden files and folders are
skipped, and so is anything a `.gitignore` or `.ignore` file leaves out.

```yaml
home:
  extensions: [md, markdown]
  max_depth: 3
```

| Setting | Default | What it is |
|---|---|---|
| `extensions` | `[md, markdown]` | The extensions of the files to list. Case doesn't matter, and a leading `.` is fine. The first one is added to the names of new files that don't have one. |
| `max_depth` | `3` | How many folders below the current one to look in. `0` is only the current folder. |

---

## `theme` and `themes`

```yaml
theme: nord
```

The built-in themes are:

- `clate` (the default): a dark navy background, with an orange accent.
  It's tokyo-night's colours, apart from the accent.
- `terminal`: your terminal's own colours, for a light terminal, or to
  match the rest of it.
- `tokyo-night`, `gruvbox` and `nord`.

`themes` adds themes or changes built-in ones. A theme with `base` starts
from another theme and only needs the slots it changes. A theme without
`base` must set every slot.

```yaml
theme: mine
themes:
  mine:
    base: clate
    accent: "#7aa2f7"
    selection: { bg: "#3b4261", bold: true }
  nord:                     # change part of a built-in theme
    accent: yellow
```

| Slot | Used for |
|---|---|
| `bg` | the background |
| `fg` | text |
| `muted` | secondary text: other tabs, hints, labels on cards |
| `accent` | the current tab, prompts, the selected board column's rule |
| `border` | borders and separators |
| `selection` | the selected row, card and list line |
| `header` | column headers and titles |
| `error` | errors |
| `warning` | values that don't fit their field, and `● unsaved` |
| `success` | messages after an action |

A slot is a colour or a style. A colour on its own sets the background for
`bg` and `selection`, and the text colour for the other slots. A style is a
map:

| Setting | What it is |
|---|---|
| `fg` | the text colour |
| `bg` | the background colour |
| `bold`, `italic`, `underline`, `dim`, `reversed` | `true` or `false` |

### Colours

A colour is one of:

- a terminal colour: `black`, `red`, `green`, `yellow`, `blue`, `magenta`,
  `cyan`, `white`, or the same with `bright-` in front (`bright-black`,
  `bright-red`, `bright-green`, `bright-yellow`, `bright-blue`,
  `bright-magenta`, `bright-cyan`, `bright-white`). `gray` and `grey` mean
  `bright-black`;
- a hex value, in quotes: `"#ff9e64"`;
- `reset`: the terminal's own colour.

Terminal colours follow your terminal's palette, so they suit any theme.
Select options use the same colours: `{ value: done, color: green }`.

---

## `defaults`

`defaults` holds what every database, field and view starts from. Anything
set on the database, field or view itself replaces it. Change these to set
something everywhere at once:

```yaml
defaults:
  date: { format: "%d %b" }       # every date field
  board: { column_width: 30 }     # every board
```

| Setting | What it holds | Built-in value |
|---|---|---|
| `database` | `fields`, `views`, `new_items`, `when_done`, `when_undone`, `archive`, `items` and `entry_level` for every database | no fields, `views: [{ name: Table, type: table }]`, `new_items: { checkbox: like_above, without_selection: top }`, no `when_done`, `when_undone` or `archive`, `items: list` and `entry_level: 3` |
| `field` | settings for every field | `type: auto`, `hidden: false` |
| `date` | settings for date fields | `format: "%Y-%m-%d"` |
| `select` | settings for select fields | `options: []`, `strict: false` |
| `multi` | settings for multi fields | `options: []`, `strict: false`, `separator: ","` |
| `view` | settings for every view | `type: table`, `sort: []` |
| `table` | settings for table views | `max_column_width: 40`, `empty_cell: "·"` |
| `board` | settings for board views | `card: []`, `hide_empty_groups: false`, `column_width: 26` |
