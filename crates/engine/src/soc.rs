//! What actions cost, and how the security team reacts.

use crate::config::{Cost, Noise};
use crate::game::{Access, Alert, Game, LineKind, RELAY};
use crate::modules::Module;

/// First line of every /var/log/auth.log. When it is gone, so are the traces.
pub const LOG_MARK: &str = "sshd: log opened";
pub const AUTH_LOG: &str = "/var/log/auth.log";

impl Game {
    pub(crate) fn has(&self, module: Module) -> bool {
        self.modules.contains(&module)
    }

    /// Pays for an action: more for each repetition, more when the SOC listens.
    pub(crate) fn charge(&mut self, noise: Noise) {
        let as_noise = match noise {
            Noise::WebAttack if self.has(Module::PlainTraffic) => Noise::WebRequest,
            other => other,
        };
        let mut cost = self.balance.cost(as_noise);
        let uses = self.uses.entry(noise).or_insert(0);
        cost.detection *= 1.0 + cost.repeat * *uses as f32;
        *uses += 1;
        cost.detection *= match self.alert() {
            Alert::Calm => 1.0,
            Alert::Alert => self.balance.soc.alert_factor,
            Alert::Hunt => self.balance.soc.hunt_factor,
        };
        let is_fast_scan = matches!(noise, Noise::ScanFast | Noise::SweepFast);
        if is_fast_scan && self.has(Module::GhostScan) {
            cost.detection *= self.balance.modules.ghost_scan_factor;
        }
        if noise == Noise::Crack && self.has(Module::QuickCrack) {
            cost.minutes = self.balance.modules.quick_crack_minutes;
        }
        self.turn_noises.push(noise);
        self.spend(cost);
    }

    pub(crate) fn spend(&mut self, cost: Cost) {
        self.minutes_used += cost.minutes;
        self.turn.minutes += cost.minutes;
        self.shift_detection(cost.detection);
    }

    /// Adds or removes detection, within its limits.
    pub(crate) fn shift_detection(&mut self, change: f32) {
        let old = self.detection;
        self.detection = (old + change).clamp(0.0, self.balance.limits.detection);
        self.turn.detection += self.detection - old;
    }

    /// What happens on its own while minutes pass.
    pub(crate) fn pass_time(&mut self) {
        let (start, end) = (self.lived_until, self.minutes_used);
        // A scheduled script that waits must not start other scheduled scripts.
        if end <= start || self.in_cron {
            return;
        }
        self.lived_until = end;
        self.in_cron = true;
        self.run_cron(start, end);
        self.in_cron = false;
        if self.alert() == Alert::Hunt {
            let step = self.balance.soc.hunt_minutes_per_point.max(1);
            self.shift_detection((end / step - start / step) as f32);
        }
    }

    pub(crate) fn update_alert(&mut self) {
        let alert = self.alert();
        if alert <= self.announced {
            return;
        }
        self.announced = alert;
        match alert {
            Alert::Calm => {}
            Alert::Alert => self.say(
                LineKind::Notice,
                "The SOC opened a ticket about you. From now on, noise counts for more.",
            ),
            Alert::Hunt => {
                self.say(
                    LineKind::Notice,
                    "The SOC is hunting you: your sessions were closed, and time itself now gives you away.",
                );
                self.sessions.truncate(1);
                self.question = None;
            }
        }
    }

    /// Notices erased logs, whatever the command that did it.
    pub(crate) fn check_logs(&mut self) {
        for host in 0..self.world.machines.len() {
            if host == RELAY || self.erased[host] {
                continue;
            }
            let machine = self.machine(host);
            if machine.system_file(AUTH_LOG).contains(LOG_MARK) {
                continue;
            }
            let name = machine.hostname.clone();
            self.erased[host] = true;
            let mut amount = self.balance.soc.erased_logs;
            if self.has(Module::DeepClean) {
                amount *= self.balance.modules.deep_clean_factor;
            }
            self.shift_detection(-amount);
            self.say(
                LineKind::Notice,
                format!("The traces of your visit on {name} are gone."),
            );
        }
    }

    pub(crate) fn on_new_access(&mut self, host: usize, level: Access) {
        if level == Access::User && self.has(Module::Auditor) {
            self.audit(host);
        }
        if level != Access::Root || host == self.world.core {
            return;
        }
        self.say(
            LineKind::Notice,
            format!("You are root. The traces of your visit are in {AUTH_LOG}."),
        );
        let mut choices: Vec<Module> = Module::ALL
            .into_iter()
            .filter(|module| !self.has(*module))
            .collect();
        self.rng.shuffle(&mut choices);
        choices.truncate(3);
        self.offer = choices;
    }

    /// The modules to choose from, after a machine was rooted.
    pub fn module_offer(&self) -> &[Module] {
        &self.offer
    }

    /// What to reach and where to start, for a player who forgot the briefing.
    pub fn goal(&self) -> &[String] {
        &self.world.goal
    }

    pub fn modules(&self) -> &[Module] {
        &self.modules
    }

    /// Takes one of the offered modules, or none.
    pub fn choose_module(&mut self, choice: Option<Module>) {
        if let Some(module) = choice.filter(|module| self.offer.contains(module)) {
            self.modules.push(module);
        }
        self.offer.clear();
    }
}
