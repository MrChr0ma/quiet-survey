//! The simulation behind the game. It knows nothing about the interface.
//!
//! Everything goes through [`Game`]: call [`Game::submit`] with a typed line,
//! get text back, then read the new state with the view methods.

mod commands;
mod complete;
mod config;
mod fs;
mod game;
mod generate;
mod help;
mod machine;
mod network;
mod parser;
mod program;
mod report;
mod rng;
mod shell;
mod web;

pub use complete::Completion;
pub use config::Balance;
pub use game::{
    Access, Alert, Game, JournalEntry, Line, LineKind, LinkView, NodeView, Outcome, PromptView,
    Section, Turn,
};
pub use machine::Zone;
pub use report::{Mistake, Report, Step};
pub use rng::Seed;
