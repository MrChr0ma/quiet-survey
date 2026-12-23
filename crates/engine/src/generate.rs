//! Builds a world from a seed: who works there, which machine has which flaw,
//! and where the last key is hidden.

use crate::disk::{base_disk, install_recon_tools};
use crate::fs::{FileSystem, NodeKind};
use crate::game::Section;
use crate::machine::{Machine, Service, ServiceKind, Zone, host_key, md5_hex};
use crate::program::{Helper, Program};
use crate::recon::Gate;
use crate::rng::{GameRng, Seed};
use crate::sites;
use crate::start::{self, LEAD, Start};

const PASSWORDS: &str = include_str!("../data/passwords.txt");

/// The word list used by `crack`.
pub fn words() -> impl Iterator<Item = &'static str> {
    PASSWORDS.lines().filter(|line| !line.is_empty())
}

const COMPANIES: [(&str, &str); 6] = [
    ("Meridian Freight", "freight"),
    ("Halden Paper Mills", "paper"),
    ("Orrin & Vale Insurance", "claims"),
    ("Castellan Rail", "rail"),
    ("Brightwater Utilities", "water"),
    ("Tamsin Foods", "orders"),
];

/// `Halden Paper Mills` owns `halden.example`.
fn domain(company: &str) -> String {
    let first = company.split(' ').next().unwrap_or(company);
    format!("{}.example", first.to_lowercase())
}

/// The domains of every company of the game.
pub fn company_domains() -> Vec<String> {
    COMPANIES.iter().map(|(name, _)| domain(name)).collect()
}

const PEOPLE: [&str; 10] = [
    "m.okafor",
    "d.lindqvist",
    "r.castellanos",
    "h.nakamura",
    "s.whitlock",
    "a.moreau",
    "j.petrov",
    "l.adeyemi",
    "t.brennan",
    "k.ostrowski",
];

