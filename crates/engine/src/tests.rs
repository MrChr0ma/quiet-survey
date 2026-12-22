//! Tests of the rules. Some start directly on a machine, to stay short: the
//! solver crate plays whole runs from the outside.

use crate::game::{Access, Alert, Game, LineKind, Outcome, Section, Turn};
use crate::generate::{Role, RootPath, WebFlaw};
use crate::help::{self, Stage};
use crate::modules::Module;
use crate::rng::Seed;

fn text(turn: &Turn) -> String {
    turn.lines
        .iter()
        .map(|line| line.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

fn say(game: &mut Game, line: &str) -> String {
    text(&game.submit(line))
}

/// A game where some machine has the wanted flaws, and its number.
fn find_machine(wanted: impl Fn(&Role) -> bool, first_seed: u32) -> (Game, usize) {
    (first_seed..first_seed + 1000)
        .find_map(|seed| {
            let game = Game::new(Seed(seed));
            let host = game
                .world
                .roles
                .iter()
                .position(|role| role.web.is_some() && wanted(role))?;
            Some((game, host))
        })
        .expect("a seed with this flaw")
}

/// Opens a session as the user of that machine.
fn on_machine(wanted: impl Fn(&Role) -> bool) -> (Game, usize) {
    let (mut game, host) = find_machine(wanted, 0);
    enter(&mut game, host);
    (game, host)
}

fn enter(game: &mut Game, host: usize) {
    let home = game.machine(host).system_file("/etc/passwd");
    let user = home
        .lines()
        .find(|line| line.contains(":1001:"))
        .and_then(|line| line.split(':').next())
        .expect("a user")
        .to_string();
    game.log_in(host, &user);
    game.submit("");
}

fn user(game: &Game) -> String {
    game.sessions.last().expect("a session").user.clone()
}

#[test]
fn every_way_to_root_accepts_several_solutions() {
    // (flaw, a program that must be allowed by sudo, commands)
    let solutions: [(RootPath, &str, &[&str]); 9] = [
        (
            RootPath::Sudo,
            "find",
            &["sudo find /etc/hostname -exec /bin/sh \\;"],
        ),
        (
            RootPath::Sudo,
            "find",
            &[
                "sudo find /etc/hostname -exec chmod u+s /bin/bash \\;",
                "bash -p",
            ],
        ),
        (
            RootPath::Sudo,
            "cp",
            &[
                "echo \"$(whoami) ALL=(ALL) ALL\" > /tmp/s",
                "sudo cp /tmp/s /etc/sudoers",
                "sudo su",
            ],
        ),
        (
            RootPath::Sudo,
            "cp",
            &[
                "cp /etc/passwd /tmp/p; echo 'root::1::::::' > /tmp/s",
                "sudo cp /tmp/s /etc/shadow",
                "su",
                "anything",
            ],
        ),
        (
            RootPath::Sudo,
            "chmod",
            &[
                "sudo chmod 666 /etc/sudoers",
                "echo \"$(whoami) ALL=(ALL) ALL\" >> /etc/sudoers",
                "sudo -i",
            ],
        ),
        (
            RootPath::Sudo,
            "chmod",
            &[
                "sudo chmod 4755 /usr/bin/find",
                "find /etc/hostname -exec sh -p \\;",
            ],
        ),
        (
            RootPath::Cron,
            "",
            &[
                "echo 'chmod u+s /bin/bash' >> $(ls -d /opt/scripts/*.sh 2>/dev/null || find /opt -name '*.sh')",
                "wait 10",
                "bash -p",
            ],
        ),
        (
            RootPath::Cron,
            "",
            &[
                "echo 'cp /bin/sh /tmp/r; chmod 4755 /tmp/r' > $(find /opt -name '*.sh')",
                "wait 5; wait 5",
                "/tmp/r -p",
            ],
        ),
        (
            RootPath::Suid,
            "",
            &[
                "cd /tmp",
                "echo 'sh -p' > tar; cp tar df; cp tar gzip; cp tar systemctl",
                "chmod +x tar df gzip systemctl; PATH=/tmp:$PATH",
                "$(find /usr/local -perm -4000 | grep -v uptime)",
            ],
        ),
    ];
    for (flaw, program, lines) in solutions {
        let mut start = 0;
        let mut game = loop {
            let (mut game, host) = find_machine(|role| role.root == Some(flaw), start);
            enter(&mut game, host);
            if say(&mut game, "sudo -l").contains(program) {
                break game;
            }
            start = game.seed().0 + 1;
        };
        let mut screen = String::new();
        for line in lines {
            screen += &format!("> {line}\n{}\n", say(&mut game, line));
        }
        assert_eq!(user(&game), "root", "{flaw:?}\n{screen}");
    }
}

#[test]
fn scheduled_tasks_run_while_waiting() {
    let (mut game, _) = on_machine(|role| role.root == Some(RootPath::Cron));
    let script = say(&mut game, "find /opt -name '*.sh'");
    // Waiting inside the script itself must not loop.
    say(
        &mut game,
        &format!("echo 'chmod u+s /bin/bash; wait 60' >> {script}; wait 10; bash -p"),
    );
    assert_eq!(user(&game), "root");
}

#[test]
fn a_shadow_backup_gives_the_root_password() {
    let (mut game, _) = on_machine(|role| role.root == Some(RootPath::ShadowBackup));
    let cracked = say(&mut game, "crack $(find /var/backups -name '*shadow*')");
    let password = cracked
        .split_whitespace()
        .nth(1)
        .expect("cracked")
        .to_string();
    say(&mut game, "su -");
    say(&mut game, &password);
    assert_eq!(user(&game), "root");
    assert!(game.journal().iter().any(|entry| entry.value == password));
}

#[test]
fn rights_are_not_given_for_free() {
    for flaw in [
        RootPath::Suid,
        RootPath::Sudo,
        RootPath::Cron,
        RootPath::ShadowBackup,
    ] {
        let (mut game, host) = on_machine(|role| role.root == Some(flaw));
        for line in [
            "cat /etc/shadow",
            "cat /etc/sudoers",
            "cat /root/reminder.txt",
            "echo x >> /etc/crontab",
            "echo x > /etc/sudoers",
            "sudo sh",
            "sudo cat /etc/shadow",
            "rm /var/log/auth.log",
            "echo > /var/log/auth.log",
            "bash -p",
            "chmod u+s /bin/bash",
            "wait 30",
        ] {
            say(&mut game, line);
        }
        assert_ne!(user(&game), "root");
        assert_eq!(game.nodes()[host].access, Access::User, "{flaw:?}");
        assert!(!game.erased[host]);
    }
}

#[test]
fn web_flaws_answer_to_several_payloads() {
    let payloads: [(WebFlaw, &[&str]); 3] = [
        (
            WebFlaw::CommandInjection,
            &[
                "x;grep -r DEPLOY .",
                "x|cat $(find . -type f)",
                "$(grep -r PASS .)",
                "x%26%26cat%20config/* || find . -exec cat {} \\;",
                "`grep -r PASS /srv`",
            ],
        ),
        (
            WebFlaw::TemplateInjection,
            &[
                "{{config}}",
                "{{config.DEPLOY_PASS}}",
                "{{ config['DEPLOY_PASS'] }}",
                "{{lipsum.__globals__.os.popen('grep -r PASS /srv').read()}}",
            ],
        ),
        (WebFlaw::SqlInjection, &["1' OR '1'='1", "1 OR 1=1"]),
    ];
    for (flaw, list) in payloads {
        let (mut game, host) = find_machine(|role| role.web == Some(flaw), 0);
        game.access[host] = Access::Scanned;
        // Asks from the machine itself: the path there is not the subject.
        game.open_session(host, "www-data");
        let page = say(&mut game, "curl http://localhost/");
        let link = page.split("href=\"").nth(1).expect("a link");
        let link = link.split_once('=').expect("a parameter").0;
        let mut worked = 0;
        for payload in list {
            let payload = payload
                .replace('$', "\\$")
                .replace('`', "\\`")
                .replace("\\;", "\\\\;");
            let screen = say(
                &mut game,
                &format!("curl \"http://localhost{link}={payload}\""),
            );
            let leaked = game
                .journal()
                .iter()
                .any(|e| e.section == Section::Credentials);
            let all_rows = screen.matches("<li>").count() == 3;
            assert!(!screen.contains("curl:"), "{screen}");
            worked += usize::from(leaked || all_rows);
        }
        assert!(worked > 0, "{flaw:?}");
        if flaw != WebFlaw::SqlInjection {
            assert_eq!(worked, list.len(), "{flaw:?}");
        }
    }
}

#[test]
fn the_inside_is_only_reachable_through_a_pivot() {
    let (mut game, _) = find_machine(|_| true, 0);
    let inside = game.machine(3).ip.clone();
    let line = format!("nmap {inside}");
    assert!(!say(&mut game, &line).contains("open"));
    enter(&mut game, 1);
    assert!(say(&mut game, &line).contains("open"));
    say(&mut game, "exit");
    assert!(!say(&mut game, &line).contains("open"));
    game.modules.push(Module::OpenTunnel);
    assert!(say(&mut game, &line).contains("open"));
}

#[test]
fn the_last_door_wants_the_key_and_its_passphrase() {
    let (mut game, _) = find_machine(|_| true, 0);
    let (host, core) = (game.world.key_host, game.world.core);
    let ip = game.machine(core).ip.clone();
    let passphrase = game.world.secrets[game.world.passphrase].value.clone();
    game.log_in(host, "root");
    assert!(say(&mut game, &format!("ssh root@{ip}")).contains("denied"));
    say(
        &mut game,
        "cp /root/.ssh/core_key /tmp/key; chmod 644 /tmp/key",
    );
    assert!(say(&mut game, &format!("ssh -i /tmp/key root@{ip}")).contains("refused"));
    let line = format!("ssh -i /root/.ssh/core_key root@{ip}");
    say(&mut game, &line);
    assert!(say(&mut game, "wrong").contains("Bad passphrase"));
    if game.prompt().secret {
        game.interrupt();
    }
    say(&mut game, &line);
    say(&mut game, &passphrase);
    say(&mut game, "cat flag.txt");
    assert_eq!(game.outcome(), Outcome::Won);
}

#[test]
fn repeating_a_technique_costs_more() {
    let mut game = Game::new(Seed(1));
    let first = game.submit("nmap 10.0.0.1").detection;
    let second = game.submit("nmap 10.0.0.1").detection;
    let third = game.submit("nmap 10.0.0.1").detection;
    assert!(first < second && second < third);
}

#[test]
fn the_soc_reacts() {
    let (mut game, _) = on_machine(|_| true);
    game.shift_detection(45.0);
    assert!(say(&mut game, "id").contains("ticket"));
    assert_eq!(game.alert(), Alert::Alert);
    game.shift_detection(30.0);
    assert!(say(&mut game, "id").contains("hunting"));
    assert_eq!(game.prompt().text.split('@').next(), Some("op"));
    // Time alone is now dangerous, and the message is not repeated.
    let turn = game.submit("wait 20");
    assert!(turn.detection > 0.0);
    assert!(!text(&turn).contains("hunting"));
}

#[test]
fn erasing_logs_works_once_per_machine() {
    for line in [
        "rm /var/log/auth.log",
        "echo > /var/log/auth.log",
        "> /var/log/auth.log",
    ] {
        let (mut game, host) = find_machine(|_| true, 0);
        game.log_in(host, "root");
        game.shift_detection(30.0);
        let before = game.detection();
        say(&mut game, line);
        assert!(game.detection() < before, "{line}");
        let after = game.detection();
        say(&mut game, line);
        assert_eq!(game.detection(), after, "{line}");
    }
}

#[test]
fn a_rooted_machine_offers_three_modules() {
    let (mut game, host) = find_machine(|_| true, 0);
    game.log_in(host, "root");
    game.submit("id");
    let offer = game.module_offer().to_vec();
    assert_eq!(offer.len(), 3);
    game.choose_module(Some(offer[1]));
    assert_eq!(game.modules(), &offer[1..2]);
    assert!(game.module_offer().is_empty());
    game.submit("id");
    assert!(game.module_offer().is_empty());
}

#[test]
fn each_module_changes_the_rules() {
    let with = |module: Module, lines: &[&str]| {
        let run = |modules: Vec<Module>| {
            let (mut game, host) = find_machine(|_| true, 0);
            game.modules = modules;
            game.shift_detection(20.0);
            game.log_in(host, "root");
            let screens: Vec<String> = lines.iter().map(|line| say(&mut game, line)).collect();
            (game.detection(), game.minutes_left(), screens.join("\n"))
        };
        (run(Vec::new()), run(vec![module]))
    };
    let (without, ghost) = with(Module::GhostScan, &["nmap 10.0.0.1"]);
    assert!(ghost.0 < without.0);
    let (without, quick) = with(
        Module::QuickCrack,
        &["crack 0123456789abcdef0123456789abcdef"],
    );
    assert!(quick.1 > without.1);
    let (without, plain) = with(Module::PlainTraffic, &["curl 'http://localhost/?a=../x'"]);
    assert!(plain.0 < without.0);
    let (without, clean) = with(Module::DeepClean, &["rm /var/log/auth.log"]);
    assert!(clean.0 < without.0);
    let (without, patient) = with(Module::Patience, &["wait 12"]);
    assert!(patient.0 < without.0);

    let (mut game, _) = find_machine(|_| true, 0);
    let trap = game
        .world
        .machines
        .iter()
        .position(|m| m.honeypot)
        .expect("a trap");
    let line = format!("nmap {}", game.machine(trap).ip);
    enter(&mut game, 1);
    assert!(!say(&mut game, &line).contains("trap"));
    game.modules.push(Module::CanaryEye);
    assert!(say(&mut game, &line).contains("trap"));

    for flaw in [
        RootPath::Suid,
        RootPath::Sudo,
        RootPath::Cron,
        RootPath::ShadowBackup,
    ] {
        let (mut game, host) = find_machine(|role| role.root == Some(flaw), 0);
        game.modules.push(Module::Auditor);
        let name = game
            .machine(host)
            .account(&first_user(&game, host))
            .map(|_| ());
        assert!(name.is_some());
        let user = first_user(&game, host);
        game.log_in(host, &user);
        assert!(say(&mut game, "id").contains("Auditor,"), "{flaw:?}");
    }
}

fn first_user(game: &Game, host: usize) -> String {
    let accounts = game.machine(host).system_file("/etc/passwd");
    let line = accounts.lines().find(|line| line.contains(":1001:"));
    line.and_then(|line| line.split(':').next())
        .unwrap_or_default()
        .to_string()
}

#[test]
fn the_honeypot_is_loud_but_its_banners_are_honest_clues() {
    let (mut game, _) = find_machine(|_| true, 0);
    let trap = game
        .world
        .machines
        .iter()
        .position(|m| m.honeypot)
        .expect("a trap");
    let ip = game.machine(trap).ip.clone();
    enter(&mut game, 1);
    let scan = say(&mut game, &format!("nmap {ip}"));
    assert!(scan.contains("Ubuntu") && scan.contains("Windows"));
    for line in [format!("curl http://{ip}/"), format!("ssh root@{ip}")] {
        assert!(game.submit(&line).detection >= 20.0, "{line}");
    }
}

#[test]
fn addresses_and_names_are_unique() {
    for seed in 0..300 {
        let game = Game::new(Seed(seed));
        let mut names: Vec<&String> = Vec::new();
        for machine in &game.world.machines {
            names.extend([&machine.ip, &machine.hostname]);
            names.extend(machine.inner_ip.as_ref());
        }
        let count = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), count, "seed {seed}");
        assert_eq!(count, 7 * 2 + 4);
    }
}

