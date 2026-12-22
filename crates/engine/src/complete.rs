//! Tab completion: command names, paths and known addresses.

use crate::commands::BUILTINS;
use crate::fs::{Access, absolute, join};
use crate::game::{Access as Level, Game, Process, RELAY};

/// The proposals for the last word of a line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Completion {
    /// The line after completion. Unchanged when nothing can be added.
    pub line: String,
    /// Every match, when there are several.
    pub options: Vec<String>,
}

impl Game {
    /// Completes the end of `line`.
    pub fn complete(&self, line: &str) -> Completion {
        let unchanged = Completion {
            line: line.to_string(),
            options: Vec::new(),
        };
        let Some(process) = self.sessions.last() else {
            return unchanged;
        };
        if self.question.is_some() {
            return unchanged;
        }
        let start = line
            .rfind([' ', ';', '&', '|', '>', '='])
            .map_or(0, |position| position + 1);
        let (before, word) = line.split_at(start);
        let first_word = before.trim_end();
        let is_command = first_word.is_empty() || first_word.ends_with([';', '&', '|']);

        let mut options = if is_command && !word.contains('/') {
            self.command_names(process, word)
        } else {
            self.paths(process, word)
        };
        let network = ["nmap", "curl", "ssh"]
            .iter()
            .any(|c| before.starts_with(c));
        if network {
            options.extend(self.addresses(word));
        }
        options.sort();
        options.dedup();

        match options.as_slice() {
            [] => unchanged,
            [only] => {
                let end = if only.ends_with('/') { "" } else { " " };
                Completion {
                    line: format!("{before}{only}{end}"),
                    options: Vec::new(),
                }
            }
            [first, others @ ..] => {
                let shared = others.iter().fold(first.as_str(), |a, b| common(a, b));
                Completion {
                    line: format!("{before}{shared}"),
                    options,
                }
            }
        }
    }

    fn command_names(&self, process: &Process, start: &str) -> Vec<String> {
        let mut names: Vec<String> = BUILTINS.iter().map(ToString::to_string).collect();
        let disk = &self.machine(process.host).fs;
        let who = self.identity(process);
        let path = process.env.get("PATH").map_or("", String::as_str);
        for dir in path.split(':') {
            let dir = absolute(&process.cwd, dir);
            for name in disk.list(&dir, &who).unwrap_or_default() {
                let runs = disk
                    .find(&join(&dir, &name), &who)
                    .is_ok_and(|(_, node)| node.allows(&who, Access::Execute) && !node.is_dir());
                if runs {
                    names.push(name);
                }
            }
        }
        names.retain(|name| name.starts_with(start));
        names
    }

    fn paths(&self, process: &Process, word: &str) -> Vec<String> {
        let (folder, start) = match word.rfind('/') {
            Some(position) => word.split_at(position + 1),
            None => ("", word),
        };
        let real = match (folder.strip_prefix('~'), process.env.get("HOME")) {
            (Some(rest), Some(home)) => format!("{home}{rest}"),
            _ => folder.to_string(),
        };
        let dir = absolute(&process.cwd, &real);
        let disk = &self.machine(process.host).fs;
        let who = self.identity(process);
        disk.list(&dir, &who)
            .unwrap_or_default()
            .into_iter()
            .filter(|name| name.starts_with(start))
            .filter(|name| start.starts_with('.') || !name.starts_with('.'))
            .map(|name| {
                let is_dir = disk
                    .find(&join(&dir, &name), &who)
                    .is_ok_and(|(_, node)| node.is_dir());
                format!("{folder}{name}{}", if is_dir { "/" } else { "" })
            })
            .collect()
    }

    /// Completes addresses the player has discovered, also after `user@` or `http://`.
    fn addresses(&self, word: &str) -> Vec<String> {
        let split = word
            .rfind('@')
            .map(|p| p + 1)
            .or_else(|| word.find("://").map(|p| p + 3))
            .unwrap_or(0);
        let (before, start) = word.split_at(split);
        (0..self.world.machines.len())
            .filter(|index| *index != RELAY && self.access[*index] >= Level::Discovered)
            .map(|index| &self.machine(index).ip)
            .filter(|ip| ip.starts_with(start))
            .map(|ip| format!("{before}{ip}"))
            .collect()
    }
}

/// Longest text that both start with.
fn common<'a>(a: &'a str, b: &str) -> &'a str {
    let length: usize = a
        .chars()
        .zip(b.chars())
        .take_while(|(x, y)| x == y)
        .map(|(x, _)| x.len_utf8())
        .sum();
    &a[..length]
}
