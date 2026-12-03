//! Query tests: field types, filters, sorting and grouping, and the rows every
//! view in the example config produces from `examples/sample.md`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use clate_core::Document;
use clate_core::collection::{Collection, FileDoc};
use clate_core::config::{self, Config, Database, Filter, LoadOptions, SortKey, ViewConfig};
use clate_core::dates::DateExpr;
use clate_core::fields::{Fields, Kind, Value};
use clate_core::query::{self, Group, GroupChange};
use jiff::civil::{Date, date};

const TODAY: Date = date(2026, 11, 28);

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The example config and sample file.
struct Example {
    config: Config,
    doc: Document,
}

impl Example {
    fn load() -> Example {
        let loaded = config::load(&LoadOptions {
            markdown: Some(repo().join("examples/sample.md")),
            cwd: repo(),
            ..LoadOptions::default()
        })
        .unwrap();
        let text = std::fs::read_to_string(repo().join("examples/sample.md")).unwrap();
        let doc = Document::parse(&text, &loaded.config.syntax);
        Example {
            config: loaded.config,
            doc,
        }
    }

    fn db(&self, name: &str) -> &Database {
        &self.config.databases[name]
    }

    fn view(&self, db: &str, name: &str) -> &ViewConfig {
        self.db(db)
            .views
            .iter()
            .find(|v| v.name() == name)
            .unwrap_or_else(|| panic!("no view {name}"))
    }

    fn titles(&self, db: &str, view: &str) -> Vec<&str> {
        let database = self.db(db);
        let fields = Fields::resolve(&self.config, database, &self.doc.items);
        let view = self.view(db, view);
        query::view_rows(&self.doc.items, database, &fields, view, None, TODAY)
            .iter()
            .map(|&i| self.doc.items[i].title.as_str())
            .collect()
    }
}

/// A document and its fields, with no config file.
fn plain(text: &str) -> (Config, Database, Document, Fields) {
    let loaded = config::load(&LoadOptions::default()).unwrap();
    let config = loaded.config;
    let doc = Document::parse(text, &config.syntax);
    let (_, db) = config.database_for_file(std::path::Path::new("notes.md"));
    let fields = Fields::resolve(&config, &db, &doc.items);
    (config, db, doc, fields)
}

fn filtered(text: &str, filter: &str) -> Vec<String> {
    let (_, _, doc, fields) = plain(text);
    filter_titles(&doc, &fields, filter)
}

/// Like `filtered`, with field settings for a database `db`.
fn filtered_with(text: &str, fields_yaml: &str, filter: &str) -> Vec<String> {
    let loaded = config::load(&LoadOptions {
        sets: vec![format!(
            "databases.db={{source: notes.md, fields: {fields_yaml}}}"
        )],
        ..LoadOptions::default()
    })
    .unwrap();
    let doc = Document::parse(text, &loaded.config.syntax);
    let fields = Fields::resolve(&loaded.config, &loaded.config.databases["db"], &doc.items);
    filter_titles(&doc, &fields, filter)
}

fn filter_titles(doc: &Document, fields: &Fields, filter: &str) -> Vec<String> {
    let filter = Filter::parse_inline(filter).unwrap();
    let rows: Vec<usize> = (0..doc.items.len()).collect();
    query::filter_rows(&doc.items, fields, &rows, &filter, TODAY)
        .iter()
        .map(|&i| doc.items[i].title.clone())
        .collect()
}

fn sorted(text: &str, sort: &[&str]) -> Vec<String> {
    let (_, _, doc, fields) = plain(text);
    let keys: Vec<SortKey> = sort.iter().map(|s| s.parse().unwrap()).collect();
    let mut rows: Vec<usize> = (0..doc.items.len()).collect();
    query::sort_rows(&doc.items, &fields, &mut rows, &keys);
    rows.iter().map(|&i| doc.items[i].title.clone()).collect()
}

// ---- the example's views -------------------------------------------------

#[test]
fn example_all_view() {
    let ex = Example::load();
    assert_eq!(
        ex.titles("projects", "All"),
        vec![
            // Website first: sections sort in file order. Then by priority,
            // high to low, with no priority last.
            "Redesign landing page",
            "Update opening hours",
            "Fix booking form",
            "Write FAQ section",
            "Plain item with no attributes yet",
            "Order supplies",
            "Renew domain",
            "Numbered item",
            "Other numbered style",
        ]
    );
}

#[test]
fn example_due_soon_view() {
    let ex = Example::load();
    assert_eq!(
        ex.titles("projects", "Due soon"),
        vec!["Redesign landing page"]
    );
}

#[test]
fn example_high_priority_view() {
    let ex = Example::load();
    assert_eq!(
        ex.titles("projects", "High priority, not started"),
        vec!["Order supplies"]
    );
}

#[test]
fn example_board_view() {
    let ex = Example::load();
    let db = ex.db("projects");
    let fields = Fields::resolve(&ex.config, db, &ex.doc.items);
    let ViewConfig::Board(board) = ex.view("projects", "Board") else {
        panic!("Board should be a board")
    };
    let rows = query::view_rows(
        &ex.doc.items,
        db,
        &fields,
        ex.view("projects", "Board"),
        None,
        TODAY,
    );
    let groups = query::group_rows(
        &ex.doc.items,
        &fields,
        &rows,
        &board.group_by,
        board.hide_empty_groups,
    );
    let summary: Vec<(Option<&str>, Vec<&str>)> = groups
        .iter()
        .map(|g: &Group| {
            (
                g.value.as_deref(),
                g.rows
                    .iter()
                    .map(|&i| ex.doc.items[i].title.as_str())
                    .collect(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            (
                Some("todo"),
                vec!["Fix booking form", "Renew domain", "Numbered item"]
            ),
            (Some("doing"), vec!["Redesign landing page"]),
            (Some("in progress"), vec!["Write FAQ section"]),
            (Some("waiting"), vec!["Order supplies"]),
            (
                Some("done"),
                vec!["Update opening hours", "Other numbered style"]
            ),
            (None, vec!["Plain item with no attributes yet"]),
        ]
    );
    assert_eq!(groups[1].color, Some(config::Color::Ansi(4)));
}

#[test]
fn example_admin_view_only_has_its_section() {
    let ex = Example::load();
    assert_eq!(
        ex.titles("admin", "Admin"),
        vec![
            "Renew domain",
            "Order supplies",
            "Numbered item",
            "Other numbered style"
        ]
    );
}

#[test]
fn example_fields() {
    let ex = Example::load();
    let fields = Fields::resolve(&ex.config, ex.db("projects"), &ex.doc.items);
    let names: Vec<&str> = fields.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "title", "done", "status", "priority", "due", "cost", "owner", "type", "section"
        ],
        "the example has types, so `type` is there to set"
    );
    let title = fields.get("title").unwrap();
    assert_eq!(title.label, "Task");
    assert_eq!(title.width, Some(40));
    assert!(matches!(fields.get("due").unwrap().kind, Kind::Date { .. }));

    let renew = ex
        .doc
        .items
        .iter()
        .find(|i| i.title == "Renew domain")
        .unwrap();
    let due = fields.get("due").unwrap();
    assert_eq!(due.value(renew), Some(Value::Date(date(2026, 12, 31))));
    assert_eq!(due.display(renew).as_deref(), Some("31 Dec"));
    let cost = fields.get("cost").unwrap();
    assert_eq!(cost.display(renew).as_deref(), Some("18.50"));
}

