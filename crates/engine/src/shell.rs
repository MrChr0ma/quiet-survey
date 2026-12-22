//! Runs parsed commands: variables, redirections, PATH lookup, scripts, SUID.

use crate::config::Noise;
use crate::fs::{Access, FsError, Identity, NodeKind, absolute};
use crate::game::{Game, LineKind, Process, Question};
use crate::parser::{self, Redirect, Simple, Stream};
use crate::program::Program;

const MAX_DEPTH: usize = 12;

/// Lines written by a command, before redirections are applied.
#[derive(Default)]
pub struct Output {
    lines: Vec<(Channel, String)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Channel {
    Out,
    Err,
    Notice,
}

impl Output {
    /// Prints a text, which may hold several lines.
    pub fn print(&mut self, text: impl AsRef<str>) {
        for line in text.as_ref().lines() {
            self.lines.push((Channel::Out, line.to_string()));
        }
    }

    pub fn error(&mut self, text: impl Into<String>) {
        self.lines.push((Channel::Err, text.into()));
    }

    /// A message from the game itself. It ignores redirections.
    pub fn notice(&mut self, text: impl Into<String>) {
        self.lines.push((Channel::Notice, text.into()));
    }
}

impl Game {
    pub(crate) fn run_typed_line(&mut self, line: &str) {
        let index = self.sessions.len() - 1;
        let mut process = self.sessions[index].clone();
        let mut output = Output::default();
        self.run_line(&mut process, line, &mut output);
        // The session may be gone (exit) or have a new one above it (ssh, sh).
        if let Some(session) = self.sessions.get_mut(index) {
            *session = process;
        }
        self.show(output);
    }

    fn show(&mut self, output: Output) {
        for (channel, text) in output.lines {
            let kind = match channel {
                Channel::Out => LineKind::Output,
                Channel::Err => LineKind::Error,
                Channel::Notice => LineKind::Notice,
            };
            self.say(kind, text);
        }
    }

    /// Runs a line. Returns whether the last command worked.
    pub(crate) fn run_line(&mut self, process: &mut Process, line: &str, out: &mut Output) -> bool {
        let commands = match parser::parse(line) {
            Ok(commands) => commands,
            Err(message) => {
                out.error(format!("sh: {message}"));
                return false;
            }
        };
        let sessions = self.sessions.len();
        let mut success = true;
        for command in commands {
            if command.needs_success && !success {
                continue;
            }
            success = self.run_simple(process, &command, out);
            // A new shell or a question takes over from here.
            if self.sessions.len() != sessions || self.question.is_some() {
                break;
            }
        }
        success
    }

    fn run_simple(&mut self, process: &mut Process, command: &Simple, out: &mut Output) -> bool {
        let mut words: Vec<String> = command
            .words
            .iter()
            .map(|word| word.expand(&process.env))
            .collect();

        // Leading NAME=value pairs: for this command only, or for the shell when
        // nothing follows.
        let mut assignments = Vec::new();
        while let Some((name, value)) = words.first().and_then(|w| as_assignment(w)) {
            assignments.push((name, value));
            words.remove(0);
        }
        if words.is_empty() && command.redirects.is_empty() {
            process.env.extend(assignments);
            return true;
        }
        let saved = (!assignments.is_empty()).then(|| process.env.clone());
        process.env.extend(assignments);

        let mut local = Output::default();
        let mut success = match words.split_first() {
            Some((name, args)) => self.run_words(process, name, args, &mut local),
            None => true,
        };
        if let Some(env) = saved {
            process.env = env;
        }
        success &= self.redirect(process, &command.redirects, local, out);
        success
    }

    /// Sends each channel to a file or to the screen.
    fn redirect(
        &mut self,
        process: &Process,
        redirects: &[Redirect],
        local: Output,
        out: &mut Output,
    ) -> bool {
        let mut out_file: Option<(String, bool)> = None;
        let mut err_file: Option<(String, bool)> = None;
        for redirect in redirects {
            let target = redirect.target.expand(&process.env);
            match (redirect.stream, target.as_str()) {
                (Stream::Err, "&1") => err_file = out_file.clone(),
                (_, "&1" | "&2") => {}
                (Stream::Out, _) => out_file = Some((target, redirect.append)),
                (Stream::Err, _) => err_file = Some((target, redirect.append)),
                (Stream::Both, _) => {
                    out_file = Some((target, redirect.append));
                    err_file.clone_from(&out_file);
                }
            }
        }
        let mut out_text = String::new();
        let mut err_text = String::new();
        for (channel, line) in local.lines {
            match channel {
                Channel::Out if out_file.is_some() => out_text += &(line + "\n"),
                Channel::Err if err_file.is_some() => {
                    if err_file == out_file {
                        out_text += &(line + "\n");
                    } else {
                        err_text += &(line + "\n");
                    }
                }
                _ => out.lines.push((channel, line)),
            }
        }
        let same = err_file == out_file;
        let mut success = true;
        for (file, text) in [(out_file, out_text), (err_file.filter(|_| !same), err_text)] {
            if let Some((path, append)) = file {
                success &= self.save(process, &path, append, text, out);
            }
        }
        success
    }

