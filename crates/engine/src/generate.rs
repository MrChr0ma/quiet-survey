//! Builds a world from a seed.

use crate::fs::{FileSystem, NodeKind};
use crate::machine::{Machine, Service, ServiceKind, Zone, md5_hex};
use crate::program::{Helper, Program};
use crate::rng::{GameRng, Seed};
use crate::web::{Handler, Route, WebApp};

const PASSWORDS: &str = include_str!("../data/passwords.txt");

const COMPANIES: [(&str, &str); 6] = [
    ("Meridian Freight", "freight"),
    ("Halden Paper Mills", "paper"),
    ("Orrin & Vale Insurance", "claims"),
    ("Castellan Rail", "rail"),
    ("Brightwater Utilities", "water"),
    ("Tamsin Foods", "orders"),
];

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

/// A password the player can find.
#[derive(Debug, Clone)]
pub struct Secret {
    pub user: String,
    pub value: String,
}

pub struct World {
    pub company: String,
    pub machines: Vec<Machine>,
    pub secrets: Vec<Secret>,
    pub flag: String,
    pub briefing: Vec<String>,
    /// What there was to find, for the final report.
    pub solution: Vec<String>,
}

/// The ways a site can name its document page.
struct WebStyle {
    path: &'static str,
    param: &'static str,
    folder: &'static str,
    config: &'static str,
}

const WEB_STYLES: [WebStyle; 4] = [
    WebStyle {
        path: "/docs",
        param: "page",
        folder: "docs",
        config: "config/app.env",
    },
    WebStyle {
        path: "/view",
        param: "file",
        folder: "public/files",
        config: "settings.ini",
    },
    WebStyle {
        path: "/help",
        param: "topic",
        folder: "content/help",
        config: "config/database.conf",
    },
    WebStyle {
        path: "/notice",
        param: "name",
        folder: "notices",
        config: "private/deploy.env",
    },
];

/// In-house SUID tools. `command` starts with a bare name.
struct HelperStyle {
    name: &'static str,
    command: &'static str,
    done: &'static str,
    clue: &'static str,
}

const HELPERS: [HelperStyle; 4] = [
    HelperStyle {
        name: "backup-sync",
        command: "tar -czf /var/backups/site.tgz /srv",
        done: "archive written to /var/backups/site.tgz",
        clue: "Run backup-sync before you touch the site. It needs root to read everything, so it was set up to run that way for all of us.",
    },
    HelperStyle {
        name: "site-restart",
        command: "systemctl restart nginx",
        done: "web server restarted",
        clue: "No need to call IT when the site hangs: site-restart works from any account now.",
    },
    HelperStyle {
        name: "log-pack",
        command: "gzip -f /var/log/site.log",
        done: "log compressed",
        clue: "If the disk fills up, run log-pack. It can shrink the root-owned logs even when you cannot.",
    },
    HelperStyle {
        name: "disk-report",
        command: "df -h /srv",
        done: "report complete",
        clue: "disk-report gives the same numbers as the admins get. They made it available to every account.",
    },
];

pub fn world(seed: Seed) -> World {
    let mut rng = GameRng::new(seed);
    let (company, short) = rng.pick(&COMPANIES);
    let network = format!("10.{}.{}", rng.between(10, 60), rng.between(0, 9));

    let mut people = PEOPLE.to_vec();
    rng.shuffle(&mut people);
    let mut passwords: Vec<&str> = PASSWORDS.lines().filter(|l| !l.is_empty()).collect();
    rng.shuffle(&mut passwords);
    let flag = format!(
        "FLAG{{{short}-{:04x}{:04x}}}",
        rng.below(0x1_0000),
        rng.below(0x1_0000)
    );

    let site = SiteBrief {
        company,
        user: people[0],
        colleague: people[1],
        password: passwords[0],
        root_password: passwords[1],
        ip: format!("{network}.{}", rng.between(11, 90)),
        flag: &flag,
    };
    let (portal, solution) = portal(&mut rng, &site);
    let relay = relay(&format!("{network}.{}", rng.between(200, 250)));

    World {
        company: company.to_string(),
        secrets: vec![Secret {
            user: site.user.to_string(),
            value: site.password.to_string(),
        }],
        briefing: vec![
            format!("Target: {company}. Their public servers sit in {network}.0/24."),
            "Goal: read /root/flag.txt before the day team arrives, without waking the SOC."
                .to_string(),
            "Type help to see your commands, or hint if you are stuck.".to_string(),
        ],
        machines: vec![relay, portal],
        solution,
        flag,
    }
}

