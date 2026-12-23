//! What happens when a binary file is executed.

/// A compiled program. Scripts are plain text files and do not appear here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Program {
    Ls,
    Cat,
    Id,
    Whoami,
    Hostname,
    Find,
    Strings,
    Chmod,
    Cp,
    Rm,
    Mkdir,
    Su,
    Sudo,
    Shell,
    Curl,
    Ssh,
    Ip,
    Grep,
    Ping,
    Tcpdump,
    Exiftool,
    Base64,
    Dig,
    Keyscan,
    Knock,
    /// Present on the system, but it does nothing useful in the game.
    Inert,
    Helper(Helper),
}

/// An in-house tool. It hands `command` to a shell, exactly like the C function
/// `system()`. If `command` starts with a bare name, the shell looks it up in
/// the caller's PATH: that is the whole vulnerability.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Helper {
    pub name: String,
    pub command: String,
    pub done: String,
}

impl Program {
    /// Readable text found inside the file, as `strings` prints it.
    pub fn strings(&self) -> Vec<String> {
        let mut found = vec![
            "/lib64/ld-linux-x86-64.so.2".to_string(),
            "libc.so.6".to_string(),
        ];
        match self {
            Program::Helper(helper) => {
                found.push("setuid".to_string());
                found.push("system".to_string());
                found.push(helper.command.clone());
                found.push(helper.done.clone());
                found.push(format!("{}.c", helper.name));
            }
            _ => {
                found.push("GNU coreutils".to_string());
                found.push("Usage: %s [OPTION]...".to_string());
            }
        }
        found.push(".symtab".to_string());
        found.push(".text".to_string());
        found
    }

    /// What `cat` shows for a compiled file: noise around the readable parts.
    pub fn raw_content(&self) -> String {
        format!("\u{7f}ELF?? {}??\n", self.strings().join("?? "))
    }
}
