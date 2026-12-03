//! Inline Markdown in a title, like `**bold**` or `[a link](url)`: the text
//! to show, in runs that are bold, italic, struck out, code or a link,
//! without the marks. Only for showing: the file isn't changed.

/// A run of text, and how it's marked up.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: bool,
}

/// The emphasis marks, longest first so `**` is found before `*`.
const MARKS: [(&str, Mark); 5] = [
    ("**", Mark::Bold),
    ("__", Mark::Bold),
    ("~~", Mark::Strike),
    ("*", Mark::Italic),
    ("_", Mark::Italic),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    Bold,
    Italic,
    Strike,
}

/// The text without its marks.
pub fn plain(text: &str) -> String {
    runs(text).into_iter().map(|r| r.text).collect()
}

/// The text in runs, without its marks. Marks that don't open and close
/// a span (`snake_case`, `2 * 3`, an unclosed `[`) are kept as they are.
pub fn runs(text: &str) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    let mut style = Run::default();
    // Which mark opened each style that's on, to close it with the same.
    let mut open: Vec<(&str, Mark)> = Vec::new();
    let mut i = 0;
    let push = |out: &mut Vec<Run>, style: &Run, text: &str| {
        if text.is_empty() {
            return;
        }
        match out.last_mut() {
            Some(last) if same_style(last, style) => last.text.push_str(text),
            _ => out.push(Run {
                text: text.to_string(),
                ..style.clone()
            }),
        }
    };
    while i < text.len() {
        let rest = &text[i..];
        let prev = text[..i].chars().next_back();
        // An escaped mark is itself.
        if let Some(next) = rest.strip_prefix('\\').and_then(|r| r.chars().next())
            && next.is_ascii_punctuation()
        {
            push(&mut out, &style, &next.to_string());
            i += 1 + next.len_utf8();
            continue;
        }
        if let Some(code) = rest.strip_prefix('`').and_then(|r| r.split_once('`'))
            && !code.0.is_empty()
        {
            let run = Run {
                code: true,
                ..style.clone()
            };
            push(&mut out, &run, code.0);
            i += code.0.len() + 2;
            continue;
        }
        if let Some(inner) = rest.strip_prefix("[[").and_then(|r| r.split_once("]]"))
            && !inner.0.is_empty()
        {
            let shown = inner.0.rsplit('|').next().unwrap_or(inner.0);
            let run = Run {
                link: true,
                ..style.clone()
            };
            push(&mut out, &run, shown);
            i += inner.0.len() + 4;
            continue;
        }
        // An image shows its alt text, like a link.
        let image = rest
            .strip_prefix('!')
            .and_then(link)
            .map(|(s, l)| (s, l + 1));
        if let Some((shown, len)) = image.or_else(|| link(rest)) {
            let run = Run {
                link: true,
                ..style.clone()
            };
            for part in runs(shown) {
                let part_style = Run {
                    bold: run.bold || part.bold,
                    italic: run.italic || part.italic,
                    strike: run.strike || part.strike,
                    code: part.code,
                    link: true,
                    text: String::new(),
                };
                push(&mut out, &part_style, &part.text);
            }
            i += len;
            continue;
        }
        let mut matched = false;
        for (mark, kind) in MARKS {
            if !rest.starts_with(mark) {
                continue;
            }
            let after = rest[mark.len()..].chars().next();
            if open.last().is_some_and(|(m, _)| *m == mark) {
                // Closing the innermost span.
                open.pop();
                set(&mut style, kind, false);
                i += mark.len();
                matched = true;
            } else {
                // Opening: not before a space, not inside a word for `_`,
                // and only if it's closed later.
                let in_word = mark.starts_with('_') && prev.is_some_and(char::is_alphanumeric);
                let closed = rest[mark.len()..].find(mark).is_some_and(|end| end > 0);
                if after.is_some_and(|c| !c.is_whitespace())
                    && !in_word
                    && closed
                    && !is_on(&style, kind)
                {
                    open.push((mark, kind));
                    set(&mut style, kind, true);
                    i += mark.len();
                    matched = true;
                }
            }
            break;
        }
        if !matched {
            let c = rest.chars().next().unwrap_or(' ');
            push(&mut out, &style, &c.to_string());
            i += c.len_utf8();
        }
    }
    out
}

/// `[text](url)` at the start of `text`: the text, and the link's length.
fn link(text: &str) -> Option<(&str, usize)> {
    let inner = text.strip_prefix('[')?;
    let close = inner.find("](")?;
    let url = &inner[close + 2..];
    let end = url.find(')')?;
    Some((&inner[..close], 1 + close + 2 + end + 1))
}

fn same_style(a: &Run, b: &Run) -> bool {
    a.bold == b.bold
        && a.italic == b.italic
        && a.strike == b.strike
        && a.code == b.code
        && a.link == b.link
}

fn is_on(style: &Run, mark: Mark) -> bool {
    match mark {
        Mark::Bold => style.bold,
        Mark::Italic => style.italic,
        Mark::Strike => style.strike,
    }
}

fn set(style: &mut Run, mark: Mark, on: bool) {
    match mark {
        Mark::Bold => style.bold = on,
        Mark::Italic => style.italic = on,
        Mark::Strike => style.strike = on,
    }
}