    fn save(
        &mut self,
        process: &Process,
        path: &str,
        append: bool,
        text: String,
        out: &mut Output,
    ) -> bool {
        let full = absolute(&process.cwd, path);
        if full == "/dev/null" {
            return true;
        }
        let who = self.identity(process);
        let disk = &mut self.world.machines[process.host].fs;
        let result = if append {
            disk.append(&full, &who, &text)
        } else {
            disk.write(&full, &who, NodeKind::Text(text))
        };
        match result {
            Ok(()) => true,
            Err(error) => {
                out.error(format!("sh: {path}: {}", error.message()));
                false
            }
        }
    }

    pub(crate) fn identity(&self, process: &Process) -> Identity {
        self.machine(process.host).identity(&process.user)
    }

    fn run_words(
        &mut self,
        process: &mut Process,
        name: &str,
        args: &[String],
        out: &mut Output,
    ) -> bool {
        if let Some(success) = self.run_builtin(process, name, args, out) {
            return success;
        }
        let path = if name.contains('/') {
            absolute(&process.cwd, name)
        } else {
            match self.look_up(process, name) {
                Some(path) => path,
                None => {
                    out.error(format!("sh: {name}: command not found"));
                    return false;
                }
            }
        };
        self.execute(process, name, &path, args, out)
    }

    /// Searches PATH from left to right. The first match wins, which is what
    /// PATH hijacking relies on.
    pub(crate) fn look_up(&self, process: &Process, name: &str) -> Option<String> {
        let who = self.identity(process);
        let disk = &self.machine(process.host).fs;
        process
            .env
            .get("PATH")?
            .split(':')
            .map(|dir| absolute(&process.cwd, &format!("{dir}/{name}")))
            .find(|path| {
                disk.find(path, &who)
                    .is_ok_and(|(_, node)| !node.is_dir() && node.allows(&who, Access::Execute))
            })
    }

    /// Runs a file. A SUID file runs as its owner instead of the caller.
    pub(crate) fn execute(
        &mut self,
        process: &mut Process,
        name: &str,
        path: &str,
        args: &[String],
        out: &mut Output,
    ) -> bool {
        let who = self.identity(process);
        let found = self.machine(process.host).fs.find(path, &who);
        let node = match found {
            Ok((_, node)) if node.is_dir() => Err(FsError::IsDir),
            Ok((_, node)) if !node.allows(&who, Access::Execute) => Err(FsError::Denied),
            Ok((_, node)) => Ok(node.clone()),
            Err(error) => Err(error),
        };
        let node = match node {
            Ok(node) => node,
            Err(error) => {
                out.error(format!("sh: {name}: {}", error.message()));
                return false;
            }
        };
        if process.depth >= MAX_DEPTH {
            out.error(format!("sh: {name}: too many nested commands"));
            return false;
        }
        match &node.kind {
            // As on Linux, the SUID bit is ignored on scripts.
            NodeKind::Text(script) => {
                if !node.allows(&who, Access::Read) {
                    out.error(format!("sh: {name}: Permission denied"));
                    return false;
                }
                self.run_script(process, name, script, out)
            }
            NodeKind::Binary(program) => {
                let mut child = process.clone();
                child.depth += 1;
                if node.is_suid() && node.owner != process.user {
                    child.user.clone_from(&node.owner);
                }
                self.run_program(process, child, program, name, args, out)
            }
            NodeKind::Dir | NodeKind::Link(_) => false,
        }
    }

    pub(crate) fn run_script(
        &mut self,
        process: &Process,
        name: &str,
        script: &str,
        out: &mut Output,
    ) -> bool {
        if let Some(interpreter) = script.lines().next().and_then(|l| l.strip_prefix("#!"))
            && !interpreter.trim().ends_with("sh")
        {
            out.error(format!(
                "sh: {name}: {}: bad interpreter",
                interpreter.trim()
            ));
            return false;
        }
        let mut child = process.clone();
        child.depth += 1;
        let sessions = self.sessions.len();
        let mut success = true;
        for line in script.lines() {
            success = self.run_line(&mut child, line, out);
            if self.sessions.len() != sessions || self.question.is_some() {
                break;
            }
        }
        success
    }

