//! Turns a typed line into commands: quotes, variables, `;`, `&&`, redirections.

use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PieceKind {
    /// Kept as typed: escaped, or between single quotes.
    Literal,
    /// Variables are replaced.
    Expand,
    /// `$(command)`: replaced by what the command prints.
    Command,
}

/// Part of a word.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Piece {
    text: String,
    kind: PieceKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Word {
    pieces: Vec<Piece>,
    quoted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stream {
    Out,
    Err,
    Both,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redirect {
    pub stream: Stream,
    pub append: bool,
    pub target: Word,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Simple {
    pub words: Vec<Word>,
    pub redirects: Vec<Redirect>,
    pub link: Link,
}

/// How a command depends on the one before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Link {
    /// `;` or the start of the line.
    #[default]
    Always,
    /// `&&`
    IfOk,
    /// `||`
    IfFailed,
    /// `|`: reads what the previous command printed.
    Pipe,
}

pub type Env = BTreeMap<String, String>;

impl Word {
    /// Replaces variables. This happens when the command runs, not when it is
    /// read, so `export A=1; echo $A` works. `run` executes a `$(command)`.
    pub fn expand(&self, env: &Env, run: &mut dyn FnMut(&str) -> String) -> String {
        let mut result = String::new();
        for piece in &self.pieces {
            match piece.kind {
                PieceKind::Literal => result.push_str(&piece.text),
                PieceKind::Expand => result.push_str(&expand_variables(&piece.text, env)),
                PieceKind::Command => result.push_str(&run(&piece.text)),
            }
        }
        match env.get("HOME") {
            Some(home) if !self.quoted => expand_home(&result, home),
            _ => result,
        }
    }
}

/// Replaces `~` at the start of a word, and also after `=` and `:` in an
/// assignment such as `PATH=~/bin:$PATH`.
fn expand_home(text: &str, home: &str) -> String {
    let expand = |part: &str| match part.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("{home}{rest}"),
        _ => part.to_string(),
    };
    match text.split_once('=') {
        Some((name, value)) if !name.contains(['/', ':']) => {
            let parts: Vec<String> = value.split(':').map(expand).collect();
            format!("{name}={}", parts.join(":"))
        }
        _ => expand(text),
    }
}

fn expand_variables(text: &str, env: &Env) -> String {
    let mut result = String::new();
    let mut rest = text;
    while let Some(position) = rest.find('$') {
        result.push_str(&rest[..position]);
        rest = &rest[position + 1..];
        let (name, after) = match rest.strip_prefix('{').and_then(|r| r.split_once('}')) {
            Some(pair) => pair,
            None => {
                let end = rest
                    .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    .unwrap_or(rest.len());
                rest.split_at(end)
            }
        };
        if name.is_empty() {
            result.push('$');
        } else if let Some(value) = env.get(name) {
            result.push_str(value);
        }
        rest = after;
    }
    result.push_str(rest);
    result
}

/// Collects words into commands while the line is being read.
#[derive(Default)]
struct Builder {
    commands: Vec<Simple>,
    current: Simple,
    word: Option<Word>,
    /// A redirection still waiting for its file name.
    pending: Option<(Stream, bool)>,
}

impl Builder {
    fn push(&mut self, text: &str, kind: PieceKind, quoted: bool) {
        let word = self.word.get_or_insert_with(Word::default);
        word.quoted |= quoted;
        match word.pieces.last_mut() {
            Some(last) if last.kind == kind && kind != PieceKind::Command => {
                last.text.push_str(text)
            }
            _ => word.pieces.push(Piece {
                text: text.to_string(),
                kind,
            }),
        }
    }

    fn end_word(&mut self) {
        if let Some(word) = self.word.take() {
            match self.pending.take() {
                Some((stream, append)) => self.current.redirects.push(Redirect {
                    stream,
                    append,
                    target: word,
                }),
                None => self.current.words.push(word),
            }
        }
    }

    fn end_command(&mut self, next: Link) -> Result<(), String> {
        self.end_word();
        if self.pending.is_some() {
            return Err("syntax error: a file name is missing after '>'".to_string());
        }
        let next = Simple {
            link: next,
            ..Simple::default()
        };
        let done = std::mem::replace(&mut self.current, next);
        if !done.words.is_empty() || !done.redirects.is_empty() {
            self.commands.push(done);
        }
        Ok(())
    }
}

pub fn parse(line: &str) -> Result<Vec<Simple>, String> {
    let mut builder = Builder::default();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' => builder.end_word(),
            '#' if builder.word.is_none() => break,
            '\'' => {
                let text = read_until(&mut chars, '\'')?;
                builder.push(&text, PieceKind::Literal, true);
            }
            '"' => {
                builder.push("", PieceKind::Expand, true);
                loop {
                    match chars.next() {
                        None => return Err("syntax error: missing closing \"".to_string()),
                        Some('"') => break,
                        Some('\\') if matches!(chars.peek(), Some('"' | '\\' | '$')) => {
                            if let Some(escaped) = chars.next() {
                                builder.push(&escaped.to_string(), PieceKind::Literal, true);
                            }
                        }
                        Some('$') if chars.peek() == Some(&'(') => {
                            let text = read_command(&mut chars)?;
                            builder.push(&text, PieceKind::Command, true);
                        }
                        Some('`') => {
                            let text = read_until(&mut chars, '`')?;
                            builder.push(&text, PieceKind::Command, true);
                        }
                        Some(other) => builder.push(&other.to_string(), PieceKind::Expand, true),
                    }
                }
            }
            '\\' => {
                if let Some(escaped) = chars.next() {
                    builder.push(&escaped.to_string(), PieceKind::Literal, true);
                }
            }
            '$' if chars.peek() == Some(&'(') => {
                let text = read_command(&mut chars)?;
                builder.push(&text, PieceKind::Command, false);
            }
            '`' => {
                let text = read_until(&mut chars, '`')?;
                builder.push(&text, PieceKind::Command, false);
            }
            ';' | '\n' => builder.end_command(Link::Always)?,
            '|' if chars.next_if_eq(&'|').is_some() => builder.end_command(Link::IfFailed)?,
            '|' => builder.end_command(Link::Pipe)?,
            '&' if chars.next_if_eq(&'&').is_some() => builder.end_command(Link::IfOk)?,
            '&' if chars.peek() == Some(&'>') && builder.word.is_none() => {
                chars.next();
                builder.pending = Some((Stream::Both, take_append(&mut chars)));
            }
            '>' => {
                let stream = match &builder.word {
                    Some(word) if word.is_plain("2") => {
                        builder.word = None;
                        Stream::Err
                    }
                    Some(word) if word.is_plain("1") => {
                        builder.word = None;
                        Stream::Out
                    }
                    _ => Stream::Out,
                };
                builder.end_word();
                builder.pending = Some((stream, take_append(&mut chars)));
            }
            // A single "&" stays in the word: URLs contain them.
            other => builder.push(&other.to_string(), PieceKind::Expand, false),
        }
    }
    builder.end_command(Link::Always)?;
    Ok(builder.commands)
}

