//! The promise of the game: every run can be won, without hint or module.

use engine::{Balance, Outcome, Seed};

#[test]
fn five_hundred_seeds_can_be_won() {
    let limits = Balance::load().limits;
    for seed in 0..500 {
        let run = solver::solve(Seed(seed));
        assert_eq!(run.outcome, Outcome::Won, "{}: {:?}", run.seed, run.stuck);
        assert!(run.minutes < limits.minutes, "{}", run.seed);
        assert!(run.peak < limits.hunt_at, "{}: {}", run.seed, run.peak);
    }
}

#[test]
fn a_run_can_be_replayed() {
    assert_eq!(solver::solve(Seed(42)).log, solver::solve(Seed(42)).log);
}
