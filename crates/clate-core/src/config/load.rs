//! Finding the config layers, checking them, merging them and turning the
//! result into a [`Config`].

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::de::{allowed, did_you_mean, from_node};
use super::error::ConfigError;
use super::style::{ResolvedTheme, ThemeError, resolve_theme};
use super::tree::{self, Entry, Node, Seg, SourceFile, SourceId, Sources, Spot, Value};
use super::{
    BUILT_IN_FIELDS, Config, DEFAULTS_YAML, FILE_FIELD, FieldConfig, FieldType, ItemKind,
    PARENT_FIELD, PROJECT_CONFIG_NAME, RESERVED_NAMES, SourceFiles, ViewConfig, ViewType,
};
use crate::dates::{DATE_HELP, DateExpr};
use crate::discover::Glob;
use crate::fields::Fields;
use crate::parser::is_valid_key;
use crate::query::{check_filter, values_to_write};
use crate::writer::EditError;

/// What to load.
#[derive(Clone, Debug, Default)]
pub struct LoadOptions {
    /// The Markdown file being opened. The project config is looked for in
    /// its folder and the folders above, or without one, in `cwd` and the
    /// folders above.
    pub markdown: Option<PathBuf>,
    /// A project config to use instead of searching for one (`--config`).
    pub config: Option<PathBuf>,
    /// The user config file to use, if it exists. See [`user_config_path`].
    pub user_config: Option<PathBuf>,
    /// `--set key=value` arguments, in order.
    pub sets: Vec<String>,
    /// The folder relative paths are relative to.
    pub cwd: PathBuf,
    /// Don't load a project config: only the built-in defaults, the user
    /// config and `--set`.
    pub skip_project: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerKind {
    BuiltIn,
    User,
    Project,
    CommandLine,
}

/// A config layer that was loaded.
#[derive(Clone, Debug)]
pub struct Layer {
    pub kind: LayerKind,
    /// How the layer is named in messages.
    pub name: String,
    pub path: Option<PathBuf>,
}

/// A loaded config.
#[derive(Clone, Debug)]
pub struct Loaded {
    pub config: Config,
    /// The theme named by `theme`, with every slot filled in.
    pub theme: ResolvedTheme,
    /// The layers that were loaded, in order.
    pub layers: Vec<Layer>,
    /// The combined settings, before they were turned into a [`Config`].
    pub tree: Node,
    pub sources: Sources,
}

impl Loaded {
    /// The combined settings as YAML.
    pub fn to_yaml(&self) -> String {
        serde_saphyr::to_string(&self.tree)
            .unwrap_or_else(|e| format!("# the settings can't be shown as YAML: {e}\n"))
    }

    /// Every config file that was loaded.
    pub fn files(&self) -> Vec<PathBuf> {
        self.layers.iter().filter_map(|l| l.path.clone()).collect()
    }
}

/// Where the user config file is: `$XDG_CONFIG_HOME/clate/config.yaml`, or
/// `~/.config/clate/config.yaml`.
pub fn user_config_path() -> Option<PathBuf> {
    let base = match std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => std::env::home_dir()?.join(".config"),
    };
    Some(base.join("clate").join("config.yaml"))
}

/// Search `dir` and the folders above it for `clate.yaml`.
pub fn find_project_config(dir: &Path) -> Option<PathBuf> {
    let dir = fs::canonicalize(dir).ok()?;
    dir.ancestors()
        .map(|d| d.join(PROJECT_CONFIG_NAME))
        .find(|p| p.is_file())
}

