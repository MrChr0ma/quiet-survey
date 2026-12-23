//! Commands that work on the local machine: files, accounts, shell state.

use crate::config::{Cost, Noise};
use crate::fs::{self, Access, FsError, Node, NodeKind, absolute, join};
use crate::game::{Game, Process};
use crate::help;
use crate::machine::{Machine, md5_hex};
use crate::modules::Module;
use crate::shell::Output;

/// Commands that are part of the player's shell, not files on the disk. They
/// keep working even when PATH is broken.
pub const BUILTINS: [&str; 13] = [
    "cd", "crack", "clear", "echo", "exit", "export", "help", "hint", "history", "nmap", "pwd",
    "wait", "which",
];

/// Splits arguments into single-letter options and the rest.
fn options(args: &[String], allowed: &str) -> Result<(Vec<char>, Vec<String>), String> {
    let mut letters = Vec::new();
    let mut rest = Vec::new();
    for arg in args {
        match arg.strip_prefix('-') {
            Some(group) if !group.is_empty() => {
                for letter in group.chars() {
                    if !allowed.contains(letter) {
                        return Err(format!("invalid option -- '{letter}'"));
                    }
                    letters.push(letter);
                }
            }
            _ => rest.push(arg.clone()),
        }
    }
    Ok((letters, rest))
}

impl Game {
    /// Runs a built-in command. `None` when `name` is not one.
    pub(crate) fn run_builtin(
        &mut self,
        process: &mut Process,
        name: &str,
        args: &[String],
        out: &mut Output,
    ) -> Option<bool> {
        let success = match name {
            "cd" => self.cd(process, args, out),
            "pwd" => {
                out.print(&process.cwd);
                true
            }
            "echo" => {
                echo(args, out);
                true
            }
            "export" => export(process, args, out),
            "history" => {
                for (index, line) in self.history.iter().enumerate() {
                    out.print(format!("{:4}  {line}", index + 1));
                }
                true
            }
            "clear" => {
                self.turn.clear_screen = true;
                true
            }
            "which" => args.iter().all(|name| match self.look_up(process, name) {
                Some(path) => {
                    out.print(path);
                    true
                }
                None => false,
            }),
            "exit" => {
                self.exit(process, out);
                true
            }
            "help" => help::print(args.first().map(String::as_str), out),
            "hint" => {
                self.hint(out);
                true
            }
            "wait" => self.wait(args, out),
            "nmap" => self.nmap(process, args, out),
            "crack" => self.crack(process, args, out),
            _ => return None,
        };
        Some(success)
    }

    fn disk(&self, process: &Process) -> &fs::FileSystem {
        &self.machine(process.host).fs
    }

    fn cd(&mut self, process: &mut Process, args: &[String], out: &mut Output) -> bool {
        let home = process.env.get("HOME").cloned().unwrap_or_default();
        let target = args.first().cloned().unwrap_or(home);
        let who = self.identity(process);
        let path = absolute(&process.cwd, &target);
        let result = match self.disk(process).find(&path, &who) {
            Ok((_, node)) if !node.is_dir() => Err(FsError::NotDir),
            Ok((_, node)) if !node.allows(&who, Access::Execute) => Err(FsError::Denied),
            Ok((real, _)) => Ok(real),
            Err(error) => Err(error),
        };
        match result {
            Ok(real) => {
                process.cwd = real;
                true
            }
            Err(error) => {
                out.error(format!("cd: {target}: {}", error.message()));
                false
            }
        }
    }

    fn exit(&mut self, process: &Process, out: &mut Output) {
        // `exit` inside a script only ends the script.
        if process.depth > 0 {
            return;
        }
        if self.sessions.len() > 1 {
            self.sessions.pop();
            out.print("logout");
        } else {
            out.notice("This is your own relay, there is nothing to leave.");
        }
    }

    fn wait(&mut self, args: &[String], out: &mut Output) -> bool {
        let minutes = args.first().map_or(Ok(5), |text| text.parse::<u32>());
        match minutes {
            Ok(minutes @ 1..=60) => {
                self.spend(Cost {
                    minutes,
                    ..Cost::default()
                });
                // Tasks run now, so that the rest of the line sees their effect.
                self.pass_time();
                if self.has(Module::Patience) {
                    let step = self.balance.modules.patience_minutes_per_point.max(1);
                    self.shift_detection(-((minutes / step) as f32));
                }
                out.notice(format!("{minutes} minutes pass."));
                true
            }
            _ => {
                out.error("wait: give a number of minutes from 1 to 60");
                false
            }
        }
    }