struct SiteBrief<'a> {
    company: &'a str,
    user: &'a str,
    colleague: &'a str,
    password: &'a str,
    root_password: &'a str,
    ip: String,
    flag: &'a str,
}

/// Files that every machine has.
fn base_disk(hostname: &str, people: &[(&str, u32)]) -> FileSystem {
    let mut disk = FileSystem::default();
    disk.install("/", "root", 0o755, NodeKind::Dir);
    for dir in [
        "/etc",
        "/home",
        "/opt",
        "/usr/local/bin",
        "/var/log",
        "/var/backups",
    ] {
        disk.install(dir, "root", 0o755, NodeKind::Dir);
    }
    disk.install("/root", "root", 0o700, NodeKind::Dir);
    disk.install("/tmp", "root", 0o1777, NodeKind::Dir);
    disk.install("/bin", "root", 0o777, NodeKind::Link("usr/bin".to_string()));
    disk.install_text("/etc/hostname", "root", 0o644, &format!("{hostname}\n"));

    let mut passwd = "root:x:0:0:root:/root:/bin/bash\n\
        daemon:x:1:1:daemon:/usr/sbin:/usr/sbin/nologin\n\
        www-data:x:33:33:www-data:/var/www:/usr/sbin/nologin\n"
        .to_string();
    for (name, uid) in people {
        passwd += &format!("{name}:x:{uid}:{uid}::/home/{name}:/bin/bash\n");
        disk.install(&format!("/home/{name}"), name, 0o750, NodeKind::Dir);
    }
    disk.install_text("/etc/passwd", "root", 0o644, &passwd);

    let programs = [
        ("ls", Program::Ls),
        ("cat", Program::Cat),
        ("id", Program::Id),
        ("whoami", Program::Whoami),
        ("hostname", Program::Hostname),
        ("find", Program::Find),
        ("strings", Program::Strings),
        ("chmod", Program::Chmod),
        ("cp", Program::Cp),
        ("rm", Program::Rm),
        ("mkdir", Program::Mkdir),
        ("sh", Program::Shell),
        ("bash", Program::Shell),
        ("curl", Program::Curl),
        ("ssh", Program::Ssh),
        ("ip", Program::Ip),
        ("tar", Program::Inert),
        ("gzip", Program::Inert),
        ("df", Program::Inert),
        ("systemctl", Program::Inert),
    ];
    for (name, program) in programs {
        disk.install(
            &format!("/usr/bin/{name}"),
            "root",
            0o755,
            NodeKind::Binary(program),
        );
    }
    for (name, program) in [
        ("su", Program::Su),
        ("sudo", Program::Sudo),
        ("passwd", Program::Inert),
    ] {
        disk.install(
            &format!("/usr/bin/{name}"),
            "root",
            0o4755,
            NodeKind::Binary(program),
        );
    }
    disk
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
    Machine {
        hostname: "relay".to_string(),
        ip: ip.to_string(),
        zone: Zone::Outside,
        fs: disk,
        services: Vec::new(),
        links: vec![1],
    }
}

