//! Help pages, hints, and the advice of the final report.

use crate::config::Noise;
use crate::game::{Access, Game, RELAY};
use crate::generate::{RootPath, WebFlaw};
use crate::machine::Zone;
use crate::shell::Output;
use crate::start::StartKind;

struct Page {
    name: &'static str,
    summary: &'static str,
    details: &'static str,
}

const PAGES: [Page; 31] = [
    Page {
        name: "nmap",
        summary: "find machines and open ports",
        details: "nmap 10.0.0.0/24     list the machines of a range\nnmap -T4 ADDRESS     fast scan: quick but noisy\nnmap -T1 ADDRESS     slow scan: discreet but long",
    },
    Page {
        name: "curl",
        summary: "request a web page",
        details: "curl http://ADDRESS/\ncurl \"http://ADDRESS/page?name=value\"     quote the URL\n-i also shows the response headers",
    },
    Page {
        name: "ssh",
        summary: "open a shell on another machine",
        details: "ssh USER@ADDRESS             asks for the password (Ctrl+C to give up)\nssh -i KEYFILE USER@ADDRESS  uses a private key",
    },
    Page {
        name: "crack",
        summary: "try a word list on MD5 hashes",
        details: "crack HASH, or crack FILE\nIt takes time, but nobody hears it.",
    },
    Page {
        name: "dig",
        summary: "question a name server",
        details: "dig @SERVER NAME           the address of a name\ndig @SERVER NAME TYPE      TYPE is A, NS, MX, TXT, SRV, CNAME or ANY\ndig @SERVER ZONE AXFR      asks for a copy of the whole zone\ndig NAME                   asks the public name servers",
    },
    Page {
        name: "ssh-keyscan",
        summary: "show the key and version of ssh servers",
        details: "ssh-keyscan ADDRESS ADDRESS...     greets each server, and does not log in\nTwo machines never have the same key, unless one was copied.",
    },
    Page {
        name: "knock",
        summary: "hit ports in a given order",
        details: "knock HOST PORT PORT PORT     some firewalls open after the right sequence\nThey never tell whether it was right: scan again to know.",
    },
    Page {
        name: "tcpdump",
        summary: "read a network capture",
        details: "tcpdump -r FILE           one line per packet\ntcpdump -A -r FILE        also shows the text inside\ntcpdump -r FILE port 53   keeps some packets: tcp, udp, arp, host ADDRESS, port NUMBER",
    },
    Page {
        name: "exiftool",
        summary: "show the metadata of a file",
        details: "exiftool FILE     for pictures and PDF files",
    },
    Page {
        name: "base64",
        summary: "decode base64 text",
        details: "echo TEXT | base64 -d, or base64 -d FILE",
    },
    Page {
        name: "ls",
        summary: "list a folder",
        details: "ls -la FOLDER     shows hidden files, owners and permissions",
    },
    Page {
        name: "cd",
        summary: "change folder",
        details: "cd FOLDER, cd .., or cd alone to go home",
    },
    Page {
        name: "cat",
        summary: "read a file",
        details: "cat FILE",
    },
    Page {
        name: "id",
        summary: "show who you are",
        details: "id, or id USER",
    },
    Page {
        name: "find",
        summary: "search files",
        details: "find / -name \"*.conf\"\nfind / -perm -4000     files with the SUID bit: they run as their owner\nfind / -writable       files you can change\n-type f or d, -user NAME\n-exec COMMAND {} \\;    runs a command on each result\nAdd 2>/dev/null to hide errors.",
    },
    Page {
        name: "grep",
        summary: "keep the lines that contain a text",
        details: "grep TEXT FILE, grep -r TEXT FOLDER, or COMMAND | grep TEXT\n-i ignores capitals, -v keeps the other lines",
    },
    Page {
        name: "strings",
        summary: "show the text inside a binary",
        details: "strings FILE     often reveals which commands a program runs",
    },
    Page {
        name: "echo",
        summary: "print text or write it to a file",
        details: "echo text > FILE     replaces the file\necho text >> FILE    adds to the file",
    },
    Page {
        name: "chmod",
        summary: "change permissions",
        details: "chmod +x FILE     makes a file executable\nchmod 755 FILE",
    },
    Page {
        name: "export",
        summary: "set a variable",
        details: "export NAME=value\nPATH lists the folders searched for commands, from left to right.\necho $PATH shows it.",
    },
    Page {
        name: "cp",
        summary: "copy a file",
        details: "cp SOURCE DESTINATION",
    },
    Page {
        name: "rm",
        summary: "delete a file",
        details: "rm FILE\nAs root, deleting or emptying /var/log/auth.log hides your visit.",
    },
    Page {
        name: "su",
        summary: "become another user",
        details: "su USER     asks for the password of that user",
    },
    Page {
        name: "sudo",
        summary: "run a command as root, if allowed",
        details: "sudo -l          shows what you may run\nsudo COMMAND     runs it",
    },
    Page {
        name: "ip",
        summary: "show network addresses",
        details: "ip a     a machine with two addresses is a bridge between two networks",
    },
    Page {
        name: "wait",
        summary: "let time pass",
        details: "wait MINUTES     from 1 to 60\nScheduled tasks run while you wait. They are listed in /etc/crontab.",
    },
    Page {
        name: "shell",
        summary: "what the command line understands",
        details: "a; b     runs both\na && b   runs b if a worked\na | b    gives the output of a to b\n$(a)     is replaced by the output of a\n> file, >> file, 2>/dev/null",
    },
    Page {
        name: "hint",
        summary: "get a lead, for some time",
        details: "The first hint gives a direction. Asking again gives a method.",
    },
    Page {
        name: "history",
        summary: "list what you typed",
        details: "The up and down arrows walk through it.",
    },
    Page {
        name: "clear",
        summary: "clear the screen",
        details: "clear, or Ctrl+L",
    },
    Page {
        name: "exit",
        summary: "leave the current shell",
        details: "exit",
    },
];

