//! How a run starts: what the player holds, and how it leads to the target.
//!
//! Every start ends the same way: the player knows the address and the web port
//! of one public server, the entry. The rest of the run does not depend on it.
//!
//! A start has its own stream of random numbers, so it never changes what
//! `generate.rs` draws. Changing anything here that alters what a seed gives,
//! such as adding a kind, must raise [`START_VERSION`].

use crate::data::{Data, Media, Packet};
use crate::disk::base_disk;
use crate::fs::NodeKind;
use crate::game::{RELAY, Section};
use crate::generate::{Secret, World, company_domains, service, words};
use crate::machine::{Machine, ServiceKind, Zone, host_key, md5_hex};
use crate::recon::{DnsZone, Gate, Record, encode_base64};
use crate::rng::{GameRng, Seed};
use crate::web::{Handler, Route, WebApp};

/// The same seed and the same version give the same start.
pub const START_VERSION: u32 = 1;

/// Where the relay keeps what the player starts with.
pub const LEAD: &str = "/home/op/lead";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum StartKind {
    #[default]
    Capture,
    Knock,
    Dns,
    File,
    Decoys,
    Pivot,
}

impl StartKind {
    pub const ALL: [StartKind; 6] = [
        StartKind::Capture,
        StartKind::Knock,
        StartKind::Dns,
        StartKind::File,
        StartKind::Decoys,
        StartKind::Pivot,
    ];

    pub fn name(self) -> &'static str {
        match self {
            StartKind::Capture => "network capture",
            StartKind::Knock => "port knocking",
            StartKind::Dns => "name server",
            StartKind::File => "hidden clue in a file",
            StartKind::Decoys => "decoys",
            StartKind::Pivot => "forgotten box",
        }
    }

    /// Only told in the final report: it would help to guess the kind.
    pub fn difficulty(self) -> &'static str {
        match self {
            StartKind::Capture | StartKind::File => "easy",
            StartKind::Dns | StartKind::Decoys | StartKind::Pivot => "medium",
            StartKind::Knock => "hard",
        }
    }
}

/// Drawn before the world, because it names some of its machines.
pub struct Plan {
    pub kind: StartKind,
    rng: GameRng,
    /// The public server that the start leads to: 1 or 2.
    entry: usize,
    port: u16,
    label: String,
    /// Names of the two public servers, and of the decoys after them. They all
    /// look alike: the usual names would point at the real machine.
    fronts: Vec<String>,
}

/// The start of a run, once it is part of the world.
#[derive(Debug, Clone, Default)]
pub struct Start {
    pub kind: StartKind,
    pub entry: usize,
    pub port: u16,
    /// A direction, then a method.
    pub hints: [String; 2],
    /// The same once `half_way`, for the starts in two steps.
    pub next_hints: [&'static str; 2],
    /// The machine to cross first, if any.
    pub crossing: Option<usize>,
}

/// What a kind of start gives back once its files and machines are in place.
struct Lead {
    hints: [String; 2],
    solution: String,
}

const LABELS: [&str; 12] = [
    "quay", "larch", "ferry", "ember", "tidal", "marsh", "cobalt", "juniper", "harrow", "sable",
    "lumen", "thistle",
];
const PORTS: [u16; 9] = [3000, 5000, 8000, 8008, 8080, 8088, 8443, 8888, 9000];
const UBUNTU_SSH: &str = "OpenSSH 9.6p1 Ubuntu";

pub fn plan(seed: Seed) -> Plan {
    let mut rng = GameRng::for_start(seed, START_VERSION);
    let kind = rng.pick(&StartKind::ALL);
    let entry = rng.between(1, 2);
    let port = rng.pick(&PORTS);
    let label = format!("{}-{}", rng.pick(&LABELS), rng.between(11, 98));
    let mut numbers: Vec<usize> = (11..99).collect();
    rng.shuffle(&mut numbers);
    let fronts = numbers[..6].iter().map(|n| format!("front-{n}")).collect();
    Plan {
        kind,
        rng,
        entry,
        port,
        label,
        fronts,
    }
}

impl Plan {
    /// The name of a public server.
    pub fn hostname(&self, index: usize) -> String {
        match (self.kind, index) {
            (StartKind::Decoys, _) => self.fronts[index - 1].clone(),
            (_, 1) => "portal-01".to_string(),
            _ => "desk-02".to_string(),
        }
    }