/// Load the config: the built-in defaults, then the user config, the project
/// config and `--set` arguments on top.
pub fn load(options: &LoadOptions) -> Result<Loaded, ConfigError> {
    let mut sources = Sources::default();
    let mut layers = Vec::new();

    let built_in_name = "defaults.yaml (built in)".to_string();
    let built_in = sources.add(SourceFile {
        name: built_in_name.clone(),
        path: None,
        text: Arc::from(DEFAULTS_YAML),
    });
    let mut tree = parse_source(&sources, built_in)?;
    layers.push(Layer {
        kind: LayerKind::BuiltIn,
        name: built_in_name,
        path: None,
    });

    if let Some(path) = &options.user_config {
        let path = options.cwd.join(path);
        match fs::read_to_string(&path) {
            Ok(text) => {
                let layer = add_file(
                    &mut sources,
                    &mut tree,
                    &path,
                    text,
                    &options.cwd,
                    LayerKind::User,
                )?;
                layers.push(layer);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(ConfigError::read(path, error)),
        }
    }

    // Searched for from the Markdown file's folder, or without one, from the
    // current folder.
    let project = match &options.config {
        _ if options.skip_project => None,
        Some(path) => Some(options.cwd.join(path)),
        None => match &options.markdown {
            Some(md) => options.cwd.join(md).parent().and_then(find_project_config),
            None => find_project_config(&options.cwd),
        },
    };
    if let Some(path) = project {
        let text =
            fs::read_to_string(&path).map_err(|error| ConfigError::read(path.clone(), error))?;
        let layer = add_file(
            &mut sources,
            &mut tree,
            &path,
            text,
            &options.cwd,
            LayerKind::Project,
        )?;
        layers.push(layer);
    }

    for arg in &options.sets {
        apply_set(&mut tree, &mut sources, arg)?;
    }
    if !options.sets.is_empty() {
        layers.push(Layer {
            kind: LayerKind::CommandLine,
            name: "--set".to_string(),
            path: None,
        });
    }

    apply_templates(&mut tree);
    let config: Config =
        from_node(&tree).map_err(|e| ConfigError::from_de(&sources, e, tree.spot))?;
    let config = check(config, &tree, &sources, &options.cwd)?;
    let theme = resolve_theme(&config, &config.theme)
        .map_err(|e| theme_error(&config, &tree, &sources, e))?;

    Ok(Loaded {
        config,
        theme,
        layers,
        tree,
        sources,
    })
}

/// Settings a project config can't set, only the user config and `--set`.
/// A project's clate.yaml can come from anyone, like a cloned repo or a
/// shared folder, so it mustn't choose a program for clate to run.
const USER_ONLY: &[&str] = &["external_editor"];

/// Read a config file into the sources and merge it into the tree.
fn add_file(
    sources: &mut Sources,
    tree: &mut Node,
    path: &Path,
    text: String,
    cwd: &Path,
    kind: LayerKind,
) -> Result<Layer, ConfigError> {
    let name = display_name(path, cwd);
    let id = sources.add(SourceFile {
        name: name.clone(),
        path: Some(path.to_path_buf()),
        text: Arc::from(text),
    });
    let node = parse_source(sources, id)?;
    if kind == LayerKind::Project {
        reject_user_only(sources, &node)?;
    }
    tree.merge(node);
    Ok(Layer {
        kind,
        name,
        path: Some(path.to_path_buf()),
    })
}

/// An error if a project config sets one of the [`USER_ONLY`] settings.
fn reject_user_only(sources: &Sources, node: &Node) -> Result<(), ConfigError> {
    let Value::Map(map) = &node.value else {
        return Ok(());
    };
    let Some((key, entry)) = USER_ONLY
        .iter()
        .find_map(|key| map.get(*key).map(|entry| (*key, entry)))
    else {
        return Ok(());
    };
    Err(ConfigError::labelled(
        sources,
        entry.key_spot,
        &[Seg::Key(key.to_string())],
        "can only be set in your user config, not in a project's clate.yaml",
        "not allowed in a project config",
        Some(format!(
            "a clate.yaml can come from anyone, like a cloned repo or a shared folder, \
             so it can't choose a program for clate to run. Put `{key}` in your user \
             config, ~/.config/clate/config.yaml (or $XDG_CONFIG_HOME/clate/config.yaml \
             if that's set), or use `--set {key}.command=...`"
        )),
    ))
}

/// A path relative to `cwd` if it's inside it, otherwise as it is.
fn display_name(path: &Path, cwd: &Path) -> String {
    let canonical = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let (path_c, cwd_c) = (canonical(path), canonical(cwd));
    match path_c.strip_prefix(&cwd_c) {
        Ok(rel) => rel.display().to_string(),
        Err(_) => path.display().to_string(),
    }
}

/// Parse a config file. An empty file is an empty map.
fn parse_source(sources: &Sources, id: SourceId) -> Result<Node, ConfigError> {
    let text = sources
        .get(id)
        .map(|f| f.text.clone())
        .unwrap_or_else(|| Arc::from(""));
    let start = Spot {
        source: id,
        offset: 0,
        len: 0,
    };
    let node =
        tree::parse(&text, id, 0).map_err(|e| ConfigError::from_syntax(sources, start, e))?;
    match node.value {
        Value::Map(_) => Ok(node),
        Value::Null => Ok(Node::empty_map(node.spot)),
        _ => Err(ConfigError::at(
            sources,
            node.anchor(None),
            &[],
            "a config file must be a map of settings, like `theme: nord`",
            None,
        )),
    }
}

/// Apply `--set key.path=value` to the tree. The value is YAML. Numbers in
/// the path index into lists: `databases.projects.views.0.name=All`.
fn apply_set(tree: &mut Node, sources: &mut Sources, arg: &str) -> Result<(), ConfigError> {
    let id = sources.add(SourceFile {
        name: "--set".to_string(),
        path: None,
        text: Arc::from(arg),
    });
    let whole = Spot {
        source: id,
        offset: 0,
        len: arg.len(),
    };
    let help = Some("write `--set key=value`, like `--set editor.autosave=false`".to_string());
    let Some((key, value)) = arg.split_once('=') else {
        return Err(ConfigError::at(
            sources,
            whole,
            &[],
            "`--set` needs a `=`",
            help,
        ));
    };
    if key.split('.').any(str::is_empty) {
        return Err(ConfigError::at(
            sources,
            whole,
            &[],
            "the setting name has an empty part",
            help,
        ));
    }
    let value = tree::parse(value, id, key.len() + 1)
        .map_err(|e| ConfigError::from_syntax(sources, whole, e))?;

    let mut node = tree;
    let mut offset = 0;
    let parts: Vec<&str> = key.split('.').collect();
    let mut path = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        let key_spot = Spot {
            source: id,
            offset,
            len: part.len(),
        };
        offset += part.len() + 1;
        let last = i + 1 == parts.len();

        if matches!(node.value, Value::Seq(_)) {
            let Value::Seq(items) = &mut node.value else {
                return Ok(());
            };
            let len = items.len();
            let Some(index) = part.parse::<usize>().ok().filter(|n| *n < len) else {
                return Err(ConfigError::at(
                    sources,
                    key_spot,
                    &path,
                    &format!("`{part}` isn't a position in this list"),
                    Some(format!("the list has {len} items, numbered from 0")),
                ));
            };
            path.push(Seg::Index(index));
            node = &mut items[index];
        } else {
            if !node.is_map() {
                *node = Node::empty_map(key_spot);
            }
            let Value::Map(map) = &mut node.value else {
                return Ok(());
            };
            let entry = map.entry(part.to_string()).or_insert_with(|| Entry {
                key_spot,
                value: Node::empty_map(key_spot),
            });
            entry.key_spot = key_spot;
            path.push(Seg::Key(part.to_string()));
            node = &mut entry.value;
        }
        if last {
            node.merge(value);
            return Ok(());
        }
    }
    Ok(())
}

