//! The simulation behind the game. It knows nothing about the interface.
//!
//! Everything goes through [`Game`]: call [`Game::submit`] with a typed line,
//! get text back, then read the new state with the view methods.

mod commands;
mod complete;
mod config;
mod cron;
mod data;
mod disk;
mod fs;
mod game;
mod generate;
mod help;
mod machine;
mod modules;
mod network;
mod parser;
mod program;
mod recon;
mod report;
mod rng;
mod shell;
mod sites;
mod soc;
mod sql;
mod start;
mod template;
#[cfg(test)]
mod tests;
mod web;

pub use complete::Completion;
pub use config::Balance;
pub use game::{
    Access, Alert, Game, JournalEntry, Line, LineKind, LinkView, NodeView, Outcome, PromptView,
    Section, Turn,
};
pub use machine::Zone;
pub use modules::Module;
pub use report::{Mistake, Report, Step};
pub use rng::Seed;
pub use start::{START_VERSION, StartKind};