    fn hint(&mut self, out: &mut Output) {
        let stage = help::stage(self);
        let level = match self.hint_state {
            Some((old, level)) if old == stage => (level + 1).min(2),
            _ => 1,
        };
        let already_given = self.hint_state == Some((stage, 2));
        self.hint_state = Some((stage, level));
        // Reading the last hint again is free.
        if !already_given {
            let minutes = if level == 1 {
                self.balance.hint.first_minutes
            } else {
                self.balance.hint.second_minutes
            };
            self.spend(Cost {
                minutes,
                ..Cost::default()
            });
        }
        out.notice(help::hint_text(self, stage, level));
        if level == 1 {
            out.notice(format!(
                "Type hint again for a more direct one ({} min).",
                self.balance.hint.second_minutes
            ));
        }
    }

    pub(crate) fn ls(&self, process: &Process, args: &[String], out: &mut Output) -> bool {
        let (letters, mut paths) = match options(args, "lahAd1") {
            Ok(parsed) => parsed,
            Err(message) => {
                out.error(format!("ls: {message}"));
                return false;
            }
        };
        if paths.is_empty() {
            paths.push(".".to_string());
        }
        let who = self.identity(process);
        let long = letters.contains(&'l');
        let all = letters.contains(&'a');
        let hidden = all || letters.contains(&'A');
        let titles = paths.len() > 1;
        let mut success = true;
        for path in &paths {
            let full = absolute(&process.cwd, path);
            let (real, node) = match self.disk(process).find(&full, &who) {
                Ok(found) => found,
                Err(error) => {
                    out.error(format!("ls: cannot access '{path}': {}", error.message()));
                    success = false;
                    continue;
                }
            };
            if !node.is_dir() || letters.contains(&'d') {
                out.print(if long {
                    long_line(node, path)
                } else {
                    path.clone()
                });
                continue;
            }
            let names = match self.disk(process).list(&full, &who) {
                Ok(names) => names,
                Err(error) => {
                    out.error(format!(
                        "ls: cannot open directory '{path}': {}",
                        error.message()
                    ));
                    success = false;
                    continue;
                }
            };
            if titles {
                out.print(format!("{path}:"));
            }
            let mut names: Vec<String> = names
                .into_iter()
                .filter(|name| hidden || !name.starts_with('.'))
                .collect();
            if all {
                names.splice(0..0, [".".to_string(), "..".to_string()]);
            }
            if long || letters.contains(&'1') {
                for name in &names {
                    let child = match name.as_str() {
                        "." => real.clone(),
                        ".." => fs::split_parent(&real).0.to_string(),
                        _ => join(&real, name),
                    };
                    match self.disk(process).node(&child) {
                        Some(node) if long => out.print(long_line(node, name)),
                        _ => out.print(name),
                    }
                }
            } else {
                out.print(names.join("  "));
            }
        }
        success
    }

    pub(crate) fn cat(&self, process: &Process, args: &[String], out: &mut Output) -> bool {
        let paths: Vec<&String> = args.iter().filter(|a| !a.starts_with('-')).collect();
        if paths.is_empty() {
            return match &process.stdin {
                Some(text) => {
                    out.print(text);
                    true
                }
                None => {
                    out.error("cat: missing file name");
                    false
                }
            };
        }
        let who = self.identity(process);
        let mut success = true;
        for path in paths {
            let full = absolute(&process.cwd, path);
            match self.disk(process).read_text(&full, &who) {
                Ok(text) => out.print(text),
                Err(error) => {
                    out.error(format!("cat: {path}: {}", error.message()));
                    success = false;
                }
            }
        }
        success
    }

    pub(crate) fn strings(&self, process: &Process, args: &[String], out: &mut Output) -> bool {
        let Some(path) = args.iter().find(|a| !a.starts_with('-')) else {
            out.error("strings: missing file name");
            return false;
        };
        let who = self.identity(process);
        let full = absolute(&process.cwd, path);
        let readable = self.disk(process).read_text(&full, &who);
        match (readable, self.disk(process).find(&full, &who)) {
            (Ok(text), found) => {
                let lines = match found.map(|(_, node)| &node.kind) {
                    Ok(NodeKind::Binary(program)) => program.strings(),
                    Ok(NodeKind::Data(data)) => data.strings(),
                    _ => text.lines().map(str::to_string).collect(),
                };
                for line in lines.iter().filter(|line| line.len() >= 4) {
                    out.print(line);
                }
                true
            }
            (Err(error), _) => {
                out.error(format!("strings: '{path}': {}", error.message()));
                false
            }
        }
    }

