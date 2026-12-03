# Using clate

- [Opening a file](#opening-a-file)
- [The start screen](#the-start-screen)
- [The screen](#the-screen)
- [Moving around](#moving-around)
- [Views](#views)
- [Filtering](#filtering)
- [Sorting and columns](#sorting-and-columns)
- [Editing](#editing)
- [Adding and deleting](#adding-and-deleting)
- [Undo](#undo)
- [Saving](#saving)
- [Boards](#boards)
- [Several files as one database](#several-files-as-one-database)
- [Editing the file or the config yourself](#editing-the-file-or-the-config-yourself)
- [Changing the config while the app is open](#changing-the-config-while-the-app-is-open)
- [Other commands](#other-commands)

Keys on this page are the defaults. Press `?` in the app to see yours, and
see [`keys`](config.md#keys) to change them.

## Opening a file

```sh
clate                          # the start screen: choose a database or file
clate notes.md                 # open a file
clate notes.md --view Board    # start in a view
clate --db admin               # open a database by name
```

clate looks for `clate.yaml` in the file's folder and the folders above
it. Without one, you get a single table showing every field. Run `clate
config init notes.md`, or press `,` in the app, to get a starter config
with fields guessed from the file, and the settings you're most likely to
want written in, commented out (see
[Editing the file or the config yourself](#editing-the-file-or-the-config-yourself)).
See [Config reference](config.md) for everything it can set.

`--config PATH` uses another config file, and `--set key=value` changes one
setting for this run, like `--set theme=nord`.

## The start screen

Run `clate` without a file to get a list of what you can open:

```text
 clate › ~/notes

 Databases
   tasks  todo.md                                            3 items
   admin  todo.md › Admin                                     1 item
   New database…

 Files
   README.md                                                no items
   notes/ideas.md                                             1 item
   todo.md                                                   3 items
   New file…

 2 databases · 3 files    enter open · / filter · n new file · ? help
```

- **Databases** are the ones in the config for this folder, and in any
  `clate.yaml` in the folders below it.
- **Files** are the Markdown files in this folder and the folders below
  it, as deep as `home.max_depth` (3 by default). Hidden files and folders
  are left out, and so is anything a `.gitignore` or `.ignore` file leaves
  out. Each file's items are counted as it would open: with its database
  in the config for its folder, or if it has none, only its tasks and
  items with fields. Files with none, like a README, are dimmed and listed
  after the rest.
- A config with a mistake is listed at the top. Enter shows the error.

Enter opens the selected database or file. `/` filters the list as you
type, and Esc clears the filter. **New file…** (or `n`) makes an empty
Markdown file with the name you type, adding `.md` if it doesn't have an
extension, and opens it. A name with folders in it, like `lists/shopping`,
makes the folders too, and a file that's already there is opened as it is.

**New database…** (or `N`) adds a database to this folder's
`clate.yaml`, making the file if there isn't one:

1. Type its source: a Markdown file (`todo`, with `.md` added), or a glob
   for several files (`notes/*.md`). It starts with the selected file, if
   one is selected. Below the bar, it says how many files a glob matches,
   or that a file will be made.
2. Type its name. It starts with the file's name, or the glob's first
   folder.

Its fields are guessed from the files, as `clate config init` does, and
the database opens. The rest of `clate.yaml`, comments and all, is left
as it was. Change its fields and views afterwards with `,` (see below).

`e` opens the selected file in your editor, and `,` opens the config: the
selected database's, at its line, or this folder's. A config with a
mistake opens at the mistake. See
[Editing the file or the config yourself](#editing-the-file-or-the-config-yourself).

From inside a database, Esc (or Backspace) backs out one step at a time:
it closes an error message if there is one, then clears the filter if
you've set one, then goes back to the start screen. If there are unsaved
edits, you're asked whether to save them first. The list is made again
each time, so new files show up.

## The screen

```text
 All │ Board │ Due soon │ High priority, not started

Task                                     status      priority ▼ due    section ▲
Redesign landing page                    doing       high       05 Dec Website
Update opening hours                     done        medium            Website
Fix booking form                         todo        low               Website
Write FAQ section                        in progress                   Website
Plain item with no attributes yet                                      Website
Order supplies                           waiting     high              Admin
Renew domain                             todo                   31 Dec Admin
Numbered item                            todo                          Admin
Other numbered style                     done                          Admin

 projects › All   9 of 9 rows                                 esc back · ? help
```

- **Along the top**, the database's views. The current one is underlined.
- **The table** has a row for each item and a column for each field. `▲`
  and `▼` mark the fields it's sorted by. Select values are shown in their
  options' colours, and values that don't fit their field's type in the
  theme's warning colour.
- **The status bar** shows the database and view, how many rows are shown
  out of how many the database has, `● unsaved` if there are edits that
  aren't saved, and the filter and sort you've set. Messages appear here
  after an action: notes go away at the next key press, and errors stay
  until something replaces them, or you press Esc. On the right, Esc goes
  back to the start screen, and `?` lists the keys that work on the screen
  you're on, with what they do and their names in the config. That hint is
  left out while a message needs the room.

The table scrolls down to keep the selected row on screen, and sideways to
keep the selected column on screen. A column that only partly fits is cut
off with `…`.

Titles show their [formatting](markdown.md#formatting-in-titles), like
bold and links, without the Markdown marks. A title ending with a muted `¶`
has more lines under it: `z` or the reading pane (`p`) shows them.

**A file that no database is set up for**, like a README, shows only its
tasks and items with fields, so bullets of prose don't look like a table.
`A` shows every list item, and `A` again goes back. To keep every item,
add a database for the file with `,` or **New database…**.

**Reading a file as a page:** a file with no tasks or fields opens as a
page instead of an empty table, with its Markdown rendered: headings by
level, lists with bullets and `☐`/`☑` for tasks, quotes and code blocks
with a bar down the side, tables with their columns lined up, rules as
lines, and bold, links, images' text and the rest without the marks.
Front matter and code fences are hidden. The movement
keys scroll it, and `e` opens your editor at the line at the top. `r`
switches any file, or database, between the page and the table or board.
In a database of several files, the page is the selected item's file.

## Moving around

| Key | Does |
|---|---|
| `↑` `↓` or `k` `j` | Previous or next row |
| `←` `→` or `h` `l` | Previous or next column |
| `g` / `G`, or Home / End | First or last row |
| ctrl+u / ctrl+d, or PageUp / PageDown | Up or down a screen |
| `z` | In a table, the selected cell's whole value |
| `?` | The keys that work here, and what they do |
| `q` or ctrl+c | Quit. Closes a list or question first. |

## Views

`tab` and `shift+tab` go to the next and previous view, and `v` shows a
list of them. Views are set up in the config: see [Views](config.md#views).

Each view remembers its selected row, and the filter, sort and columns you
choose in the app, while you switch between views. They're forgotten when
you quit, unless you save them as a view.

### Saving a view

`V` saves the view you're on as a new one, with the filter, sort and
columns you've set: filter with `/`, sort with `s`, pick columns with `c`,
then press `V` and type a name. As you type, the line above the bar says
what the new view keeps, like “All” with the filter and sort you set.

The new view is added to the database's `views:` in the config file the
database is in, after the others, and the app shows it. The view you made
it from goes back to its own filter, sort and columns. For example, after
filtering “All” with `priority: high` and saving it as Urgent:

```yaml
    views:
      - name: All
      - name: Urgent
        type: table
        filter: { priority: high }
```

- The new view is the same type as the one you made it from: a board keeps
  its `group_by`, and the fields you chose for its cards. Its own settings,
  like `max_column_width`, are copied too.
- If the view had a filter of its own, the new view has both: its own and
  the one you typed.
- A database that doesn't list its views gets a `views:` with the view it
  had, `Table`, then the new one, so the tab you had stays.
- A file opened with default settings gets a database in the folder's
  `clate.yaml` first, made if there isn't one, with only its source and
  views: its fields are still guessed.
- The name must be new: each view in a database needs its own.
- Comments and the rest of the config stay as they were. If the config is
  laid out in a way the app can't add to, like `databases` written on one
  line, it says so and you can add the view by hand: `,` opens the config.

To change or delete a saved view, edit the config: `,` opens it at the
database.

## Filtering

Press `/` to open the filter bar, and type a filter on one line:

```text
status: todo
status: {not: done}, due: {before: +7d}
priority: {in: [high, medium]}
title: {contains: invoice}
any: [{priority: high}, {status: waiting}]
```

Rows are filtered as you type. While the text isn't a valid filter, the
lines above the bar say what's wrong and how to fix it, and the last valid
filter stays applied:

```text
  priority: `lw` isn't one of the options
  options: `low`, `medium`, `high`. Did you mean `low`?
/ priority: lw
```

Enter keeps the filter, and Esc puts back the one you had before. The
filter bar's filter is added to the view's own filter, so it narrows down
what the view shows. To remove it, press Esc, or open the bar, delete the
text and press Enter. All the operators are in [Filters](config.md#filters).

## Sorting and columns

`s` shows a list of fields. Choosing one sorts by it; choosing it again
sorts the other way; "The view's own sort" goes back to the view's.

`c` shows a list of fields with `[x]` next to the ones shown. Enter shows
or hides the selected one, and the list stays open so you can change
several. A column you turn on goes at the end. "The view's own columns"
goes back to the view's.

A column is as wide as its longest value, up to 40 characters (the view's
[`max_column_width`](config.md#tables)); a field's own `width` sets it
exactly. A value that doesn't fit is cut with `…`, and `z` shows the
selected cell in full.

In the selected row, empty cells show `·`, so you can see which fields
the item doesn't have. The view's [`empty_cell`](config.md#tables) changes
the mark, and `""` turns it off.

## Editing

Press Enter to edit the selected cell. What you get depends on the field's
type.

**Text, numbers, dates and titles** are edited in a bar at the bottom of
the screen, which starts with the current value:

```text
  → 2026-12-05
due: +1w
```

- The value is checked as you type. If it's wrong, the lines above the bar
  say why, and Enter does nothing until it's fixed.
- When what will be written isn't what you typed, the line above shows
  it: `+1w → 2026-12-05`, `HIGH → high`.
- Dates can be typed as `2026-12-05`, or relative to today: `today`,
  `tomorrow`, `+3d`, `-1w`, `+1m`.
- Numbers are plain decimals: `12`, `-3`, `18.50`.
- An empty value removes the attribute from the line.
- For a text field whose values repeat, like `priority:: Med` on several
  items, the line above the bar suggests the values already used, once
  each, the most used first, narrowed as you type: `Med · Low   tab`. Tab
  fills in the first; press it again for the next. Anything else you type
  is written as it is, so a new value is just typed.
- Enter saves the value and Esc leaves it as it was. Left and right, Home
  and End, Backspace and Delete edit the text.

**Select and bool fields** open a list of values. The current one is
marked with `•`.

```text
┌ status ──────────────────┐
│   todo                   │
│ • doing                  │
│   in progress            │
│   waiting                │
│   done                   │
│   (none)                 │
│   Other…                 │
└ enter choose · esc close ┘
```

`(none)` removes the attribute. For fields that aren't `strict`, the list
also has values found elsewhere in the file, and "Other…" to type a new
value. `strict` fields only offer their options.

**Multi fields** open a list with `[x]` next to the item's values. `space`
turns the selected value on or off, and Enter saves them all. "Other…" adds
a value that isn't in the list.

**The `type` column**, if your config has [item types](config.md#item-types),
offers the types in a list. Choosing one also adds the type's fields that
have a default, like `status:: todo`, and the status bar says which. Before
any item has a type, the column is hidden: press `a` and choose `type`.

**The `done` column** is checked or unchecked by Enter. `space` does the
same from any column. An item without a checkbox gets one. To set fields
when you tick an item as well, like `status:: done` and the date it was
done, set the database's [`when_done`](config.md#ticking-items):

```yaml
    when_done:   { status: done, completed: today }
    when_undone: { status: todo, completed: "" }
```

Ticking then gives `- [x] Call Sam status:: done completed:: 2026-11-30`,
and the status bar says what changed. One `u` undoes the tick and the
fields together. Databases clate adds to your config have these two lines
already, commented out: press `,` and take out the `#`.

To move done items out of the way, set
[`archive`](config.md#archiving-ticked-items) too, which is also there,
commented out:

```yaml
    archive: Archive
```

Ticking an item then moves it under an `## Archive` heading at the end of
the file, under a heading named after the section it was in, like
`### Website`. Unticking it moves it back to that section. The selection
stays where it was, so you can tick one item after another.

**The `section` column** opens a list of the file's headings, indented by
level, with the item's own heading marked:

```text
┌ Move to section ─────────┐
│   Projects               │
│ •   Website              │
│     Admin                │
│     Notes                │
│   New section…           │
└ enter move · esc close ──┘
```

Choosing a heading moves the item, with its sub-items and any text that
continues it, below the last item under that heading. "New section…" asks
for a name, adds the heading at the end of the file (at the same level as
the item's current heading), and moves the item under it. If the database
is only one section of the file, an item moved to another section isn't
part of it any more, and the status bar says so.

**The `file` column**, in a database of [several files](#several-files-as-one-database),
opens a list of its files, with "New file…" at the end, and moves the item
to the one you choose.

After an edit, the item stays selected. If it no longer matches the
view's filter, it's hidden, and the status bar says so.

Some edits are refused, because they would read back as something else: a
title containing ` x:: y` would become an attribute. The bar explains why.
See [What saving changes](markdown.md#what-saving-changes) for exactly what
each edit does to the file.

## Adding and deleting

**`n` adds an item.** Type its title and press Enter, or Esc to add
nothing.

- It goes below the selected item, with the same indent and bullet.
  Numbered items count up. If there are no rows, like when the filter
  matches nothing, it goes above the first item, or at the top of the
  database's section; set [`new_items.without_selection`](config.md#new-items)
  to `bottom` to put it after the last one instead.
- It gets a checkbox if the item above it has one. To give every new item
  a checkbox, or none, set the database's
  [`new_items.checkbox`](config.md#new-items) to `always` or `never`.
- It gets each field's `default`.
- It gets the values the view's filter and the filter bar ask for with a
  plain `field: value`, so it shows up in the view you added it in. In a
  view filtered to `priority: high`, a new item gets `priority:: high`.

**`a` adds a field to the selected item.** Choose one of the fields it
doesn't have yet, or "New field…" to name one, then type its value.

**`d` deletes the selected item**, with its sub-items and any text that
continues it. If `editor.confirm_delete` is on (the default), it asks
first, and says if lines under the item will go too.

## Undo

`u` undoes the last edit, and ctrl+r redoes it. Every edit is one step, and
you can undo back to when the file was opened. Undo and redo are saved like
any other edit.

If the file is reloaded because it changed on disk, the edits from before
can't be undone any more: undoing them would put back the old text over
the change. In a database of several files, that's only the edits to the
file that changed.

## Saving

With `editor.autosave` on (the default), every edit is saved straight away.

With it off, the status bar shows `● unsaved` until you press ctrl+s. If
you quit with unsaved edits, you're asked whether to save and quit, quit
without saving, or cancel.

### When the file changes on disk

You can edit the file in another editor while clate is open, or press
`e` to open it in yours (see
[Editing the file or the config yourself](#editing-the-file-or-the-config-yourself)):

- **If you have no unsaved edits**, clate reloads the file, keeps the
  same item selected, and says "Reloaded notes.md."
- **If you have unsaved edits**, it asks what to do:
  - **Save my version over it**: your version replaces the file.
  - **Load the version on disk**: your edits are lost.
  - **Decide later**: nothing changes, and you'll be asked again when you
    save.
- **Before every save**, clate reads the file again. If it changed since
  clate last read or saved it, you get the same question instead of the
  file being overwritten. This catches changes even when the file watcher
  misses them, like on some network drives.
- **While you're editing** a value or choosing from a list, changes on disk
  wait until you're done.

## Boards

A board view has a column for each value of a field, and a card for each
item. See [Boards](config.md#boards) to set one up.

```text
todo 3                   doing 1                  in progress 1
──────────────────────── ──────────────────────── ────────────────────────
 Fix booking form         Redesign landing page    Write FAQ section
 priority low             priority high
                          due 05 Dec
 Renew domain
 due 31 Dec

 Numbered item
```

- Each column shows its value, in the option's colour, and how many cards
  it has. `(none)` is the column for items without a value.
- A card shows its title, then the board's `card` fields that have a value.
- `←` `→` (`h` `l`) go between columns and `↑` `↓` (`k` `j`) between cards.
  The board scrolls sideways to keep the selected column on screen, and a
  column scrolls down to keep the selected card on screen, with "↑ 2 more"
  or "↓ 2 more" when cards are cut off.

| Key | Does |
|---|---|
| `H` / `L`, or shift+`←` / shift+`→` | Move the card to the column on the left or right |
| Enter | Choose a field of the card to edit |
| `n` | Add a card to the selected column |
| `c` | Choose the fields shown on cards |
| `space`, `d`, `a`, `u` | Check off, delete, add a field, undo, as in a table |

**Moving a card** changes the field the board is grouped by, so moving a
card from `todo` to `doing` writes `status:: doing`. Moving it to `(none)`
removes the field. On a `multi` field, the card's first value is replaced.
On a board grouped by `done`, moving a card checks it off or unchecks it.
On a board grouped by `section`, moving a card moves the item under that
column's heading, as editing the `section` column does in a table; it
can't be moved to `(none)`, since that's the items above the first
heading. On a board grouped by `file`, moving a card moves the item to that
column's file, and there's no `(none)` column. Cards can't be reordered within a column: they're in the view's
`sort` order.

**A new card** gets the selected column's value, so it shows up in that
column.

## Entries and the reading pane

For notes that need more than one line, a database can read headings
instead of list items: set [`items: entries`](config.md#entries). Each
`###` heading with `key:: value` lines under it is a row, and the text
under it is its body:

```markdown
## Website

### Fix booking form
type:: task
status:: todo

The form drops the phone number on mobile.
```

`z` shows the selected entry's text in a pop-up, and `p` shows or hides
the reading pane, which shows it under the table and follows the
selection. On list items, the pane shows the lines that continue the item
and its sub-items.

A deeper heading with fields, like `#### Check Safari` inside an entry, is
a child entry. Its `parent` column says which entry it's in, and editing
`parent` moves it inside another entry, one level down. `n` adds an entry
below the selected one, at its level.

## Several files as one database

A database can read every file a glob matches, like a folder of notes.
`exclude` leaves files out (see [Several files](config.md#several-files)):

```yaml
databases:
  notes:
    source: { glob: "notes/**/*.md", exclude: [notes/archive.md] }
    views:
      - { name: All, columns: [title, status, file] }
      - { name: By file, type: board, group_by: file }
```

```text
 All │ By file

title                    status file
Fix the gate             todo   notes/home.md
Draft the quarterly plan doing  notes/work.md
Review the budget        todo   notes/work.md

 notes › All   3 of 3 rows                       esc back · ? help
```

Rows are in the order of the files' paths, then the items' order in each
file, until a view sorts them.

It works like a database of one file, with these differences:

- **The `file` column** says which file each item is in. You can filter by
  it (`file: notes/work.md`), sort by it, and group a board by it.
- **Moving an item to another file:** Enter on its `file` cell lists the
  files, with "New file…" at the end. On a board grouped by `file`, `H` and
  `L` move the card to the next file. The item takes its sub-items with it,
  and goes under a heading like its own if the file has one, or else below
  its last item. Undo puts both files back.
- **Each edit is saved to the item's own file**, and only the lines that
  changed are written. Undo puts back the file it changed.
- **New items** go below the selected item, in its file. With nothing
  selected, they go in the first file, and the status bar says which. On a
  board grouped by `file`, they go in the column's file.
- **Files come and go:** a file that starts matching the glob while
  clate is open is added ("Found notes/new.md."), and one that's deleted
  or renamed is dropped, unless it has unsaved edits.
- **Unsaved edits** in several files are saved together, and quitting
  asks about "2 files" instead of one.
- **Files that can't be read**, like ones that aren't UTF-8 text, are left
  out, and the status bar names them.

`clate notes/work.md` opens just that file, with the glob database's
fields and views. See [Several files](config.md#several-files) for what a
glob can match.

## Editing the file or the config yourself

- **`e`** opens the selected item's file in your editor, at the item's
  line. With autosave off, save your edits first: the editor would open the
  file without them.
- **`,`** opens the config, at the database's settings. If the file you
  opened has no database yet (it's using the default settings), one is
  added for it to the folder's `clate.yaml` first, with fields guessed
  from the file, and the file is made if there isn't one. In the config
  error pop-up, `,` opens the file at the mistake.

clate hands the terminal to the editor and waits. When the editor
closes, clate reads the file or config again. The editor is `$VISUAL`, or
`$EDITOR`, or else the first of nano, micro and vi that's installed; see
[`external_editor`](config.md#external_editor) to use another, like VS
Code. It goes in your user config, `~/.config/clate/config.yaml`: a
project's `clate.yaml` can't choose the editor, because it can come from
anyone.

## Changing the config while the app is open

When you save a config file, the app reloads it: themes, keys, fields and
views change straight away, and each view keeps its selected row and the
filter you set, by view name. If the config has a mistake, a pop-up shows
the error, the app keeps using the old settings, and the pop-up closes
once you fix it and save again.

## Other commands

| Command | Does |
|---|---|
| `clate dump FILE [--db NAME]` | Print the items as JSON, with values read by their field's type. |
| `clate config init FILE [--force]` | Write `clate.yaml` next to the file, with fields guessed from it. |
| `clate config check [FILE]` | Check the config and print every setting, combined from all layers. |
| `clate config schema [PATH]` | Write the JSON Schema for config files, or print it with `-`. |

`dump` is useful for scripts, or to see how clate reads a file:

```json
{
  "file": "examples/sample.md",
  "database": "projects",
  "fields": [
    { "name": "title", "label": "Task", "type": "title", "declared": true },
    { "name": "status", "label": "status", "type": "select", "declared": true }
  ],
  "items": [
    {
      "line": 7,
      "depth": 0,
      "checkbox": null,
      "title": "Redesign landing page",
      "section": "Website",
      "attrs": { "status": "doing", "priority": "high", "due": "2026-12-05" }
    }
  ]
}
```

`line` counts from 1. In a database of [entries](config.md#entries), each
item also has `parent`: the title of the entry it's inside, or `null`.
`--config` and `--set` work with every command.