    /// Adds the start to a finished world. `outer` is the public network.
    pub fn install(mut self, world: &mut World, outer: &str) {
        // The relay must not sit in the network that the player looks for.
        let relay_ip = self.outside_address();
        let relay = &mut world.machines[RELAY];
        relay.host_key = host_key("relay", &relay_ip);
        relay.ip = relay_ip;

        let mut zone = world.domain.clone();
        if self.kind == StartKind::Dns {
            let child = self.rng.pick(&["ops", "field", "night", "depot"]);
            zone = format!("{child}.{zone}");
        }
        let name = format!("{}.{zone}", self.label);
        let entry = &mut world.machines[self.entry];
        entry.public_name = Some(name.clone());
        for service in &mut entry.services {
            if matches!(service.kind, ServiceKind::Web(_)) {
                service.port = self.port;
            }
        }
        entry.services.sort_by_key(|service| service.port);

        let target = Target {
            url: format!("http://{name}:{}/", self.port),
            ip: entry.ip.clone(),
            hostname: entry.hostname.clone(),
            name,
        };
        let lead = match self.kind {
            StartKind::Capture => self.capture(world, &target),
            StartKind::Knock => self.knock(world, &target),
            StartKind::Dns => self.dns(world, &target, &zone),
            StartKind::File => self.file(world, &target),
            StartKind::Decoys => self.decoys(world, &target, outer),
            StartKind::Pivot => self.pivot(world, outer),
        };
        world.solution.insert(
            0,
            format!(
                "Way in ({}, {}, start rules v{START_VERSION}): {} It led to {}, {}, port {}.",
                self.kind.name(),
                self.kind.difficulty(),
                lead.solution,
                target.hostname,
                target.ip,
                self.port
            ),
        );
        world.start = Start {
            kind: self.kind,
            entry: self.entry,
            port: self.port,
            hints: lead.hints,
            next_hints: match self.kind {
                StartKind::Knock => [
                    "You knocked, and nothing answered. That is what a good door does.",
                    "The firewall lets you through now. Scan the name from the script with nmap.",
                ],
                _ => [
                    "This box has two network cards. The relay only sees one side.",
                    "From a shell on the box, run ip a, then nmap on the second range, ending in /24.",
                ],
            },
            crossing: (self.kind == StartKind::Pivot).then(|| world.machines.len() - 1),
        };
    }

    /// An address far from the target, different each time.
    fn outside_address(&mut self) -> String {
        format!(
            "172.{}.{}.{}",
            self.rng.between(16, 31),
            self.rng.below(256),
            self.rng.between(10, 250)
        )
    }

    /// An address on the Internet that has nothing to do with the target.
    fn stranger(&mut self) -> String {
        let network = self.rng.pick(&["203.0.113", "198.51.100", "192.0.2"]);
        format!("{network}.{}", self.rng.between(2, 250))
    }

    /// An address of the same kind as the target, where nothing answers.
    fn lookalike(&mut self, target: &Target) -> String {
        let network = target.ip.rsplit_once('.').map_or("", |(net, _)| net);
        loop {
            let (a, b) = (self.rng.between(10, 60), self.rng.between(0, 200));
            // Not next to the target: a sweep there would find it.
            if format!("10.{a}.{b}") != network {
                return format!("10.{a}.{b}.{}", self.rng.between(15, 43));
            }
        }
    }

    // ----- Network capture -----