// ---- field types ---------------------------------------------------------

#[test]
fn undeclared_fields_get_guessed_types() {
    let (_, _, _, fields) = plain(
        "- a due:: 2026-01-02 n:: 3 ok:: true t:: hello mixed:: 2026-01-02\n\
         - b due:: 2026-02-03 n:: -4.5 ok:: FALSE t:: 5 mixed:: 7\n\
         - c empty::\n",
    );
    let kind = |name: &str| fields.get(name).map(|f| &f.kind);
    assert!(matches!(kind("due"), Some(Kind::Date { .. })));
    assert!(matches!(kind("n"), Some(Kind::Number { decimals: None })));
    assert!(matches!(kind("ok"), Some(Kind::Bool)));
    assert!(matches!(kind("t"), Some(Kind::Text)));
    assert!(matches!(kind("mixed"), Some(Kind::Text)));
    assert!(matches!(kind("empty"), Some(Kind::Text)));
    // Guessed dates use `defaults.date.format`.
    let Some(Kind::Date { format }) = kind("due") else {
        panic!()
    };
    assert_eq!(format, "%Y-%m-%d");
}

#[test]
fn values_by_type() {
    let (_, _, doc, fields) =
        plain("- [x] Item n:: 1.50 d:: 2026-03-04 b:: true\n## S\n- [ ] Two n:: 2\n");
    let item = &doc.items[0];
    assert_eq!(
        fields.get("title").unwrap().value(item),
        Some(Value::Text("Item".into()))
    );
    assert_eq!(
        fields.get("done").unwrap().value(item),
        Some(Value::Bool(true))
    );
    assert_eq!(fields.get("section").unwrap().value(item), None);
    assert_eq!(
        fields.get("n").unwrap().value(item),
        Some(Value::Number(1.5))
    );
    assert_eq!(
        fields.get("n").unwrap().display(item).as_deref(),
        Some("1.50")
    );
    assert_eq!(
        fields.get("d").unwrap().value(item),
        Some(Value::Date(date(2026, 3, 4)))
    );
    assert_eq!(
        fields.get("b").unwrap().value(item),
        Some(Value::Bool(true))
    );
    let two = &doc.items[1];
    assert_eq!(
        fields.get("section").unwrap().value(two),
        Some(Value::Text("S".into()))
    );
    assert_eq!(
        fields.get("done").unwrap().value(two),
        Some(Value::Bool(false))
    );
    assert_eq!(fields.get("b").unwrap().value(two), None);
}

#[test]
fn invalid_values_are_marked() {
    let loaded = config::load(&LoadOptions {
        sets: vec![
            "databases.db={source: notes.md, fields: {n: {type: number}, s: {type: select, strict: true, options: [a]}, m: {type: multi, options: [x, y]}}}".to_string(),
        ],
        ..LoadOptions::default()
    })
    .unwrap();
    let db = &loaded.config.databases["db"];
    let doc = Document::parse("- T n:: lots s:: b m:: x,  y\n", &loaded.config.syntax);
    let fields = Fields::resolve(&loaded.config, db, &doc.items);
    let item = &doc.items[0];
    assert_eq!(
        fields.get("n").unwrap().value(item),
        Some(Value::Invalid("lots".into()))
    );
    assert_eq!(
        fields.get("s").unwrap().value(item),
        Some(Value::Invalid("b".into()))
    );
    assert_eq!(
        fields.get("m").unwrap().value(item),
        Some(Value::Multi(vec!["x".into(), "y".into()]))
    );
    assert_eq!(
        fields.get("m").unwrap().display(item).as_deref(),
        Some("x, y")
    );
}

// ---- filters -------------------------------------------------------------

const ITEMS: &str = "\
## Work
- Alpha status:: todo n:: 5 due:: 2026-11-20 tags:: red, blue
- Beta status:: done n:: 10 due:: 2026-12-10
- Gamma URGENT status:: Doing n:: 2.5 tags:: blue
## Home
- Delta n:: 7 due:: 2027-01-01 tags:: green
- [x] Epsilon
";

#[test]
fn filter_eq_is_shorthand_and_ignores_case() {
    assert_eq!(filtered(ITEMS, "status: doing"), vec!["Gamma URGENT"]);
    assert_eq!(filtered(ITEMS, "status: {eq: TODO}"), vec!["Alpha"]);
}

#[test]
fn filter_not_includes_missing_values() {
    assert_eq!(
        filtered(ITEMS, "status: {not: done}"),
        vec!["Alpha", "Gamma URGENT", "Delta", "Epsilon"]
    );
}

#[test]
fn filter_in_and_not_in() {
    assert_eq!(
        filtered(ITEMS, "status: {in: [todo, done]}"),
        vec!["Alpha", "Beta"]
    );
    assert_eq!(
        filtered(ITEMS, "status: {not_in: [todo, done]}"),
        vec!["Gamma URGENT", "Delta", "Epsilon"]
    );
}

#[test]
fn filter_contains() {
    assert_eq!(
        filtered(ITEMS, "title: {contains: urgent}"),
        vec!["Gamma URGENT"]
    );
    assert_eq!(
        filtered(ITEMS, "tags: {contains: blu}"),
        vec!["Alpha", "Gamma URGENT"]
    );
}

