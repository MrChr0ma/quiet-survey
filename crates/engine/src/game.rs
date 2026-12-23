//! The state of a run, and what the interface can ask for.

use std::collections::BTreeMap;

use crate::config::{Balance, Noise};
use crate::generate::{self, World};
use crate::help;
use crate::machine::{Machine, Zone};
use crate::modules::Module;
use crate::network::last_byte;
use crate::parser::Env;
use crate::report::Step;
use crate::rng::{GameRng, Seed};
use crate::start::StartKind;

/// Index of the player's own computer in the list of machines.
pub const RELAY: usize = 0;

/// What the player holds on a machine. The order matters: later is better.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Access {
    Unknown,
    Discovered,
    Scanned,
    User,
    Root,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Playing,
    Won,
    Detected,
    OutOfTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Alert {
    Calm,
    Alert,
    Hunt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Output,
    Error,
    /// Contains something that was just written in the notebook.
    Found,
    /// A message from the game, not from the simulated machine.
    Notice,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub kind: LineKind,
    pub text: String,
}

/// Everything that one submitted line produced.
#[derive(Debug, Clone, Default)]
pub struct Turn {
    pub lines: Vec<Line>,
    pub minutes: u32,
    pub detection: f32,
    pub clear_screen: bool,
}

pub struct PromptView {
    pub text: String,
    /// The answer is a password: do not show it.
    pub secret: bool,
}

/// Parts of the notebook, in the order they are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Section {
    Hosts,
    Credentials,
    Keys,
    Ports,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalEntry {
    pub section: Section,
    pub value: String,
    pub note: String,
}

pub struct NodeView {
    pub name: Option<String>,
    pub ip: Option<String>,
    pub zone: Zone,
    pub access: Access,
    pub ports: Vec<String>,
    pub is_relay: bool,
    /// The shell is currently on this machine.
    pub is_here: bool,
}

pub struct LinkView {
    pub from: usize,
    pub to: usize,
    /// The player went through this link.
    pub open: bool,
}

/// A running shell or script: where it is, who it runs as.
#[derive(Debug, Clone)]
pub struct Process {
    pub host: usize,
    pub user: String,
    pub cwd: String,
    pub env: Env,
    /// A shell started from here can talk to the player.
    pub interactive: bool,
    /// Counts scripts calling scripts, to stop endless loops.
    pub depth: usize,
    /// What the previous command of a pipe printed.
    pub stdin: Option<String>,
}

/// A question waiting for an answer.
#[derive(Debug, Clone)]
pub enum Question {
    SshPassword {
        user: String,
        host: usize,
    },
    SuPassword {
        user: String,
    },
    /// `digest` is the MD5 hash of the right answer, read from the key file.
    KeyPassphrase {
        user: String,
        host: usize,
        digest: String,
    },
}

pub struct Game {
    pub(crate) seed: Seed,
    pub(crate) balance: Balance,
    pub(crate) world: World,
    pub(crate) access: Vec<Access>,
    pub(crate) sessions: Vec<Process>,
    pub(crate) question: Option<Question>,
    pub(crate) history: Vec<String>,
    pub(crate) minutes_used: u32,
    pub(crate) detection: f32,
    pub(crate) outcome: Outcome,
    pub(crate) steps: Vec<Step>,
    /// Indexes in `world.secrets`.
    pub(crate) found: Vec<usize>,
    /// Stage of the last hint, and how many levels were given for it.
    pub(crate) hint_state: Option<(help::Stage, u8)>,
    pub(crate) turn: Turn,
    pub(crate) turn_noises: Vec<Noise>,
    /// How many times each technique was used.
    pub(crate) uses: BTreeMap<Noise, u32>,
    /// The worst alert level announced so far.
    pub(crate) announced: Alert,
    pub(crate) erased: Vec<bool>,
    /// For each machine, the one the player came from.
    pub(crate) entered_from: Vec<Option<usize>>,
    pub(crate) modules: Vec<Module>,
    pub(crate) offer: Vec<Module>,
    pub(crate) rng: GameRng,
    /// Up to when the world has lived: scheduled tasks and the hunt.
    pub(crate) lived_until: u32,
    pub(crate) in_cron: bool,
}