#[test]
fn every_stage_has_two_hints() {
    let (game, _) = find_machine(|_| true, 0);
    let mut stages = vec![
        Stage::FindOutside,
        Stage::FindInside,
        Stage::UseKey,
        Stage::ReadFlag,
    ];
    for host in (1..6).filter(|host| game.world.roles[*host].web.is_some()) {
        stages.extend([
            Stage::Scan(host),
            Stage::Web(host),
            Stage::Crack(host),
            Stage::LogIn(host),
            Stage::BecomeRoot(host),
            Stage::FindKey(host),
            Stage::FindPassphrase(host),
        ]);
    }
    for stage in stages {
        assert_ne!(
            help::hint_text(&game, stage, 1),
            help::hint_text(&game, stage, 2)
        );
    }
}

#[test]
fn hints_follow_the_player() {
    let (mut game, host) = find_machine(|_| true, 0);
    let first = game.submit("hint");
    let second = game.submit("hint");
    let third = game.submit("hint");
    assert_eq!((first.minutes, second.minutes, third.minutes), (5, 10, 0));
    assert_ne!(first.lines[0], second.lines[0]);
    assert_eq!(second.lines[0], third.lines[0]);
    enter(&mut game, host);
    assert_eq!(help::stage(&game), Stage::BecomeRoot(host));
    game.submit("exit");
    game.access[host] = Access::Root;
    assert_eq!(help::stage(&game), Stage::FindInside);
}

