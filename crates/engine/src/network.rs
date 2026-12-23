//! Commands that talk to other machines. Nothing leaves the program: a target is
//! an entry in the list of simulated machines.

use crate::config::Noise;
use crate::fs::absolute;
use crate::game::{Access, Game, Process, Question};
use crate::machine::{ServiceKind, Zone};
use crate::modules::Module;
use crate::shell::Output;
use crate::web::Url;

impl Game {
    /// Finds a machine by address or name.
    pub(crate) fn resolve(&self, from: usize, name: &str) -> Option<usize> {
        if name == "localhost" || name == "127.0.0.1" {
            return Some(from);
        }
        self.world
            .machines
            .iter()
            .enumerate()
            .position(|(index, machine)| {
                // Short names of the outside mean nothing before the machine is
                // found: they are the same in many runs, and would skip the start.
                let is_hidden = matches!(machine.zone, Zone::Outside | Zone::Dmz)
                    && self.access[index] < Access::Discovered;
                machine.has_address(name) || (machine.hostname == name && !is_hidden)
            })
    }

    pub(crate) fn can_reach(&self, from: usize, to: usize) -> bool {
        let direct = from == to || self.machine(from).links.contains(&to);
        let tunnel = || {
            (0..self.world.machines.len()).any(|host| {
                self.access[host] >= Access::User && self.machine(host).links.contains(&to)
            })
        };
        direct || (self.has(Module::OpenTunnel) && tunnel())
    }

    /// The address of a machine on a network such as `10.4.2`.
    fn address_in(&self, host: usize, network: &str) -> Option<&String> {
        let machine = self.machine(host);
        let inside = |ip: &&String| ip.rsplit_once('.').is_some_and(|(net, _)| net == network);
        Some(&machine.ip)
            .filter(inside)
            .or_else(|| machine.inner_ip.as_ref().filter(inside))
    }

    pub(crate) fn raise_access(&mut self, host: usize, level: Access) {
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
        let mut found: Vec<usize> = (0..self.world.machines.len())
            .filter(|index| {
                self.address_in(*index, network).is_some() && self.can_reach(process.host, *index)
            })
            .collect();
        // By address: the order of the list would tell decoys apart.
        found.sort_by_key(|index| self.address_in(*index, network).map(|ip| last_byte(ip)));
        for index in &found {
            self.raise_access(*index, Access::Discovered);
            let machine = self.machine(*index);
            let note = if *index == process.host {
                "up (this machine)"
            } else {
                "up"
            };
            let ip = self.address_in(*index, network).unwrap_or(&machine.ip);
            out.print(format!("{ip:<14} {:<12} {note}", machine.hostname));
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
        if machine.honeypot && self.has(Module::CanaryEye) {
            out.notice("Canary eye: these banners contradict each other. This machine is a trap.");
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
        self.raise_access(host, Access::Discovered);
        let service = self
            .machine(host)
            .services
            .iter()
            .find(|service| service.port == url.port)
            .cloned();
        if service.is_some() && self.trap(host, out) {
            return false;
        }
        let app = match service.map(|service| service.kind) {
            Some(ServiceKind::Web(app)) => app,
            Some(ServiceKind::Ssh | ServiceKind::Dns(_) | ServiceKind::Other(_)) => {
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
        let response = self.respond(host, &app, &url);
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
        let (key, target) = match args {
            [target] => (None, target),
            [option, key, target] if option == "-i" => (Some(key), target),
            [target, option, key] if option == "-i" => (Some(key), target),
            _ => {
                out.error("ssh: usage: ssh USER@ADDRESS, or ssh -i KEY USER@ADDRESS");
                return false;
            }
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
        self.raise_access(host, Access::Discovered);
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
        if self.trap(host, out) {
            return false;
        }
        if let Some(key) = key {
            return self.use_key(process, key, user, host, out);
        }
        // Root never logs in with a password.
        if user == "root" {
            out.error(format!("root@{name}: Permission denied (publickey)."));
            return false;
        }
        self.question = Some(Question::SshPassword {
            user: user.to_string(),
            host,
        });
        true
    }

    /// Checks a key against the target's authorized_keys file.
    fn use_key(
        &mut self,
        process: &Process,
        key: &str,
        user: &str,
        host: usize,
        out: &mut Output,
    ) -> bool {
        let who = self.identity(process);
        let path = absolute(&process.cwd, key);
        let disk = &self.machine(process.host).fs;
        let text = match disk.read_text(&path, &who) {
            Ok(text) => text,
            Err(error) => {
                out.error(format!("ssh: {key}: {}", error.message()));
                return false;
            }
        };
        if disk
            .find(&path, &who)
            .is_ok_and(|(_, node)| node.mode & 0o077 != 0)
        {
            out.error(format!(
                "ssh: {key}: others can read this key, it is refused. Try chmod 600."
            ));
            return false;
        }
        // The key file holds a mark known to the target, then a digest of the
        // passphrase.
        let mut lines = text.lines().skip(1);
        let (Some(mark), Some(digest)) = (lines.next(), lines.next()) else {
            out.error(format!("ssh: {key}: this is not a private key"));
            return false;
        };
        let machine = self.machine(host);
        let accepted = machine.account(user).is_some_and(|account| {
            let file = format!("{}/.ssh/authorized_keys", account.home);
            machine
                .system_file(&file)
                .lines()
                .any(|line| line.contains(mark))
        });
        if !accepted {
            let name = machine.hostname.clone();
            self.charge(Noise::LoginFailed);
            out.error(format!("{user}@{name}: Permission denied (publickey)."));
            return false;
        }
        self.question = Some(Question::KeyPassphrase {
            user: user.to_string(),
            host,
            digest: digest.to_string(),
        });
        true
    }

    /// Touching the honeypot is loud, and leads nowhere.
    fn trap(&mut self, host: usize, out: &mut Output) -> bool {
        if !self.machine(host).honeypot {
            return false;
        }
        self.charge(Noise::Honeypot);
        out.error("Connection closed by the other side.");
        out.notice("Nothing real answers there. That machine was waiting for someone like you.");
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
        if let Some(ip) = &self.machine(process.host).inner_ip {
            out.print(format!(
                "3: eth1: <BROADCAST,MULTICAST,UP>\n    inet {ip}/24 scope global eth1"
            ));
        }
        true
    }
}

/// The end of an address, to sort the machines of one network.
pub fn last_byte(ip: &str) -> u8 {
    ip.rsplit_once('.')
        .and_then(|(_, last)| last.parse().ok())
        .unwrap_or(0)
}
