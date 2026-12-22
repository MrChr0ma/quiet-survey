//! `cargo run -p solver` plays 500 seeds. `cargo run -p solver -- SEED` shows
//! one run line by line.

use engine::{Outcome, Seed};

const SEEDS: u32 = 500;

fn main() {
    if let Some(text) = std::env::args().nth(1) {
        let Some(seed) = Seed::parse(&text) else {
            println!("This is not a seed: {text}");
            return;
        };
        let run = solver::solve(seed);
        println!("{}", run.log);
        println!(
            "{:?} in {} min, peak {:.1}%",
            run.outcome, run.minutes, run.peak
        );
        if let Some(reason) = run.stuck {
            println!("Stuck: {reason}");
        }
        return;
    }
    let runs: Vec<_> = (0..SEEDS).map(|seed| solver::solve(Seed(seed))).collect();
    let (won, lost): (Vec<_>, Vec<_>) = runs.iter().partition(|run| run.outcome == Outcome::Won);
    for run in &lost {
        println!("{} {:?} {:?}", run.seed, run.outcome, run.stuck);
    }
    println!("{} of {SEEDS} seeds won", won.len());
    if won.is_empty() {
        return;
    }
    let mut minutes: Vec<u32> = won.iter().map(|run| run.minutes).collect();
    let mut peaks: Vec<f32> = won.iter().map(|run| run.peak).collect();
    minutes.sort_unstable();
    peaks.sort_by(f32::total_cmp);
    let middle = won.len() / 2;
    let last = won.len() - 1;
    println!(
        "minutes: median {}, worst {}",
        minutes[middle], minutes[last]
    );
    println!(
        "detection peak: median {:.0}%, worst {:.0}%",
        peaks[middle], peaks[last]
    );
}
