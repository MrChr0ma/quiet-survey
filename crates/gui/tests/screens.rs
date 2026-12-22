//! Plays through the real interface with the keyboard and the mouse, and saves
//! a picture of each screen in `target/screens` for a human to look at.

use eframe::egui::{Event, Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use gui::App;

type Ui = Harness<'static, App>;

fn open(width: f32, height: f32) -> Ui {
    let mut ui = Harness::builder()
        .with_size(vec2(width, height))
        .with_max_steps(400)
        .wgpu()
        .build_eframe(|cc| App::new(&cc.egui_ctx));
    ui.run();
    ui
}

fn picture(ui: &mut Ui, name: &str) {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/screens");
    std::fs::create_dir_all(folder).expect("folder");
    let image = ui.render().expect("a picture");
    image.save(format!("{folder}/{name}.png")).expect("saved");
}

fn write(ui: &mut Ui, text: &str) {
    ui.event(Event::Text(text.to_string()));
    ui.run();
}

fn press(ui: &mut Ui, key: Key) {
    ui.key_press(key);
    ui.run();
}

fn enter(ui: &mut Ui, line: &str) {
    write(ui, line);
    press(ui, Key::Enter);
}

/// Starts the seed 7, whose content is known to the tests below.
fn start(ui: &mut Ui) {
    ui.get_by_label("Or replay a seed").click();
    ui.run();
    let field = ui.get_by_role(eframe::egui::accesskit::Role::TextInput);
    field.focus();
    ui.run();
    write(ui, "7");
    ui.get_by_label("Play this seed").click();
    ui.run();
}

fn shell_text(ui: &Ui) -> String {
    ui.query_all_by(|node| node.value().is_some() || node.label().is_some())
        .filter_map(|node| {
            let node = node.accesskit_node();
            node.value().or_else(|| node.label().map(|l| l.to_string()))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn after<'a>(text: &'a str, mark: &str) -> &'a str {
    let start = text
        .find(mark)
        .unwrap_or_else(|| panic!("{mark} not in {text}"))
        + mark.len();
    let rest = &text[start..];
    &rest[..rest.find(['\n', ' ', '"', ',']).unwrap_or(rest.len())]
}

/// From the first scan to a user shell. Returns the address of the target.
fn reach_user(ui: &mut Ui) -> String {
    let range = after(&shell_text(ui), "sit in ")
        .trim_end_matches('.')
        .to_string();
    enter(ui, &format!("nmap {range}"));
    let text = shell_text(ui);
    let ip = text
        .lines()
        .find(|line| line.contains("portal-01") && line.trim_end().ends_with(" up"))
        .and_then(|line| line.split_whitespace().next())
        .expect("the target")
        .to_string();
    enter(ui, &format!("nmap -T4 {ip}"));
    enter(ui, &format!("curl http://{ip}/"));
    let link = after(&shell_text(ui), "href=\"").to_string();
    let base = link.trim_end_matches("opening-hours.txt").to_string();
    enter(ui, &format!("curl \"http://{ip}{base}changes.txt\""));
    let config = after(&shell_text(ui), "moved to ").to_string();
    for up in ["../", "../../"] {
        enter(ui, &format!("curl \"http://{ip}{base}{up}{config}\""));
        if shell_text(ui).contains("DEPLOY_PASS=") {
            break;
        }
    }
    let text = shell_text(ui);
    let user = after(&text, "DEPLOY_USER=").to_string();
    let password = after(&text, "DEPLOY_PASS=").to_string();
    enter(ui, &format!("ssh {user}@{ip}"));
    write(ui, &password);
    picture(ui, "04-password");
    press(ui, Key::Enter);
    ip
}

#[test]
fn a_whole_run_from_title_to_report() {
    let mut ui = open(1280.0, 720.0);
    picture(&mut ui, "01-title");
    start(&mut ui);
    picture(&mut ui, "02-start");
    let ip = reach_user(&mut ui);
    picture(&mut ui, "05-user");

    enter(&mut ui, "find / -perm -4000 2>/dev/null");
    let text = shell_text(&ui);
    let tool = text
        .lines()
        .rfind(|line| line.starts_with("/usr/local/bin/") && !line.contains("show-uptime"))
        .expect("a tool")
        .to_string();
    enter(&mut ui, &format!("strings {tool}"));
    let text = shell_text(&ui);
    let command = text
        .lines()
        .skip_while(|l| *l != "system")
        .find(|l| *l != "system")
        .expect("a command");
    let name = command.split(' ').next().expect("a name").to_string();
    enter(
        &mut ui,
        &format!("echo /bin/sh > /tmp/{name}; chmod +x /tmp/{name}"),
    );
    enter(&mut ui, "export PATH=/tmp:$PATH");
    enter(&mut ui, &tool);

    // Hovering the machine shows its details.
    let node = ui.get_by_label_contains("portal-01, root").rect().center();
    ui.hover_at(node);
    ui.run();
    picture(&mut ui, "06-root");
    ui.remove_cursor();

    enter(&mut ui, "cat /root/flag.txt");
    picture(&mut ui, "07-won");
    press(&mut ui, Key::Enter);
    assert!(ui.query_by_label("Flag recovered").is_some());
    picture(&mut ui, "08-report");
    press(&mut ui, Key::R);
    assert!(
        !shell_text(&ui).contains(&ip),
        "a replay starts from nothing"
    );
}

#[test]
fn the_shell_keeps_the_keyboard() {
    let mut ui = open(1280.0, 720.0);
    start(&mut ui);
    let has_line = |ui: &Ui, wanted: &str| shell_text(ui).lines().any(|line| line == wanted);

    // Tab completes, and typing still works right after.
    write(&mut ui, "cat re");
    press(&mut ui, Key::Tab);
    write(&mut ui, "x");
    assert!(has_line(&ui, "cat readme.txt x"), "{}", shell_text(&ui));
    // Ctrl+C drops the line.
    ui.event(Event::Copy);
    ui.run();
    assert!(!has_line(&ui, "cat readme.txt x"));

    // The arrows walk through the history.
    enter(&mut ui, "pwd");
    enter(&mut ui, "id");
    press(&mut ui, Key::ArrowUp);
    press(&mut ui, Key::ArrowUp);
    assert!(has_line(&ui, "pwd"));
    press(&mut ui, Key::ArrowDown);
    assert!(has_line(&ui, "id"));
    press(&mut ui, Key::ArrowDown);

    // Escape and clicks elsewhere do not lose it either.
    press(&mut ui, Key::Escape);
    ui.get_by_label("A+").click();
    ui.run();
    write(&mut ui, "whoami");
    assert!(has_line(&ui, "whoami"));
}

#[test]
fn map_and_notebook_insert_into_the_shell() {
    let mut ui = open(1280.0, 720.0);
    start(&mut ui);
    let range = after(&shell_text(&ui), "sit in ")
        .trim_end_matches('.')
        .to_string();
    enter(&mut ui, &format!("nmap {range}"));
    let has_line =
        |ui: &Ui, start: &str| shell_text(ui).lines().any(|line| line.starts_with(start));

    write(&mut ui, "nmap -T1");
    ui.get_by_label_contains("portal-01, found").click();
    ui.run();
    assert!(has_line(&ui, "nmap -T1 10."), "{}", shell_text(&ui));
    ui.event(Event::Copy);
    ui.run();

    // The same with the keyboard only: map, second node, insert.
    write(&mut ui, "curl http://");
    press(&mut ui, Key::F2);
    press(&mut ui, Key::ArrowDown);
    picture(&mut ui, "03-map-keyboard");
    press(&mut ui, Key::Enter);
    assert!(has_line(&ui, "curl http://10."), "{}", shell_text(&ui));
    ui.event(Event::Copy);
    ui.run();

    write(&mut ui, "ssh bob@");
    press(&mut ui, Key::F3);
    press(&mut ui, Key::Enter);
    assert!(has_line(&ui, "ssh bob@10."), "{}", shell_text(&ui));
}

#[test]
fn moods_sizes_and_defeat() {
    let mut ui = open(1280.0, 720.0);
    start(&mut ui);
    for _ in 0..5 {
        enter(&mut ui, "nmap -T4 10.0.0.1");
    }
    picture(&mut ui, "09-alert");
    for _ in 0..4 {
        enter(&mut ui, "nmap -T4 10.0.0.1");
    }
    for _ in 0..5 {
        ui.key_press_modifiers(Modifiers::COMMAND, Key::Plus);
        ui.run();
    }
    enter(&mut ui, "help");
    picture(&mut ui, "10-hunt-large-text");
    ui.set_size(vec2(1920.0, 1080.0));
    ui.run();
    picture(&mut ui, "11-large-window");
    ui.set_size(vec2(960.0, 600.0));
    for _ in 0..5 {
        ui.key_press_modifiers(Modifiers::COMMAND, Key::Minus);
        ui.run();
    }
    picture(&mut ui, "12-small-window");
    for _ in 0..4 {
        enter(&mut ui, "nmap -T4 10.0.0.1");
    }
    press(&mut ui, Key::Enter);
    assert!(ui.query_by_label("The SOC cut your access").is_some());
    picture(&mut ui, "13-defeat");
}

/// When nothing moves, the window must not redraw by itself.
#[test]
fn an_idle_screen_is_not_redrawn() {
    let mut ui = open(1280.0, 720.0);
    start(&mut ui);
    ui.run();
    let delay = ui
        .output()
        .viewport_output
        .values()
        .map(|v| v.repaint_delay)
        .min();
    assert!(delay.expect("a window").as_secs() > 60, "{delay:?}");
}