#[test]
fn filter_numbers_compare_as_numbers() {
    assert_eq!(filtered(ITEMS, "n: {gt: 5}"), vec!["Beta", "Delta"]);
    assert_eq!(
        filtered(ITEMS, "n: {gte: 5}"),
        vec!["Alpha", "Beta", "Delta"]
    );
    assert_eq!(filtered(ITEMS, "n: {lt: 5}"), vec!["Gamma URGENT"]);
    assert_eq!(
        filtered(ITEMS, "n: {lte: 5, gt: 2}"),
        vec!["Alpha", "Gamma URGENT"]
    );
    assert_eq!(filtered(ITEMS, "n: 10.0"), vec!["Beta"]);
}

#[test]
fn filter_dates() {
    assert_eq!(filtered(ITEMS, "due: {before: today}"), vec!["Alpha"]);
    assert_eq!(
        filtered(ITEMS, "due: {after: today}"),
        vec!["Beta", "Delta"]
    );
    assert_eq!(
        filtered(ITEMS, "due: {before: +14d}"),
        vec!["Alpha", "Beta"]
    );
    assert_eq!(filtered(ITEMS, "due: {after: +1m}"), vec!["Delta"]);
    assert_eq!(filtered(ITEMS, "due: {before: 2026-12-10}"), vec!["Alpha"]);
    assert_eq!(
        filtered(ITEMS, "due: {gte: 2026-12-10}"),
        vec!["Beta", "Delta"]
    );
    assert_eq!(filtered(ITEMS, "due: 2026-11-20"), vec!["Alpha"]);
}

#[test]
fn filter_empty() {
    assert_eq!(
        filtered(ITEMS, "due: {empty: true}"),
        vec!["Gamma URGENT", "Epsilon"]
    );
    assert_eq!(
        filtered(ITEMS, "tags: {empty: false}"),
        vec!["Alpha", "Gamma URGENT", "Delta"]
    );
}

#[test]
fn filter_built_in_fields() {
    assert_eq!(filtered(ITEMS, "done: true"), vec!["Epsilon"]);
    assert_eq!(filtered(ITEMS, "section: home"), vec!["Delta", "Epsilon"]);
}

#[test]
fn filter_multi_eq_matches_any_value() {
    // Guessed as text, `tags` only equals the whole value.
    assert_eq!(filtered(ITEMS, "tags: blue"), vec!["Gamma URGENT"]);
    let multi = "{tags: {type: multi}}";
    assert_eq!(
        filtered_with(ITEMS, multi, "tags: blue"),
        vec!["Alpha", "Gamma URGENT"]
    );
    assert_eq!(
        filtered_with(ITEMS, multi, "tags: {in: [red, green]}"),
        vec!["Alpha", "Delta"]
    );
}

#[test]
fn filter_any_all_none() {
    assert_eq!(
        filtered(ITEMS, "any: [{status: todo}, {section: Home}]"),
        vec!["Alpha", "Delta", "Epsilon"]
    );
    assert_eq!(
        filtered(ITEMS, "all: [{n: {gt: 2}}, {n: {lt: 7}}]"),
        vec!["Alpha", "Gamma URGENT"]
    );
    assert_eq!(
        filtered(ITEMS, "none: [{section: Work}]"),
        vec!["Delta", "Epsilon"]
    );
    assert_eq!(
        filtered(ITEMS, "section: Work, any: [{n: 5}, {n: 10}]"),
        vec!["Alpha", "Beta"]
    );
}

#[test]
fn filter_on_unknown_field_matches_nothing_except_empty() {
    assert!(filtered(ITEMS, "nope: x").is_empty());
    assert_eq!(filtered(ITEMS, "nope: {empty: true}").len(), 5);
}

#[test]
fn inline_filter_errors_point_at_the_problem() {
    let err = Filter::parse_inline("due: {bfore: today}").unwrap_err();
    assert_eq!(err.setting(), Some("due.bfore"));
    assert!(Filter::parse_inline("status: [a, b]").is_err());
    assert!(Filter::parse_inline("status: {").is_err());
    assert!(Filter::parse_inline("").unwrap().is_empty());
}

// ---- sorting -------------------------------------------------------------

#[test]
fn sort_numbers_numerically_and_empties_last() {
    assert_eq!(
        sorted(ITEMS, &["n"]),
        vec!["Gamma URGENT", "Alpha", "Delta", "Beta", "Epsilon"]
    );
    assert_eq!(
        sorted(ITEMS, &["-n"]),
        vec!["Beta", "Delta", "Alpha", "Gamma URGENT", "Epsilon"]
    );
}

#[test]
fn sort_dates_as_dates() {
    assert_eq!(
        sorted(ITEMS, &["-due"]),
        vec!["Delta", "Beta", "Alpha", "Gamma URGENT", "Epsilon"]
    );
}

#[test]
fn sort_text_ignoring_case_and_stable() {
    assert_eq!(
        sorted("- b\n- B x:: 1\n- a\n- C\n", &["title"]),
        vec!["a", "b", "B", "C"]
    );
}

#[test]
fn sort_by_several_keys() {
    assert_eq!(
        sorted(ITEMS, &["section", "-n"]),
        vec!["Beta", "Alpha", "Gamma URGENT", "Delta", "Epsilon"]
    );
}

#[test]
fn sort_select_by_option_order() {
    let ex = Example::load();
    let db = ex.db("projects");
    let fields = Fields::resolve(&ex.config, db, &ex.doc.items);
    let mut rows: Vec<usize> = (0..ex.doc.items.len()).collect();
    query::sort_rows(
        &ex.doc.items,
        &fields,
        &mut rows,
        &["status".parse().unwrap()],
    );
    let statuses: Vec<&str> = rows
        .iter()
        .filter_map(|&i| ex.doc.items[i].value("status"))
        .collect();
    assert_eq!(
        statuses,
        vec![
            "todo",
            "todo",
            "todo",
            "doing",
            "in progress",
            "waiting",
            "done",
            "done"
        ]
    );
}

// ---- grouping ------------------------------------------------------------