/// Start every database, field and view from the settings in `defaults`.
fn apply_templates(tree: &mut Node) {
    let Some(defaults) = tree.get("defaults").filter(|d| d.is_map()).cloned() else {
        return;
    };
    let database = defaults.get("database").filter(|d| d.is_map()).cloned();

    if let Some(db) = tree.at_mut(&["defaults", "database"]) {
        apply_to_contents(db, &defaults);
    }
    if let Some(types) = tree.get_mut("types").and_then(Node::as_map_mut) {
        for entry in types.values_mut() {
            apply_to_contents(&mut entry.value, &defaults);
        }
    }
    let Some(databases) = tree.get_mut("databases").and_then(Node::as_map_mut) else {
        return;
    };
    for entry in databases.values_mut() {
        let db = &mut entry.value;
        if matches!(db.value, Value::Null) {
            *db = Node::empty_map(db.spot);
        }
        if let Some(template) = &database {
            db.fill_from(template);
        }
        apply_to_contents(db, &defaults);
    }
}

/// Apply the field and view templates to a database's fields and views.
fn apply_to_contents(db: &mut Node, defaults: &Node) {
    let field_types: Vec<&str> = FieldType::ALL.iter().map(|t| t.name()).collect();
    let view_types: Vec<&str> = ViewType::ALL.iter().map(|t| t.name()).collect();
    if let Some(fields) = db.get_mut("fields").and_then(Node::as_map_mut) {
        for entry in fields.values_mut() {
            apply_typed(&mut entry.value, defaults, "field", &field_types);
        }
    }
    if let Some(views) = db.get_mut("views").and_then(Node::as_seq_mut) {
        for view in views {
            apply_typed(view, defaults, "view", &view_types);
        }
    }
}