/// A web server with a file inclusion, and a SUID tool that trusts PATH.
fn portal(rng: &mut GameRng, site: &SiteBrief) -> (Machine, Vec<String>) {
    let hostname = "portal-01";
    let style = &WEB_STYLES[rng.below(WEB_STYLES.len())];
    let helper = &HELPERS[rng.below(HELPERS.len())];
    let SiteBrief {
        company,
        user,
        colleague,
        ..
    } = *site;

    let mut disk = base_disk(hostname, &[(user, 1001), (colleague, 1002)]);
    disk.install_text(
        "/etc/shadow",
        "root",
        0o600,
        &format!(
            "root:{}:20401:0:99999:7:::\n{user}:{}:20433:0:99999:7:::\n{colleague}:!:20433:0:99999:7:::\n",
            md5_hex(site.root_password),
            md5_hex(site.password)
        ),
    );
    disk.install_text("/root/flag.txt", "root", 0o600, &format!("{}\n", site.flag));

    // The site: public pages, and settings that should have stayed private.
    let root = "/srv/site";
    let folder = format!("{root}/{}", style.folder);
    let link = |page: &str| {
        format!(
            "  <a href=\"{}?{}={page}\">{page}</a>\n",
            style.path, style.param
        )
    };
    disk.install_text(
        &format!("{root}/index.html"),
        "root",
        0o644,
        &format!(
            "<h1>{company}</h1>\n<p>Customer portal. Please read before you call us:</p>\n<nav>\n{}{}{}</nav>\n",
            link("opening-hours.txt"),
            link("contact.txt"),
            link("changes.txt")
        ),
    );
    disk.install_text(
        &format!("{folder}/opening-hours.txt"),
        "root",
        0o644,
        "Front desk: Monday to Friday, 08:00 to 17:30.\nThe portal stays open at night, the people do not.\n",
    );
    disk.install_text(
        &format!("{folder}/contact.txt"),
        "root",
        0o644,
        &format!("Portal questions: {user}\nInvoices: {colleague}\n"),
    );
    disk.install_text(
        &format!("{folder}/changes.txt"),
        "root",
        0o644,
        &format!(
            "Release 4.2\n- New colours on the front page.\n- Passwords are no longer written in the pages. They moved to {}, at the top of the site folder.\n",
            style.config
        ),
    );
    disk.install_text(
        &format!("{root}/{}", style.config),
        "www-data",
        0o640,
        &format!(
            "# {company} portal\nMODE=production\nDEPLOY_USER={user}\nDEPLOY_PASS={}\n",
            site.password
        ),
    );

    // In-house tools: one careful, one careless.
    let careful = Program::Helper(Helper {
        name: "show-uptime".to_string(),
        command: "/usr/bin/hostname".to_string(),
        done: "up 41 days".to_string(),
    });
    let careless = Program::Helper(Helper {
        name: helper.name.to_string(),
        command: helper.command.to_string(),
        done: helper.done.to_string(),
    });
    let helper_path = format!("/usr/local/bin/{}", helper.name);
    disk.install(&helper_path, "root", 0o4755, NodeKind::Binary(careless));
    if rng.chance(60) {
        disk.install(
            "/usr/local/bin/show-uptime",
            "root",
            0o4755,
            NodeKind::Binary(careful),
        );
    }
    disk.install_text(
        &format!("/home/{user}/notes.txt"),
        user,
        0o640,
        &format!("From {colleague}:\n{}\n", helper.clue),
    );
    disk.install_text(
        "/var/log/site.log",
        "root",
        0o644,
        "02:10:44 GET / 200\n02:31:07 GET / 200\n02:58:19 GET /favicon.ico 404\n",
    );

    let app = WebApp {
        run_as: "www-data".to_string(),
        server: "nginx/1.24.0".to_string(),
        routes: vec![
            Route {
                path: "/".to_string(),
                handler: Handler::Static {
                    file: format!("{root}/index.html"),
                },
            },
            Route {
                path: style.path.to_string(),
                handler: Handler::FileParam {
                    param: style.param.to_string(),
                    folder,
                },
            },
        ],
    };
    let up = "../".repeat(style.folder.split('/').count());
    let called = helper.command.split(' ').next().unwrap_or_default();
    let solution = vec![
        format!(
            "{hostname}, web: {} opens any file the web server can read. {}?{}={up}{} gives the password of {user}.",
            style.path, style.path, style.param, style.config
        ),
        format!("{hostname}, ssh: {user} uses that same password to log in."),
        format!(
            "{hostname}, root: {helper_path} is SUID and calls {called} without its full path. A fake {called} placed first in PATH runs as root."
        ),
    ];
    let machine = Machine {
        hostname: hostname.to_string(),
        ip: site.ip.clone(),
        zone: Zone::Dmz,
        fs: disk,
        services: vec![
            Service {
                port: 22,
                banner: "OpenSSH 9.6p1".to_string(),
                kind: ServiceKind::Ssh,
            },
            Service {
                port: 80,
                banner: "nginx 1.24.0".to_string(),
                kind: ServiceKind::Web(app),
            },
        ],
        links: Vec::new(),
    };
    (machine, solution)
}