    fn capture(&mut self, world: &mut World, target: &Target) -> Lead {
        let protocol = self.rng.pick(&["HTTP", "DNS", "SMTP"]);
        let client = format!(
            "192.168.{}.{}",
            self.rng.below(200),
            self.rng.between(20, 200)
        );
        let mut others: Vec<String> = company_domains()
            .into_iter()
            .filter(|domain| *domain != world.domain)
            .collect();
        self.rng.shuffle(&mut others);
        others.truncate(self.rng.between(3, 5));

        // Conversations of the same shape: only the name tells them apart.
        let mut talks = vec![self.talk(protocol, &client, &target.name, &target.ip, self.port)];
        for domain in others {
            let name = format!("{}-{}.{domain}", self.rng.pick(&LABELS), {
                self.rng.between(11, 98)
            });
            let (ip, port) = (self.lookalike(target), self.rng.pick(&PORTS));
            talks.push(self.talk(protocol, &client, &name, &ip, port));
        }
        for _ in 0..self.rng.between(3, 6) {
            talks.push(vec![self.small_talk(&client)]);
        }
        self.rng.shuffle(&mut talks);

        let mut clock = self.rng.between(18, 22) * 3600 + self.rng.below(3600);
        let mut packets: Vec<Packet> = talks.into_iter().flatten().collect();
        for packet in &mut packets {
            clock += 1 + self.rng.below(8);
            packet.time = format!(
                "{:02}:{:02}:{:02}.{:06}",
                clock / 3600,
                clock / 60 % 60,
                clock % 60,
                self.rng.below(1_000_000)
            );
        }

        let file = self
            .rng
            .pick(&["evening.pcap", "wifi.pcap", "guest-network.pcap"]);
        let relay = &mut world.machines[RELAY].fs;
        let kind = NodeKind::Data(Data::Capture(packets));
        relay.install(&format!("{LEAD}/{file}"), "op", 0o644, kind);
        note(
            world,
            "Recorded on the guest wifi of a cafe, across the street from their office.\n\
             One of the people there works for them. The others do not.",
        );
        let command = format!("tcpdump -A -r {LEAD}/{file}");
        Lead {
            hints: [
                "Somebody visited their server while this was recorded. Traffic carries names."
                    .to_string(),
                format!(
                    "Run {command} and look for {}. The name, or the address next to it, comes with a port.",
                    world.domain
                ),
            ],
            solution: format!("{command} shows {} in the {protocol} traffic.", target.name),
        }
    }

    /// Somebody reaches a server, and names it on the way.
    fn talk(
        &mut self,
        protocol: &str,
        client: &str,
        name: &str,
        ip: &str,
        port: u16,
    ) -> Vec<Packet> {
        let me = (client.to_string(), self.rng.between(49_152, 65_000) as u16);
        let server = (ip.to_string(), port);
        let hello = packet("tcp", &me, &server, "Flags [S], length 0", &[]);
        match protocol {
            "HTTP" => {
                let path = self.rng.pick(&["/", "/index.html", "/favicon.ico"]);
                let host = format!("Host: {name}:{port}");
                let lines = [&format!("GET {path} HTTP/1.1"), &host, "Accept: */*"];
                let summary = format!("Flags [P.], length 212: HTTP: GET {path} HTTP/1.1");
                let answer = "Flags [P.], length 498: HTTP: HTTP/1.1 200 OK";
                vec![
                    hello,
                    packet("tcp", &me, &server, &summary, &lines),
                    packet("tcp", &server, &me, answer, &["HTTP/1.1 200 OK"]),
                ]
            }
            "DNS" => {
                let resolver = ("192.0.2.53".to_string(), 53);
                let asked = format!("{}+ A? {name}.", self.rng.between(1000, 65_000));
                let answer = format!("1/0/0 {name}. A {ip}");
                vec![
                    packet("udp", &me, &resolver, &asked, &[name]),
                    packet("udp", &resolver, &me, &answer, &[name]),
                    hello,
                    packet("tcp", &me, &server, "Flags [P.], length 517", &[]),
                ]
            }
            _ => {
                let relay = (self.stranger(), 25);
                let link = format!("The page moved, use http://{name}:{port}/ until Monday.");
                let lines = ["Subject: new address", "", &link];
                vec![
                    packet("tcp", &me, &relay, "Flags [S], length 0", &[]),
                    packet("tcp", &me, &relay, "Flags [P.], length 301: SMTP", &lines),
                ]
            }
        }
    }