/// Fill in `node`'s settings from `defaults.<its type>` if there is one,
/// then from `defaults.<common>`.
fn apply_typed(node: &mut Node, defaults: &Node, common: &str, types: &[&str]) {
    if matches!(node.value, Value::Null) {
        *node = Node::empty_map(node.spot);
    }
    if !node.is_map() {
        return;
    }
    let common = defaults.get(common).filter(|n| n.is_map());
    let type_name = node
        .get("type")
        .or_else(|| common.and_then(|c| c.get("type")))
        .and_then(Node::as_str)
        .map(str::to_string);
    if let Some(name) = type_name
        && types.contains(&name.as_str())
        && let Some(template) = defaults.get(&name).filter(|n| n.is_map())
    {
        node.fill_from(template);
    }
    if let Some(common) = common {
        node.fill_from(common);
    }
}

/// The narrowest a board column can be and still show a card.
const MIN_COLUMN_WIDTH: u16 = 8;

fn key_path(keys: &[&str]) -> Vec<Seg> {
    keys.iter().map(|k| Seg::Key((*k).to_string())).collect()
}

/// Checks that need more than one setting, or more than a type, plus
/// turning source paths into paths relative to the config file.
fn check(
    mut config: Config,
    tree: &Node,
    sources: &Sources,
    cwd: &Path,
) -> Result<Config, ConfigError> {
    let fail = |path: Vec<Seg>, problem: String, help: Option<String>| {
        ConfigError::at(sources, tree.spot_for(&path), &path, &problem, help)
    };

    if config.version != 1 {
        return Err(fail(
            key_path(&["version"]),
            format!("unsupported config version `{}`", config.version),
            Some("this version of clate reads `version: 1`".to_string()),
        ));
    }

    let sep = &config.syntax.separator;
    let sep_ok = sep
        .chars()
        .next()
        .is_some_and(|c| !c.is_alphanumeric() && c != '_' && c != '-')
        && !sep.contains(char::is_whitespace);
    if !sep_ok {
        return Err(fail(
            key_path(&["syntax", "separator"]),
            format!("`{sep}` can't be a separator"),
            Some("a separator can't be empty, contain spaces, or start with a letter, digit, `_` or `-`".to_string()),
        ));
    }

    for name in config.themes.keys() {
        resolve_theme(&config, name).map_err(|e| theme_error(&config, tree, sources, e))?;
    }

    if let Err(problem) = check_date_format(&config.defaults.date.format) {
        let (problem, help) = problem;
        return Err(fail(
            key_path(&["defaults", "date", "format"]),
            problem,
            help,
        ));
    }

    // The attribute that holds an item's type, and each type's name and
    // fields.
    let type_field = config.type_field.as_str();
    if let Some((problem, help)) = field_name_problem(type_field) {
        return Err(fail(key_path(&["type_field"]), problem, help));
    }
    if BUILT_IN_FIELDS.contains(&type_field) || type_field == FILE_FIELD {
        return Err(fail(
            key_path(&["type_field"]),
            format!("`{type_field}` is a built-in field, so it can't hold an item's type"),
            Some("use a name of your own, like `type` or `kind`".to_string()),
        ));
    }
    let separator = config.syntax.separator.as_str();
    for (name, item_type) in &config.types {
        if name.trim().is_empty()
            || name.trim() != name
            || name.contains(['\n', '\r'])
            || name.contains(separator)
        {
            return Err(fail(
                key_path(&["types", name]),
                format!("`{name}` can't be a type name"),
                Some(format!(
                    "a type's name is written as `{type_field}{separator} <name>`, so it needs some text, and can't contain `{separator}` or a line break"
                )),
            ));
        }
        for (field, field_config) in &item_type.fields {
            let path = key_path(&["types", name, "fields", field]);
            let sub = |key: &str| {
                let mut p = path.clone();
                p.push(Seg::Key(key.to_string()));
                p
            };
            if let Some((problem, help)) = field_name_problem(field) {
                return Err(fail(path, problem, help));
            }
            if BUILT_IN_FIELDS.contains(&field.as_str()) || field == FILE_FIELD {
                return Err(fail(
                    path,
                    format!("`{field}` is a built-in field, so a type can't set it"),
                    Some("a type's fields are attributes, like `status`".to_string()),
                ));
            }
            if field == type_field {
                return Err(fail(
                    path,
                    format!("`{field}` holds the type itself, so a type can't set it"),
                    Some(
                        "`type_field` is the attribute that says what type an item is".to_string(),
                    ),
                ));
            }
            check_field(field_config)
                .map_err(|(key, problem, help)| fail(sub(key), problem, help))?;
        }
    }

    for (db_name, db) in &config.databases {
        for (field, field_config) in &db.fields {
            let path = key_path(&["databases", db_name, "fields", field]);
            let sub = |key: &str| {
                let mut p = path.clone();
                p.push(Seg::Key(key.to_string()));
                p
            };
            if let Some((problem, help)) = field_name_problem(field) {
                return Err(fail(path, problem, help));
            }
            let built_in = BUILT_IN_FIELDS.contains(&field.as_str())
                || (field == FILE_FIELD && db.source.is_glob())
                || (field == PARENT_FIELD && db.items == ItemKind::Entries);
            if built_in {
                let help = Some("built-in fields accept `label`, `width` and `hidden`".to_string());
                if field_config.field_type() != FieldType::Auto {
                    return Err(fail(
                        sub("type"),
                        format!("`{field}` is a built-in field, so its type can't be changed"),
                        help,
                    ));
                }
                if field_config.default_value().is_some() {
                    return Err(fail(
                        sub("default"),
                        format!("`{field}` is a built-in field, so it can't have a default"),
                        help,
                    ));
                }
            }
            check_field(field_config)
                .map_err(|(key, problem, help)| fail(sub(key), problem, help))?;
        }

        if db.views.is_empty() {
            return Err(fail(
                key_path(&["databases", db_name, "views"]),
                "a database needs at least one view".to_string(),
                Some(
                    "leave `views` out to get the default view, `defaults.database.views`"
                        .to_string(),
                ),
            ));
        }
        let mut names: Vec<&str> = Vec::new();
        for (i, view) in db.views.iter().enumerate() {
            let mut path = key_path(&["databases", db_name, "views"]);
            path.push(Seg::Index(i));
            let sub = |key: &str| {
                let mut p = path.clone();
                p.push(Seg::Key(key.to_string()));
                p
            };
            if names.contains(&view.name()) {
                return Err(fail(
                    sub("name"),
                    format!("there's already a view named `{}`", view.name()),
                    None,
                ));
            }
            names.push(view.name());
            let fields: Vec<(&str, &String)> = match view {
                ViewConfig::Table(t) => {
                    t.columns.iter().flatten().map(|c| ("columns", c)).collect()
                }
                ViewConfig::Board(b) => std::iter::once(("group_by", &b.group_by))
                    .chain(b.card.iter().map(|c| ("card", c)))
                    .collect(),
            };
            for (key, name) in fields {
                if !is_valid_key(name) {
                    return Err(fail(
                        sub(key),
                        format!("`{name}` isn't a field name"),
                        Some("names start with a letter and contain only letters, digits, `_` and `-`".to_string()),
                    ));
                }
            }
            if let ViewConfig::Table(table) = view
                && table.max_column_width < MIN_COLUMN_WIDTH
            {
                return Err(fail(
                    sub("max_column_width"),
                    format!(
                        "a column {} characters wide is too narrow",
                        table.max_column_width
                    ),
                    Some(format!("`max_column_width` is at least {MIN_COLUMN_WIDTH}")),
                ));
            }
            if let ViewConfig::Board(board) = view
                && board.column_width < MIN_COLUMN_WIDTH
            {
                return Err(fail(
                    sub("column_width"),
                    format!(
                        "a column {} characters wide is too narrow",
                        board.column_width
                    ),
                    Some(format!("`column_width` is at least {MIN_COLUMN_WIDTH}")),
                ));
            }
            // Fields that are only in the file can't be checked yet.
            if let Some(filter) = view.filter() {
                let declared = Fields::resolve(&config, db, &[]);
                if let Err(problem) = check_filter(filter, &declared, true) {
                    let mut at = sub("filter");
                    at.extend(problem.path);
                    return Err(fail(at, problem.message, problem.help));
                }
            }
        }
    }

    // What ticking an item writes, checked against the fields the config
    // sets up. Every database starts from `defaults.database`, so its
    // values are checked too, as a file with no database of its own has
    // them.
    let today = crate::dates::today();
    let (_, plain) = config.database_for_file(Path::new(""));
    let checks = config
        .databases
        .iter()
        .map(|(name, db)| (vec!["databases", name.as_str()], db))
        .chain(std::iter::once((vec!["defaults", "database"], &plain)));
    for (at, db) in checks {
        let declared = Fields::resolve(&config, db, &[]);
        for (key, values) in [
            ("when_done", &db.when_done),
            ("when_undone", &db.when_undone),
        ] {
            if let Err(problem) = values_to_write(&declared, db, values, today) {
                let mut path: Vec<&str> = at.clone();
                path.extend([key, problem.field.as_str()]);
                return Err(fail(key_path(&path), problem.message, problem.help));
            }
        }
        if !(1..=6).contains(&db.entry_level) {
            let mut path: Vec<&str> = at.clone();
            path.push("entry_level");
            return Err(fail(
                key_path(&path),
                format!("there's no heading level {}", db.entry_level),
                Some(
                    "headings go from 1 (`#`) to 6 (`######`); entries usually start at 3"
                        .to_string(),
                ),
            ));
        }
        if let Some(archive) = &db.archive {
            let mut path: Vec<&str> = at.clone();
            path.push("archive");
            let problem = if db.source.section.as_deref() == Some(archive.trim()) {
                Some((
                    "the archive can't be the database's own section".to_string(),
                    "use another heading, like `Archive`, which goes inside the section",
                ))
            } else {
                crate::writer::heading_line(1, archive).err().map(|e| {
                    let message = match e {
                        EditError::EmptyHeading => "the archive heading needs some text".to_string(),
                        EditError::Multiline => "the archive heading can't have line breaks".to_string(),
                        EditError::WouldChangeMeaning { read_back, .. } => {
                            format!("the heading `{archive}` would read back as {read_back}")
                        }
                        other => other.to_string(),
                    };
                    (
                        message,
                        "`archive` is the text of the heading ticked items move under, like `Archive`",
                    )
                })
            };
            if let Some((message, help)) = problem {
                return Err(fail(key_path(&path), message, Some(help.to_string())));
            }
        }
    }

    // Source paths are relative to the config file they're written in.
    for (name, db) in config.databases.iter_mut() {
        let node = tree.at(&["databases", name, "source"]);
        let origin = node.map(|n| match n.get("file").or_else(|| n.get("glob")) {
            Some(value) => value.spot.source,
            None => n.spot.source,
        });
        let base = origin
            .and_then(|id| sources.get(id))
            .and_then(|f| f.path.as_ref())
            .and_then(|p| p.parent())
            .map_or_else(|| cwd.to_path_buf(), Path::to_path_buf);
        match &mut db.source.files {
            SourceFiles::File(file) => *file = base.join(&*file),
            SourceFiles::Glob {
                folder,
                pattern,
                exclude,
            } => {
                for (i, pattern) in exclude.iter().enumerate() {
                    if let Err(problem) = Glob::new(pattern) {
                        let mut at = key_path(&["databases", name, "source", "exclude"]);
                        at.push(Seg::Index(i));
                        return Err(fail(
                            at,
                            format!("`{pattern}` isn't a glob that can be read: {problem}"),
                            Some(
                                "`*` matches within a folder, `**` any number of folders, and `{a,b}` either"
                                    .to_string(),
                            ),
                        ));
                    }
                }
                if let Err(problem) = Glob::new(pattern) {
                    return Err(fail(
                        key_path(&["databases", name, "source", "glob"]),
                        format!("`{pattern}` isn't a glob that can be read: {problem}"),
                        Some(
                            "`*` matches within a folder, `**` any number of folders, and `{a,b}` either"
                                .to_string(),
                        ),
                    ));
                }
                *folder = base;
            }
        }
    }

    Ok(config)
}

