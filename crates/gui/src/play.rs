//! A run in progress, seen from the interface: the text on screen, the line being
//! typed, and which panel the keyboard drives.

use eframe::egui::{Event, Key};
use engine::{Game, Line, LineKind, Outcome, Seed};

/// Older lines are dropped past this number.
const MAX_ENTRIES: usize = 1500;

/// The panel that receives the arrow keys. Typing always goes to the shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Shell,
    Map,
    Notebook,
}

pub enum Entry {
    Command {
        prompt: String,
        text: String,
        cost: String,
    },
    Line(Line),
}

pub struct Play {
    pub game: Game,
    pub entries: Vec<Entry>,
    pub input: String,
    /// Position of the text cursor in `input`, counted in characters.
    pub cursor: usize,
    /// Set when the code moved the cursor, so the text field must follow.
    pub move_cursor: bool,
    pub scroll_down: bool,
    pub focus: Focus,
    /// Node or notebook entry selected with the arrows.
    pub selected: usize,
    /// Position in the history while the up and down arrows are used.
    recall: Option<usize>,
    /// Minutes and detection of the last command.
    pub last_cost: (u32, f32),
    /// Changes with each run, so that animations start afresh.
    pub run: u32,
    pub confirm_leave: bool,
    /// The highlighted card of the module screen.
    pub module_card: usize,
}

impl Play {
    pub fn new(seed: Seed, run: u32) -> Play {
        let game = Game::new(seed);
        let entries = game.briefing().into_iter().map(Entry::Line).collect();
        Play {
            game,
            entries,
            input: String::new(),
            cursor: 0,
            move_cursor: false,
            scroll_down: true,
            focus: Focus::Shell,
            selected: 0,
            recall: None,
            last_cost: (0, 0.0),
            run,
            confirm_leave: false,
            module_card: 0,
        }
    }

    pub fn is_over(&self) -> bool {
        self.game.outcome() != Outcome::Playing
    }

    pub fn submit(&mut self) {
        let prompt = self.game.prompt();
        let input = std::mem::take(&mut self.input);
        let turn = self.game.submit(&input);
        let text = if prompt.secret {
            "*".repeat(input.chars().count())
        } else {
            input
        };
        let mut cost = Vec::new();
        if turn.minutes > 0 {
            cost.push(format!("{} min", turn.minutes));
        }
        if turn.detection != 0.0 {
            cost.push(format!("{:+.1}%", turn.detection));
        }
        self.entries.push(Entry::Command {
            prompt: prompt.text,
            text,
            cost: cost.join("  "),
        });
        self.entries.extend(turn.lines.into_iter().map(Entry::Line));
        if turn.clear_screen {
            self.entries.clear();
        }
        let extra = self.entries.len().saturating_sub(MAX_ENTRIES);
        self.entries.drain(..extra);
        self.last_cost = (turn.minutes, turn.detection);
        self.recall = None;
        self.set_cursor(0);
    }

    /// Takes the module shown on a card.
    pub fn take_module(&mut self, card: usize) {
        let Some(module) = self.game.module_offer().get(card).copied() else {
            return;
        };
        self.game.choose_module(Some(module));
        self.entries.push(Entry::Line(Line {
            kind: LineKind::Notice,
            text: format!("New module: {}. {}", module.name(), module.effect()),
        }));
        self.module_card = 0;
        self.focus = Focus::Shell;
        self.scroll_down = true;
    }

    /// Ctrl+C: drops the line being typed, or the question being asked.
    pub fn interrupt(&mut self) {
        let prompt = self.game.prompt();
        let text = if prompt.secret { "" } else { &self.input };
        self.entries.push(Entry::Command {
            prompt: prompt.text,
            text: format!("{text}^C"),
            cost: String::new(),
        });
        self.game.interrupt();
        self.input.clear();
        self.recall = None;
        self.set_cursor(0);
    }

    fn set_cursor(&mut self, position: usize) {
        self.cursor = position;
        self.move_cursor = true;
        self.scroll_down = true;
    }

    /// Splits the input at the cursor.
    fn around_cursor(&self) -> (String, String) {
        let before = self.input.chars().take(self.cursor).collect();
        let after = self.input.chars().skip(self.cursor).collect();
        (before, after)
    }