#[test]
fn group_unknown_values_after_options() {
    let loaded = config::load(&LoadOptions {
        sets: vec![
            "databases.db={source: x.md, fields: {s: {type: select, options: [a, b]}}}".to_string(),
        ],
        ..LoadOptions::default()
    })
    .unwrap();
    let db = &loaded.config.databases["db"];
    let doc = Document::parse(
        "- one s:: z\n- two s:: a\n- three\n- four s:: y\n",
        &loaded.config.syntax,
    );
    let fields = Fields::resolve(&loaded.config, db, &doc.items);
    let rows: Vec<usize> = (0..doc.items.len()).collect();

    let groups = query::group_rows(&doc.items, &fields, &rows, "s", false);
    let values: Vec<Option<&str>> = groups.iter().map(|g| g.value.as_deref()).collect();
    assert_eq!(
        values,
        vec![Some("a"), Some("b"), Some("z"), Some("y"), None]
    );

    let groups = query::group_rows(&doc.items, &fields, &rows, "s", true);
    let values: Vec<Option<&str>> = groups.iter().map(|g| g.value.as_deref()).collect();
    assert_eq!(values, vec![Some("a"), Some("z"), Some("y"), None]);
}

#[test]
fn group_other_fields_by_sorted_values() {
    let (_, _, doc, fields) = plain(ITEMS);
    let rows: Vec<usize> = (0..doc.items.len()).collect();
    let groups = query::group_rows(&doc.items, &fields, &rows, "n", true);
    let values: Vec<Option<&str>> = groups.iter().map(|g| g.value.as_deref()).collect();
    assert_eq!(
        values,
        vec![Some("2.5"), Some("5"), Some("7"), Some("10"), None]
    );
}

// ---- dates ---------------------------------------------------------------

#[test]
fn relative_dates() {
    let resolve = |s: &str| s.parse::<DateExpr>().unwrap().resolve(TODAY).unwrap();
    assert_eq!(resolve("today"), TODAY);
    assert_eq!(resolve("tomorrow"), date(2026, 11, 29));
    assert_eq!(resolve("yesterday"), date(2026, 11, 27));
    assert_eq!(resolve("+7d"), date(2026, 12, 5));
    assert_eq!(resolve("7d"), date(2026, 12, 5));
    assert_eq!(resolve("-2w"), date(2026, 11, 14));
    assert_eq!(resolve("+1m"), date(2026, 12, 28));
    assert_eq!(resolve("+1y"), date(2027, 11, 28));
    assert_eq!(resolve("2026-12-31"), date(2026, 12, 31));
    // Adding a month to the 31st lands on the last day of a shorter month.
    let jan31 = "+1m"
        .parse::<DateExpr>()
        .unwrap()
        .resolve(date(2026, 1, 31));
    assert_eq!(jan31, Some(date(2026, 2, 28)));
}

#[test]
fn bad_dates() {
    for bad in [
        "",
        "next week",
        "+d",
        "1.5d",
        "2026-1-2",
        "2026-02-30",
        "+7x",
        "++7d",
    ] {
        assert!(bad.parse::<DateExpr>().is_err(), "{bad:?} should not parse");
    }
}

// ---- dump ----------------------------------------------------------------

#[test]
fn dump_sample() {
    let ex = Example::load();
    let db = ex.db("projects");
    let fields = Fields::resolve(&ex.config, db, &ex.doc.items);
    let rows = query::source_rows(&ex.doc.items, &db.source);
    let json = clate_core::dump::to_json(&ex.doc.items, &fields, &rows);
    insta::assert_snapshot!(serde_json::to_string_pretty(&json).unwrap());
}

// ---- checking a filter against the fields --------------------------------

const CHECK_FIELDS: &str = "{priority: {type: select, strict: true, options: [low, medium, high]}, \
     status: {type: select, options: [todo, done]}, \
     tags: {type: multi, strict: true, options: [home, work]}, \
     cost: {type: number}, due: {type: date}, ok: {type: bool}, owner: {type: text}}";

/// Check a filter typed in the filter bar, where every field must exist.
fn check(filter: &str) -> Result<(), query::FilterProblem> {
    let loaded = config::load(&LoadOptions {
        sets: vec![format!(
            "databases.db={{source: notes.md, fields: {CHECK_FIELDS}}}"
        )],
        ..LoadOptions::default()
    })
    .unwrap();
    let doc = Document::parse("- a found:: x\n", &loaded.config.syntax);
    let fields = Fields::resolve(&loaded.config, &loaded.config.databases["db"], &doc.items);
    query::check_filter(&Filter::parse_inline(filter).unwrap(), &fields, false)
}

fn problem(filter: &str) -> (String, Option<String>) {
    let p = check(filter).expect_err("expected a problem");
    (p.to_string(), p.help)
}

#[test]
fn filters_that_can_match_pass_the_check() {
    for filter in [
        "priority: high",
        "priority: HIGH",
        "priority: {in: [low, medium], not: high}",
        "status: anything",
        "tags: work",
        "tags: {contains: wo}",
        "cost: 3, due: {before: +7d, after: 2026-01-01}, ok: true",
        "cost: {gt: -2.5}",
        "due: today",
        "owner: {contains: sam}",
        "title: {contains: x}, done: false, section: Website",
        "found: x",
        "priority: {empty: true}",
        "any: [{priority: low}, {status: todo}], none: [{ok: false}]",
    ] {
        assert_eq!(check(filter), Ok(()), "{filter}");
    }
}

#[test]
fn a_value_that_isnt_an_option_of_a_strict_field() {
    let (message, help) = problem("priority: lw");
    assert_eq!(message, "priority: `lw` isn't one of the options");
    assert_eq!(
        help.as_deref(),
        Some("options: `low`, `medium`, `high`. Did you mean `low`?")
    );

    let (message, _) = problem("priority: {in: [high, mdium]}");
    assert_eq!(message, "priority.in[1]: `mdium` isn't one of the options");

    let (message, _) = problem("tags: {not: play}");
    assert_eq!(message, "tags.not: `play` isn't one of the options");

    let (message, _) = problem("any: [{status: todo}, {priority: urgent}]");
    assert_eq!(
        message,
        "any[1].priority: `urgent` isn't one of the options"
    );
}

#[test]
fn a_field_that_doesnt_exist() {
    let (message, help) = problem("stauts: todo");
    assert_eq!(message, "stauts: there's no field `stauts`");
    let help = help.unwrap();
    assert!(
        help.starts_with("fields: `title`, `done`, `priority`"),
        "{help}"
    );
    assert!(help.ends_with("Did you mean `status`?"), "{help}");
}

#[test]
fn unknown_fields_can_be_allowed() {
    // In the config, a field may only be in the file, so it can't be checked.
    let (config, db, doc, fields) = plain("- a\n");
    let _ = (config, db, doc);
    let filter = Filter::parse_inline("stauts: todo").unwrap();
    assert_eq!(query::check_filter(&filter, &fields, true), Ok(()));
}

