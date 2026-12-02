//! Config errors. Each one shows the file and line, a snippet of the YAML
//! with the problem underlined, the setting's full name and what's allowed.

use std::path::PathBuf;

use miette::{Diagnostic, NamedSource, SourceSpan};

use super::de::DeError;
use super::tree::{Seg, Sources, Spot, SyntaxError, format_path};

/// A config error. The details are boxed to keep `Result`s small.
#[derive(Debug)]
pub struct ConfigError(Box<ConfigErrorKind>);

#[derive(Debug, thiserror::Error, Diagnostic)]
pub enum ConfigErrorKind {
    /// A config file couldn't be read.
    #[error("can't read the config file {}", path.display())]
    #[diagnostic(code(clate::config::read))]
    Read {
        path: PathBuf,
        #[source]
        error: std::io::Error,
    },

    /// A problem at a specific place in a config file.
    #[error("{message}")]
    #[diagnostic(code(clate::config::invalid))]
    Invalid {
        message: String,
        /// The setting's full name, like `databases.projects.fields.status`.
        setting: Option<String>,
        #[source_code]
        source_code: NamedSource<String>,
        #[label("{label}")]
        span: SourceSpan,
        label: String,
        #[help]
        help: Option<String>,
        /// The file and line, counting from 1, if the problem is in a file.
        location: Option<(PathBuf, usize)>,
    },

    /// A problem that isn't at a place in a file.
    #[error("{message}")]
    #[diagnostic(code(clate::config::invalid))]
    Plain {
        message: String,
        #[help]
        help: Option<String>,
    },
}

impl From<ConfigErrorKind> for ConfigError {
    fn from(kind: ConfigErrorKind) -> ConfigError {
        ConfigError(Box::new(kind))
    }
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for ConfigError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.0.source()
    }
}

impl Diagnostic for ConfigError {
    fn code<'a>(&'a self) -> Option<Box<dyn std::fmt::Display + 'a>> {
        self.0.code()
    }
    fn severity(&self) -> Option<miette::Severity> {
        self.0.severity()
    }
    fn help<'a>(&'a self) -> Option<Box<dyn std::fmt::Display + 'a>> {
        self.0.help()
    }
    fn url<'a>(&'a self) -> Option<Box<dyn std::fmt::Display + 'a>> {
        self.0.url()
    }
    fn source_code(&self) -> Option<&dyn miette::SourceCode> {
        self.0.source_code()
    }
    fn labels(&self) -> Option<Box<dyn Iterator<Item = miette::LabeledSpan> + '_>> {
        self.0.labels()
    }
    fn related<'a>(&'a self) -> Option<Box<dyn Iterator<Item = &'a dyn Diagnostic> + 'a>> {
        self.0.related()
    }
    fn diagnostic_source(&self) -> Option<&dyn Diagnostic> {
        self.0.diagnostic_source()
    }
}

impl ConfigError {
    /// What went wrong.
    pub fn kind(&self) -> &ConfigErrorKind {
        &self.0
    }

    pub(crate) fn read(path: PathBuf, error: std::io::Error) -> ConfigError {
        ConfigErrorKind::Read { path, error }.into()
    }

    /// An error about the setting at `path`, pointing at `spot`.
    pub(crate) fn at(
        sources: &Sources,
        spot: Spot,
        path: &[Seg],
        problem: &str,
        help: Option<String>,
    ) -> ConfigError {
        ConfigError::labelled(sources, spot, path, problem, problem, help)
    }

    /// Like [`ConfigError::at`], with a shorter label under the snippet.
    pub(crate) fn labelled(
        sources: &Sources,
        spot: Spot,
        path: &[Seg],
        problem: &str,
        label: &str,
        help: Option<String>,
    ) -> ConfigError {
        let setting = (!path.is_empty()).then(|| format_path(path));
        let message = match &setting {
            Some(name) => format!("{name}: {problem}"),
            None => problem.to_string(),
        };
        let Some(file) = sources.get(spot.source) else {
            return ConfigErrorKind::Plain { message, help }.into();
        };
        let text = file.text.to_string();
        let offset = spot.offset.min(text.len());
        let len = spot.len.min(text.len() - offset);
        let line = text[..offset].matches('\n').count() + 1;
        let location = file.path.clone().map(|path| (path, line));
        ConfigErrorKind::Invalid {
            location,
            message,
            setting,
            source_code: NamedSource::new(file.name.clone(), text).with_language("yaml"),
            span: SourceSpan::new(offset.into(), len),
            label: label.to_string(),
            help,
        }
        .into()
    }

    pub(crate) fn from_de(sources: &Sources, error: DeError, fallback: Spot) -> ConfigError {
        let path = error.full_path();
        let spot = error.spot.unwrap_or(fallback);
        ConfigError::at(sources, spot, &path, &error.message, error.help.clone())
    }

    pub(crate) fn from_syntax(sources: &Sources, spot: Spot, error: SyntaxError) -> ConfigError {
        let spot = Spot {
            offset: error.offset,
            len: 0,
            ..spot
        };
        let before = sources.get(spot.source).map_or("", |file| {
            let offset = floor_char_boundary(&file.text, spot.offset);
            let start = file.text[..offset].rfind('\n').map_or(0, |i| i + 1);
            &file.text[start..offset]
        });
        let help = match open_bracket(before) {
            Some('{') => Some(
                "inside `{ }`, separate settings with commas, and write each as `name: value`, like `{ glob: \"*.md\", exclude: [old.md] }`"
                    .to_string(),
            ),
            Some('[') => Some(
                "inside `[ ]`, separate the items with commas, like `[old.md, \"drafts/*\"]`"
                    .to_string(),
            ),
            _ => None,
        };
        ConfigError::labelled(
            sources,
            spot,
            &[],
            &format!("invalid YAML: {}", error.message),
            &error.message,
            help,
        )
    }

    /// The file the problem is in and its line, counting from 1, if it's in
    /// a file.
    pub fn location(&self) -> Option<(PathBuf, usize)> {
        match self.kind() {
            ConfigErrorKind::Invalid { location, .. } => location.clone(),
            ConfigErrorKind::Read { path, .. } => Some((path.clone(), 1)),
            ConfigErrorKind::Plain { .. } => None,
        }
    }

    /// The setting's full name, if the error is about one.
    pub fn setting(&self) -> Option<&str> {
        match self.kind() {
            ConfigErrorKind::Invalid { setting, .. } => setting.as_deref(),
            _ => None,
        }
    }
}

/// The innermost `{` or `[` still open at the end of `line`, leaving out
/// ones in quotes and comments.
fn open_bracket(line: &str) -> Option<char> {
    let mut open = Vec::new();
    let mut quote = None;
    let mut previous = ' ';
    for c in line.chars() {
        match (quote, c) {
            (Some(q), _) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '#') if previous.is_whitespace() => break,
            (None, '{' | '[') => open.push(c),
            (None, '}' | ']') => {
                open.pop();
            }
            _ => {}
        }
        previous = c;
    }
    open.pop()
}

/// The largest index at or before `index` that's on a character boundary.
fn floor_char_boundary(text: &str, index: usize) -> usize {
    let mut i = index.min(text.len());
    while !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}