    /// `grep [-i] [-v] [-r] TEXT [FILE...]`: plain text, no patterns.
    pub(crate) fn grep(&self, process: &Process, args: &[String], out: &mut Output) -> bool {
        let (letters, rest) = match options(args, "ivrnE") {
            Ok(parsed) => parsed,
            Err(message) => {
                out.error(format!("grep: {message}"));
                return false;
            }
        };
        let Some((wanted, files)) = rest.split_first() else {
            out.error("grep: usage: grep TEXT FILE");
            return false;
        };
        let ignore_case = letters.contains(&'i');
        let invert = letters.contains(&'v');
        let fold = |text: &str| {
            if ignore_case {
                text.to_lowercase()
            } else {
                text.to_string()
            }
        };
        let wanted = fold(wanted);
        let who = self.identity(process);
        let mut texts = Vec::new();
        if files.is_empty() {
            texts.push((String::new(), process.stdin.clone().unwrap_or_default()));
        }
        for file in files {
            let full = absolute(&process.cwd, file);
            let mut paths = vec![(full.clone(), file.clone())];
            if letters.contains(&'r')
                && let Ok((real, node)) = self.disk(process).find(&full, &who)
                && node.is_dir()
            {
                let start = format!("{}/", real.trim_end_matches('/'));
                paths = self
                    .disk(process)
                    .all()
                    .filter(|(path, node)| path.starts_with(&start) && !node.is_dir())
                    .map(|(path, _)| (path.clone(), path.clone()))
                    .collect();
            }
            for (path, shown) in paths {
                match self.disk(process).read_text(&path, &who) {
                    Ok(text) => texts.push((shown, text)),
                    Err(error) => out.error(format!("grep: {shown}: {}", error.message())),
                }
            }
        }
        let named = texts.len() > 1;
        let mut found = false;
        for (name, text) in texts {
            for line in text.lines() {
                if fold(line).contains(&wanted) != invert {
                    found = true;
                    out.print(if named {
                        format!("{name}:{line}")
                    } else {
                        line.to_string()
                    });
                }
            }
        }
        found
    }