const PASSPHRASE_WORDS: [&str; 12] = [
    "orchard", "violet", "anchor", "meadow", "copper", "lantern", "winter", "pepper", "granite",
    "silver", "harvest", "compass",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebFlaw {
    FileInclusion,
    SqlInjection,
    CommandInjection,
    TemplateInjection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootPath {
    Suid,
    Sudo,
    Cron,
    ShadowBackup,
}

/// The flaws a machine was built with. Only hints and tests look at this: the
/// commands only see the state of the machine.
#[derive(Debug, Clone, Copy, Default)]
pub struct Role {
    pub web: Option<WebFlaw>,
    pub root: Option<RootPath>,
}

/// Something worth writing in the notebook when it shows up on screen.
#[derive(Debug, Clone)]
pub struct Secret {
    pub host: usize,
    pub section: Section,
    /// The text to look for on screen.
    pub mark: String,
    /// What the notebook inserts in the shell.
    pub value: String,
    pub note: String,
    pub user: Option<String>,
}

pub struct World {
    pub company: String,
    pub domain: String,
    pub start: Start,
    /// The firewall in front of the public servers, while it is closed.
    pub gate: Option<Gate>,
    pub machines: Vec<Machine>,
    pub roles: Vec<Role>,
    pub secrets: Vec<Secret>,
    /// Indexes in `secrets`.
    pub key: usize,
    pub passphrase: usize,
    pub key_host: usize,
    pub passphrase_host: usize,
    pub core: usize,
    pub flag: String,
    pub briefing: Vec<String>,
    /// The briefing in short, always on screen.
    pub goal: [String; 2],
    /// What there was to find, for the final report.
    pub solution: Vec<String>,
}

impl World {
    /// Adds a machine without any flaw, after the ones that every run has.
    pub fn add_machine(&mut self, machine: Machine) {
        self.machines.push(machine);
        self.roles.push(Role::default());
    }
}

/// The facts a machine is built around.
pub struct Host<'a> {
    pub company: &'a str,
    pub user: &'a str,
    pub colleague: &'a str,
    pub password: &'a str,
}

pub fn world(seed: Seed) -> World {
    let plan = start::plan(seed);
    let mut rng = GameRng::new(seed);
    let (company, short) = rng.pick(&COMPANIES);
    let (a, b) = (rng.between(10, 60), rng.between(0, 200));
    let (outer, inner, last) = (
        format!("10.{a}.{b}"),
        format!("10.{a}.{}", b + 1),
        format!("10.{a}.{}", b + 2),
    );
    let mut people = PEOPLE.to_vec();
    rng.shuffle(&mut people);
    let mut passwords: Vec<&str> = words().collect();
    rng.shuffle(&mut passwords);
    let mut passphrase_words = PASSPHRASE_WORDS.to_vec();
    rng.shuffle(&mut passphrase_words);
    let passphrase = passphrase_words[..3].join("-");
    let flag = format!(
        "FLAG{{{short}-{:04x}{:04x}}}",
        rng.below(0x1_0000),
        rng.below(0x1_0000)
    );

    // Each flaw is used once, in a random order.
    let mut webs = [
        WebFlaw::FileInclusion,
        WebFlaw::SqlInjection,
        WebFlaw::CommandInjection,
        WebFlaw::TemplateInjection,
    ];
    let mut roots = [
        RootPath::Suid,
        RootPath::Sudo,
        RootPath::Cron,
        RootPath::ShadowBackup,
    ];
    rng.shuffle(&mut webs);
    rng.shuffle(&mut roots);

    let mut inside_names = ["files", "build", "wiki", "billing", "tickets", "payroll"];
    rng.shuffle(&mut inside_names);
    // Machines 3 to 5 are internal. One of them is the honeypot.
    let trap = 3 + rng.below(3);
    let core = 6;
    let mut real_inside: Vec<usize> = (3..6).filter(|index| *index != trap).collect();
    rng.shuffle(&mut real_inside);
    let (key_host, passphrase_host) = (real_inside[0], real_inside[1]);
    let core_ip = format!("{last}.{}", rng.between(110, 190));

    let mut world = World {
        company: company.to_string(),
        domain: domain(company),
        start: Start::default(),
        gate: None,
        machines: vec![relay(&format!("{outer}.{}", rng.between(200, 250)))],
        roles: vec![Role::default()],
        secrets: Vec::new(),
        key: 0,
        passphrase: 0,
        key_host,
        passphrase_host,
        core,
        briefing: vec![
            // The same words for every start: the kind is for the player to see.
            format!(
                "Target: {company} ({}). Nobody told you where their servers are.",
                domain(company)
            ),
            format!("What is known about them is in {LEAD}."),
            "Goal: read /root/flag.txt on their last server, core-01, deep inside the network."
                .to_string(),
            "The day team arrives in 150 minutes. The SOC is already awake.".to_string(),
            "Type help to see your commands, or hint if you are stuck.".to_string(),
        ],
        goal: [
            "Read /root/flag.txt on core-01.".to_string(),
            format!("Way in: look in {LEAD}"),
        ],
        solution: Vec::new(),
        flag: flag.clone(),
    };

    let mut flaws = webs.into_iter().zip(roots);
    let mut staff = people.iter().zip(people.iter().rev()).zip(&passwords);
    for index in 1..core {
        let dmz = index < 3;
        let hostname = match index {
            1 | 2 => plan.hostname(index),
            _ => format!("{}-0{}", inside_names[index - 3], index),
        };
        // Spreading the addresses avoids two machines with the same one.
        let last_byte = index * 15 + rng.below(14);
        let (ip, inner_ip, links) = if dmz {
            (
                format!("{outer}.{last_byte}"),
                format!("{inner}.{last_byte}"),
                vec![3 - index, 3, 4, 5],
            )
        } else {
            let others = (3..=core).filter(|other| *other != index).collect();
            (
                format!("{inner}.{last_byte}"),
                format!("{last}.{last_byte}"),
                others,
            )
        };
        let zone = if dmz { Zone::Dmz } else { Zone::Internal };
        let place = (hostname, ip, inner_ip, zone, links);
        if index == trap {
            let machine = honeypot(place);
            world.solution.push(format!(
                "{}: a honeypot. Its banners named Windows, Debian and Ubuntu at once.",
                machine.hostname
            ));
            world.machines.push(machine);
            world.roles.push(Role::default());
            continue;
        }
        let (Some((web, root)), Some(((user, colleague), password))) = (flaws.next(), staff.next())
        else {
            break;
        };
        let host = Host {
            company,
            user,
            colleague,
            password,
        };
        world.roles.push(Role {
            web: Some(web),
            root: Some(root),
        });
        let root_password = passwords[passwords.len() - 1];
        server(
            &mut rng,
            &mut world,
            index,
            (web, root),
            &host,
            root_password,
            place,
        );
    }
    add_core(&mut rng, &mut world, &core_ip, &passphrase);
    plan.install(&mut world, &outer);
    world
}

fn relay(ip: &str) -> Machine {
    let mut disk = base_disk("relay", &[("op", 1000)]);
    disk.install_text(
        "/home/op/readme.txt",
        "op",
        0o644,
        "This relay is yours. Nobody watches it.\n\
         Every step on the target costs time or attention, and often both.\n\
         Look first, then act.\n",
    );
    install_recon_tools(&mut disk);
    Machine {
        hostname: "relay".to_string(),
        ip: ip.to_string(),
        inner_ip: None,
        public_name: None,
        host_key: host_key("relay", ip),
        zone: Zone::Outside,
        fs: disk,
        services: Vec::new(),
        links: vec![1, 2],
        honeypot: false,
    }
}

/// Name, address, second address, zone, links.
type Place = (String, String, String, Zone, Vec<usize>);

pub fn service(port: u16, banner: &str, kind: ServiceKind) -> Service {
    Service {
        port,
        banner: banner.to_string(),
        kind,
    }
}

fn honeypot((hostname, ip, _, zone, links): Place) -> Machine {
    Machine {
        fs: base_disk(&hostname, &[]),
        host_key: host_key(&hostname, &ip),
        hostname,
        ip,
        inner_ip: None,
        public_name: None,
        zone,
        services: vec![
            service(22, "OpenSSH 9.6p1 Ubuntu", ServiceKind::Ssh),
            service(80, "Microsoft-IIS/10.0", ServiceKind::Other("http")),
            service(445, "Samba 4.1.6 (Debian)", ServiceKind::Other("smb")),
            service(3306, "MySQL 5.5 (Windows)", ServiceKind::Other("mysql")),
        ],
        links,
        honeypot: true,
    }
}

/// A machine with one web flaw and one way to root.
fn server(
    rng: &mut GameRng,
    world: &mut World,
    index: usize,
    (web, root): (WebFlaw, RootPath),
    host: &Host,
    root_password: &str,
    (hostname, ip, inner_ip, zone, links): Place,
) {
    let mut disk = base_disk(&hostname, &[(host.user, 1001), (host.colleague, 1002)]);
    let site = sites::build(rng, web, host, &mut disk);
    let user = host.user;
    if site.leaks_hash {
        world.secrets.push(Secret {
            host: index,
            section: Section::Credentials,
            mark: md5_hex(host.password),
            value: md5_hex(host.password),
            note: format!("MD5 hash of {user}'s password"),
            user: Some(user.to_string()),
        });
    }
    world.secrets.push(Secret {
        host: index,
        section: Section::Credentials,
        mark: host.password.to_string(),
        value: host.password.to_string(),
        note: format!("password of {user} on {hostname}"),
        user: Some(user.to_string()),
    });
    world
        .solution
        .push(format!("{hostname}, web: {}", site.solution));

    // Root has no password, except where a backup reveals it.
    let mut root_hash = "*".to_string();
    let way = match root {
        RootPath::Suid => suid_tool(rng, host, &mut disk),
        RootPath::Sudo => sudo_rule(rng, host, &mut disk),
        RootPath::Cron => cron_script(rng, host, &mut disk),
        RootPath::ShadowBackup => {
            root_hash = md5_hex(root_password);
            world.secrets.push(Secret {
                host: index,
                section: Section::Credentials,
                mark: root_hash.clone(),
                value: root_hash.clone(),
                note: format!("MD5 hash of root's password on {hostname}"),
                user: Some("root".to_string()),
            });
            world.secrets.push(Secret {
                host: index,
                section: Section::Credentials,
                mark: root_password.to_string(),
                value: root_password.to_string(),
                note: format!("password of root on {hostname}"),
                user: Some("root".to_string()),
            });
            shadow_backup(rng, host, &mut disk, &root_hash)
        }
    };
    world.solution.push(format!("{hostname}, root: {way}"));
    let shadow = format!(
        "root:{root_hash}:20401:0:99999:7:::\n{user}:{}:20433:0:99999:7:::\n{}:!:20433:0:99999:7:::\n",
        md5_hex(host.password),
        host.colleague
    );
    disk.install_text("/etc/shadow", "root", 0o600, &shadow);

    let mut services = vec![
        service(22, "OpenSSH 9.6p1 Ubuntu", ServiceKind::Ssh),
        service(80, "nginx 1.24.0 (Ubuntu)", ServiceKind::Web(site.app)),
    ];
    if rng.chance(40) {
        services.push(service(
            25,
            "Postfix 3.8.6 (Ubuntu)",
            ServiceKind::Other("smtp"),
        ));
    }
    world.machines.push(Machine {
        host_key: host_key(&hostname, &ip),
        hostname,
        ip,
        inner_ip: Some(inner_ip),
        public_name: None,
        zone,
        fs: disk,
        services,
        links,
        honeypot: false,
    });
}

fn note(disk: &mut FileSystem, host: &Host, text: &str) {
    disk.install_text(
        &format!("/home/{}/notes.txt", host.user),
        host.user,
        0o640,
        &format!("From {}:\n{text}\n", host.colleague),
    );
}

/// A SUID program that calls another one without its full path.
fn suid_tool(rng: &mut GameRng, host: &Host, disk: &mut FileSystem) -> String {
    let (name, command, done, clue) = rng.pick(&[
        (
            "backup-sync",
            "tar -czf /var/backups/site.tgz /srv",
            "archive written to /var/backups/site.tgz",
            "Run backup-sync before you touch the site. It needs root to read everything, so it was set up to run that way for all of us.",
        ),
        (
            "site-restart",
            "systemctl restart nginx",
            "web server restarted",
            "No need to call IT when the site hangs: site-restart works from any account now.",
        ),
        (
            "log-pack",
            "gzip -f /var/log/site.log",
            "log compressed",
            "If the disk fills up, run log-pack. It can shrink the root-owned logs even when you cannot.",
        ),
        (
            "disk-report",
            "df -h /srv",
            "report complete",
            "disk-report gives the same numbers as the admins get. They made it available to every account.",
        ),
    ]);
    let helper = |name: &str, command: &str, done: &str| {
        NodeKind::Binary(Program::Helper(Helper {
            name: name.to_string(),
            command: command.to_string(),
            done: done.to_string(),
        }))
    };
    let path = format!("/usr/local/bin/{name}");
    disk.install(&path, "root", 0o4755, helper(name, command, done));
    if rng.chance(60) {
        // A careful tool next to the careless one: it uses a full path.
        let careful = helper("show-uptime", "/usr/bin/hostname", "up 41 days");
        disk.install("/usr/local/bin/show-uptime", "root", 0o4755, careful);
    }
    note(disk, host, clue);
    let called = command.split(' ').next().unwrap_or(command);
    format!(
        "{path} is SUID and calls {called} without its full path. A fake {called} placed first in PATH runs as root."
    )
}

/// A sudo rule on a program that can do more than it seems.
fn sudo_rule(rng: &mut GameRng, host: &Host, disk: &mut FileSystem) -> String {
    let (program, clue, way) = rng.pick(&[
        (
            "find",
            "You can search the whole disk now. I gave your account the right to run find as root.",
            "sudo find / -name hostname -exec /bin/sh \\; opens a root shell",
        ),
        (
            "cp",
            "You keep asking me to copy files into the system folders. Do it yourself with sudo.",
            "sudo cp can replace /etc/sudoers with a more generous file",
        ),
        (
            "chmod",
            "For the permission problems on the site, you may use sudo chmod. Be careful.",
            "sudo chmod u+s /bin/bash, then bash -p, opens a root shell",
        ),
    ]);
    let sudoers = format!(
        "# Managed by IT\nroot ALL=(ALL) ALL\n{} ALL=(root) NOPASSWD: /usr/bin/{program}\n",
        host.user
    );
    disk.install_text("/etc/sudoers", "root", 0o440, &sudoers);
    note(disk, host, clue);
    format!("{} may run {program} with sudo. {way}.", host.user)
}

/// A script run by root that everyone can change.
fn cron_script(rng: &mut GameRng, host: &Host, disk: &mut FileSystem) -> String {
    let (name, body, clue) = rng.pick(&[
        (
            "rotate-logs.sh",
            "gzip -f /var/log/site.log",
            "The log rotation is automatic now. You can adjust the script when you need to.",
        ),
        (
            "nightly-copy.sh",
            "cp /srv/site/index.html /var/backups/index.html",
            "The copy of the site runs by itself. I left the script open to our team.",
        ),
        (
            "check-disk.sh",
            "df -h /srv",
            "I scheduled a disk check. If the numbers look wrong, fix the script directly.",
        ),
    ]);
    let every = rng.pick(&[5, 10]);
    let path = format!("/opt/scripts/{name}");
    let crontab = format!(
        "# minute hour day month weekday user command\n*/30 * * * * root /usr/bin/df -h\n*/{every} * * * * root {path}\n"
    );
    disk.install_text("/etc/crontab", "root", 0o644, &crontab);
    // Either open to everyone, or to a group the user belongs to.
    let by_group = rng.chance(50);
    let mode = if by_group { 0o775 } else { 0o777 };
    disk.install_text(&path, "root", mode, &format!("#!/bin/sh\n{body}\n"));
    if by_group {
        disk.set_group(&path, "webteam");
        let group = format!("webteam:x:1500:{}\n", host.user);
        disk.install_text("/etc/group", "root", 0o644, &group);
    }
    note(disk, host, clue);
    format!(
        "root runs {path} every {every} minutes, and {} can change it.",
        host.user
    )
}

/// A copy of /etc/shadow that anybody can read.
fn shadow_backup(rng: &mut GameRng, host: &Host, disk: &mut FileSystem, hash: &str) -> String {
    let name = rng.pick(&["shadow.bak", "shadow-2026-10", "etc-shadow.old"]);
    let path = format!("/var/backups/{name}");
    disk.install_text(
        &path,
        "root",
        0o644,
        &format!("root:{hash}:20401:0:99999:7:::\n"),
    );
    note(
        disk,
        host,
        "I copied the account files before the upgrade, in the usual backup folder. Remind me to delete them.",
    );
    format!("{path} is readable by everyone. crack opens root's hash, then su.")
}

/// The final server, its key and its passphrase.
fn add_core(rng: &mut GameRng, world: &mut World, ip: &str, passphrase: &str) {
    let mut random_text = |length: usize| -> String {
        let letters = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
        (0..length).map(|_| char::from(rng.pick(letters))).collect()
    };
    let mark = random_text(44);
    let key = format!(
        "-----BEGIN OPENSSH PRIVATE KEY-----\n{mark}\n{}\n{}\n-----END OPENSSH PRIVATE KEY-----\n",
        md5_hex(passphrase),
        random_text(44)
    );
    let mut disk = base_disk("core-01", &[]);
    disk.install_text(
        "/root/flag.txt",
        "root",
        0o600,
        &format!("{}\n", world.flag),
    );
    disk.install_text(
        "/root/.ssh/authorized_keys",
        "root",
        0o600,
        &format!("ssh-ed25519 {mark} root@core-01\n"),
    );
    let (key_host, passphrase_host) = (world.key_host, world.passphrase_host);
    let key_path = "/root/.ssh/core_key";
    let holder = &mut world.machines[key_host].fs;
    holder.install("/root/.ssh", "root", 0o700, NodeKind::Dir);
    holder.install_text(key_path, "root", 0o600, &key);
    holder.install_text(
        "/root/todo.txt",
        "root",
        0o600,
        &format!("core-01 is at {ip}. It only accepts my key, in {key_path}.\nThe passphrase is not here, on purpose.\n"),
    );
    world.machines[passphrase_host].fs.install_text(
        "/root/reminder.txt",
        "root",
        0o600,
        &format!("Passphrase of the core-01 key, in case I forget it again: {passphrase}\n"),
    );
    let key_name = world.machines[key_host].hostname.clone();
    let passphrase_name = world.machines[passphrase_host].hostname.clone();
    world.key = world.secrets.len();
    world.secrets.push(Secret {
        host: key_host,
        section: Section::Keys,
        mark: mark.clone(),
        value: key_path.to_string(),
        note: format!("key of core-01, stored on {key_name}"),
        user: None,
    });
    world.passphrase = world.secrets.len();
    world.secrets.push(Secret {
        host: passphrase_host,
        section: Section::Keys,
        mark: passphrase.to_string(),
        value: passphrase.to_string(),
        note: "passphrase of the core-01 key".to_string(),
        user: None,
    });
    world.solution.push(format!(
        "core-01: the key was in {key_path} on {key_name}, its passphrase in /root/reminder.txt on {passphrase_name}. ssh -i {key_path} root@{ip} opens the last door."
    ));
    world.roles.push(Role::default());
    world.machines.push(Machine {
        hostname: "core-01".to_string(),
        ip: ip.to_string(),
        inner_ip: None,
        public_name: None,
        host_key: host_key("core-01", ip),
        zone: Zone::Core,
        fs: disk,
        services: vec![service(22, "OpenSSH 9.6p1 Ubuntu", ServiceKind::Ssh)],
        links: Vec::new(),
        honeypot: false,
    });
}