impl Game {
    pub fn new(seed: Seed) -> Game {
        let world = generate::world(seed);
        let mut access = vec![Access::Unknown; world.machines.len()];
        access[RELAY] = Access::User;
        let count = world.machines.len();
        let mut game = Game {
            seed,
            balance: Balance::load(),
            world,
            access,
            sessions: Vec::new(),
            question: None,
            history: Vec::new(),
            minutes_used: 0,
            detection: 0.0,
            outcome: Outcome::Playing,
            steps: Vec::new(),
            found: Vec::new(),
            hint_state: None,
            turn: Turn::default(),
            turn_noises: Vec::new(),
            uses: BTreeMap::new(),
            announced: Alert::Calm,
            erased: vec![false; count],
            entered_from: vec![None; count],
            modules: Vec::new(),
            offer: Vec::new(),
            // Another stream than the one that built the world.
            rng: GameRng::new(Seed(!seed.0)),
            lived_until: 0,
            in_cron: false,
        };
        game.open_session(RELAY, "op");
        game
    }

    /// Text shown when the run starts.
    pub fn briefing(&self) -> Vec<Line> {
        self.world
            .briefing
            .iter()
            .map(|text| Line {
                kind: LineKind::Notice,
                text: text.clone(),
            })
            .collect()
    }

    /// Runs one typed line, or answers the current question.
    pub fn submit(&mut self, input: &str) -> Turn {
        if self.outcome != Outcome::Playing {
            return Turn::default();
        }
        self.turn = Turn::default();
        self.turn_noises.clear();
        let label = match self.question.take() {
            Some(question) => {
                let label = match &question {
                    Question::SshPassword { user, host } => {
                        format!("ssh {user}@{} (password)", self.machine(*host).ip)
                    }
                    Question::SuPassword { user } => format!("su {user} (password)"),
                    Question::KeyPassphrase { user, host, .. } => {
                        format!("ssh {user}@{} (passphrase)", self.machine(*host).ip)
                    }
                };
                self.answer(question, input);
                label
            }
            None => {
                let line = input.trim();
                if !line.is_empty() {
                    self.history.push(line.to_string());
                    self.run_typed_line(line);
                }
                line.to_string()
            }
        };
        self.pass_time();
        self.after_turn(label);
        std::mem::take(&mut self.turn)
    }

    /// Ctrl+C: gives up on the current question.
    pub fn interrupt(&mut self) {
        self.question = None;
    }

    fn after_turn(&mut self, label: String) {
        let milestone = self.update_access();
        let new_secrets = self.note_secrets();
        self.check_logs();
        self.update_alert();
        let flag_seen = self
            .turn
            .lines
            .iter()
            .any(|line| line.text.contains(&self.world.flag));
        let limits = &self.balance.limits;
        if flag_seen {
            self.outcome = Outcome::Won;
        } else if self.detection >= limits.detection {
            self.outcome = Outcome::Detected;
        } else if self.minutes_used >= limits.minutes {
            self.outcome = Outcome::OutOfTime;
        }
        let milestone = if flag_seen {
            Some("Read the flag".to_string())
        } else {
            milestone.or(new_secrets)
        };
        if self.turn.minutes > 0 || self.turn.detection > 0.0 || milestone.is_some() {
            self.steps.push(Step {
                at_minute: self.minutes_used,
                command: label,
                minutes: self.turn.minutes,
                detection: self.turn.detection,
                milestone,
                advice: self.turn_noises.iter().find_map(|n| help::advice(*n)),
            });
        }
    }

    /// Being someone on a machine is what counts as access to it.
    fn update_access(&mut self) -> Option<String> {
        let mut milestone = None;
        let mut reached = None;
        for process in &self.sessions {
            if process.host == RELAY {
                continue;
            }
            let level = if process.user == "root" {
                Access::Root
            } else {
                Access::User
            };
            if self.access[process.host] < level {
                self.access[process.host] = level;
                reached = Some((process.host, level));
                let name = &self.world.machines[process.host].hostname;
                milestone = Some(match level {
                    Access::Root => format!("Became root on {name}"),
                    _ => format!("Opened a shell on {name} as {}", process.user),
                });
            }
        }
        if let Some((host, level)) = reached {
            self.on_new_access(host, level);
        }
        milestone
    }