    /// Packets that every network is full of.
    fn small_talk(&mut self, client: &str) -> Packet {
        let me = (client.to_string(), 123);
        let stranger = (self.stranger(), 123);
        if self.rng.chance(50) {
            packet("udp", &me, &stranger, "NTPv4, Client, length 48", &[])
        } else {
            let router = client.rsplit_once('.').map_or(client, |(net, _)| net);
            let summary = format!("Request who-has {router}.1 tell {client}, length 28");
            packet("arp", &(client.to_string(), 0), &stranger, &summary, &[])
        }
    }

    // ----- Port knocking -----

    fn knock(&mut self, world: &mut World, target: &Target) -> Lead {
        let length = self.rng.between(4, 5);
        let mut pool: Vec<u16> = Vec::new();
        while pool.len() < 60 {
            let port = self.rng.between(1100, 64_000) as u16;
            if !pool.contains(&port) && !PORTS.contains(&port) {
                pool.push(port);
            }
        }
        let sequence = pool.split_off(pool.len() - length);
        let missing = self.rng.below(length);
        let admin = self.stranger();

        // The log keeps the order of each visitor, mixed with the others. The
        // scanners know some ports of the sequence, never all of them.
        let mut visitors = vec![(admin.clone(), sequence.clone())];
        for _ in 0..self.rng.between(4, 6) {
            let mut ip = self.stranger();
            while visitors.iter().any(|(other, _)| *other == ip) {
                ip = self.stranger();
            }
            let mut ports: Vec<u16> = (0..self.rng.between(3, 6))
                .map(|_| self.rng.pick(&pool))
                .collect();
            let known = (missing + 1 + self.rng.below(length - 1)) % length;
            let place = self.rng.below(ports.len());
            ports[place] = sequence[known];
            visitors.push((ip, ports));
        }
        let mut log = String::new();
        let mut clock = self.rng.between(1, 4) * 3600;
        while visitors.iter().any(|(_, ports)| !ports.is_empty()) {
            let who = self.rng.below(visitors.len());
            let (ip, ports) = &mut visitors[who];
            if ports.is_empty() {
                continue;
            }
            let port = ports.remove(0);
            clock += 1 + self.rng.below(5);
            log += &format!(
                "Nov 12 {:02}:{:02}:{:02} gw kernel: DROP IN=eth0 SRC={ip} PROTO=TCP DPT={port}\n",
                clock / 3600,
                clock / 60 % 60,
                clock % 60
            );
        }

        let shown: Vec<String> = sequence
            .iter()
            .enumerate()
            .map(|(i, port)| {
                if i == missing {
                    "????".to_string()
                } else {
                    port.to_string()
                }
            })
            .collect();
        let script = format!(
            "#!/bin/sh\n# Opens the door for a while. The order matters.\nknock {} {}\ncurl {}\n",
            target.name,
            shown.join(" "),
            target.url
        );
        let relay = &mut world.machines[RELAY];
        // Nothing gets through before the right sequence.
        relay.links.clear();
        (relay.fs).install_text(&format!("{LEAD}/knock.sh"), "op", 0o755, &script);
        (relay.fs).install_text(&format!("{LEAD}/firewall.log"), "op", 0o644, &log);
        note(
            world,
            "Both files come from the bin of one of their admins. A stain hides a number in the script.\n\
             The log is from the night when the script was last used. It worked that night.",
        );
        world.gate = Some(Gate {
            host: self.entry,
            sequence: sequence.clone(),
            progress: 0,
        });
        let known = shown.iter().find(|port| *port != "????");
        let known = known.map_or("", String::as_str);
        let full: Vec<String> = sequence.iter().map(ToString::to_string).collect();
        Lead {
            hints: [
                "The script lacks one number. The firewall wrote down everything it refused that night."
                    .to_string(),
                format!(
                    "Run grep {known} {LEAD}/firewall.log, then grep each SRC address found. Only one visitor followed the whole script. Type knock with the full sequence, then nmap."
                ),
            ],
            solution: format!(
                "in firewall.log, {admin} alone followed the script, which gives the hidden port {}. knock {} {} opens the firewall.",
                sequence[missing],
                target.name,
                full.join(" ")
            ),
        }
    }

    // ----- Name server -----

