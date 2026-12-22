//! Help pages, hints, and the advice of the final report.

use crate::config::Noise;
use crate::game::{Access, Game, RELAY};
use crate::shell::Output;

struct Page {
    name: &'static str,
    summary: &'static str,
    details: &'static str,
}

const PAGES: [Page; 22] = [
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
        details: "ssh USER@ADDRESS     asks for the password (Ctrl+C to give up)",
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
        details: "find / -name \"*.conf\"\nfind / -perm -4000     files with the SUID bit: they run as their owner\nfind / -writable       files you can change\n-type f or d, -user NAME\nAdd 2>/dev/null to hide errors.",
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
        details: "rm FILE",
    },
    Page {
        name: "su",
        summary: "become another user",
        details: "su USER     asks for the password of that user",
    },
    Page {
        name: "sudo",
        summary: "run a command as root, if allowed",
        details: "sudo -l     shows what you may run",
    },
    Page {
        name: "ip",
        summary: "show network addresses",
        details: "ip a",
    },
    Page {
        name: "wait",
        summary: "let time pass",
        details: "wait MINUTES     from 1 to 60",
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
            out.print(format!("  {:<9} {}", page.name, page.summary));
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

/// Where the player is stuck, deduced from the state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    FindHost,
    ScanHost,
    ExploreWeb,
    LogIn,
    BecomeRoot,
    ReadFlag,
}

pub fn stage(game: &Game) -> Stage {
    let best = game
        .access
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != RELAY)
        .map(|(_, access)| *access)
        .max()
        .unwrap_or(Access::Unknown);
    match best {
        Access::Unknown => Stage::FindHost,
        Access::Discovered => Stage::ScanHost,
        Access::Scanned if game.found.is_empty() => Stage::ExploreWeb,
        Access::Scanned => Stage::LogIn,
        Access::User => Stage::BecomeRoot,
        Access::Root => Stage::ReadFlag,
    }
}

pub fn hint_text(stage: Stage, level: u8) -> &'static str {
    let [direction, method] = match stage {
        Stage::FindHost => [
            "You have a range of addresses, but no target yet.",
            "nmap accepts a whole range: use the one from the briefing, ending in /24.",
        ],
        Stage::ScanHost => [
            "You know a machine exists. What does it offer to the outside?",
            "Scan its address with nmap. -T1 is slower than -T4, and much quieter.",
        ],
        Stage::ExploreWeb => [
            "The web site opens files by name. Who decides which files are allowed?",
            "Put ../ in the file parameter to leave its folder. The pages of the site say where the settings are kept.",
        ],
        Stage::LogIn => [
            "People reuse passwords. Where else could this one work?",
            "Try the user and password from the notebook with ssh.",
        ],
        Stage::BecomeRoot => [
            "Some programs run as their owner, whoever starts them. One of them was made in-house.",
            "List SUID files with find / -perm -4000 and read them with strings. A command called without its full path is searched in PATH, and PATH is yours to change.",
        ],
        Stage::ReadFlag => [
            "You are root. Nothing is closed to you any more.",
            "Read /root/flag.txt.",
        ],
    };
    if level <= 1 { direction } else { method }
}

/// Said in the final report about an expensive action.
pub fn advice(noise: Noise) -> Option<&'static str> {
    match noise {
        Noise::ScanFast => Some("A slow scan (-T1) is four times quieter."),
        Noise::SweepFast => Some("A slow sweep (-T1) leaves fewer traces."),
        Noise::LoginFailed => Some("Failed logins are watched closely. Check the password first."),
        Noise::WebAttack => Some("Odd characters in a URL stand out in web logs."),
        Noise::WideSearch => Some("Searching a precise folder is free, unlike the whole disk."),
        Noise::ScanSlow
        | Noise::SweepSlow
        | Noise::WebRequest
        | Noise::Login
        | Noise::PrivilegedRun
        | Noise::PrivilegeChange => None,
    }
}