    /// `caller` is the process that typed the command, `child` the new one,
    /// which may have gained another user through SUID.
    fn run_program(
        &mut self,
        caller: &Process,
        mut child: Process,
        program: &Program,
        name: &str,
        args: &[String],
        out: &mut Output,
    ) -> bool {
        match program {
            Program::Ls => self.ls(&child, args, out),
            Program::Cat => self.cat(&child, args, out),
            Program::Id => self.id(&child, args, out),
            Program::Whoami => {
                out.print(&child.user);
                true
            }
            Program::Hostname => {
                out.print(&self.machine(child.host).hostname);
                true
            }
            Program::Find => self.find(&child, args, out),
            Program::Strings => self.strings(&child, args, out),
            Program::Chmod => self.chmod(&child, args, out),
            Program::Cp => self.cp(&child, args, out),
            Program::Rm => self.rm(&child, args, out),
            Program::Mkdir => self.mkdir(&child, args, out),
            Program::Ip => self.ip(&child, args, out),
            Program::Curl => self.curl(&child, args, out),
            Program::Ssh => self.ssh(&child, args, out),
            Program::Su => self.su(caller, args, out),
            Program::Sudo => {
                let host = &self.machine(caller.host).hostname;
                out.error(format!(
                    "Sorry, user {} may not run sudo on {host}.",
                    caller.user
                ));
                false
            }
            Program::Shell => {
                // Real shells give up SUID rights unless they get "-p".
                if !args.iter().any(|a| a == "-p") {
                    child.user.clone_from(&caller.user);
                }
                self.start_shell(child, args, out)
            }
            Program::Inert => true,
            Program::Helper(helper) => {
                if child.user != caller.user {
                    self.charge(Noise::PrivilegedRun);
                }
                let sessions = self.sessions.len();
                let success = self.run_line(&mut child, &helper.command, out);
                if self.sessions.len() == sessions && success {
                    out.print(format!("{name}: {}", helper.done));
                }
                success
            }
        }
    }

    /// `sh`, `sh -c "command"` or `sh script`.
    fn start_shell(&mut self, mut child: Process, args: &[String], out: &mut Output) -> bool {
        let mut rest = args.iter().filter(|a| *a != "-p" && *a != "-i");
        match rest.next().map(String::as_str) {
            Some("-c") => match rest.next() {
                Some(line) => self.run_line(&mut child, line, out),
                None => {
                    out.error("sh: -c: option requires an argument");
                    false
                }
            },
            Some(option) if option.starts_with('-') => {
                out.error(format!("sh: {option}: invalid option"));
                false
            }
            Some(file) => {
                let who = self.identity(&child);
                let path = absolute(&child.cwd, file);
                match self.machine(child.host).fs.read_text(&path, &who) {
                    Ok(script) => self.run_script(&child, file, &script, out),
                    Err(error) => {
                        out.error(format!("sh: {file}: {}", error.message()));
                        false
                    }
                }
            }
            None if child.interactive => {
                let changed = self
                    .sessions
                    .last()
                    .is_some_and(|session| session.user != child.user);
                if changed {
                    self.charge(Noise::PrivilegeChange);
                }
                child.depth = 0;
                self.sessions.push(child);
                true
            }
            // Without a terminal, a shell with nothing to run just ends.
            None => true,
        }
    }

    fn su(&mut self, caller: &Process, args: &[String], out: &mut Output) -> bool {
        let user = args
            .iter()
            .find(|a| !a.starts_with('-'))
            .map_or("root", String::as_str);
        if self.machine(caller.host).account(user).is_none() {
            out.error(format!("su: user {user} does not exist"));
            return false;
        }
        if !caller.interactive {
            out.error("su: must be run from a terminal");
            return false;
        }
        if caller.user == "root" {
            self.open_session(caller.host, user);
        } else {
            self.question = Some(Question::SuPassword {
                user: user.to_string(),
            });
        }
        true
    }

    pub(crate) fn answer(&mut self, question: Question, input: &str) {
        match question {
            Question::SshPassword { user, host } => {
                let allowed = self
                    .machine(host)
                    .account(&user)
                    .is_some_and(|account| account.can_log_in && account.uid != 0);
                if allowed && self.machine(host).password_matches(&user, input) {
                    self.charge(Noise::Login);
                    self.open_session(host, &user);
                    let name = self.machine(host).hostname.clone();
                    self.say(LineKind::Output, format!("Welcome to {name}."));
                } else {
                    self.charge(Noise::LoginFailed);
                    self.say(LineKind::Error, "Permission denied, please try again.");
                }
            }
            Question::SuPassword { user } => {
                let host = self.sessions.last().map_or(0, |process| process.host);
                if self.machine(host).password_matches(&user, input) {
                    self.charge(Noise::PrivilegeChange);
                    self.open_session(host, &user);
                } else {
                    self.charge(Noise::LoginFailed);
                    self.say(LineKind::Error, "su: Authentication failure");
                }
            }
        }
    }
}

fn as_assignment(word: &str) -> Option<(String, String)> {
    let (name, value) = word.split_once('=')?;
    let valid = !name.is_empty()
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    valid.then(|| (name.to_string(), value.to_string()))
}