#[test]
fn the_same_seed_gives_the_same_run() {
    let (mut a, mut b) = (Game::new(Seed(0xABCD_1234)), Game::new(Seed(0xABCD_1234)));
    assert_eq!(a.briefing(), b.briefing());
    for line in [
        "ls -la",
        "nmap portal-01",
        "curl http://portal-01/",
        "nmap desk-02",
    ] {
        assert_eq!(text(&a.submit(line)), text(&b.submit(line)));
    }
    assert_eq!(a.journal(), b.journal());
    // Written down once: this changes only if generation changes.
    assert_eq!(a.company(), "Halden Paper Mills");
    assert_eq!(Seed::parse("abcd-1234"), Some(Seed(0xABCD_1234)));
    assert_eq!(Seed(0xABCD_1234).to_string(), "ABCD-1234");
    for bad in ["", "xyz", "123456789"] {
        assert_eq!(Seed::parse(bad), None);
    }
}

#[test]
fn both_resources_can_run_out() {
    let mut game = Game::new(Seed(1));
    for _ in 0..3 {
        game.submit("wait 60");
    }
    assert_eq!(game.outcome(), Outcome::OutOfTime);
    let mut game = Game::new(Seed(1));
    while game.outcome() == Outcome::Playing {
        game.submit("nmap -T4 10.0.0.1");
    }
    assert_eq!(game.outcome(), Outcome::Detected);
}