#[test]
fn a_value_of_the_wrong_type() {
    assert_eq!(
        problem("cost: {gt: abc}").0,
        "cost.gt: `abc` isn't a number"
    );
    let (message, help) = problem("due: tomorow");
    assert_eq!(message, "due: `tomorow` isn't a date");
    assert!(help.unwrap().contains("today"));
    assert_eq!(problem("ok: yes").0, "ok: `yes` isn't `true` or `false`");
    assert_eq!(
        problem("done: maybe").0,
        "done: `maybe` isn't `true` or `false`"
    );
}

#[test]
fn before_and_after_need_a_date_field() {
    let (message, help) = problem("status: {before: today}");
    assert_eq!(message, "status.before: `before` only works on date fields");
    assert_eq!(help.as_deref(), Some("`status` is a select field"));
    assert_eq!(
        problem("title: {after: today}").0,
        "title.after: `after` only works on date fields"
    );
}

// ---- values typed in the app ---------------------------------------------

/// The fields of a database with `CHECK_FIELDS`, plus a `found` attribute.
fn check_fields() -> Fields {
    let loaded = config::load(&LoadOptions {
        sets: vec![format!(
            "databases.db={{source: notes.md, fields: {CHECK_FIELDS}}}"
        )],
        ..LoadOptions::default()
    })
    .unwrap();
    let doc = Document::parse("- a found:: x\n", &loaded.config.syntax);
    Fields::resolve(&loaded.config, &loaded.config.databases["db"], &doc.items)
}

fn to_write(field: &str, typed: &str) -> Result<String, String> {
    let fields = check_fields();
    fields
        .get(field)
        .unwrap()
        .to_write(typed, TODAY)
        .map_err(|e| e.to_string())
}

#[test]
fn typed_values_are_checked_and_written_plainly() {
    assert_eq!(to_write("cost", " 18.50 "), Ok("18.50".to_string()));
    assert_eq!(to_write("cost", "-3"), Ok("-3".to_string()));
    assert_eq!(
        to_write("cost", "abc"),
        Err("`abc` isn't a number".to_string())
    );

    // Dates are written as YYYY-MM-DD, whatever they were typed as.
    assert_eq!(to_write("due", "+3d"), Ok("2026-12-01".to_string()));
    assert_eq!(to_write("due", "tomorrow"), Ok("2026-11-29".to_string()));
    assert_eq!(to_write("due", "2026-12-05"), Ok("2026-12-05".to_string()));
    assert_eq!(
        to_write("due", "tomorow"),
        Err("`tomorow` isn't a date".to_string())
    );

    assert_eq!(to_write("ok", "TRUE"), Ok("true".to_string()));
    assert_eq!(
        to_write("ok", "yes"),
        Err("`yes` isn't `true` or `false`".to_string())
    );

    // Options are written the way the config spells them.
    assert_eq!(to_write("priority", "HIGH"), Ok("high".to_string()));
    assert_eq!(
        to_write("priority", "urgent"),
        Err("`urgent` isn't one of the options".to_string())
    );
    assert_eq!(to_write("status", "TODO"), Ok("todo".to_string()));
    assert_eq!(
        to_write("status", "blocked"),
        Ok("blocked".to_string()),
        "fields that aren't strict take any value"
    );

    assert_eq!(to_write("tags", "work,HOME"), Ok("work, home".to_string()));
    assert_eq!(
        to_write("tags", "work, play"),
        Err("`play` isn't one of the options".to_string())
    );

    assert_eq!(to_write("owner", "  sam  "), Ok("sam".to_string()));
    assert_eq!(to_write("found", "anything"), Ok("anything".to_string()));
    assert_eq!(to_write("title", " A title "), Ok("A title".to_string()));
    assert_eq!(to_write("owner", "   "), Ok(String::new()));
    assert!(to_write("section", "Website").is_err());
}

#[test]
fn typed_value_errors_say_what_is_allowed() {
    let fields = check_fields();
    let error = fields
        .get("priority")
        .unwrap()
        .to_write("hgh", TODAY)
        .unwrap_err();
    assert_eq!(
        error.help.as_deref(),
        Some("options: `low`, `medium`, `high`. Did you mean `high`?")
    );
    let error = fields
        .get("due")
        .unwrap()
        .to_write("soon", TODAY)
        .unwrap_err();
    assert!(error.help.unwrap().contains("+7d"));
}

#[test]
fn multi_values_are_joined_with_the_separator() {
    let fields = check_fields();
    let tags = fields.get("tags").unwrap();
    assert_eq!(
        tags.join(&["work".to_string(), "home".to_string()]),
        "work, home"
    );
    assert_eq!(tags.join(&[]), "");

    let with_separator = |separator: &str| {
        let loaded = config::load(&LoadOptions {
            sets: vec![format!(
                "databases.db={{source: notes.md, fields: {{t: {{type: multi, separator: '{separator}'}}}}}}"
            )],
            ..LoadOptions::default()
        })
        .unwrap();
        let doc = Document::parse("- a\n", &loaded.config.syntax);
        let fields = Fields::resolve(&loaded.config, &loaded.config.databases["db"], &doc.items);
        fields
            .get("t")
            .unwrap()
            .join(&["a".to_string(), "b".to_string()])
    };
    assert_eq!(with_separator(";"), "a; b");
    assert_eq!(with_separator("/"), "a / b");
    assert_eq!(with_separator(" | "), "a | b");
}

#[test]
fn only_the_section_cant_be_edited() {
    let fields = check_fields();
    let editable: Vec<&str> = fields
        .iter()
        .filter(|f| !f.is_editable())
        .map(|f| f.name.as_str())
        .collect();
    assert_eq!(editable, vec!["section"]);
}

// ---- new items -----------------------------------------------------------

fn new_item(fields_yaml: &str, filters: &[&str]) -> clate_core::writer::NewItem {
    let loaded = config::load(&LoadOptions {
        sets: vec![format!(
            "databases.db={{source: notes.md, fields: {fields_yaml}}}"
        )],
        ..LoadOptions::default()
    })
    .unwrap();
    let doc = Document::parse("- a\n", &loaded.config.syntax);
    let fields = Fields::resolve(&loaded.config, &loaded.config.databases["db"], &doc.items);
    let filters: Vec<Filter> = filters
        .iter()
        .map(|f| Filter::parse_inline(f).unwrap())
        .collect();
    let filters: Vec<&Filter> = filters.iter().collect();
    query::new_item(&fields, &filters, "New", Some(false), TODAY)
}

fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
    items
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

#[test]
fn new_items_get_the_fields_defaults() {
    let item = new_item(
        "{status: {type: select, options: [todo, done], default: todo}, \
         due: {type: date, default: +7d}, owner: {type: text}, n: {type: number, default: 1}}",
        &[],
    );
    assert_eq!(item.title, "New");
    assert_eq!(item.checkbox, Some(false));
    assert_eq!(
        item.attrs,
        pairs(&[("status", "todo"), ("due", "2026-12-05"), ("n", "1")])
    );
}

#[test]
fn new_items_get_the_values_the_filters_ask_for() {
    // So a new item shows up in the view it was added in.
    let fields = "{status: {type: select, options: [todo, doing], default: todo}, \
                  priority: {type: select, strict: true, options: [low, high]}}";
    let item = new_item(
        fields,
        &["priority: HIGH, status: {not: done}", "done: true"],
    );
    assert_eq!(item.checkbox, Some(true));
    assert_eq!(
        item.attrs,
        pairs(&[("status", "todo"), ("priority", "high")]),
        "in field order, with options spelled as in the config"
    );

    let item = new_item(fields, &["status: doing"]);
    assert_eq!(
        item.attrs,
        pairs(&[("status", "doing")]),
        "replaces the default"
    );

    // Only plain `field: value` conditions at the top are used.
    let item = new_item(
        fields,
        &["any: [{priority: high}], status: {in: [doing]}, title: x, section: S"],
    );
    assert_eq!(item.attrs, pairs(&[("status", "todo")]));

    // Values that the field can't take are left out.
    let item = new_item(fields, &["priority: urgent"]);
    assert_eq!(item.attrs, pairs(&[("status", "todo")]));
}

#[test]
fn new_items_can_add_fields_that_are_only_in_filters() {
    let item = new_item("{}", &["owner: sam"]);
    assert_eq!(item.attrs, pairs(&[("owner", "sam")]));
}

// ---- moving an item to another group -------------------------------------

fn group_change(line: &str, field: &str, group: Option<&str>) -> Result<GroupChange, String> {
    let loaded = config::load(&LoadOptions {
        sets: vec![format!(
            "databases.db={{source: notes.md, fields: {CHECK_FIELDS}}}"
        )],
        ..LoadOptions::default()
    })
    .unwrap();
    let doc = Document::parse(line, &loaded.config.syntax);
    let fields = Fields::resolve(&loaded.config, &loaded.config.databases["db"], &doc.items);
    query::group_change(fields.get(field).unwrap(), &doc.items[0], group).map_err(|e| e.to_string())
}

#[test]
fn moving_to_a_group_sets_the_field_to_its_value() {
    let set = |s: &str| Ok(GroupChange::Set(s.to_string()));
    assert_eq!(
        group_change("- a status:: todo\n", "status", Some("done")),
        set("done")
    );
    assert_eq!(group_change("- a\n", "status", Some("done")), set("done"));
    assert_eq!(group_change("- a cost:: 3\n", "cost", Some("4")), set("4"));
    assert_eq!(
        group_change("- a owner:: x\n", "owner", Some("sam")),
        set("sam")
    );
}

#[test]
fn moving_to_the_group_without_a_value_removes_the_field() {
    assert_eq!(
        group_change("- a status:: todo\n", "status", None),
        Ok(GroupChange::Remove)
    );
    assert_eq!(
        group_change("- a tags:: home, work\n", "tags", None),
        Ok(GroupChange::Remove)
    );
}

#[test]
fn moving_a_multi_value_replaces_its_first_value() {
    // It's grouped by its first value.
    let set = |s: &str| Ok(GroupChange::Set(s.to_string()));
    assert_eq!(
        group_change("- a tags:: home, x\n", "tags", Some("work")),
        set("work, x")
    );
    assert_eq!(
        group_change("- a tags:: home, work\n", "tags", Some("work")),
        set("work")
    );
    assert_eq!(group_change("- a\n", "tags", Some("work")), set("work"));
}

#[test]
fn moving_between_done_groups_checks_the_item() {
    assert_eq!(
        group_change("- [ ] a\n", "done", Some("true")),
        Ok(GroupChange::Done(true))
    );
    assert_eq!(
        group_change("- [x] a\n", "done", Some("false")),
        Ok(GroupChange::Done(false))
    );
}

#[test]
fn the_title_and_section_cant_be_changed_by_moving() {
    assert!(group_change("# S\n- a\n", "section", Some("T")).is_err());
    assert!(group_change("- a\n", "title", Some("b")).is_err());
}

// ---- glob sources ------------------------------------------------------------

/// Two files read as one database, `notes`, with a glob source.
fn notes() -> (Config, Collection, Fields) {
    let loaded = config::load(&LoadOptions {
        sets: vec!["databases.notes={source: {glob: \"**/*.md\"}}".to_string()],
        ..LoadOptions::default()
    })
    .unwrap();
    let config = loaded.config;
    let file = |path: &str, text: &str| {
        FileDoc::new(
            PathBuf::from("/n").join(path),
            path.to_string(),
            text.to_string(),
            &config.syntax,
        )
    };
    let collection = Collection::new(vec![
        file("a.md", "- one status:: todo\n- two\n"),
        file("sub/b.md", "- three status:: done\n"),
    ]);
    let fields = Fields::resolve(&config, &config.databases["notes"], collection.items());
    (config, collection, fields)
}

#[test]
fn a_glob_database_has_a_file_field() {
    let (_, collection, fields) = notes();
    let names: Vec<&str> = fields.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, vec!["title", "done", "status", "section", "file"]);
    let file = fields.get("file").unwrap();
    assert_eq!(file.kind, Kind::File);
    assert!(!file.is_editable());
    assert_eq!(
        file.value(&collection.items()[2]),
        Some(Value::Text("sub/b.md".to_string()))
    );
}

