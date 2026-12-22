//! The summary shown at the end of a run.

use crate::game::{Game, Outcome};

#[derive(Debug, Clone)]
pub struct Step {
    pub at_minute: u32,
    pub command: String,
    pub minutes: u32,
    pub detection: f32,
    /// Set when the step made real progress.
    pub milestone: Option<String>,
    pub(crate) advice: Option<&'static str>,
}

#[derive(Debug, Clone)]
pub struct Mistake {
    pub command: String,
    pub minutes: u32,
    pub detection: f32,
    pub advice: String,
}

#[derive(Debug, Clone)]
pub struct Report {
    pub outcome: Outcome,
    pub minutes_used: u32,
    pub detection: f32,
    pub path: Vec<Step>,
    pub mistakes: Vec<Mistake>,
    pub what_was_there: Vec<String>,
}

impl Game {
    pub fn report(&self) -> Report {
        let mut mistakes: Vec<Mistake> = self
            .steps
            .iter()
            // Erasing logs on the same line can make up for the noise.
            .filter(|step| step.detection > 0.0)
            .filter_map(|step| {
                Some(Mistake {
                    command: step.command.clone(),
                    minutes: step.minutes,
                    detection: step.detection,
                    advice: step.advice?.to_string(),
                })
            })
            .collect();
        mistakes.sort_by(|a, b| b.detection.total_cmp(&a.detection));
        mistakes.truncate(4);
        Report {
            outcome: self.outcome,
            minutes_used: self.minutes_used,
            detection: self.detection,
            path: self
                .steps
                .iter()
                .filter(|step| step.milestone.is_some())
                .cloned()
                .collect(),
            mistakes,
            what_was_there: self.world.solution.clone(),
        }
    }
}
