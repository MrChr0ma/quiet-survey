//! Commands that help to find a way in. They only exist on the relay.

use crate::config::Noise;
use crate::data::Data;
use crate::fs::{NodeKind, absolute};
use crate::game::{Access, Game, Process, RELAY};
use crate::machine::ServiceKind;
use crate::shell::Output;

/// What a name server knows about one zone.
#[derive(Debug, Clone)]
pub struct DnsZone {
    pub name: String,
    /// Anybody may copy the whole zone (AXFR).
    pub transfer: bool,
    pub records: Vec<Record>,
}

#[derive(Debug, Clone)]
pub struct Record {
    pub name: String,
    pub kind: &'static str,
    pub value: String,
}

impl Record {
    pub fn new(name: impl Into<String>, kind: &'static str, value: impl Into<String>) -> Record {
        Record {
            name: name.into(),
            kind,
            value: value.into(),
        }
    }
}

/// A firewall that opens after the right sequence of ports.
#[derive(Debug, Clone)]
pub struct Gate {
    pub host: usize,
    pub sequence: Vec<u16>,
    /// How many ports of the sequence were hit so far.
    pub progress: usize,
}

const RECORD_KINDS: [&str; 9] = ["A", "NS", "MX", "TXT", "SRV", "CNAME", "SOA", "ANY", "AXFR"];