pub fn print(topic: Option<&str>, out: &mut Output) -> bool {
    let Some(topic) = topic else {
        for page in &PAGES {
            out.print(format!("  {:<11} {}", page.name, page.summary));
        }
        out.notice("Type help NAME for examples. Reading files is free, noise is not.");
        return true;
    };
    match PAGES.iter().find(|page| page.name == topic) {
        Some(page) => {
            out.print(format!("{}: {}", page.name, page.summary));
            out.print(page.details);
            true
        }
        None => {
            out.error(format!("help: no page about '{topic}'"));
            false
        }
    }
}

/// Where the player is stuck, deduced from the state. The number is a machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    FindOutside,
    /// The first half of the start is done, for the starts that have two.
    FinishStart,
    FindInside,
    Scan(usize),
    Web(usize),
    Crack(usize),
    LogIn(usize),
    BecomeRoot(usize),
    FindKey(usize),
    FindPassphrase(usize),
    UseKey,
    ReadFlag,
}

pub fn stage(game: &Game) -> Stage {
    let world = &game.world;
    if game.access[world.core] >= Access::User {
        return Stage::ReadFlag;
    }
    // The machine the player is on comes first.
    let here = game.sessions.last().map_or(RELAY, |process| process.host);
    let on_target = world.machines[here].zone != Zone::Outside;
    if on_target && game.access[here] == Access::User {
        return Stage::BecomeRoot(here);
    }
    let targets = |zone: Zone| -> Vec<usize> {
        (0..world.machines.len())
            .filter(|i| world.machines[*i].zone == zone && !world.machines[*i].honeypot)
            .collect()
    };
    let inside = targets(Zone::Internal);
    if inside.iter().all(|host| game.access[*host] == Access::Root) {
        return match (game.has_found(world.key), game.has_found(world.passphrase)) {
            (false, _) => Stage::FindKey(world.key_host),
            (_, false) => Stage::FindPassphrase(world.passphrase_host),
            _ => Stage::UseKey,
        };
    }
    let outside = targets(Zone::Dmz);
    let has_pivot = outside
        .iter()
        .any(|host| game.access[*host] >= Access::User);
    let (zone, nothing_found) = if has_pivot {
        (inside, Stage::FindInside)
    } else {
        (outside, start_stage(game))
    };
    let next = zone
        .into_iter()
        .filter(|host| game.access[*host] < Access::Root)
        .max_by_key(|host| game.access[*host]);
    match next {
        None => nothing_found,
        Some(host) => match game.access[host] {
            Access::Unknown => nothing_found,
            Access::Discovered => Stage::Scan(host),
            Access::Scanned => {
                let secret = |wanted: &str| {
                    game.found.iter().any(|index| {
                        let secret = &world.secrets[*index];
                        secret.host == host && secret.note.starts_with(wanted)
                    })
                };
                if secret("password") {
                    Stage::LogIn(host)
                } else if secret("MD5") {
                    Stage::Crack(host)
                } else {
                    Stage::Web(host)
                }
            }
            Access::User | Access::Root => Stage::BecomeRoot(host),
        },
    }
}

fn start_stage(game: &Game) -> Stage {
    let start = &game.world.start;
    let half_way = match start.kind {
        StartKind::Knock => game.world.gate.is_none(),
        StartKind::Pivot => start
            .crossing
            .is_some_and(|host| game.access[host] >= Access::User),
        StartKind::Capture | StartKind::Dns | StartKind::File | StartKind::Decoys => false,
    };
    if half_way {
        Stage::FinishStart
    } else {
        Stage::FindOutside
    }
}

