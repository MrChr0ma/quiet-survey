//! Scheduled tasks. They are read from the simulated /etc/crontab, and run with
//! the account written there, whether or not the player is looking.

use crate::fs::Identity;
use crate::game::{Game, Process};
use crate::parser::Env;
use crate::shell::Output;

impl Game {
    /// Runs the tasks due between two moments. Several due times count once.
    pub(crate) fn run_cron(&mut self, start: u32, end: u32) {
        for host in 0..self.world.machines.len() {
            let table = self.machine(host).system_file("/etc/crontab");
            for line in table.lines() {
                let Some((every, user, command)) = parse_task(line) else {
                    continue;
                };
                if end / every == start / every || self.machine(host).account(user).is_none() {
                    continue;
                }
                let mut process = Process {
                    host,
                    user: user.to_string(),
                    cwd: "/".to_string(),
                    env: Env::from([("PATH".to_string(), "/usr/bin:/bin".to_string())]),
                    interactive: false,
                    depth: 1,
                    stdin: None,
                };
                // Tasks of the machine are not the player's noise.
                let saved = (self.minutes_used, self.detection, self.turn.clone());
                let (uses, noises) = (self.uses.clone(), self.turn_noises.clone());
                self.run_line(&mut process, command, &mut Output::default());
                (self.minutes_used, self.detection, self.turn) = saved;
                (self.uses, self.turn_noises) = (uses, noises);
            }
        }
    }
}

/// Reads `*/5 * * * * root /path/to/script`. Other schedules are ignored.
fn parse_task(line: &str) -> Option<(u32, &str, &str)> {
    let rest = line.trim().strip_prefix("*/")?;
    let (every, rest) = rest.split_once(' ')?;
    let mut rest = rest.trim_start();
    for _ in 0..4 {
        rest = rest.strip_prefix('*')?.trim_start();
    }
    let (user, command) = rest.split_once(' ')?;
    let every = every.parse().ok().filter(|minutes| *minutes > 0)?;
    Some((every, user, command.trim()))
}

/// The identity of root, for checks made by the game itself.
pub fn root() -> Identity {
    Identity {
        user: "root".to_string(),
        groups: vec!["root".to_string()],
    }
}

#[cfg(test)]
mod tests {
    use super::parse_task;

    #[test]
    fn schedules() {
        assert_eq!(
            parse_task("*/5 * * * * root /opt/a.sh -v"),
            Some((5, "root", "/opt/a.sh -v"))
        );
        for bad in [
            "",
            "# note",
            "*/0 * * * * root a",
            "*/x * * * * root a",
            "5 * * * * root a",
            "*/5 *",
        ] {
            assert_eq!(parse_task(bad), None, "{bad}");
        }
    }
}