    fn dns(&mut self, world: &mut World, target: &Target, zone: &str) -> Lead {
        let domain = world.domain.clone();
        let ip = self.outside_address();
        let port = self.port;
        let mut records = vec![Record::new(zone, "NS", format!("ns1.{domain}."))];
        let mut hosts = ["mail", "vpn", "backup", "print", "meet", "stock"];
        self.rng.shuffle(&mut hosts);
        for host in &hosts[..self.rng.between(3, 5)] {
            records.push(Record::new(
                format!("{host}.{zone}"),
                "A",
                self.lookalike(target),
            ));
        }
        records.push(Record::new(
            format!("{}.{zone}", hosts[0]),
            "TXT",
            "\"switched off since March\"",
        ));
        let name = &target.name;
        records.push(Record::new(name, "A", &target.ip));
        let clue = self.rng.pick(&["SRV", "TXT", "CNAME"]);
        match clue {
            "SRV" => records.push(Record::new(
                format!("_http._tcp.{zone}"),
                "SRV",
                format!("0 5 {port} {name}."),
            )),
            "TXT" => records.push(Record::new(
                name,
                "TXT",
                format!("\"customer site, listens on {port}\""),
            )),
            _ => {
                let site = format!("www.{zone}");
                records.push(Record::new(&site, "CNAME", format!("{name}.")));
                records.push(Record::new(
                    format!("_info.{zone}"),
                    "TXT",
                    format!("\"{site} listens on {port}\""),
                ));
            }
        }
        records.sort_by(|a, b| a.name.cmp(&b.name));

        // The main zone is guarded. It names the other one, which is not.
        let main = DnsZone {
            name: domain.clone(),
            transfer: false,
            records: vec![
                Record::new(&domain, "NS", format!("ns1.{domain}.")),
                Record::new(&domain, "MX", format!("10 mx.{domain}.")),
                Record::new(&domain, "TXT", format!("\"hosts moved to {zone}\"")),
                Record::new(format!("ns1.{domain}"), "A", &ip),
            ],
        };
        let other = DnsZone {
            name: zone.to_string(),
            transfer: true,
            records,
        };
        let kind = ServiceKind::Dns(vec![main, other]);
        let machine = outside_machine("ns1", &ip, vec![service(53, "BIND 9.18.24", kind)]);
        let index = world.machines.len();
        world.machines[RELAY].links.push(index);
        world.add_machine(machine);
        note(
            world,
            &format!(
                "Only one of their machines is known: the name server of {domain}, at {ip}.\n\
                 It is badly kept, they say."
            ),
        );
        Lead {
            hints: [
                "A name server answers questions. Some answer too many of them.".to_string(),
                format!(
                    "Run dig @{ip} {domain} ANY. It names another zone: ask for all of it with dig @{ip} ZONE AXFR."
                ),
            ],
            solution: format!(
                "dig @{ip} {domain} ANY names the zone {zone}, and dig @{ip} {zone} AXFR copies it. A {clue} record points at {name}."
            ),
        }
    }

    // ----- Hidden clue in a file -----

