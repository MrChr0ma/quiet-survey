//! Turns a typed line into commands: quotes, variables, `;`, `&&`, redirections.

use std::collections::BTreeMap;

/// Part of a word. Single quotes switch variables off.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Piece {
    text: String,
    expand: bool,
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
    /// Set by `&&`: only run when the previous command worked.
    pub needs_success: bool,
}

pub type Env = BTreeMap<String, String>;

impl Word {
    /// Replaces variables. This happens when the command runs, not when it is
    /// read, so `export A=1; echo $A` works.
    pub fn expand(&self, env: &Env) -> String {
        let mut result = String::new();
        for piece in &self.pieces {
            if piece.expand {
                result.push_str(&expand_variables(&piece.text, env));
            } else {
                result.push_str(&piece.text);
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
    fn push(&mut self, text: &str, expand: bool, quoted: bool) {
        let word = self.word.get_or_insert_with(Word::default);
        word.quoted |= quoted;
        match word.pieces.last_mut() {
            Some(last) if last.expand == expand => last.text.push_str(text),
            _ => word.pieces.push(Piece {
                text: text.to_string(),
                expand,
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

    fn end_command(&mut self, next_needs_success: bool) -> Result<(), String> {
        self.end_word();
        if self.pending.is_some() {
            return Err("syntax error: a file name is missing after '>'".to_string());
        }
        let next = Simple {
            needs_success: next_needs_success,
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
                builder.push(&text, false, true);
            }
            '"' => {
                builder.push("", true, true);
                loop {
                    match chars.next() {
                        None => return Err("syntax error: missing closing \"".to_string()),
                        Some('"') => break,
                        Some('\\') if matches!(chars.peek(), Some('"' | '\\' | '$')) => {
                            if let Some(escaped) = chars.next() {
                                builder.push(&escaped.to_string(), false, true);
                            }
                        }
                        Some(other) => builder.push(&other.to_string(), true, true),
                    }
                }
            }
            '\\' => {
                if let Some(escaped) = chars.next() {
                    builder.push(&escaped.to_string(), false, true);
                }
            }
            ';' => builder.end_command(false)?,
            '|' => {
                return Err("this shell has no pipes: run the commands one by one".to_string());
            }
            '&' if chars.peek() == Some(&'&') => {
                chars.next();
                builder.end_command(true)?;
            }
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
            other => builder.push(&other.to_string(), true, false),
        }
    }
    builder.end_command(false)?;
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
            .flat_map(|command| command.words.iter().map(|w| w.expand(&env)))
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
        assert!(list[2].needs_success);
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
        for line in ["echo 'a", "echo \"a", "echo a >", "ls | cat"] {
            assert!(parse(line).is_err(), "{line}");
        }
    }
}