    /// Inserts a value from the map or the notebook, as a separate word when it
    /// follows a complete one.
    pub fn insert(&mut self, value: &str) {
        let (mut before, after) = self.around_cursor();
        let needs_space = before
            .chars()
            .last()
            .is_some_and(|c| c.is_alphanumeric() || c == ')');
        if needs_space && !self.game.prompt().secret {
            before.push(' ');
        }
        before.push_str(value);
        self.focus = Focus::Shell;
        self.set_cursor(before.chars().count());
        self.input = before + &after;
    }

    /// Adds typed text at the cursor.
    pub fn write(&mut self, text: &str) {
        let (before, after) = self.around_cursor();
        let before = before + text;
        self.focus = Focus::Shell;
        self.set_cursor(before.chars().count());
        self.input = before + &after;
    }

    /// Removes the character before the cursor.
    fn erase(&mut self) {
        let (mut before, after) = self.around_cursor();
        before.pop();
        self.set_cursor(before.chars().count());
        self.input = before + &after;
    }

    /// When one frame brings text and command keys together, plays them in the
    /// order they were typed. Returns false when the event is not one of those.
    pub fn replay(&mut self, event: &Event) -> bool {
        match event {
            Event::Text(text) => self.write(text),
            Event::Key {
                key,
                pressed,
                modifiers,
                ..
            } if modifiers.is_none() => {
                let action = match key {
                    Key::Enter => Play::submit,
                    Key::Tab => Play::complete,
                    Key::Backspace => Play::erase,
                    _ => return false,
                };
                if *pressed {
                    action(self);
                }
            }
            _ => return false,
        }
        true
    }

    pub fn complete(&mut self) {
        let (before, after) = self.around_cursor();
        let completion = self.game.complete(&before);
        if completion.line == before && !completion.options.is_empty() {
            // Nothing more to add: show the choices, as a real shell does.
            self.entries.push(Entry::Command {
                prompt: self.game.prompt().text,
                text: self.input.clone(),
                cost: String::new(),
            });
            let names: Vec<&str> = completion
                .options
                .iter()
                .map(|option| {
                    option
                        .trim_end_matches('/')
                        .rsplit('/')
                        .next()
                        .unwrap_or(option)
                })
                .collect();
            self.entries.push(Entry::Line(Line {
                kind: LineKind::Output,
                text: names.join("  "),
            }));
        }
        self.set_cursor(completion.line.chars().count());
        self.input = completion.line + &after;
    }

    pub fn older(&mut self) {
        let history = self.game.history();
        let position = match self.recall {
            Some(position) => position.saturating_sub(1),
            None => history.len().saturating_sub(1),
        };
        if let Some(line) = history.get(position) {
            self.input = line.clone();
            self.recall = Some(position);
            self.set_cursor(self.input.chars().count());
        }
    }

    pub fn newer(&mut self) {
        let Some(position) = self.recall else {
            return;
        };
        match self.game.history().get(position + 1) {
            Some(line) => {
                self.input = line.clone();
                self.recall = Some(position + 1);
            }
            None => {
                self.input.clear();
                self.recall = None;
            }
        }
        self.set_cursor(self.input.chars().count());
    }

    /// Number of things the arrows can select in the current panel.
    fn selectable(&self) -> usize {
        match self.focus {
            Focus::Shell => 0,
            Focus::Map => self.game.nodes().len(),
            Focus::Notebook => self.game.journal().len(),
        }
    }

    pub fn focus_on(&mut self, focus: Focus) {
        self.focus = if self.focus == focus {
            Focus::Shell
        } else {
            focus
        };
        self.selected = 0;
    }

    pub fn move_selection(&mut self, forward: bool) {
        let count = self.selectable().max(1);
        let step = if forward { 1 } else { count - 1 };
        self.selected = (self.selected + step) % count;
    }

    pub fn insert_selected(&mut self) {
        let value = match self.focus {
            Focus::Shell => None,
            Focus::Map => {
                let nodes = self.game.nodes();
                nodes.get(self.selected).and_then(|node| node.ip.clone())
            }
            Focus::Notebook => {
                let journal = self.game.journal();
                journal.get(self.selected).map(|entry| entry.value.clone())
            }
        };
        if let Some(value) = value {
            self.insert(&value);
        }
    }
}