#[test]
fn completion_knows_commands_paths_and_hosts() {
    let mut game = Game::new(Seed(7));
    assert_eq!(game.complete("nm").line, "nmap ");
    assert_eq!(game.complete("ls | gre").line, "ls | grep ");
    assert_eq!(game.complete("cat re").line, "cat readme.txt ");
    assert_eq!(game.complete("cd /ho").line, "cd /home/");
    assert!(game.complete("c").options.contains(&"curl".to_string()));
    enter(&mut game, 1);
    let ip = game.nodes()[1].ip.clone().expect("known");
    let end = &ip[..ip.len() - 1];
    assert_eq!(
        game.complete(&format!("ssh bob@{end}")).line,
        format!("ssh bob@{ip} ")
    );
    assert_eq!(game.complete("cat ~/n").line, "cat ~/notes.txt ");
}

/// Whatever is typed, the game answers. It never panics.
#[test]
fn strange_input_is_harmless() {
    let (mut game, _) = on_machine(|_| true);
    let lines = [
        "",
        "   ",
        ";",
        "&&",
        ">",
        "> /tmp/x",
        "echo > ",
        "echo \"",
        "é'",
        "$",
        "${",
        "${}",
        "~",
        "echo $NOPE ${HOME",
        "cd é/../..",
        "cd ../../../..",
        "ls -Z",
        "cat",
        "cat /",
        "strings",
        "find -perm",
        "find . -perm -",
        "find . -perm é",
        "find / -name",
        "chmod",
        "chmod +x",
        "chmod é /tmp",
        "cp",
        "cp a",
        "cp / /tmp",
        "nmap",
        "nmap /",
        "nmap a/24",
        "nmap -p",
        "curl",
        "curl ://",
        "curl http://é?%",
        "ssh",
        "ssh @",
        "ssh a@b",
        "su nobody",
        "id nobody",
        "export",
        "export =",
        "export A",
        "export PATH=",
        "ls",
        "export PATH=/usr/bin",
        "ip",
        "wait 0",
        "wait -1",
        "wait 99999999999",
        "help nothing",
        "which",
        "exit",
        "exit",
        "exit",
        "PATH= ls",
        "A=1",
        "sh -c",
        "sh -c 'sh -c id'",
        "sh -x",
        "echo a | cat",
        "|",
        "a |",
        "echo $(echo $(id))",
        "echo $(",
        "echo `",
        "echo ()",
        "grep",
        "grep a",
        "grep -r a /",
        "crack",
        "crack é",
        "crack /etc",
        "sudo",
        "sudo -l ls",
        "sudo -i",
        "sudo -u",
        "ssh -i",
        "ssh -i /etc/passwd root@relay",
        "find / -exec",
        "find / -exec \\;",
        "find /etc -exec echo {} \\;",
        "ping",
    ];
    for line in lines {
        game.submit(line);
        let _ = game.complete(line);
    }
    // A script that calls itself stops.
    game.submit("cd /tmp; echo ./loop > loop; chmod +x loop");
    let turn = game.submit("./loop");
    assert!(turn.lines.iter().any(|l| l.kind == LineKind::Error));
}

/// The payloads shown in the final report must work exactly as written.
#[test]
fn the_report_tells_the_truth_about_sql() {
    for seed in 0..60 {
        let mut game = Game::new(Seed(seed));
        let lines = game.world.solution.clone();
        let Some(line) = lines.iter().find(|line| line.contains("UNION")) else {
            continue;
        };
        let name = line.split(',').next().expect("a machine").to_string();
        let path = line.split(" web: ").nth(1).expect("a path");
        let path = path.split(' ').next().expect("a path");
        let param = line.split(" pastes ").nth(1).expect("a parameter");
        let param = param.split(' ').next().expect("a parameter");
        let payload = line.split("SQL query. ").nth(1).expect("a payload");
        let payload = payload.split(" gives ").next().expect("a payload");
        let machines = &game.world.machines;
        let host = machines.iter().position(|m| m.hostname == name);
        game.open_session(host.expect("a host"), "www-data");
        let screen = say(
            &mut game,
            &format!("curl \"http://localhost{path}?{param}={payload}\""),
        );
        assert!(
            game.journal().iter().any(|e| e.value.len() == 32),
            "{line}\n{screen}"
        );
    }
}