    fn file(&mut self, world: &mut World, target: &Target) -> Lead {
        let relay = &mut world.machines[RELAY].fs;
        let url = &target.url;
        let secret = encode_base64(format!("Before we are ready: {url}").as_bytes());
        let hideout = self.rng.below(6);
        let (file, method) = match hideout {
            0 | 1 => {
                let file = self.rng.pick(&["office.jpg", "badge.jpg", "reception.jpg"]);
                let tag = self
                    .rng
                    .pick(&["Image Description", "User Comment", "Artist"]);
                let mut tags = vec![
                    ("File Type", "JPEG".to_string()),
                    ("Camera Model Name", "Pixel 9".to_string()),
                    ("Image Size", "4080x3072".to_string()),
                ];
                let mut texts = vec!["JFIF".to_string(), "8BIM".to_string()];
                let method = if hideout == 0 {
                    tags.push((tag, format!("uploaded from {url}")));
                    format!("exiftool {LEAD}/{file} shows an address in {tag}")
                } else {
                    // Written after the end of the picture: no viewer shows it.
                    texts.push(secret);
                    format!("strings {LEAD}/{file} ends with a text that base64 -d decodes")
                };
                let media = Media {
                    magic: "Exif",
                    tags,
                    texts,
                };
                let kind = NodeKind::Data(Data::Media(media));
                relay.install(&format!("{LEAD}/{file}"), "op", 0o644, kind);
                (file, method)
            }
            2 | 3 => {
                let file = self
                    .rng
                    .pick(&["leaflet.pdf", "price-list.pdf", "job-offer.pdf"]);
                let mut tags = vec![
                    ("File Type", "PDF".to_string()),
                    ("Page Count", "2".to_string()),
                    ("Author", "Front office".to_string()),
                ];
                let mut texts = vec!["endobj".to_string(), "/Type /Page".to_string()];
                let method = if hideout == 2 {
                    let tag = self.rng.pick(&["Producer", "Subject", "Keywords"]);
                    tags.push((tag, format!("printed from {url}")));
                    format!("exiftool {LEAD}/{file} shows an address in {tag}")
                } else {
                    texts.push(format!("/Annot /F 2 /URI ({url})"));
                    format!("strings {LEAD}/{file} shows a link that the page hides")
                };
                texts.push("%%EOF".to_string());
                let media = Media {
                    magic: "%PDF-1.7",
                    tags,
                    texts,
                };
                let kind = NodeKind::Data(Data::Media(media));
                relay.install(&format!("{LEAD}/{file}"), "op", 0o644, kind);
                (file, method)
            }
            _ => {
                let file = self.rng.pick(&["newsletter.eml", "invitation.eml"]);
                let (header, part, method) = if hideout == 4 {
                    (
                        format!("List-Unsubscribe: <{url}>\n"),
                        String::new(),
                        format!(
                            "cat {LEAD}/{file} shows an address in the List-Unsubscribe header"
                        ),
                    )
                } else {
                    (
                        String::new(),
                        format!(
                            "--part\nContent-Transfer-Encoding: base64\n\n{secret}\n--part--\n"
                        ),
                        format!("the last part of {LEAD}/{file} is text that base64 -d decodes"),
                    )
                };
                let text = format!(
                    "From: hello@{0}\nTo: customers@{0}\nSubject: We are moving\n{header}MIME-Version: 1.0\n\n\
                     Dear customer,\nour site is closed for a few days. The new one is not public yet.\n{part}",
                    world.domain
                );
                relay.install_text(&format!("{LEAD}/{file}"), "op", 0o644, &text);
                (file, method)
            }
        };
        note(
            world,
            "They send this to everybody. Nothing on it says where their site is.\n\
             People rarely check what else a file carries.",
        );
        Lead {
            hints: [
                "A file holds more than what it shows to a hurried reader.".to_string(),
                format!(
                    "Try exiftool, strings and cat on {LEAD}/{file}. Letters without meaning, in one block, may be base64: echo BLOCK | base64 -d."
                ),
            ],
            solution: format!("{method}."),
        }
    }

    // ----- Decoys -----

