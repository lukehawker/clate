//! clate: Markdown list items as Notion-style tables and boards.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use miette::{Context, IntoDiagnostic, Result, miette};

use clate::app::{App, read_markdown, unknown_database};
use clate::session::Session;
use clate::tui;
use clate_core::config::{self, LayerKind, LoadOptions, Loaded, PROJECT_CONFIG_NAME};
use clate_core::fields::Fields;
use clate_core::writer::save_text;
use clate_core::{Document, dates, dump, query};

#[derive(Parser)]
#[command(
    name = "clate",
    version,
    about = "Markdown list items as tables and boards, with edits written back to the file.",
    args_conflicts_with_subcommands = true,
    subcommand_negates_reqs = true
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,

    /// The Markdown file to open. Without one, a start screen lists the
    /// databases and Markdown files here to choose from.
    file: Option<PathBuf>,

    /// The database to open.
    #[arg(long, value_name = "NAME")]
    db: Option<String>,

    /// The view to start in.
    #[arg(long, value_name = "NAME")]
    view: Option<String>,

    #[command(flatten)]
    config: ConfigArgs,
}

#[derive(Args)]
struct ConfigArgs {
    /// Use this project config instead of searching for clate.yaml.
    #[arg(long, global = true, value_name = "PATH")]
    config: Option<PathBuf>,

    /// Change a setting, like `--set editor.autosave=false`. Can be repeated.
    #[arg(long = "set", global = true, value_name = "KEY=VALUE")]
    sets: Vec<String>,
}

#[derive(Subcommand)]
enum Command {
    /// Print a file's items as JSON, with values read by their field's type.
    Dump {
        /// The Markdown file.
        file: PathBuf,
        /// The database whose settings to use.
        #[arg(long, value_name = "NAME")]
        db: Option<String>,
    },
    /// Create, check or describe config files.
    #[command(subcommand)]
    Config(ConfigCommand),
}

#[derive(Subcommand)]
enum ConfigCommand {
    /// Write a clate.yaml next to FILE, with fields guessed from it.
    Init {
        /// The Markdown file.
        file: PathBuf,
        /// Replace an existing clate.yaml.
        #[arg(long)]
        force: bool,
    },
    /// Check the config and print every setting, combined from all layers.
    Check {
        /// A Markdown file, to check the config that applies to it.
        file: Option<PathBuf>,
    },
    /// Write the JSON Schema for config files ("-" prints it).
    Schema {
        #[arg(default_value = "schema/clate.schema.json")]
        path: PathBuf,
    },
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(report) => {
            eprintln!("{report:?}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    let cwd = std::env::current_dir()
        .into_diagnostic()
        .wrap_err("can't find the current folder")?;
    match cli.command {
        Some(Command::Dump { file, db }) => dump_file(&cli.config, &cwd, &file, db.as_deref()),
        Some(Command::Config(ConfigCommand::Check { file })) => check(&cli.config, &cwd, file),
        Some(Command::Config(ConfigCommand::Schema { path })) => write_schema(&path),
        Some(Command::Config(ConfigCommand::Init { file, force })) => {
            init(&cli.config, &cwd, &file, force)
        }
        None => open(&cli, &cwd),
    }
}

fn load_options(args: &ConfigArgs, cwd: &Path, markdown: Option<PathBuf>) -> LoadOptions {
    LoadOptions {
        markdown,
        config: args.config.clone(),
        user_config: config::user_config_path(),
        sets: args.sets.clone(),
        cwd: cwd.to_path_buf(),
        skip_project: false,
    }
}

fn load(args: &ConfigArgs, cwd: &Path, markdown: Option<PathBuf>) -> Result<Loaded> {
    Ok(config::load(&load_options(args, cwd, markdown))?)
}

fn dump_file(args: &ConfigArgs, cwd: &Path, file: &Path, db: Option<&str>) -> Result<()> {
    let loaded = load(args, cwd, Some(file.to_path_buf()))?;
    let config = &loaded.config;
    let path = cwd.join(file);
    let (name, database) = match db {
        Some(name) => {
            let database = config
                .databases
                .get(name)
                .ok_or_else(|| unknown_database(config, name))?;
            (name.to_string(), database.clone())
        }
        None => config.database_for_file(&path),
    };
    let doc = Document::parse(&read_markdown(&path)?, &config.syntax_for(&database));
    let fields = Fields::resolve(config, &database, &doc.items);
    let rows = query::source_rows(&doc.items, &database.source);
    let mut json = serde_json::Map::new();
    json.insert("file".into(), file.display().to_string().into());
    json.insert("database".into(), name.into());
    if let serde_json::Value::Object(rest) = dump::to_json(&doc.items, &fields, &rows) {
        json.extend(rest);
    }
    let mut text = serde_json::to_string_pretty(&json).into_diagnostic()?;
    text.push('\n');
    print_stdout(&text)
}

/// Write to stdout. A closed pipe (as in `clate dump x.md | head`) isn't an
/// error.
fn print_stdout(text: &str) -> Result<()> {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
        other => other.into_diagnostic(),
    }
}

fn check(args: &ConfigArgs, cwd: &Path, file: Option<PathBuf>) -> Result<()> {
    let loaded = load(args, cwd, file)?;
    let mut out = String::from("# The config is valid. Layers, later ones win:\n");
    let has_user = loaded.layers.iter().any(|l| l.kind == LayerKind::User);
    for layer in &loaded.layers {
        let kind = match layer.kind {
            LayerKind::BuiltIn => "built in",
            LayerKind::User => "user",
            LayerKind::Project => "project",
            LayerKind::CommandLine => "command line",
        };
        out.push_str(&format!("#   {kind}: {}\n", layer.name));
        if layer.kind == LayerKind::BuiltIn
            && !has_user
            && let Some(path) = config::user_config_path()
        {
            out.push_str(&format!("#   user: {} (not found)\n", path.display()));
        }
    }
    out.push('\n');
    out.push_str(&loaded.to_yaml());
    print_stdout(&out)
}

fn write_schema(path: &Path) -> Result<()> {
    let schema = config::schema_json();
    if path == Path::new("-") {
        return print_stdout(&schema);
    }
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)
            .into_diagnostic()
            .wrap_err_with(|| format!("can't create {}", dir.display()))?;
    }
    save_text(path, &schema)
        .into_diagnostic()
        .wrap_err_with(|| format!("can't write {}", path.display()))?;
    eprintln!("wrote {}", path.display());
    Ok(())
}