    /// Looks for MD5 hashes in a text or a file, and tries the word list on them.
    fn crack(&mut self, process: &Process, args: &[String], out: &mut Output) -> bool {
        let Some(target) = args.first() else {
            out.error("crack: usage: crack HASH, or crack FILE");
            return false;
        };
        let who = self.identity(process);
        let path = absolute(&process.cwd, target);
        let text = match self.disk(process).read_text(&path, &who) {
            Ok(text) => text,
            Err(FsError::NotFound) => target.clone(),
            Err(error) => {
                out.error(format!("crack: {target}: {}", error.message()));
                return false;
            }
        };
        let hashes: Vec<String> = text
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|part| part.len() == 32 && part.chars().all(|c| c.is_ascii_hexdigit()))
            .map(str::to_lowercase)
            .collect();
        if hashes.is_empty() {
            out.error("crack: no MD5 hash found (32 characters, 0 to 9 and a to f)");
            return false;
        }
        self.charge(Noise::Crack);
        let mut success = false;
        for hash in hashes {
            match crate::generate::words().find(|word| md5_hex(word) == hash) {
                Some(word) => {
                    out.print(format!("{hash}  {word}"));
                    success = true;
                }
                None => out.print(format!("{hash}  not in the word list")),
            }
        }
        success
    }

    pub(crate) fn id(&self, process: &Process, args: &[String], out: &mut Output) -> bool {
        let machine = self.machine(process.host);
        let user = args.first().unwrap_or(&process.user);
        let Some(account) = machine.account(user) else {
            out.error(format!("id: '{user}': no such user"));
            return false;
        };
        let uid = account.uid;
        let mut groups = Vec::new();
        for group in machine.identity(user).groups {
            groups.push(format!("{}({group})", group_id(machine, &group, uid)));
        }
        out.print(format!(
            "uid={uid}({user}) gid={uid}({user}) groups={}",
            groups.join(",")
        ));
        true
    }

    pub(crate) fn chmod(&mut self, process: &Process, args: &[String], out: &mut Output) -> bool {
        let Some((mode, paths)) = args.split_first().filter(|(_, paths)| !paths.is_empty()) else {
            out.error("chmod: usage: chmod MODE FILE, for example chmod +x script");
            return false;
        };
        let who = self.identity(process);
        let mut success = true;
        for path in paths {
            let full = absolute(&process.cwd, path);
            let disk = &mut self.world.machines[process.host].fs;
            let old = match disk.find(&full, &who) {
                Ok((_, node)) => node.mode,
                Err(error) => {
                    out.error(format!("chmod: '{path}': {}", error.message()));
                    success = false;
                    continue;
                }
            };
            let Some(new) = apply_mode(old, mode) else {
                out.error(format!("chmod: invalid mode: '{mode}'"));
                return false;
            };
            if let Err(error) = disk.set_mode(&full, &who, new) {
                out.error(format!("chmod: '{path}': {}", error.message()));
                success = false;
            }
        }
        success
    }

    pub(crate) fn cp(&mut self, process: &Process, args: &[String], out: &mut Output) -> bool {
        let paths: Vec<&String> = args.iter().filter(|a| !a.starts_with('-')).collect();
        let [from, to] = paths.as_slice() else {
            out.error("cp: usage: cp SOURCE DESTINATION");
            return false;
        };
        let who = self.identity(process);
        let disk = &mut self.world.machines[process.host].fs;
        let source = absolute(&process.cwd, from);
        let copied = match disk.find(&source, &who) {
            Ok((_, node)) if node.is_dir() => Err(FsError::IsDir),
            Ok((_, node)) if !node.allows(&who, Access::Read) => Err(FsError::Denied),
            Ok((_, node)) => Ok((node.kind.clone(), node.mode & 0o777)),
            Err(error) => Err(error),
        };
        let (kind, mode) = match copied {
            Ok(copied) => copied,
            Err(error) => {
                out.error(format!("cp: '{from}': {}", error.message()));
                return false;
            }
        };
        let mut target = absolute(&process.cwd, to);
        if disk
            .find(&target, &who)
            .is_ok_and(|(_, node)| node.is_dir())
        {
            target = join(&target, fs::split_parent(&source).1);
        }
        let is_new = disk.find(&target, &who).is_err();
        if let Err(error) = disk.write(&target, &who, kind) {
            out.error(format!("cp: '{to}': {}", error.message()));
            return false;
        }
        // A copy keeps the permissions, but never the SUID bit or the owner.
        !is_new || disk.set_mode(&target, &who, mode).is_ok()
    }

    pub(crate) fn rm(&mut self, process: &Process, args: &[String], out: &mut Output) -> bool {
        let who = self.identity(process);
        let mut success = true;
        for path in args.iter().filter(|a| !a.starts_with('-')) {
            let full = absolute(&process.cwd, path);
            let disk = &mut self.world.machines[process.host].fs;
            if let Err(error) = disk.remove(&full, &who) {
                out.error(format!("rm: cannot remove '{path}': {}", error.message()));
                success = false;
            }
        }
        success
    }

    pub(crate) fn mkdir(&mut self, process: &Process, args: &[String], out: &mut Output) -> bool {
        let who = self.identity(process);
        let mut success = true;
        for path in args.iter().filter(|a| !a.starts_with('-')) {
            let full = absolute(&process.cwd, path);
            let disk = &mut self.world.machines[process.host].fs;
            let problem = match disk.make_dir(&full, &who) {
                Ok(true) => continue,
                Ok(false) => "File exists",
                Err(error) => error.message(),
            };
            out.error(format!("mkdir: '{path}': {problem}"));
            success = false;
        }
        success
    }

    pub(crate) fn find(&mut self, process: &Process, args: &[String], out: &mut Output) -> bool {
        let split = args
            .iter()
            .position(|a| a.starts_with('-'))
            .unwrap_or(args.len());
        let (roots, tests) = args.split_at(split);
        // `-exec command {} \;` runs a command on each result.
        let (tests, action) = match tests.iter().position(|a| a == "-exec") {
            Some(position) => {
                let command: Vec<String> = tests[position + 1..]
                    .iter()
                    .take_while(|word| *word != ";" && *word != "+")
                    .cloned()
                    .collect();
                if command.is_empty() || position + 1 + command.len() == tests.len() {
                    out.error("find: -exec needs a command ending with \\;");
                    return false;
                }
                (&tests[..position], Some(command))
            }
            None => (tests, None),
        };
        let mut results = Vec::new();
        let tests = match FindTest::parse_all(tests) {
            Ok(tests) => tests,
            Err(message) => {
                out.error(format!("find: {message}"));
                return false;
            }
        };
        let mut roots = roots.to_vec();
        if roots.is_empty() {
            roots.push(".".to_string());
        }
        let who = self.identity(process);
        let mut wide = false;
        let mut success = true;
        for root in &roots {
            let full = absolute(&process.cwd, root);
            let real = match self.disk(process).find(&full, &who) {
                Ok((real, _)) => real,
                Err(error) => {
                    out.error(format!("find: '{root}': {}", error.message()));
                    success = false;
                    continue;
                }
            };
            wide |= real.matches('/').count() <= 1;
            // Folders left to visit, with the name to print for each.
            let mut todo = vec![(real, root.clone())];
            while let Some((path, shown)) = todo.pop() {
                let disk = self.disk(process);
                let Some(node) = disk.node(&path) else {
                    continue;
                };
                if tests.iter().all(|test| test.accepts(&shown, node, &who)) {
                    match action {
                        Some(_) => results.push(shown.clone()),
                        None => out.print(&shown),
                    }
                }
                if !node.is_dir() {
                    continue;
                }
                if !node.allows(&who, Access::Read) || !node.allows(&who, Access::Execute) {
                    out.error(format!("find: '{shown}': Permission denied"));
                    success = false;
                    continue;
                }
                for name in disk.children(&path).iter().rev() {
                    let shown = join(shown.trim_end_matches('/'), name);
                    todo.push((join(&path, name), shown));
                }
            }
        }
        if wide {
            self.charge(Noise::WideSearch);
        }
        if let Some(command) = action {
            let sessions = self.sessions.len();
            for path in results.iter().take(200) {
                let words: Vec<String> = command.iter().map(|w| w.replace("{}", path)).collect();
                if let Some((name, args)) = words.split_first() {
                    success &= self.run_words(&mut process.clone(), name, args, out);
                }
                if self.sessions.len() != sessions || self.question.is_some() {
                    break;
                }
            }
        }
        success
    }
}

