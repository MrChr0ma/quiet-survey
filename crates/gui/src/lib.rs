//! The interface. It sends typed lines to the engine and draws its state.
//! No rule of the game belongs here.

mod app;
mod gauges;
mod map;
mod modules;
mod notebook;
mod play;
mod screens;
mod shell;
mod theme;
mod widgets;

pub use app::App;