/// Why `name` can't be a field name, with help, if it can't.
fn field_name_problem(name: &str) -> Option<(String, Option<String>)> {
    let help = if RESERVED_NAMES.contains(&name) {
        "`any`, `all` and `none` combine conditions in filters"
    } else if !is_valid_key(name) {
        "names start with a letter and contain only letters, digits, `_` and `-`"
    } else {
        return None;
    };
    Some((
        format!("`{name}` can't be a field name"),
        Some(help.to_string()),
    ))
}

/// Check a field's settings. On failure: the setting, the problem and help.
fn check_field(field: &FieldConfig) -> Result<(), (&'static str, String, Option<String>)> {
    match field {
        FieldConfig::Date(date) => {
            check_date_format(&date.format).map_err(|(problem, help)| ("format", problem, help))?;
            if let Some(default) = &date.default
                && default.parse::<DateExpr>().is_err()
            {
                return Err((
                    "default",
                    format!("`{default}` isn't a date"),
                    Some(DATE_HELP.to_string()),
                ));
            }
        }
        FieldConfig::Number(number) => {
            if let Some(default) = &number.default
                && default.parse::<f64>().is_err()
            {
                return Err(("default", format!("`{default}` isn't a number"), None));
            }
        }
        FieldConfig::Bool(b) => {
            if let Some(default) = &b.default
                && !matches!(default.as_str(), "true" | "false")
            {
                return Err((
                    "default",
                    format!("`{default}` isn't `true` or `false`"),
                    None,
                ));
            }
        }
        FieldConfig::Select(select) => {
            if let Some(default) = &select.default
                && select.strict
                && !select.options.iter().any(|o| &o.value == default)
            {
                let options: Vec<&str> = select.options.iter().map(|o| o.value.as_str()).collect();
                return Err((
                    "default",
                    format!("`{default}` isn't one of the options"),
                    Some(allowed(
                        "the field is strict, so the default must be one of",
                        default,
                        &options,
                    )),
                ));
            }
        }
        FieldConfig::Multi(multi) => {
            if multi.separator.trim().is_empty() {
                return Err((
                    "separator",
                    "the separator can't be empty".to_string(),
                    None,
                ));
            }
            if let Some(default) = &multi.default
                && multi.strict
            {
                let options: Vec<&str> = multi.options.iter().map(|o| o.value.as_str()).collect();
                for value in default.split(multi.separator.as_str()).map(str::trim) {
                    if !value.is_empty() && !options.contains(&value) {
                        return Err((
                            "default",
                            format!("`{value}` isn't one of the options"),
                            Some(allowed(
                                "the field is strict, so the default must use",
                                value,
                                &options,
                            )),
                        ));
                    }
                }
            }
        }
        FieldConfig::Auto(_) | FieldConfig::Text(_) | FieldConfig::Id(_) => {}
    }
    Ok(())
}