fn init(args: &ConfigArgs, cwd: &Path, file: &Path, force: bool) -> Result<()> {
    let path = cwd.join(file);
    let dir = path
        .parent()
        .map_or_else(|| cwd.to_path_buf(), Path::to_path_buf);
    let target = dir.join(PROJECT_CONFIG_NAME);
    if target.exists() && !force {
        return Err(miette!(
            help = "use --force to replace it",
            "{} already exists",
            target.display()
        ));
    }
    // The user config and --set still apply (the separator, say), but not a
    // project config: that's what's being made.
    let mut options = load_options(args, cwd, None);
    options.config = None;
    let loaded = config::load(&options)?;
    let doc = Document::parse(&read_markdown(&path)?, &loaded.config.syntax);
    let source = path.file_name().map_or_else(
        || file.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let name = path
        .file_stem()
        .map_or_else(|| "notes".to_string(), |n| n.to_string_lossy().into_owned());
    let yaml = config::init::starter_config(&doc, &source, &name);
    save_text(&target, &yaml)
        .into_diagnostic()
        .wrap_err_with(|| format!("can't write {}", target.display()))?;
    eprintln!("wrote {}", target.display());
    Ok(())
}

/// Open the start screen, or with a file or `--db`, that database.
fn open(cli: &Cli, cwd: &Path) -> Result<()> {
    let options = load_options(&cli.config, cwd, cli.file.clone());
    let today = dates::today();
    let session = if cli.file.is_none() && cli.db.is_none() {
        if cli.view.is_some() {
            return Err(miette!(
                help = "give a Markdown file or --db as well",
                "--view needs something to open"
            ));
        }
        Session::home(options, today)?
    } else {
        let app = App::open(
            options.clone(),
            cli.db.as_deref(),
            cli.file.as_deref(),
            cli.view.as_deref(),
            today,
        )?;
        Session::with_app(app, options, today)
    };
    tui::run(session)
        .into_diagnostic()
        .wrap_err("the terminal stopped working")
}