pub fn hint_text(game: &Game, stage: Stage, level: u8) -> String {
    let world = &game.world;
    let name = |host: usize| world.machines[host].hostname.clone();
    let (about, [direction, method]) = match stage {
        Stage::FindOutside => (None, world.start.hints.each_ref().map(String::as_str)),
        Stage::FinishStart => (None, world.start.next_hints),
        Stage::FindInside => (
            None,
            [
                "Your new machine has two network cards. The relay only sees one side.",
                "From a shell on that machine, run ip a, then nmap on the second range, ending in /24.",
            ],
        ),
        Stage::Scan(host) => (
            Some(host),
            [
                "It exists. What does it offer to the outside?",
                "Scan its address with nmap. -T1 is slower than -T4, and much quieter.",
            ],
        ),
        Stage::Web(host) => (
            Some(host),
            match world.roles[host].web {
                Some(WebFlaw::FileInclusion) => [
                    "The web site opens files by name. Who decides which files are allowed?",
                    "Put ../ in the file parameter to leave its folder. The pages of the site say where the settings are kept.",
                ],
                Some(WebFlaw::SqlInjection) => [
                    "The web site asks a database. What if your text became part of the question?",
                    "Add a quote to see the query, then UNION SELECT with the same number of columns. information_schema.tables lists the tables.",
                ],
                Some(WebFlaw::CommandInjection) => [
                    "The web site runs a real command with your text at the end of it.",
                    "Add ; and a command of your own, such as ls. Then cat the settings file. Quote the whole URL.",
                ],
                Some(WebFlaw::TemplateInjection) => [
                    "The web site repeats your text. Does it only repeat it?",
                    "Try {{7*7}} in the parameter. If it answers 49, try {{config}}.",
                ],
                None => ["Nothing to gain there.", "Try another machine."],
            },
        ),
        Stage::Crack(host) => (
            Some(host),
            [
                "A hash is a password that was mixed up. Many people choose simple ones.",
                "Run crack with the hash from the notebook.",
            ],
        ),
        Stage::LogIn(host) => (
            Some(host),
            [
                "People reuse passwords. Where else could this one work?",
                "Try the user and password from the notebook with ssh.",
            ],
        ),
        Stage::BecomeRoot(host) => (
            Some(host),
            match world.roles[host].root {
                Some(RootPath::Suid) => [
                    "Some programs run as their owner, whoever starts them. One of them was made in-house.",
                    "List SUID files with find / -perm -4000 and read them with strings. A command called without its full path is searched in PATH, and PATH is yours to change.",
                ],
                Some(RootPath::Sudo) => [
                    "An administrator gave this account a small favour.",
                    "Run sudo -l. The program it names can touch any file as root, or start another program.",
                ],
                Some(RootPath::Cron) => [
                    "Something runs here on a schedule, with more rights than you.",
                    "Read /etc/crontab and look at the permissions of the script. Add a line to it, such as chmod u+s /bin/bash, then wait, then bash -p.",
                ],
                Some(RootPath::ShadowBackup) => [
                    "Backups are often less guarded than what they copy.",
                    "Look in /var/backups, run crack on what you can read, then su.",
                ],
                None => ["Look around.", "Read what is in your home folder."],
            },
        ),
        Stage::FindKey(host) => (
            Some(host),
            [
                "The last server only accepts a key. Its owner works here.",
                "As root, look in /root, hidden folders included: ls -la.",
            ],
        ),
        Stage::FindPassphrase(host) => (
            Some(host),
            [
                "A key is protected by a passphrase, and somebody wrote it down.",
                "As root, read the files in /root.",
            ],
        ),
        Stage::UseKey => (
            Some(world.core),
            [
                "You hold a key and its passphrase. They open one last door.",
                "From the machine that holds the key: ssh -i KEYFILE root@ADDRESS. The note next to the key gives the address.",
            ],
        ),
        Stage::ReadFlag => (
            None,
            ["You are at the end of the road.", "Read /root/flag.txt."],
        ),
    };
    let text = if level <= 1 { direction } else { method };
    match about {
        Some(host) => format!("{}: {text}", name(host)),
        None => text.to_string(),
    }
}

/// Said in the final report about an expensive action.
pub fn advice(noise: Noise) -> Option<&'static str> {
    match noise {
        Noise::ScanFast => Some("A slow scan (-T1) is much quieter."),
        Noise::SweepFast => Some("A slow sweep (-T1) leaves fewer traces."),
        Noise::LoginFailed => Some("Failed logins are watched closely. Check the password first."),
        Noise::WebAttack => Some("Odd characters in a URL stand out in web logs."),
        Noise::WideSearch => Some("Searching a precise folder is free, unlike the whole disk."),
        Noise::Honeypot => {
            Some("That machine was a trap: its banners named two different systems.")
        }
        Noise::Crack
        | Noise::ScanSlow
        | Noise::SweepSlow
        | Noise::WebRequest
        | Noise::Login
        | Noise::PrivilegedRun
        | Noise::PrivilegeChange
        | Noise::NameQuery
        | Noise::KeyScan
        | Noise::Knock => None,
    }
}