    fn decoys(&mut self, world: &mut World, target: &Target, outer: &str) -> Lead {
        let clue = self.rng.pick(&["known key", "same image", "old kit"]);
        let first = world.machines.len();
        let count = self.rng.between(3, 4);
        let shared = host_key("image", &format!("{outer}.{}", self.rng.below(1000)));
        let mut used: Vec<String> = world.machines.iter().map(|m| m.ip.clone()).collect();
        for rank in 0..count {
            let mut ip = target.ip.clone();
            while used.contains(&ip) {
                ip = format!("{outer}.{}", self.rng.between(2, 60));
            }
            used.push(ip.clone());
            let hostname = self.fronts[2 + rank].clone();
            let ssh = if clue == "old kit" {
                "OpenSSH 6.0p1 Debian-4+deb7u2"
            } else {
                UBUNTU_SSH
            };
            let port = self.rng.pick(&PORTS);
            let mut machine = outside_machine(
                &hostname,
                &ip,
                vec![
                    service(22, ssh, ServiceKind::Ssh),
                    // As on every trap, two systems at once.
                    service(port, "Microsoft-IIS/10.0", ServiceKind::Other("http")),
                ],
            );
            machine.zone = Zone::Dmz;
            machine.honeypot = true;
            if clue == "same image" {
                machine.host_key.clone_from(&shared);
            }
            world.add_machine(machine);
        }
        // The other public server stays behind the real one.
        world.machines[RELAY].links = vec![self.entry];
        world.machines[RELAY].links.extend(first..first + count);

        let (about, method, solution) = match clue {
            "known key" => {
                let key = world.machines[self.entry].host_key.clone();
                let mut lines: Vec<String> = (0..self.rng.between(2, 3))
                    .map(|_| {
                        let ip = self.stranger();
                        format!("{ip} ssh-ed25519 {}", host_key("elsewhere", &ip))
                    })
                    .collect();
                // OpenSSH can hide the names in this file, never the keys.
                let digest = md5_hex(&target.name);
                let salt = encode_base64(&digest.as_bytes()[..20]);
                let hash = encode_base64(&digest.as_bytes()[12..]);
                let place = self.rng.below(lines.len() + 1);
                lines.insert(place, format!("|1|{salt}|{hash} ssh-ed25519 {key}"));
                let text = lines.join("\n") + "\n";
                let relay = &mut world.machines[RELAY].fs;
                relay.install_text(&format!("{LEAD}/known_hosts"), "op", 0o644, &text);
                (
                    "The file known_hosts comes from the laptop of one of their admins.\nThat laptop has met the real one.",
                    "The real one shows a key that is also in known_hosts.",
                    "its ssh key is the one of the admin's known_hosts",
                )
            }
            "same image" => (
                "All the baits were installed in one hour, from the same disk image.",
                "Baits copied from one image share the same key. The real one has its own.",
                "the decoys all share one ssh key, copied with their image",
            ),
            _ => (
                "The baits come from a free kit. Its authors stopped working on it in 2013.",
                "The baits announce a very old system. The real one is up to date.",
                "the decoys announce an OpenSSH of 2013",
            ),
        };
        note(
            world,
            &format!(
                "Their public range is {outer}.0/24, but most of what answers there is bait.\n\
                 Touch a bait, and the SOC knows. One machine is real.\n{about}"
            ),
        );
        Lead {
            hints: [
                "Machines that greet you alike are not alike. Compare them before you touch one."
                    .to_string(),
                format!(
                    "Run nmap {outer}.0/24, then ssh-keyscan with every address found. {method} Scan that one with nmap."
                ),
            ],
            solution: format!(
                "ssh-keyscan on {outer}.0/24 gives the real machine away: {solution}."
            ),
        }
    }

    // ----- Pivot -----

