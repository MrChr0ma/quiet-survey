//! Tools gained during a run. Each one opens another way to play.

use crate::fs::{Access, SUID};
use crate::game::{Game, LineKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Module {
    GhostScan,
    QuickCrack,
    CanaryEye,
    PlainTraffic,
    OpenTunnel,
    DeepClean,
    Patience,
    Auditor,
}

impl Module {
    pub const ALL: [Module; 8] = [
        Module::GhostScan,
        Module::QuickCrack,
        Module::CanaryEye,
        Module::PlainTraffic,
        Module::OpenTunnel,
        Module::DeepClean,
        Module::Patience,
        Module::Auditor,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Module::GhostScan => "Ghost scan",
            Module::QuickCrack => "Quick crack",
            Module::CanaryEye => "Canary eye",
            Module::PlainTraffic => "Plain traffic",
            Module::OpenTunnel => "Open tunnel",
            Module::DeepClean => "Deep clean",
            Module::Patience => "Patience",
            Module::Auditor => "Auditor",
        }
    }

    pub fn effect(self) -> &'static str {
        match self {
            Module::GhostScan => "Fast scans make four times less noise.",
            Module::QuickCrack => "Cracking a hash takes a single minute.",
            Module::CanaryEye => "nmap warns you when a machine is a trap.",
            Module::PlainTraffic => "Web attacks look like ordinary requests.",
            Module::OpenTunnel => {
                "From any shell, relay included, you reach everything your machines can reach."
            }
            Module::DeepClean => "Erasing logs removes twice as much detection.",
            Module::Patience => "Waiting lowers detection, one point every three minutes.",
            Module::Auditor => "A first login lists the weak spots of the machine.",
        }
    }

    pub fn play_style(self) -> &'static str {
        match self {
            Module::GhostScan => "Stop paying for silence with time.",
            Module::QuickCrack => "Go for hashes first.",
            Module::CanaryEye => "Scan the internal network without fear.",
            Module::PlainTraffic => "Try as many payloads as you like.",
            Module::OpenTunnel => "Work from home, skip the long way round.",
            Module::DeepClean => "Be loud, then clean up.",
            Module::Patience => "Trade spare minutes for calm.",
            Module::Auditor => "Root faster, search less.",
        }
    }
}

impl Game {
    /// Prints what looks wrong on a machine, read from its real state.
    pub(crate) fn audit(&mut self, host: usize) {
        let machine = self.machine(host);
        let Some(process) = self.sessions.last() else {
            return;
        };
        let who = machine.identity(&process.user);
        let mut found: Vec<String> = machine
            .sudo_rules(&who.user)
            .iter()
            .map(|rule| format!("sudo: you may run {rule} as root"))
            .collect();
        let cron = machine.system_file("/etc/crontab");
        for (path, node) in machine.fs.all() {
            if path.starts_with("/usr/local/") && node.mode & SUID != 0 {
                found.push(format!("SUID: {path}"));
            }
            if cron.contains(path.as_str()) && !node.is_dir() && node.allows(&who, Access::Write) {
                found.push(format!("cron: root runs {path}, and you can change it"));
            }
            if path.starts_with("/var/backups/") && node.allows(&who, Access::Read) {
                found.push(format!("backup: {path} is readable"));
            }
        }
        for line in found {
            self.say(LineKind::Notice, format!("Auditor, {line}"));
        }
    }
}
