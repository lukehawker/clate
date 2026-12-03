//! Parser tests: list items, checkboxes, attributes, sections, code blocks and
//! which items count as rows.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use clate_core::config::{RowMode, Syntax};
use clate_core::{Document, Item};

fn syntax(separator: &str, rows: RowMode) -> Syntax {
    Syntax {
        separator: separator.to_string(),
        rows,
        rows_without_database: RowMode::TopLevel,
        entry_level: None,
    }
}

fn parse(text: &str) -> Document {
    Document::parse(text, &syntax("::", RowMode::TopLevel))
}

fn attrs(item: &Item) -> Vec<(&str, &str)> {
    item.attrs
        .iter()
        .map(|a| (a.key.as_str(), a.value.as_str()))
        .collect()
}

fn titles(doc: &Document) -> Vec<&str> {
    doc.items.iter().map(|i| i.title.as_str()).collect()
}

#[test]
fn plain_item_has_title_and_no_attributes() {
    let doc = parse("- Buy milk\n");
    assert_eq!(doc.items.len(), 1);
    let item = &doc.items[0];
    assert_eq!(item.title, "Buy milk");
    assert!(item.attrs.is_empty());
    assert_eq!(item.checkbox, None);
    assert_eq!(item.bullet, "-");
    assert_eq!(item.indent, "");
    assert_eq!(item.line, 0);
}

#[test]
fn attributes_split_from_title() {
    let doc = parse("- Redesign landing page status:: doing priority:: high due:: 2026-12-05\n");
    let item = &doc.items[0];
    assert_eq!(item.title, "Redesign landing page");
    assert_eq!(
        attrs(item),
        vec![
            ("status", "doing"),
            ("priority", "high"),
            ("due", "2026-12-05")
        ]
    );
}

#[test]
fn values_can_contain_spaces() {
    let doc = parse("- Write FAQ status:: in progress owner:: sam smith\n");
    assert_eq!(
        attrs(&doc.items[0]),
        vec![("status", "in progress"), ("owner", "sam smith")]
    );
}

#[test]
fn extra_spaces_around_values_are_trimmed() {
    let doc = parse("- Task   status::   doing    priority:: high   \n");
    let item = &doc.items[0];
    assert_eq!(item.title, "Task");
    assert_eq!(attrs(item), vec![("status", "doing"), ("priority", "high")]);
}

#[test]
fn item_with_only_attributes_has_empty_title() {
    let doc = parse("- status:: todo\n");
    assert_eq!(doc.items[0].title, "");
    assert_eq!(attrs(&doc.items[0]), vec![("status", "todo")]);
}

#[test]
fn attribute_with_empty_value() {
    let doc = parse("- Task owner:: status:: todo\n- Other owner::\n");
    assert_eq!(
        attrs(&doc.items[0]),
        vec![("owner", ""), ("status", "todo")]
    );
    assert_eq!(attrs(&doc.items[1]), vec![("owner", "")]);
}

#[test]
fn separator_must_be_followed_by_whitespace() {
    // `std::vector` is not an attribute: there is no space after `::`.
    let doc = parse("- Use std::vector here lang:: c++\n");
    let item = &doc.items[0];
    assert_eq!(item.title, "Use std::vector here");
    assert_eq!(attrs(item), vec![("lang", "c++")]);
}

#[test]
fn key_must_start_at_a_word_boundary() {
    // `a-b::` is one key; `x:y::` is not a key because `:` isn't allowed in keys.
    let doc = parse("- T a-b:: 1 x_y2:: 2\n- U see:x:: 3\n");
    assert_eq!(attrs(&doc.items[0]), vec![("a-b", "1"), ("x_y2", "2")]);
    assert_eq!(doc.items[1].title, "U see:x:: 3");
    assert!(doc.items[1].attrs.is_empty());
}

#[test]
fn key_must_start_with_a_letter() {
    let doc = parse("- T 1st:: no _x:: no\n");
    assert!(doc.items[0].attrs.is_empty());
    assert_eq!(doc.items[0].title, "T 1st:: no _x:: no");
}

