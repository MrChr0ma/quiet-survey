//! The web sites of the machines, one kind per web flaw.

use crate::fs::FileSystem;
use crate::generate::{Host, WebFlaw};
use crate::machine::md5_hex;
use crate::rng::GameRng;
use crate::sql::Table;
use crate::web::{Handler, Route, WebApp};

const ROOT: &str = "/srv/site";

pub struct Site {
    pub app: WebApp,
    /// What there was to find, for the final report.
    pub solution: String,
    /// The page leaks the hash of the password instead of the password.
    pub leaks_hash: bool,
}

const CONFIGS: [&str; 5] = [
    "config/app.env",
    "settings.ini",
    "config/database.conf",
    "private/deploy.env",
    "etc/site.conf",
];

pub fn build(rng: &mut GameRng, flaw: WebFlaw, host: &Host, disk: &mut FileSystem) -> Site {
    let config = rng.pick(&CONFIGS);
    let mut settings = format!("COMPANY={}\nMODE=production\n", host.company);
    // The site with a database keeps its accounts there.
    if flaw != WebFlaw::SqlInjection {
        settings += &format!("DEPLOY_USER={}\nDEPLOY_PASS={}\n", host.user, host.password);
    }
    disk.install_text(&format!("{ROOT}/{config}"), "www-data", 0o640, &settings);
    let mut site = match flaw {
        WebFlaw::FileInclusion => file_inclusion(rng, host, disk, config),
        WebFlaw::SqlInjection => sql_injection(rng, host, disk),
        WebFlaw::CommandInjection => command_injection(rng, host, disk, config),
        WebFlaw::TemplateInjection => template_injection(rng, host, disk, config),
    };
    site.app.routes.insert(
        0,
        Route {
            path: "/".to_string(),
            handler: Handler::Static {
                file: format!("{ROOT}/index.html"),
            },
        },
    );
    site
}

fn app(path: &str, handler: Handler, tables: Vec<Table>) -> WebApp {
    WebApp {
        run_as: "www-data".to_string(),
        server: "nginx/1.24.0 (Ubuntu)".to_string(),
        routes: vec![Route {
            path: path.to_string(),
            handler,
        }],
        root: ROOT.to_string(),
        tables,
    }
}

fn index(disk: &mut FileSystem, host: &Host, title: &str, links: &[String]) {
    let links: String = links
        .iter()
        .map(|link| format!("  <a href=\"{link}\">{link}</a>\n"))
        .collect();
    let text = format!(
        "<h1>{}</h1>\n<p>{title}</p>\n<nav>\n{links}</nav>\n",
        host.company
    );
    disk.install_text(&format!("{ROOT}/index.html"), "root", 0o644, &text);
}

fn file_inclusion(rng: &mut GameRng, host: &Host, disk: &mut FileSystem, config: &str) -> Site {
    let (path, param, folder) = rng.pick(&[
        ("/docs", "page", "docs"),
        ("/view", "file", "public/files"),
        ("/help", "topic", "content/help"),
        ("/notice", "name", "notices"),
    ]);
    let link = |page: &str| format!("{path}?{param}={page}");
    index(
        disk,
        host,
        "Customer portal. Please read before you call us:",
        &[
            link("opening-hours.txt"),
            link("contact.txt"),
            link("changes.txt"),
        ],
    );
    let full = format!("{ROOT}/{folder}");
    let mut page = |name: &str, text: String| {
        disk.install_text(&format!("{full}/{name}"), "root", 0o644, &text);
    };
    page(
        "opening-hours.txt",
        "Front desk: Monday to Friday, 08:00 to 17:30.\nThe portal stays open at night, the people do not.\n".to_string(),
    );
    page(
        "contact.txt",
        format!(
            "Portal questions: {}\nInvoices: {}\n",
            host.user, host.colleague
        ),
    );
    page(
        "changes.txt",
        format!(
            "Release 4.2\n- New colours on the front page.\n- Passwords are no longer written in the pages. They moved to {config}, at the top of the site folder.\n"
        ),
    );
    let up = "../".repeat(folder.split('/').count());
    Site {
        app: app(
            path,
            Handler::FileParam {
                param: param.to_string(),
                folder: full,
            },
            Vec::new(),
        ),
        solution: format!(
            "{path} opens any file the web server can read. {path}?{param}={up}{config} gives the password of {}.",
            host.user
        ),
        leaks_hash: false,
    }
}

