//! Commands that talk to other machines. Nothing leaves the program: a target is
//! an entry in the list of simulated machines.

use crate::config::Noise;
use crate::game::{Access, Game, Process, Question};
use crate::machine::ServiceKind;
use crate::shell::Output;
use crate::web::Url;

impl Game {
    /// Finds a machine by address or name.
    fn resolve(&self, from: usize, name: &str) -> Option<usize> {
        if name == "localhost" || name == "127.0.0.1" {
            return Some(from);
        }
        self.world
            .machines
            .iter()
            .position(|machine| machine.ip == name || machine.hostname == name)
    }

    fn can_reach(&self, from: usize, to: usize) -> bool {
        from == to || self.machine(from).links.contains(&to)
    }

    fn raise_access(&mut self, host: usize, level: Access) {
        if self.access[host] < level {
            self.access[host] = level;
        }
    }

    pub(crate) fn nmap(&mut self, process: &Process, args: &[String], out: &mut Output) -> bool {
        let mut slow = false;
        let mut targets = Vec::new();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "-T0" | "-T1" | "-T2" => slow = true,
                // Accepted for habit: a scan always covers every port here.
                "-T3" | "-T4" | "-T5" | "-sV" | "-sS" | "-sT" | "-sC" | "-sn" | "-A" | "-Pn"
                | "-p-" | "-v" | "-n" => {}
                "-p" => {
                    args.next();
                }
                option if option.starts_with('-') => {
                    out.error(format!("nmap: unrecognized option '{option}'"));
                    return false;
                }
                target => targets.push(target.to_string()),
            }
        }
        if targets.is_empty() {
            out.error("nmap: no target given. Try: nmap -T4 ADDRESS");
            return false;
        }
        for target in &targets {
            match target.split_once('/') {
                Some((base, "24")) => self.sweep(process, base, slow, out),
                Some(_) => out.error("nmap: only /24 ranges are supported"),
                None => self.scan(process, target, slow, out),
            }
        }
        true
    }

    fn sweep(&mut self, process: &Process, base: &str, slow: bool, out: &mut Output) {
        self.charge(if slow {
            Noise::SweepSlow
        } else {
            Noise::SweepFast
        });
        let network = base.rsplit_once('.').map_or(base, |(network, _)| network);
        let found: Vec<usize> = (0..self.world.machines.len())
            .filter(|index| {
                let ip = &self.machine(*index).ip;
                ip.rsplit_once('.').is_some_and(|(net, _)| net == network)
                    && self.can_reach(process.host, *index)
            })
            .collect();
        for index in &found {
            self.raise_access(*index, Access::Discovered);
            let machine = self.machine(*index);
            let note = if *index == process.host {
                "up (this machine)"
            } else {
                "up"
            };
            out.print(format!(
                "{:<14} {:<12} {note}",
                machine.ip, machine.hostname
            ));
        }
        let plural = if found.len() == 1 { "" } else { "s" };
        out.print(format!(
            "256 addresses scanned, {} host{plural} up",
            found.len()
        ));
    }

    fn scan(&mut self, process: &Process, target: &str, slow: bool, out: &mut Output) {
        self.charge(if slow {
            Noise::ScanSlow
        } else {
            Noise::ScanFast
        });
        let host = self
            .resolve(process.host, target)
            .filter(|host| self.can_reach(process.host, *host));
        let Some(host) = host else {
            out.error(format!("{target}: host seems down"));
            return;
        };
        self.raise_access(host, Access::Scanned);
        let machine = self.machine(host);
        out.print(format!(
            "Scan report for {} ({})",
            machine.hostname, machine.ip
        ));
        if machine.services.is_empty() {
            out.print("All ports are closed.");
            return;
        }
        out.print("PORT      STATE  SERVICE  VERSION");
        for service in &machine.services {
            let port = format!("{}/tcp", service.port);
            out.print(format!(
                "{port:<9} open   {:<8} {}",
                service.name(),
                service.banner
            ));
        }
    }

    pub(crate) fn curl(&mut self, process: &Process, args: &[String], out: &mut Output) -> bool {
        let mut show_headers = false;
        let mut address = None;
        for arg in args {
            match arg.as_str() {
                "-i" | "-v" => show_headers = true,
                "-s" | "-L" | "-k" => {}
                option if option.starts_with('-') => {
                    out.error(format!("curl: option {option}: is unknown"));
                    return false;
                }
                url => address = Some(url),
            }
        }
        let Some(address) = address else {
            out.error("curl: no URL given. Try: curl http://ADDRESS/");
            return false;
        };
        let url = match Url::parse(address) {
            Ok(url) => url,
            Err(message) => {
                out.error(format!("curl: {message}"));
                return false;
            }
        };
        let Some(host) = self.resolve(process.host, &url.host) else {
            out.error(format!("curl: (6) Could not resolve host: {}", url.host));
            return false;
        };
        if !self.can_reach(process.host, host) {
            out.error(format!("curl: (28) Connection to {} timed out", url.host));
            return false;
        }
        let service = self
            .machine(host)
            .services
            .iter()
            .find(|service| service.port == url.port);
        let app = match service.map(|service| &service.kind) {
            Some(ServiceKind::Web(app)) => app,
            Some(ServiceKind::Ssh) => {
                out.error("curl: (1) Received HTTP/0.9 when not allowed");
                return false;
            }
            None => {
                out.error(format!(
                    "curl: (7) Failed to connect to {} port {}: Connection refused",
                    url.host, url.port
                ));
                return false;
            }
        };
        let response = app.respond(self.machine(host), &url);
        if show_headers {
            out.print(format!(
                "HTTP/1.1 {}\nServer: {}\n\n",
                response.status, app.server
            ));
        }
        out.print(&response.body);
        self.charge(if url.looks_like_an_attack() {
            Noise::WebAttack
        } else {
            Noise::WebRequest
        });
        true
    }

    pub(crate) fn ssh(&mut self, process: &Process, args: &[String], out: &mut Output) -> bool {
        let [target] = args else {
            out.error("ssh: usage: ssh USER@ADDRESS");
            return false;
        };
        let (user, name) = target
            .split_once('@')
            .unwrap_or((process.user.as_str(), target.as_str()));
        let Some(host) = self.resolve(process.host, name) else {
            out.error(format!("ssh: Could not resolve hostname {name}"));
            return false;
        };
        if !self.can_reach(process.host, host) {
            out.error(format!("ssh: connect to host {name}: Connection timed out"));
            return false;
        }
        let listening = self
            .machine(host)
            .services
            .iter()
            .any(|service| matches!(service.kind, ServiceKind::Ssh));
        if !listening {
            out.error(format!("ssh: connect to host {name}: Connection refused"));
            return false;
        }
        if !process.interactive {
            out.error("ssh: must be run from a terminal");
            return false;
        }
        self.question = Some(Question::SshPassword {
            user: user.to_string(),
            host,
        });
        true
    }

    pub(crate) fn ip(&self, process: &Process, args: &[String], out: &mut Output) -> bool {
        let known = ["a", "addr", "address"];
        if !args.first().is_some_and(|a| known.contains(&a.as_str())) {
            out.error("ip: usage: ip a");
            return false;
        }
        let ip = &self.machine(process.host).ip;
        out.print("1: lo: <LOOPBACK,UP>\n    inet 127.0.0.1/8 scope host lo");
        out.print(format!(
            "2: eth0: <BROADCAST,MULTICAST,UP>\n    inet {ip}/24 scope global eth0"
        ));
        true
    }
}