#[test]
fn the_file_field_filters_sorts_and_groups() {
    let (_, collection, fields) = notes();
    let items = collection.items();
    let all: Vec<usize> = (0..items.len()).collect();
    let title =
        |rows: &[usize]| -> Vec<String> { rows.iter().map(|&i| items[i].title.clone()).collect() };

    let filter = Filter::parse_inline("file: sub/b.md").unwrap();
    let rows = query::filter_rows(items, &fields, &all, &filter, TODAY);
    assert_eq!(title(&rows), vec!["three"]);

    let mut rows = all.clone();
    let by_file = SortKey {
        field: "file".to_string(),
        descending: true,
    };
    query::sort_rows(items, &fields, &mut rows, &[by_file]);
    assert_eq!(title(&rows), vec!["three", "one", "two"]);

    let groups = query::group_rows(items, &fields, &all, "file", false);
    let values: Vec<Option<&str>> = groups.iter().map(|g| g.value.as_deref()).collect();
    assert_eq!(
        values,
        vec![Some("a.md"), Some("sub/b.md")],
        "every item has a file, so there's no column for items without one"
    );

    assert!(
        query::group_change(fields.get("file").unwrap(), &items[0], Some("sub/b.md")).is_err(),
        "cards can't be moved to another file by changing a value"
    );
}

#[test]
fn a_file_database_has_no_file_field() {
    let (_, _, doc, fields) = plain("- a file:: report.pdf\n");
    let file = fields.get("file").unwrap();
    assert_eq!(file.kind, Kind::Text, "just an attribute");
    assert_eq!(
        file.value(&doc.items[0]),
        Some(Value::Text("report.pdf".to_string()))
    );
}

// ---- what ticking an item writes (when_done, when_undone) ---------------

/// What `values` would write, for a database with these field settings and
/// items.
fn written(fields_yaml: &str, items: &str, values: &[(&str, &str)]) -> Result<Vec<String>, String> {
    let loaded = config::load(&LoadOptions {
        sets: vec![format!(
            "databases.db={{source: notes.md, fields: {fields_yaml}}}"
        )],
        ..LoadOptions::default()
    })
    .unwrap();
    let db = &loaded.config.databases["db"];
    let doc = Document::parse(items, &loaded.config.syntax);
    let fields = Fields::resolve(&loaded.config, db, &doc.items);
    let values: indexmap::IndexMap<String, String> = values
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect();
    query::values_to_write(&fields, db, &values, TODAY)
        .map(|pairs| pairs.iter().map(|(k, v)| format!("{k}={v}")).collect())
        .map_err(|p| format!("{}: {}", p.field, p.message))
}

#[test]
fn dates_like_today_are_written_as_dates() {
    assert_eq!(
        written("{}", "- a\n", &[("status", "done"), ("completed", "today")]),
        Ok(vec![
            "status=done".to_string(),
            "completed=2026-11-28".to_string()
        ]),
        "a field that isn't anywhere yet"
    );
    assert_eq!(
        written("{due: {type: date}}", "- a\n", &[("due", "+3d")]),
        Ok(vec!["due=2026-12-01".to_string()])
    );
    assert_eq!(
        written(
            "{}",
            "- a finished:: 2026-11-01\n",
            &[("finished", "tomorrow")]
        ),
        Ok(vec!["finished=2026-11-29".to_string()]),
        "a field guessed to be a date"
    );
    assert_eq!(
        written("{}", "- a finished:: yes\n", &[("finished", "-1w")]),
        Ok(vec!["finished=2026-11-21".to_string()]),
        "a field without a type in the config"
    );
}

#[test]
fn other_values_are_written_as_they_are() {
    assert_eq!(
        written("{note: {type: text}}", "- a\n", &[("note", "today")]),
        Ok(vec!["note=today".to_string()]),
        "a text field set in the config"
    );
    assert_eq!(
        written(
            "{}",
            "- a\n",
            &[("size", "3d"), ("when", "2026-12-01"), ("n", "5")]
        ),
        Ok(vec![
            "size=3d".to_string(),
            "when=2026-12-01".to_string(),
            "n=5".to_string()
        ])
    );
    assert_eq!(
        written("{}", "- a completed:: 2026-11-01\n", &[("completed", "")]),
        Ok(vec!["completed=".to_string()]),
        "empty removes it"
    );
    assert_eq!(
        written(
            "{status: {type: select, strict: true, options: [todo, done]}}",
            "- a\n",
            &[("status", "Done")]
        ),
        Ok(vec!["status=done".to_string()]),
        "an option as it's written in the config"
    );
}

#[test]
fn values_a_field_cant_take_are_problems() {
    let error = written(
        "{status: {type: select, strict: true, options: [todo, done]}}",
        "- a\n",
        &[("status", "finished")],
    )
    .unwrap_err();
    assert!(error.starts_with("status: "), "{error}");
    assert!(error.contains("isn't one of the options"), "{error}");
    let error = written("{n: {type: number}}", "- a\n", &[("n", "lots")]).unwrap_err();
    assert!(error.contains("isn't a number"), "{error}");
    for field in ["done", "title", "section"] {
        let error = written("{}", "- a\n", &[(field, "x")]).unwrap_err();
        assert!(error.contains("built-in"), "{error}");
    }
    let error = written("{}", "- a\n", &[("two words", "x")]).unwrap_err();
    assert!(error.contains("can't be a field name"), "{error}");
}

// ---- types ---------------------------------------------------------------

/// A document and its fields, with two types: `task` and `meeting`, which
/// both have a `status`.
fn typed(text: &str) -> (Config, Database, Document, Fields) {
    let loaded = config::load(&LoadOptions {
        sets: vec![
            "types={task: {fields: {status: {type: select, options: [todo, doing, done], default: todo}, due: {type: date, default: +7d}, notes: {type: text}}}, meeting: {fields: {date: {type: date, default: today}, status: {type: select, options: [planned, held]}}}}".to_string(),
        ],
        ..LoadOptions::default()
    })
    .unwrap();
    let config = loaded.config;
    let doc = Document::parse(text, &config.syntax);
    let (_, db) = config.database_for_file(std::path::Path::new("notes.md"));
    let fields = Fields::resolve(&config, &db, &doc.items);
    (config, db, doc, fields)
}

fn names(fields: &Fields) -> Vec<&str> {
    fields.iter().map(|f| f.name.as_str()).collect()
}

fn options(fields: &Fields, name: &str) -> Vec<String> {
    match &fields.get(name).unwrap().kind {
        Kind::Select { options, .. } => options.iter().map(|o| o.value.clone()).collect(),
        other => panic!("{name} is {other:?}"),
    }
}