fn long_line(node: &Node, name: &str) -> String {
    let arrow = match &node.kind {
        NodeKind::Link(target) => format!(" -> {target}"),
        NodeKind::Dir | NodeKind::Text(_) | NodeKind::Binary(_) | NodeKind::Data(_) => {
            String::new()
        }
    };
    format!(
        "{} 1 {:<9} {:<9} {:>6} Nov 14 09:12 {name}{arrow}",
        node.mode_string(),
        node.owner,
        node.group,
        node.size()
    )
}

fn group_id(machine: &Machine, group: &str, own_id: u32) -> u32 {
    machine
        .account(group)
        .map_or(own_id + 100, |account| account.uid)
}

fn echo(args: &[String], out: &mut Output) {
    let escapes = args.first().is_some_and(|a| a == "-e");
    let skip = usize::from(escapes || args.first().is_some_and(|a| a == "-n"));
    let mut text = args[skip..].join(" ");
    if escapes {
        text = text.replace("\\n", "\n").replace("\\t", "\t");
    }
    if text.is_empty() {
        text.push('\n');
    }
    out.print(text);
}

fn export(process: &mut Process, args: &[String], out: &mut Output) -> bool {
    if args.is_empty() {
        for (name, value) in &process.env {
            out.print(format!("export {name}=\"{value}\""));
        }
    }
    for arg in args {
        if let Some((name, value)) = arg.split_once('=') {
            if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                out.error(format!("export: '{arg}': not a valid identifier"));
                return false;
            }
            process.env.insert(name.to_string(), value.to_string());
        }
    }
    true
}

/// Applies `755`, `4755`, `+x`, `u+s`, `go-w`... `None` when it makes no sense.
fn apply_mode(old: u16, text: &str) -> Option<u16> {
    if text.chars().all(|c| c.is_digit(8)) {
        return u16::from_str_radix(text, 8).ok().filter(|m| *m <= 0o7777);
    }
    let mut mode = old;
    for part in text.split(',') {
        let position = part.find(['+', '-', '='])?;
        let (who, change) = part.split_at(position);
        let mut classes = 0;
        for letter in who.chars() {
            classes |= match letter {
                'u' => 0o700,
                'g' => 0o070,
                'o' => 0o007,
                'a' => 0o777,
                _ => return None,
            };
        }
        if classes == 0 {
            classes = 0o777;
        }
        let mut bits = 0;
        for letter in change[1..].chars() {
            bits |= match letter {
                'r' => 0o444 & classes,
                'w' => 0o222 & classes,
                'x' => 0o111 & classes,
                's' if classes & 0o700 != 0 => fs::SUID,
                's' => 0,
                't' => 0o1000,
                _ => return None,
            };
        }
        match &change[..1] {
            "+" => mode |= bits,
            "-" => mode &= !bits,
            _ => mode = (mode & !classes) | bits,
        }
    }
    Some(mode)
}

