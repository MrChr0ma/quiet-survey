//! Every start can be solved from the screen alone, and leads to the right place.

use std::collections::BTreeMap;

use engine::{Game, Outcome, Seed, StartKind};

const SEEDS_PER_KIND: usize = 100;

/// The first seeds of each kind of start.
fn seeds_by_kind() -> BTreeMap<StartKind, Vec<Seed>> {
    let mut seeds: BTreeMap<StartKind, Vec<Seed>> = BTreeMap::new();
    for seed in (0..5000).map(Seed) {
        let list = seeds.entry(Game::new(seed).start_kind()).or_default();
        if list.len() < SEEDS_PER_KIND {
            list.push(seed);
        }
        if seeds.len() == StartKind::ALL.len() && seeds.values().all(|l| l.len() == SEEDS_PER_KIND)
        {
            break;
        }
    }
    seeds
}

#[test]
fn every_start_leads_to_the_right_host_and_port() {
    let seeds = seeds_by_kind();
    for kind in StartKind::ALL {
        let list = &seeds[&kind];
        assert_eq!(list.len(), SEEDS_PER_KIND, "{kind:?}");
        let mut worst = (0, 0.0_f32);
        for seed in list {
            let run = solver::find_way_in(*seed);
            let game = Game::new(*seed);
            let (address, port) = game.entry();
            assert_eq!(run.stuck, None, "{kind:?} {seed}\n{}", run.log);
            assert_eq!(
                run.way_in,
                Some((address.to_string(), port)),
                "{kind:?} {seed}\n{}",
                run.log
            );
            worst = (worst.0.max(run.minutes), worst.1.max(run.peak));
        }
        println!(
            "{kind:?}: {} seeds, host and port right, at worst {} min and {:.1}%",
            list.len(),
            worst.0,
            worst.1
        );
        // A start must leave most of the night, and of the silence, to the rest.
        assert!(worst.0 <= 15 && worst.1 <= 20.0, "{kind:?} {worst:?}");
    }
}

#[test]
fn a_start_can_be_replayed() {
    for seed in (0..200).map(Seed) {
        let (a, b) = (solver::find_way_in(seed), solver::find_way_in(seed));
        assert_eq!(a.log, b.log, "{seed}");
        assert_eq!(a.outcome, Outcome::Playing);
    }
}