    fn pivot(&mut self, world: &mut World, outer: &str) -> Lead {
        let (hostname, model, user) = self.rng.pick(&[
            ("cam-gate", "Harbor H200 camera", "service"),
            ("print-hall", "Inkwell 40 printer", "support"),
            ("heat-roof", "Calor RX heating controller", "field"),
        ]);
        let ip = self.outside_address();
        let inner_ip = format!("{outer}.{}", self.rng.between(200, 250));
        // Not a password of another machine: the notebook would mix them up.
        let list: Vec<&str> = words()
            .filter(|word| {
                let mut marks = world.secrets.iter().map(|secret| secret.mark.as_str());
                !marks.any(|mark| mark.contains(word) || word.contains(mark))
            })
            .collect();
        let password = self.rng.pick(&list);
        let flaw = self.rng.pick(&["manual", "backup", "robots"]);

        let mut disk = base_disk(hostname, &[(user, 1001)]);
        let shadow = format!(
            "root:*:20401:0:99999:7:::\n{user}:{}:::::::\n",
            md5_hex(password)
        );
        disk.install_text("/etc/shadow", "root", 0o600, &shadow);
        disk.install_text(
            &format!("/home/{user}/readme.txt"),
            user,
            0o644,
            "eth0: the way out, for the maintenance company.\neth1: the public servers.\n",
        );
        let account = format!("user: {user}\npassword: {password}\n");
        let (link, pages, solution) = match flaw {
            "manual" => (
                "<a href=\"/manual.txt\">/manual.txt</a>\n",
                vec![(
                    "/manual.txt",
                    format!(
                        "{model}, first use.\nFactory account, to change on the first day:\n{account}"
                    ),
                )],
                "/manual.txt gives the factory account, which nobody changed",
            ),
            "backup" => (
                "<!-- old settings kept in /backup/ -->\n",
                vec![
                    (
                        "/backup/",
                        "Index of /backup/\n  settings.old\n".to_string(),
                    ),
                    (
                        "/backup/settings.old",
                        format!("model: {model}\nssh: yes\n{account}"),
                    ),
                ],
                "a comment in the page leads to /backup/settings.old, with an account in it",
            ),
            _ => (
                "<p>Search engines: see robots.txt.</p>\n",
                vec![
                    (
                        "/robots.txt",
                        "User-agent: *\nDisallow: /technician.txt\n".to_string(),
                    ),
                    (
                        "/technician.txt",
                        format!("For the visiting technician, over ssh:\n{account}"),
                    ),
                ],
                "robots.txt names /technician.txt, which holds an account",
            ),
        };
        let index = format!("<h1>{model}</h1>\n<p>Status: running.</p>\n{link}");
        let mut routes = Vec::new();
        for (path, text) in [("/", index)].into_iter().chain(pages) {
            let file = match path.trim_matches('/') {
                "" => "/srv/site/index.html".to_string(),
                "backup" => "/srv/site/backup/index.html".to_string(),
                name => format!("/srv/site/{name}"),
            };
            disk.install_text(&file, "root", 0o644, &text);
            routes.push(Route {
                path: path.to_string(),
                handler: Handler::Static { file },
            });
        }
        let app = WebApp {
            run_as: "www-data".to_string(),
            server: "lighttpd/1.4.76".to_string(),
            routes,
            root: "/srv/site".to_string(),
            tables: Vec::new(),
        };
        let mut machine = outside_machine(
            hostname,
            &ip,
            vec![
                service(22, "Dropbear sshd 2024.86", ServiceKind::Ssh),
                service(80, "lighttpd 1.4.76", ServiceKind::Web(app)),
            ],
        );
        machine.fs = disk;
        machine.inner_ip = Some(inner_ip);
        machine.links = vec![self.entry];
        let index = world.machines.len();
        world.machines[RELAY].links = vec![index];
        world.add_machine(machine);
        world.secrets.push(Secret {
            host: index,
            section: Section::Credentials,
            mark: password.to_string(),
            value: password.to_string(),
            note: format!("password of {user} on {hostname}"),
            user: Some(user.to_string()),
        });
        note(
            world,
            &format!(
                "Their public servers only talk to a few addresses, and yours is not one of them.\n\
                 A forgotten box of theirs still answers, at {ip}. It has a web page and ssh."
            ),
        );
        Lead {
            hints: [
                "Small boxes are installed once, then forgotten, with everything left on them."
                    .to_string(),
                format!(
                    "Open http://{ip}/ with curl and follow every path it names, comments and robots.txt included. An account waits there: use it with ssh."
                ),
            ],
            solution: format!(
                "on http://{ip}/, {solution}. ssh {user}@{ip} opens the box, and its second network card sees {outer}.0/24."
            ),
        }
    }
}

struct Target {
    name: String,
    hostname: String,
    ip: String,
    url: String,
}

/// The text that comes with every start.
fn note(world: &mut World, text: &str) {
    let relay = &mut world.machines[RELAY].fs;
    relay.install_text(
        &format!("{LEAD}/note.txt"),
        "op",
        0o644,
        &format!("{text}\n"),
    );
}

fn packet(
    protocol: &'static str,
    from: &(String, u16),
    to: &(String, u16),
    summary: &str,
    payload: &[&str],
) -> Packet {
    Packet {
        time: String::new(),
        protocol,
        from: from.clone(),
        to: to.clone(),
        summary: summary.to_string(),
        payload: payload.iter().map(ToString::to_string).collect(),
    }
}

/// A machine that only exists for the start.
fn outside_machine(hostname: &str, ip: &str, services: Vec<crate::machine::Service>) -> Machine {
    Machine {
        fs: base_disk(hostname, &[]),
        hostname: hostname.to_string(),
        ip: ip.to_string(),
        inner_ip: None,
        public_name: None,
        host_key: host_key(hostname, ip),
        zone: Zone::Outside,
        services,
        links: Vec::new(),
        honeypot: false,
    }
}