impl Game {
    /// `tcpdump -r FILE [-A] [tcp|udp|arp] [host ADDRESS] [port NUMBER]`.
    pub(crate) fn tcpdump(&self, process: &Process, args: &[String], out: &mut Output) -> bool {
        let mut file = None;
        let mut text = false;
        let mut protocol = None;
        let (mut host, mut port) = (None, None);
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "-r" => file = args.next(),
                "-A" => text = true,
                "-n" | "-nn" | "-v" | "and" => {}
                "tcp" | "udp" | "arp" => protocol = Some(arg.as_str()),
                "host" => host = args.next(),
                "port" => match args.next().and_then(|word| word.parse::<u16>().ok()) {
                    Some(number) => port = Some(number),
                    None => {
                        out.error("tcpdump: port needs a number");
                        return false;
                    }
                },
                _ => {
                    out.error(format!("tcpdump: cannot understand '{arg}'"));
                    return false;
                }
            }
        }
        let Some(file) = file else {
            out.error("tcpdump: you may not listen here. Read a capture: tcpdump -r FILE");
            return false;
        };
        let packets = match self.data(process, file) {
            Ok(Some(Data::Capture(packets))) => packets,
            Ok(_) => {
                out.error(format!("tcpdump: {file}: unknown file format"));
                return false;
            }
            Err(message) => {
                out.error(format!("tcpdump: {file}: {message}"));
                return false;
            }
        };
        for packet in packets {
            let ends = [&packet.from, &packet.to];
            let wanted = protocol.is_none_or(|name| packet.protocol == name)
                && host.is_none_or(|host| ends.iter().any(|(address, _)| address == host))
                && port.is_none_or(|port| ends.iter().any(|(_, number)| *number == port));
            if !wanted {
                continue;
            }
            out.print(packet.line());
            if text {
                for line in &packet.payload {
                    out.print(format!("    {line}"));
                }
            }
        }
        true
    }

    pub(crate) fn exiftool(&self, process: &Process, args: &[String], out: &mut Output) -> bool {
        let Some(file) = args.iter().find(|arg| !arg.starts_with('-')) else {
            out.error("exiftool: usage: exiftool FILE");
            return false;
        };
        match self.data(process, file) {
            Ok(Some(Data::Media(media))) => {
                for (name, value) in &media.tags {
                    out.print(format!("{name:<20}: {value}"));
                }
                true
            }
            Ok(_) => {
                out.error(format!("exiftool: {file}: no metadata in this file"));
                false
            }
            Err(message) => {
                out.error(format!("exiftool: {file}: {message}"));
                false
            }
        }
    }

    /// The special content of a file, or `None` for a text or a program.
    fn data(&self, process: &Process, file: &str) -> Result<Option<&Data>, &'static str> {
        let who = self.identity(process);
        let disk = &self.machine(process.host).fs;
        let path = absolute(&process.cwd, file);
        disk.read_text(&path, &who)
            .and_then(|_| disk.find(&path, &who))
            .map(|(_, node)| match &node.kind {
                NodeKind::Data(data) => Some(data),
                NodeKind::Dir | NodeKind::Text(_) | NodeKind::Binary(_) | NodeKind::Link(_) => None,
            })
            .map_err(|error| error.message())
    }

    /// `base64 [-d] [FILE]`, or at the end of a pipe.
    pub(crate) fn base64(&self, process: &Process, args: &[String], out: &mut Output) -> bool {
        let decode = args.iter().any(|arg| arg == "-d" || arg == "--decode");
        let text = match args.iter().find(|arg| !arg.starts_with('-')) {
            Some(file) => {
                let path = absolute(&process.cwd, file);
                match (self.machine(process.host).fs).read_text(&path, &self.identity(process)) {
                    Ok(text) => text,
                    Err(error) => {
                        out.error(format!("base64: {file}: {}", error.message()));
                        return false;
                    }
                }
            }
            None => match &process.stdin {
                Some(text) => text.clone(),
                None => {
                    out.error("base64: give a file, or a text: echo TEXT | base64 -d");
                    return false;
                }
            },
        };
        if !decode {
            out.print(encode_base64(text.as_bytes()));
            return true;
        }
        match decode_base64(&text) {
            Some(bytes) => {
                out.print(String::from_utf8_lossy(&bytes));
                true
            }
            None => {
                out.error("base64: invalid input");
                false
            }
        }
    }

    /// `dig [@SERVER] NAME [TYPE]`.
    pub(crate) fn dig(&mut self, process: &Process, args: &[String], out: &mut Output) -> bool {
        let (mut server, mut name, mut kind) = (None, None, "A".to_string());
        for arg in args {
            let upper = arg.to_uppercase();
            if let Some(address) = arg.strip_prefix('@') {
                server = Some(address);
            } else if RECORD_KINDS.contains(&upper.as_str()) {
                kind = upper;
            } else if arg.starts_with(['+', '-']) {
                // Display options change nothing here.
            } else {
                name = Some(arg.trim_end_matches('.').to_lowercase());
            }
        }
        let Some(name) = name else {
            out.error("dig: usage: dig @SERVER NAME TYPE");
            return false;
        };
        let Some(server) = server else {
            return self.public_name(&name, &kind, out);
        };
        let zones = self
            .resolve(process.host, server)
            .filter(|host| self.can_reach(process.host, *host))
            .and_then(|host| {
                let services = &self.machine(host).services;
                services.iter().find_map(|service| match &service.kind {
                    ServiceKind::Dns(zones) => Some((host, zones.clone())),
                    ServiceKind::Ssh | ServiceKind::Web(_) | ServiceKind::Other(_) => None,
                })
            });
        let Some((host, zones)) = zones else {
            out.error(format!("dig: no name server answers at {server}"));
            return false;
        };
        self.raise_access(host, Access::Discovered);
        self.charge(Noise::NameQuery);
        // The most precise zone answers.
        let zone = zones
            .iter()
            .filter(|zone| name == zone.name || name.ends_with(&format!(".{}", zone.name)))
            .max_by_key(|zone| zone.name.len());
        let Some(zone) = zone else {
            out.error(format!("dig: status: REFUSED, {name} is not served here"));
            return false;
        };
        if kind == "AXFR" && !(zone.transfer && zone.name == name) {
            out.error("; Transfer failed.");
            return false;
        }
        let answers: Vec<&Record> = zone
            .records
            .iter()
            .filter(|record| match kind.as_str() {
                "AXFR" => true,
                "ANY" => record.name == name,
                kind => record.name == name && record.kind == kind,
            })
            .collect();
        if answers.is_empty() {
            let known = zone.records.iter().any(|record| record.name == name);
            let status = if known { "NOERROR" } else { "NXDOMAIN" };
            out.print(format!(";; status: {status}, no {kind} record for {name}"));
            return false;
        }
        for record in &answers {
            out.print(format!(
                "{}.  3600  IN  {:<5}  {}",
                record.name, record.kind, record.value
            ));
        }
        out.print(format!(";; {} records", answers.len()));
        true
    }

    /// Without a server, only names that the whole world can look up answer.
    fn public_name(&mut self, name: &str, kind: &str, out: &mut Output) -> bool {
        self.charge(Noise::NameQuery);
        let found = (self.world.machines.iter())
            .find(|machine| machine.public_name.as_deref() == Some(name))
            .filter(|_| kind == "A" || kind == "ANY");
        match found {
            Some(machine) => {
                out.print(format!("{name}.  3600  IN  A      {}", machine.ip));
                true
            }
            None => {
                out.print(format!(
                    ";; no {kind} record for {name}. To ask a precise server: dig @SERVER NAME TYPE"
                ));
                false
            }
        }
    }

    /// `ssh-keyscan ADDRESS...`: greets the ssh server and leaves.
    pub(crate) fn keyscan(&mut self, process: &Process, args: &[String], out: &mut Output) -> bool {
        let targets: Vec<&String> = args.iter().filter(|arg| !arg.starts_with('-')).collect();
        if targets.is_empty() {
            out.error("ssh-keyscan: usage: ssh-keyscan ADDRESS");
            return false;
        }
        let mut success = true;
        for target in targets {
            self.charge(Noise::KeyScan);
            let host = self
                .resolve(process.host, target)
                .filter(|host| self.can_reach(process.host, *host))
                .map(|host| self.machine(host));
            let banner = host.and_then(|machine| {
                let ssh = |kind: &ServiceKind| matches!(kind, ServiceKind::Ssh);
                let service = machine.services.iter().find(|s| ssh(&s.kind))?;
                Some((service, &machine.host_key))
            });
            match banner {
                Some((service, key)) => {
                    let banner = service.banner.replacen(' ', "_", 1);
                    out.print(format!("# {target}:{} SSH-2.0-{banner}", service.port));
                    out.print(format!("{target} ssh-ed25519 {key}"));
                }
                None => {
                    out.error(format!("ssh-keyscan: {target}: no answer"));
                    success = false;
                }
            }
        }
        success
    }

    /// `knock HOST PORT PORT...`: one packet on each port, in order.
    pub(crate) fn knock(&mut self, process: &Process, args: &[String], out: &mut Output) -> bool {
        let Some((target, ports)) = args.split_first().filter(|(_, ports)| !ports.is_empty())
        else {
            out.error("knock: usage: knock HOST PORT PORT PORT");
            return false;
        };
        let mut numbers = Vec::new();
        for port in ports {
            match port.parse::<u16>() {
                Ok(number) if number > 0 => numbers.push(number),
                _ => {
                    out.error(format!("knock: '{port}' is not a port"));
                    return false;
                }
            }
        }
        let Some(host) = self.resolve(process.host, target) else {
            out.error(format!("knock: could not resolve {target}"));
            return false;
        };
        self.charge(Noise::Knock);
        for number in numbers {
            out.print(format!("hitting tcp {target}:{number}"));
            if process.host == RELAY {
                self.hit(host, number);
            }
        }
        true
    }

    /// The firewall says nothing, whether the port was right or not.
    fn hit(&mut self, host: usize, port: u16) {
        let Some(gate) = self.world.gate.as_mut().filter(|gate| gate.host == host) else {
            return;
        };
        if gate.sequence.get(gate.progress) == Some(&port) {
            gate.progress += 1;
        } else {
            // A wrong port may still be the start of a new attempt.
            gate.progress = usize::from(gate.sequence.first() == Some(&port));
        }
        if gate.progress == gate.sequence.len() {
            self.world.gate = None;
            self.world.machines[RELAY].links = vec![1, 2];
        }
    }
}

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn encode_base64(bytes: &[u8]) -> String {
    let mut text = String::new();
    for group in bytes.chunks(3) {
        let at = |i: usize| u32::from(group.get(i).copied().unwrap_or(0));
        let bits = at(0) << 16 | at(1) << 8 | at(2);
        for i in 0..4 {
            if i <= group.len() {
                let index = (bits >> (18 - 6 * i)) & 63;
                text.push(char::from(BASE64[index as usize]));
            } else {
                text.push('=');
            }
        }
    }
    text
}

fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let (mut bits, mut count) = (0u32, 0);
    let letters = text.bytes().filter(|b| !b.is_ascii_whitespace());
    for byte in letters.take_while(|b| *b != b'=') {
        let value = BASE64.iter().position(|letter| *letter == byte)?;
        bits = (bits << 6 | value as u32) & 0xFF_FFFF;
        count += 6;
        if count >= 8 {
            count -= 8;
            bytes.push((bits >> count) as u8);
        }
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_goes_both_ways() {
        for (plain, coded) in [
            ("", ""),
            ("a", "YQ=="),
            ("ab", "YWI="),
            ("abc", "YWJj"),
            ("http://x.example:8080/", "aHR0cDovL3guZXhhbXBsZTo4MDgwLw=="),
        ] {
            assert_eq!(encode_base64(plain.as_bytes()), coded);
            assert_eq!(decode_base64(coded).as_deref(), Some(plain.as_bytes()));
        }
        assert_eq!(decode_base64("é"), None);
    }
}