#[test]
fn checkboxes() {
    let doc =
        parse("- [ ] open\n- [x] closed\n- [X] closed too\n- [] not a checkbox\n- [y] nor this\n");
    let boxes: Vec<_> = doc.items.iter().map(|i| i.checkbox).collect();
    assert_eq!(boxes, vec![Some(false), Some(true), Some(true), None, None]);
    assert_eq!(
        titles(&doc),
        vec![
            "open",
            "closed",
            "closed too",
            "[] not a checkbox",
            "[y] nor this"
        ]
    );
}

#[test]
fn checkbox_with_attributes_and_no_title() {
    let doc = parse("- [ ] status:: todo\n");
    let item = &doc.items[0];
    assert_eq!(item.checkbox, Some(false));
    assert_eq!(item.title, "");
    assert_eq!(attrs(item), vec![("status", "todo")]);
}

#[test]
fn all_bullet_styles() {
    let doc = parse("- a\n* b\n+ c\n1. d\n2) e\n10. f\n");
    let bullets: Vec<_> = doc.items.iter().map(|i| i.bullet.as_str()).collect();
    assert_eq!(bullets, vec!["-", "*", "+", "1.", "2)", "10."]);
    assert_eq!(titles(&doc), vec!["a", "b", "c", "d", "e", "f"]);
}

#[test]
fn not_list_items() {
    let doc = parse("-no space\n1.no space\n---\n* * *\n- - -\n___\nplain text\n#tag\n-\n");
    assert!(doc.items.is_empty(), "got {:?}", titles(&doc));
}

#[test]
fn sections_come_from_nearest_heading() {
    let doc =
        parse("- before any heading\n# One\n- a\n## Two ##\n- b\n### Three\n- c\n## Four\n- d\n");
    let sections: Vec<_> = doc.items.iter().map(|i| i.section.as_deref()).collect();
    assert_eq!(
        sections,
        vec![None, Some("One"), Some("Two"), Some("Three"), Some("Four")]
    );
    let paths: Vec<Vec<&str>> = doc
        .items
        .iter()
        .map(|i| i.headings.iter().map(String::as_str).collect())
        .collect();
    assert_eq!(
        paths,
        vec![
            vec![],
            vec!["One"],
            vec!["One", "Two"],
            vec!["One", "Two", "Three"],
            vec!["One", "Four"],
        ]
    );
}

#[test]
fn heading_needs_a_space_after_hashes() {
    let doc = parse("# Real\n#hashtag\n- a\n####### seven\n- b\n");
    assert_eq!(doc.items[0].section.as_deref(), Some("Real"));
    assert_eq!(doc.items[1].section.as_deref(), Some("Real"));
}

#[test]
fn fenced_code_blocks_are_skipped() {
    let text = "\
- before
```markdown
- not an item status:: fake
# not a heading
```
~~~
- also not
```
- still inside the tilde fence
~~~
````
```
- inside a longer fence
````
- after
";
    let doc = parse(text);
    assert_eq!(titles(&doc), vec!["before", "after"]);
    assert_eq!(doc.items[1].section, None);
}

#[test]
fn unclosed_fence_hides_the_rest() {
    let doc = parse("- a\n```\n- b\n");
    assert_eq!(titles(&doc), vec!["a"]);
}

#[test]
fn front_matter_is_skipped() {
    let doc = parse("---\ntags:\n  - one\n- two\n---\n- real item\n");
    assert_eq!(titles(&doc), vec!["real item"]);
}

#[test]
fn leading_rule_without_closing_is_not_front_matter() {
    let doc = parse("---\n- item\n");
    assert_eq!(titles(&doc), vec!["item"]);
}