    /// Writes passwords, hashes and keys in the notebook when they appear on screen.
    fn note_secrets(&mut self) -> Option<String> {
        let mut milestone = None;
        for (index, secret) in self.world.secrets.iter().enumerate() {
            let mut seen = false;
            for line in &mut self.turn.lines {
                if line.text.contains(&secret.mark) {
                    line.kind = LineKind::Found;
                    seen = true;
                }
            }
            if seen && !self.found.contains(&index) {
                self.found.push(index);
                milestone = Some(format!("Found the {}", secret.note));
            }
        }
        milestone
    }

    pub(crate) fn say(&mut self, kind: LineKind, text: impl Into<String>) {
        self.turn.lines.push(Line {
            kind,
            text: text.into(),
        });
    }

    pub(crate) fn machine(&self, index: usize) -> &Machine {
        &self.world.machines[index]
    }

    /// Opens a login shell, as ssh does.
    pub(crate) fn open_session(&mut self, host: usize, user: &str) {
        let home = self
            .machine(host)
            .account(user)
            .map_or_else(|| "/".to_string(), |account| account.home);
        let env = Env::from([
            ("HOME".to_string(), home.clone()),
            ("USER".to_string(), user.to_string()),
            (
                "PATH".to_string(),
                "/usr/local/bin:/usr/bin:/bin".to_string(),
            ),
        ]);
        self.sessions.push(Process {
            host,
            user: user.to_string(),
            cwd: home,
            env,
            interactive: true,
            depth: 0,
            stdin: None,
        });
    }

    pub(crate) fn has_found(&self, secret: usize) -> bool {
        self.found.contains(&secret)
    }

    // ----- Views for the interface -----

    pub fn seed(&self) -> Seed {
        self.seed
    }

    pub fn company(&self) -> &str {
        &self.world.company
    }

    pub fn outcome(&self) -> Outcome {
        self.outcome
    }

    pub fn detection(&self) -> f32 {
        self.detection
    }

    pub fn minutes_left(&self) -> u32 {
        self.balance
            .limits
            .minutes
            .saturating_sub(self.minutes_used)
    }

    pub fn balance(&self) -> &Balance {
        &self.balance
    }

    pub fn alert(&self) -> Alert {
        if self.detection >= self.balance.limits.hunt_at {
            Alert::Hunt
        } else if self.detection >= self.balance.limits.alert_at {
            Alert::Alert
        } else {
            Alert::Calm
        }
    }

    pub fn history(&self) -> &[String] {
        &self.history
    }

    pub fn prompt(&self) -> PromptView {
        match &self.question {
            Some(Question::SshPassword { user, host }) => PromptView {
                text: format!("{user}@{}'s password:", self.machine(*host).ip),
                secret: true,
            },
            Some(Question::KeyPassphrase { .. }) => PromptView {
                text: "Passphrase for the key:".to_string(),
                secret: true,
            },
            Some(Question::SuPassword { .. }) => PromptView {
                text: "Password:".to_string(),
                secret: true,
            },
            None => PromptView {
                text: self.shell_prompt(),
                secret: false,
            },
        }
    }

    fn shell_prompt(&self) -> String {
        let Some(process) = self.sessions.last() else {
            return "$".to_string();
        };
        let home = process.env.get("HOME").map_or("", String::as_str);
        let cwd = match process.cwd.strip_prefix(home) {
            Some(rest) if home.len() > 1 && (rest.is_empty() || rest.starts_with('/')) => {
                format!("~{rest}")
            }
            _ => process.cwd.clone(),
        };
        let sign = if process.user == "root" { '#' } else { '$' };
        let host = &self.machine(process.host).hostname;
        format!("{}@{host}:{cwd}{sign}", process.user)
    }

    /// What the start of this run was, for the tests and the tools. Showing it
    /// during a run would spoil it.
    pub fn start_kind(&self) -> StartKind {
        self.world.start.kind
    }

    /// The address and the web port that the start leads to. A spoiler too.
    pub fn entry(&self) -> (&str, u16) {
        let start = &self.world.start;
        (&self.machine(start.entry).ip, start.port)
    }