/// Check that a date format can format a date.
fn check_date_format(format: &str) -> Result<(), (String, Option<String>)> {
    let sample = jiff::civil::Date::constant(2026, 1, 31);
    match jiff::fmt::strtime::format(format, sample) {
        Ok(_) => Ok(()),
        Err(e) => Err((
            format!("`{format}` isn't a date format"),
            Some(format!(
                "use strftime codes for dates, like `%Y-%m-%d` or `%d %b` ({e})"
            )),
        )),
    }
}

fn theme_error(config: &Config, tree: &Node, sources: &Sources, error: ThemeError) -> ConfigError {
    let names: Vec<&str> = config.themes.keys().map(String::as_str).collect();
    let fail = |path: Vec<Seg>, problem: String, help: Option<String>| {
        ConfigError::at(sources, tree.spot_for(&path), &path, &problem, help)
    };
    match error {
        ThemeError::Unknown { name } => {
            // Either `theme:` or some theme's `base:` names it.
            let path = config
                .themes
                .iter()
                .find(|(_, t)| t.base.as_deref() == Some(name.as_str()))
                .map_or_else(
                    || key_path(&["theme"]),
                    |(theme, _)| key_path(&["themes", theme, "base"]),
                );
            let help = match did_you_mean(&name, names.iter().copied()) {
                Some(close) => format!("themes: {}. Did you mean `{close}`?", names.join(", ")),
                None => format!("themes: {}", names.join(", ")),
            };
            fail(path, format!("unknown theme `{name}`"), Some(help))
        }
        ThemeError::Cycle { names } => {
            let first = names.first().cloned().unwrap_or_default();
            fail(
                key_path(&["themes", &first, "base"]),
                format!("these themes are each other's base: {}", names.join(" → ")),
                Some("a theme's `base` can't lead back to itself".to_string()),
            )
        }
        ThemeError::Missing { theme, slot } => fail(
            key_path(&["themes", &theme]),
            format!("theme `{theme}` doesn't set `{slot}`"),
            Some(
                "set it, or set `base` to start from another theme, like `base: terminal`"
                    .to_string(),
            ),
        ),
    }
}