fn sql_injection(rng: &mut GameRng, host: &Host, disk: &mut FileSystem) -> Site {
    let (path, param, table) = rng.pick(&[
        ("/item", "id", "items"),
        ("/shipment", "ref", "shipments"),
        ("/invoice", "number", "invoices"),
    ]);
    let (accounts, login, digest) = rng.pick(&[
        ("staff", "login", "password_md5"),
        ("operators", "name", "secret"),
        ("accounts", "username", "hash"),
    ]);
    let wide = rng.chance(50);
    let quoted = rng.chance(50);
    let columns = if wide {
        "label, status, updated"
    } else {
        "label, status"
    };
    let quote = if quoted { "'" } else { "" };
    index(
        disk,
        host,
        "Internal tracking. Staff accounts share the same database, please be careful.",
        &[format!("{path}?{param}=1"), format!("{path}?{param}=2")],
    );
    let texts = |items: &[&str]| items.iter().map(ToString::to_string).collect::<Vec<_>>();
    let tables = vec![
        Table {
            name: table.to_string(),
            columns: texts(&["id", "label", "status", "updated"]),
            rows: vec![
                texts(&["1", "Pallet of paper rolls", "delivered", "2026-11-12"]),
                texts(&["2", "Spare pump", "waiting", "2026-11-13"]),
                texts(&["3", "Office chairs", "lost", "2026-11-13"]),
            ],
        },
        Table {
            name: accounts.to_string(),
            columns: texts(&[login, digest]),
            rows: vec![texts(&[host.user, &md5_hex(host.password)])],
        },
    ];
    // Closes the quote that the site adds after the value.
    let end = if quoted { " WHERE '1'='1" } else { "" };
    let filler = if wide { ", 3" } else { "" };
    Site {
        app: app(
            path,
            Handler::Query {
                param: param.to_string(),
                before: format!("SELECT {columns} FROM {table} WHERE id = {quote}"),
                after: quote.to_string(),
            },
            tables,
        ),
        solution: format!(
            "{path} pastes {param} into its SQL query. 0{quote} UNION SELECT {login}, {digest}{filler} FROM {accounts}{end} gives the MD5 hash of {}, which crack opens.",
            host.user
        ),
        leaks_hash: true,
    }
}

fn command_injection(rng: &mut GameRng, host: &Host, disk: &mut FileSystem, config: &str) -> Site {
    let (path, param) = rng.pick(&[
        ("/ping", "host"),
        ("/status", "server"),
        ("/check", "address"),
    ]);
    index(
        disk,
        host,
        "Is a server down? Check it yourself, no need to open a ticket.",
        &[format!("{path}?{param}=127.0.0.1")],
    );
    Site {
        app: app(
            path,
            Handler::Command {
                param: param.to_string(),
                before: "ping -c 1 ".to_string(),
            },
            Vec::new(),
        ),
        solution: format!(
            "{path} hands {param} to a shell. {path}?{param}=x;cat {config} gives the password of {}.",
            host.user
        ),
        leaks_hash: false,
    }
}

fn template_injection(rng: &mut GameRng, host: &Host, disk: &mut FileSystem, config: &str) -> Site {
    let (path, param, before) = rng.pick(&[
        ("/welcome", "name", "Good evening, "),
        ("/badge", "visitor", "Visitor badge for "),
        ("/preview", "title", "Preview of your notice: "),
    ]);
    index(
        disk,
        host,
        "Reception desk. Pages are rendered with Jinja2.",
        &[format!("{path}?{param}=Alex")],
    );
    Site {
        app: app(
            path,
            Handler::Template {
                param: param.to_string(),
                before: before.to_string(),
                settings: format!("{ROOT}/{config}"),
            },
            Vec::new(),
        ),
        solution: format!(
            "{path} evaluates {param} as a template. {path}?{param}={{{{config}}}} shows the settings, with the password of {}.",
            host.user
        ),
        leaks_hash: false,
    }
}