#[test]
fn nested_items_have_depth() {
    let syntax = syntax("::", RowMode::All);
    let doc = Document::parse("- a\n  - b\n    - c\n  - d\n- e\n\t- f\n", &syntax);
    let depths: Vec<_> = doc
        .items
        .iter()
        .map(|i| (i.title.as_str(), i.depth))
        .collect();
    assert_eq!(
        depths,
        vec![("a", 0), ("b", 1), ("c", 2), ("d", 1), ("e", 0), ("f", 1)]
    );
}

#[test]
fn indented_list_after_paragraph_is_top_level() {
    let syntax = syntax("::", RowMode::All);
    let doc = Document::parse("- a\n\nSome text\n\n  - b\n", &syntax);
    let depths: Vec<_> = doc.items.iter().map(|i| i.depth).collect();
    assert_eq!(depths, vec![0, 0]);
}

#[test]
fn heading_resets_nesting() {
    let syntax = syntax("::", RowMode::All);
    let doc = Document::parse("- a\n# H\n  - b\n", &syntax);
    let depths: Vec<_> = doc.items.iter().map(|i| i.depth).collect();
    assert_eq!(depths, vec![0, 0]);
}

#[test]
fn rows_top_level() {
    let doc = parse("- a\n  - b k:: v\n- c\n");
    assert_eq!(titles(&doc), vec!["a", "c"]);
}

#[test]
fn rows_tagged() {
    let syntax = syntax("::", RowMode::Tagged);
    let doc = Document::parse("- a\n  - b k:: v\n- c k:: v\n", &syntax);
    assert_eq!(titles(&doc), vec!["b", "c"]);
}

#[test]
fn rows_all() {
    let syntax = syntax("::", RowMode::All);
    let doc = Document::parse("- a\n  - b k:: v\n- c\n", &syntax);
    assert_eq!(titles(&doc), vec!["a", "b", "c"]);
}

#[test]
fn other_separator() {
    let syntax = syntax("~~", RowMode::TopLevel);
    let doc = Document::parse(
        "- Task ~~old~~ name status~~ doing due~~ 2026-01-02 a::b:: c\n",
        &syntax,
    );
    let item = &doc.items[0];
    assert_eq!(item.title, "Task ~~old~~ name");
    assert_eq!(
        attrs(item),
        vec![("status", "doing"), ("due", "2026-01-02 a::b:: c")]
    );
}

#[test]
fn separator_with_regex_characters() {
    let syntax = syntax("=>", RowMode::TopLevel);
    let doc = Document::parse("- T k=> v x.y=> no\n", &syntax);
    assert_eq!(attrs(&doc.items[0]), vec![("k", "v x.y=> no")]);
}

#[test]
fn unicode_text() {
    let doc = parse("- Café über status:: fertig ✅ owner:: Zoë\n## Café ☕\n- b\n");
    let item = &doc.items[0];
    assert_eq!(item.title, "Café über");
    assert_eq!(attrs(item), vec![("status", "fertig ✅"), ("owner", "Zoë")]);
    assert_eq!(doc.items[1].section.as_deref(), Some("Café ☕"));
}

#[test]
fn crlf_line_endings() {
    let doc = parse("# H\r\n- a status:: x\r\n- b\r\n");
    assert_eq!(titles(&doc), vec!["a", "b"]);
    assert_eq!(attrs(&doc.items[0]), vec![("status", "x")]);
    assert_eq!(doc.items[0].section.as_deref(), Some("H"));
}

#[test]
fn byte_order_mark_is_ignored() {
    let doc = parse("\u{feff}- first status:: x\n");
    assert_eq!(titles(&doc), vec!["first"]);
    assert_eq!(doc.items[0].indent, "");
}

#[test]
fn item_lines_are_recorded() {
    let doc = parse("# H\n\n- a\ntext\n- b\n");
    let lines: Vec<_> = doc.items.iter().map(|i| i.line).collect();
    assert_eq!(lines, vec![2, 4]);
}

#[test]
fn duplicate_keys_are_kept_and_first_wins() {
    let doc = parse("- T k:: 1 k:: 2\n");
    let item = &doc.items[0];
    assert_eq!(attrs(item), vec![("k", "1"), ("k", "2")]);
    assert_eq!(item.attr("k").map(|a| a.value.as_str()), Some("1"));
}