    /// The machines to draw. Those of the start stay out until they are found:
    /// their number alone would tell how the run begins.
    fn drawn(&self) -> Vec<usize> {
        let mut drawn: Vec<usize> = (0..self.world.machines.len())
            .filter(|index| *index <= self.world.core || self.access[*index] > Access::Unknown)
            .collect();
        drawn.sort_by_key(|index| {
            let machine = self.machine(*index);
            match machine.zone {
                Zone::Outside => (0, *index),
                // By address, so that decoys do not come last.
                Zone::Dmz => (1, usize::from(last_byte(&machine.ip))),
                Zone::Internal => (2, *index),
                Zone::Core => (3, *index),
            }
        });
        drawn
    }

    pub fn nodes(&self) -> Vec<NodeView> {
        let here = self.sessions.last().map(|process| process.host);
        self.drawn()
            .into_iter()
            .map(|index| {
                let machine = self.machine(index);
                let access = self.access[index];
                let known = access >= Access::Discovered;
                NodeView {
                    name: known.then(|| machine.hostname.clone()),
                    ip: known.then(|| machine.ip.clone()),
                    zone: machine.zone,
                    access,
                    ports: if access >= Access::Scanned && index != RELAY {
                        machine
                            .services
                            .iter()
                            .map(|s| format!("{}/{}  {}", s.port, s.name(), s.banner))
                            .collect()
                    } else {
                        Vec::new()
                    },
                    is_relay: index == RELAY,
                    is_here: here == Some(index),
                }
            })
            .collect()
    }

    pub fn links(&self) -> Vec<LinkView> {
        let mut links = Vec::new();
        let drawn = self.drawn();
        let nothing_found = self.access[RELAY + 1..]
            .iter()
            .all(|access| *access == Access::Unknown);
        for (position, from) in drawn.iter().enumerate() {
            let machine = self.machine(*from);
            // Only the real machine leads further: the map must not say so.
            let could_be_bait = self.world.start.kind == StartKind::Decoys
                && machine.zone == Zone::Dmz
                && (Access::Discovered..Access::User).contains(&self.access[*from]);
            if could_be_bait {
                continue;
            }
            // Before the first discovery, the map is the same for every start.
            let targets: &[usize] = if *from == RELAY && nothing_found {
                &[1, 2]
            } else {
                &machine.links
            };
            for to in targets {
                // Neighbours of the same zone are not drawn.
                if self.machine(*to).zone == machine.zone {
                    continue;
                }
                let Some(end) = drawn.iter().position(|index| index == to) else {
                    continue;
                };
                links.push(LinkView {
                    from: position,
                    to: end,
                    open: self.entered_from[*to] == Some(*from),
                });
            }
        }
        links
    }

    /// The notebook, built from what the player knows.
    pub fn journal(&self) -> Vec<JournalEntry> {
        let mut entries = Vec::new();
        let mut add = |section, value: String, note: String| {
            entries.push(JournalEntry {
                section,
                value,
                note,
            });
        };
        for index in self.drawn() {
            let machine = self.machine(index);
            let access = self.access[index];
            if index == RELAY || access < Access::Discovered {
                continue;
            }
            let state = match access {
                Access::Unknown | Access::Discovered => "not scanned",
                Access::Scanned => "scanned",
                Access::User => "user access",
                Access::Root => "root",
            };
            let note = format!("{}, {state}", machine.hostname);
            add(Section::Hosts, machine.ip.clone(), note);
            if access >= Access::Scanned {
                for service in &machine.services {
                    add(
                        Section::Ports,
                        format!("{}:{}", machine.ip, service.port),
                        format!("{}, {}", service.name(), service.banner),
                    );
                }
            }
        }
        let mut users = Vec::new();
        for index in &self.found {
            let secret = &self.world.secrets[*index];
            if let Some(user) = &secret.user
                && !users.contains(&user)
            {
                add(Section::Credentials, user.clone(), "user name".to_string());
                users.push(user);
            }
            add(secret.section, secret.value.clone(), secret.note.clone());
        }
        // A stable sort: entries keep their order inside a section.
        entries.sort_by_key(|entry| entry.section);
        entries
    }
}