#[test]
fn an_items_type_brings_its_fields() {
    let (_, _, _, fields) = typed("- a type:: task owner:: sam\n- b\n");
    assert_eq!(
        names(&fields),
        [
            "title", "done", "type", "status", "due", "notes", "owner", "section"
        ]
    );
    assert_eq!(options(&fields, "status"), ["todo", "doing", "done"]);
    assert!(matches!(fields.get("due").unwrap().kind, Kind::Date { .. }));
    // A type's defaults are given when an item gets the type, not to every
    // new item.
    assert_eq!(fields.get("status").unwrap().default, None);

    // The type field offers the types, and takes other values too.
    assert_eq!(options(&fields, "type"), ["task", "meeting"]);
    assert!(matches!(
        fields.get("type").unwrap().kind,
        Kind::Select { strict: false, .. }
    ));
}

#[test]
fn types_no_item_has_bring_nothing() {
    let (_, _, _, fields) = typed("- a type:: bug\n- b\n");
    assert_eq!(names(&fields), ["title", "done", "type", "section"]);
    assert!(!fields.get("type").unwrap().hidden);
}

#[test]
fn the_type_field_is_there_to_set_but_hidden_until_an_item_has_a_type() {
    let (_, _, _, fields) = typed("- a\n");
    assert_eq!(names(&fields), ["title", "done", "type", "section"]);
    assert!(fields.get("type").unwrap().hidden);
    assert_eq!(options(&fields, "type"), ["task", "meeting"]);

    // Without types, there's no type field until an item has one.
    let (_, _, _, fields) = plain("- a\n");
    assert!(fields.get("type").is_none());
}

#[test]
fn types_are_matched_in_any_case() {
    let (_, _, _, fields) = typed("- a type:: Meeting\n");
    assert_eq!(
        names(&fields),
        ["title", "done", "type", "date", "status", "section"]
    );
}

#[test]
fn when_types_share_a_field_the_first_type_wins() {
    // `task` comes first in `types`, so its `status` is used.
    let (_, _, _, fields) = typed("- a type:: meeting\n- b type:: task\n");
    assert_eq!(options(&fields, "status"), ["todo", "doing", "done"]);
    let (_, _, _, fields) = typed("- a type:: meeting\n");
    assert_eq!(options(&fields, "status"), ["planned", "held"]);
}

#[test]
fn the_databases_own_fields_win_over_a_types() {
    let loaded = config::load(&LoadOptions {
        sets: vec![
            "types={task: {fields: {status: {type: select, options: [todo, done]}}}}".to_string(),
            "databases.db={source: notes.md, fields: {status: {type: text}}}".to_string(),
        ],
        ..LoadOptions::default()
    })
    .unwrap();
    let doc = Document::parse("- a type:: task\n", &loaded.config.syntax);
    let fields = Fields::resolve(&loaded.config, &loaded.config.databases["db"], &doc.items);
    assert_eq!(fields.get("status").unwrap().kind, Kind::Text);
}

#[test]
fn a_types_defaults_are_the_fields_an_item_doesnt_have() {
    let (config, _, _, _) = typed("");
    let pairs = |list: &[(&str, &str)]| -> Vec<(String, String)> {
        list.iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect()
    };
    let none = |_: &str| false;
    // `notes` has no default, and `+7d` is written as the date.
    assert_eq!(
        query::type_defaults(&config, "task", none, |_| false, TODAY),
        pairs(&[("status", "todo"), ("due", "2026-12-05")])
    );
    let has_status = |name: &str| name == "status";
    assert_eq!(
        query::type_defaults(&config, "Task", has_status, |_| false, TODAY),
        pairs(&[("due", "2026-12-05")])
    );
    assert!(query::type_defaults(&config, "bug", none, |_| false, TODAY).is_empty());
}

// ---- IDs -----------------------------------------------------------------

const ID_CHARS: &str = "23456789abcdefghjkmnpqrstuvwxyz";

fn is_new_id(id: &str) -> bool {
    id.len() == 6 && id.chars().all(|c| ID_CHARS.contains(c))
}

#[test]
fn new_ids_are_six_plain_characters_that_arent_taken() {
    let id = clate_core::fields::new_id(|_| false);
    assert!(is_new_id(&id), "{id}");

    // One that's taken is never given: it tries again.
    let tries = std::cell::Cell::new(0);
    let id = clate_core::fields::new_id(|_| {
        tries.set(tries.get() + 1);
        tries.get() < 3
    });
    assert_eq!(tries.get(), 3);
    assert!(is_new_id(&id), "{id}");
}

/// A config with a `task` type that has an `id`.
fn with_ids(extra: &[&str]) -> Config {
    let mut sets = vec![
        "types={task: {fields: {id: {type: id}, status: {type: select, options: [todo, done], default: todo}}}}"
            .to_string(),
    ];
    sets.extend(extra.iter().map(|s| (*s).to_string()));
    config::load(&LoadOptions {
        sets,
        ..LoadOptions::default()
    })
    .unwrap()
    .config
}

#[test]
fn a_type_with_an_id_gives_a_new_one() {
    let config = with_ids(&[]);
    let added = query::type_defaults(&config, "task", |_| false, |_| false, TODAY);
    let names: Vec<&str> = added.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(names, ["id", "status"]);
    assert!(is_new_id(&added[0].1), "{added:?}");

    // An item with an ID keeps it.
    let has_id = |name: &str| name == "id";
    let added = query::type_defaults(&config, "task", has_id, |_| false, TODAY);
    assert_eq!(added, [("status".to_string(), "todo".to_string())]);
}

#[test]
fn an_id_used_twice_is_marked() {
    let config = with_ids(&[]);
    let doc = Document::parse(
        "- a type:: task id:: k3x9mp\n- b type:: task id:: k3x9mp\n- c type:: task id:: q7w2re\n",
        &config.syntax,
    );
    let (_, db) = config.database_for_file(std::path::Path::new("notes.md"));
    let fields = Fields::resolve(&config, &db, &doc.items);
    let id = fields.get("id").unwrap();
    assert_eq!(
        id.value(&doc.items[0]),
        Some(Value::Invalid("k3x9mp".to_string()))
    );
    assert_eq!(
        id.value(&doc.items[1]),
        Some(Value::Invalid("k3x9mp".to_string()))
    );
    assert_eq!(
        id.value(&doc.items[2]),
        Some(Value::Text("q7w2re".to_string()))
    );
}