#[test]
fn empty_document() {
    assert!(parse("").items.is_empty());
    assert!(parse("\n\n").items.is_empty());
}

#[test]
fn marked_rows_are_items_with_a_checkbox_or_fields() {
    let syntax = Syntax {
        separator: "::".to_string(),
        rows: RowMode::Marked,
        rows_without_database: RowMode::Marked,
        entry_level: None,
    };
    let doc = Document::parse(
        "- **A feature.** Not a task\n- [ ] a task\n- a field status:: todo\n- prose\n  - [ ] a sub-task\n",
        &syntax,
    );
    let titles: Vec<&str> = doc.items.iter().map(|i| i.title.as_str()).collect();
    assert_eq!(titles, ["a task", "a field", "a sub-task"]);
}

#[test]
fn an_item_has_more_when_lines_continue_it() {
    let doc = Document::parse(
        "- a\n  more\n- b\n- c\n  - sub\n",
        &syntax("::", RowMode::TopLevel),
    );
    let more: Vec<bool> = doc.items.iter().map(clate_core::Item::has_more).collect();
    assert_eq!(more, [true, false, true]);
}

#[test]
fn every_line_has_a_role_for_reading_the_file_as_a_page() {
    use clate_core::parser::LineRole;
    let doc = parse(
        "# Title\n\nSome text\n- [ ] a task\n  1. one\n```\n# not a heading\n```\n> quoted\n",
    );
    let roles = doc.line_roles();
    assert_eq!(roles.len(), 9);
    assert_eq!(roles[0], LineRole::Heading { level: 1 });
    assert_eq!(roles[1], LineRole::Blank);
    assert_eq!(roles[2], LineRole::Text);
    assert_eq!(
        roles[3],
        LineRole::Item {
            indent: String::new(),
            bullet: "-".to_string(),
            checkbox: Some(false),
            content_start: 6,
        }
    );
    assert!(matches!(&roles[4], LineRole::Item { bullet, .. } if bullet == "1."));
    assert_eq!(
        roles[5],
        LineRole::Fence {
            info: String::new()
        }
    );
    assert_eq!(roles[6], LineRole::Code, "not a heading");
    assert_eq!(
        roles[7],
        LineRole::Fence {
            info: String::new()
        }
    );
    assert_eq!(roles[8], LineRole::Text);
}

#[test]
fn front_matter_rules_and_tables_have_their_own_roles() {
    use clate_core::parser::LineRole;
    let doc = parse(
        "---\ntitle: x\n---\n```rust\nfn main() {}\n```\n***\n| Key | Action |\n|:---|---:|\n| `q` | quit \\| leave |\nafter\n",
    );
    let roles = doc.line_roles();
    assert_eq!(roles[0], LineRole::FrontMatter);
    assert_eq!(roles[1], LineRole::FrontMatter);
    assert_eq!(roles[2], LineRole::FrontMatter);
    assert_eq!(
        roles[3],
        LineRole::Fence {
            info: "rust".to_string()
        }
    );
    assert_eq!(roles[4], LineRole::Code);
    assert_eq!(
        roles[5],
        LineRole::Fence {
            info: String::new()
        }
    );
    assert_eq!(roles[6], LineRole::Rule);
    assert_eq!(
        roles[7],
        LineRole::TableRow {
            cells: vec!["Key".to_string(), "Action".to_string()],
            header: true,
        }
    );
    assert_eq!(roles[8], LineRole::TableRule);
    assert_eq!(
        roles[9],
        LineRole::TableRow {
            cells: vec!["`q`".to_string(), "quit | leave".to_string()],
            header: false,
        }
    );
    assert_eq!(
        roles[10],
        LineRole::Text,
        "a line without a | ends the table"
    );

    // A line with a | but no rule under it isn't a table.
    let doc = parse("a | b\nc\n");
    assert_eq!(doc.line_roles(), [LineRole::Text, LineRole::Text]);
}