enum FindTest {
    Name(String),
    Type(char),
    User(String),
    /// Every one of these bits must be set.
    PermAll(u16),
    /// At least one of these bits must be set.
    PermAny(u16),
    PermExact(u16),
    Can(Access),
}

impl FindTest {
    fn parse_all(args: &[String]) -> Result<Vec<FindTest>, String> {
        let mut tests = Vec::new();
        let mut args = args.iter();
        while let Some(name) = args.next() {
            let mut value = || {
                args.next()
                    .cloned()
                    .ok_or_else(|| format!("missing argument to '{name}'"))
            };
            tests.push(match name.as_str() {
                "-name" => FindTest::Name(value()?),
                "-type" => FindTest::Type(value()?.chars().next().unwrap_or('f')),
                "-user" => FindTest::User(value()?),
                "-perm" => parse_perm(&value()?)?,
                "-writable" => FindTest::Can(Access::Write),
                "-readable" => FindTest::Can(Access::Read),
                "-executable" => FindTest::Can(Access::Execute),
                "-print" => continue,
                _ => return Err(format!("unknown test '{name}'")),
            });
        }
        Ok(tests)
    }

    fn accepts(&self, path: &str, node: &Node, who: &fs::Identity) -> bool {
        match self {
            FindTest::Name(pattern) => {
                let name: Vec<char> = fs::split_parent(path).1.chars().collect();
                let pattern: Vec<char> = pattern.chars().collect();
                matches_pattern(&pattern, &name)
            }
            FindTest::Type(letter) => match node.kind {
                NodeKind::Dir => *letter == 'd',
                NodeKind::Link(_) => *letter == 'l',
                NodeKind::Text(_) | NodeKind::Binary(_) | NodeKind::Data(_) => *letter == 'f',
            },
            FindTest::User(user) => node.owner == *user,
            FindTest::PermAll(bits) => node.mode & bits == *bits,
            FindTest::PermAny(bits) => node.mode & bits != 0,
            FindTest::PermExact(bits) => node.mode == *bits,
            FindTest::Can(access) => node.allows(who, *access),
        }
    }
}

fn parse_perm(text: &str) -> Result<FindTest, String> {
    let error = || format!("invalid mode '{text}'");
    let (kind, mode): (fn(u16) -> FindTest, &str) = match text.split_at_checked(1) {
        Some(("-", mode)) => (FindTest::PermAll, mode),
        Some(("/", mode)) => (FindTest::PermAny, mode),
        _ => (FindTest::PermExact, text),
    };
    if mode.is_empty() {
        return Err(error());
    }
    apply_mode(0, mode).map(kind).ok_or_else(error)
}

/// Matches `*` and `?`.
fn matches_pattern(pattern: &[char], name: &[char]) -> bool {
    match (pattern.split_first(), name.split_first()) {
        (None, None) => true,
        (Some(('*', rest)), _) => (0..=name.len()).any(|i| matches_pattern(rest, &name[i..])),
        (Some(('?', rest)), Some((_, tail))) => matches_pattern(rest, tail),
        (Some((a, rest)), Some((b, tail))) if a == b => matches_pattern(rest, tail),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chmod_modes() {
        assert_eq!(apply_mode(0o644, "+x"), Some(0o755));
        assert_eq!(apply_mode(0o644, "u+s"), Some(0o4644));
        assert_eq!(apply_mode(0o777, "go-w"), Some(0o755));
        assert_eq!(apply_mode(0, "4755"), Some(0o4755));
        assert_eq!(apply_mode(0, "u=s"), Some(0o4000));
        assert_eq!(apply_mode(0, "99"), None);
        assert_eq!(apply_mode(0, "u+z"), None);
        assert_eq!(apply_mode(0, "77777777"), None);
    }

    #[test]
    fn file_patterns() {
        let check = |pattern: &str, name: &str| {
            let pattern: Vec<char> = pattern.chars().collect();
            let name: Vec<char> = name.chars().collect();
            matches_pattern(&pattern, &name)
        };
        assert!(check("*.txt", "notes.txt"));
        assert!(check("n?tes*", "notes.txt"));
        assert!(!check("*.log", "notes.txt"));
    }
}