impl Word {
    fn is_plain(&self, text: &str) -> bool {
        !self.quoted && self.pieces.len() == 1 && self.pieces[0].text == text
    }
}

fn take_append(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> bool {
    chars.next_if_eq(&'>').is_some()
}

/// Reads `(command)`, which may hold other parentheses.
fn read_command(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Result<String, String> {
    chars.next();
    let mut depth = 1;
    let mut text = String::new();
    for c in chars.by_ref() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return Ok(text);
        }
        text.push(c);
    }
    Err("syntax error: missing closing )".to_string())
}

fn read_until(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    end: char,
) -> Result<String, String> {
    let mut text = String::new();
    for c in chars.by_ref() {
        if c == end {
            return Ok(text);
        }
        text.push(c);
    }
    Err(format!("syntax error: missing closing {end}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        let env = Env::from([
            ("PATH".to_string(), "/usr/bin".to_string()),
            ("HOME".to_string(), "/home/op".to_string()),
        ]);
        parse(line)
            .expect("valid line")
            .iter()
            .flat_map(|command| {
                command
                    .words
                    .iter()
                    .map(|w| w.expand(&env, &mut |line| format!("<{line}>")))
            })
            .collect()
    }

    #[test]
    fn quotes_and_variables() {
        assert_eq!(
            words("export PATH=/tmp:$PATH"),
            ["export", "PATH=/tmp:/usr/bin"]
        );
        assert_eq!(words("echo '$PATH' \"a  b\""), ["echo", "$PATH", "a  b"]);
        assert_eq!(words("cat ~/x '~/x'"), ["cat", "/home/op/x", "~/x"]);
        assert_eq!(
            words("export P=~:~/b:/c"),
            ["export", "P=/home/op:/home/op/b:/c"]
        );
        assert_eq!(words("echo ''"), ["echo", ""]);
    }

    #[test]
    fn redirections_and_sequences() {
        let list = parse("find / -perm -4000 2>/dev/null; echo a >> b && id").expect("valid");
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].redirects[0].stream, Stream::Err);
        assert!(list[1].redirects[0].append);
        assert_eq!(list[2].link, Link::IfOk);
        let list = parse("a | b || c").expect("valid");
        assert_eq!((list[1].link, list[2].link), (Link::Pipe, Link::IfFailed));
        assert_eq!(
            words("echo $(id -u (x)) `a`"),
            ["echo", "<id -u (x)>", "<a>"]
        );
    }

    #[test]
    fn urls_keep_their_ampersand() {
        assert_eq!(
            words("curl http://a/b?c=1&d=2"),
            ["curl", "http://a/b?c=1&d=2"]
        );
    }

    #[test]
    fn mistakes_are_reported_not_fatal() {
        for line in ["echo 'a", "echo \"a", "echo a >", "echo $(id"] {
            assert!(parse(line).is_err(), "{line}");
        }
    }
}
