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

/// Plays a whole run with the lines the solver found, typed on the keyboard.
#[test]
fn a_whole_run_from_title_to_report() {
    let mut ui = open(1280.0, 720.0);
    picture(&mut ui, "01-title");
    start(&mut ui);
    picture(&mut ui, "02-start");
    let typed = solver::solve(engine::Seed(7)).typed;
    let mut choices = 0;
    for (index, line) in typed.iter().enumerate() {
        write(&mut ui, line);
        if index > 0 && typed[index - 1].starts_with("ssh ") && choices == 0 {
            picture(&mut ui, "04-password");
        }
        press(&mut ui, Key::Enter);
        if line.starts_with("curl") && choices == 0 {
            picture(&mut ui, "05-web");
        }
        if ui.query_by_label("Take one module").is_some() {
            choices += 1;
            if choices == 1 {
                press(&mut ui, Key::ArrowRight);
                picture(&mut ui, "06-module-choice");
                press(&mut ui, Key::Enter);
                picture(&mut ui, "06-root");
            } else {
                ui.get_by_label_contains("card 3").click();
                ui.run();
            }
            assert!(ui.query_by_label("Take one module").is_none());
        }
    }
    // Three machines are needed, and this run may take the second public server.
    assert!((3..=4).contains(&choices), "{choices} choices");
    let node = ui.get_by_label_contains("core-01, root").rect().center();
    ui.hover_at(node);
    ui.run();
    picture(&mut ui, "07-won");
    ui.remove_cursor();
    press(&mut ui, Key::Enter);
    assert!(ui.query_by_label("Flag recovered").is_some());
    picture(&mut ui, "08-report");
    for _ in 0..3 {
        press(&mut ui, Key::PageDown);
    }
    picture(&mut ui, "08-report-end");
    press(&mut ui, Key::R);
    assert!(ui.query_by_label_contains("core-01, root").is_none());
    assert!(ui.query_by_label_contains("portal-01").is_none());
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

    // Page up shows older lines, and the shell still has the keyboard.
    enter(&mut ui, "help");
    let first = |ui: &Ui| ui.get_by_label_contains("Target:").rect().top();
    let before = first(&ui);
    press(&mut ui, Key::PageUp);
    assert!(first(&ui) > before);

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

    // The goal stays on screen once the briefing is gone.
    enter(&mut ui, "clear");
    ui.get_by_label("Read /root/flag.txt on core-01.");
    ui.get_by_label(&format!("Way in: {range}"));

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
    for _ in 0..4 {
        enter(&mut ui, "nmap -T4 10.0.0.1");
    }
    picture(&mut ui, "09-alert");
    for _ in 0..3 {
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
    for _ in 0..12 {
        write(&mut ui, "nmap -T4 10.0.0.1");
        press(&mut ui, Key::Enter);
        if ui.query_by_label("The SOC cut your access").is_some() {
            break;
        }
    }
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

/// A slow computer groups the keys: their order must survive.
#[test]
fn keys_of_one_frame_keep_their_order() {
    let mut ui = open(1280.0, 720.0);
    start(&mut ui);
    let text = |text: &str| Event::Text(text.to_string());
    let key = |key| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    // Straight into the input of the next frame: `ui.event` would spread them.
    ui.input_mut().events.extend([
        text("pwd"),
        key(Key::Enter),
        text("whoamx"),
        key(Key::Backspace),
        text("i"),
        key(Key::Enter),
        text("cat re"),
        key(Key::Tab),
    ]);
    ui.run();
    let text = shell_text(&ui);
    for wanted in ["/home/op", "op", "cat readme.txt "] {
        assert!(text.lines().any(|line| line == wanted), "{wanted}: {text}");
    }
}
