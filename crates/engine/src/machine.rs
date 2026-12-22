//! One simulated computer.
//!
//! Accounts are not stored in a separate list: they are read from the simulated
//! /etc/passwd, /etc/group and /etc/shadow. Changing those files really changes
//! who can log in.

use md5::{Digest, Md5};

use crate::fs::{FileSystem, Identity};
use crate::web::WebApp;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    Outside,
    Dmz,
    Internal,
    Core,
}

#[derive(Debug, Clone)]
pub enum ServiceKind {
    Ssh,
    Web(WebApp),
}

#[derive(Debug, Clone)]
pub struct Service {
    pub port: u16,
    pub banner: String,
    pub kind: ServiceKind,
}

impl Service {
    pub fn name(&self) -> &'static str {
        match self.kind {
            ServiceKind::Ssh => "ssh",
            ServiceKind::Web(_) => "http",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Machine {
    pub hostname: String,
    pub ip: String,
    pub zone: Zone,
    pub fs: FileSystem,
    pub services: Vec<Service>,
    /// Indexes of the machines that can be reached from this one.
    pub links: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub name: String,
    pub uid: u32,
    pub home: String,
    pub can_log_in: bool,
}

impl Machine {
    fn system_file(&self, path: &str) -> String {
        let root = Identity {
            user: "root".to_string(),
            groups: vec!["root".to_string()],
        };
        self.fs.read_text(path, &root).unwrap_or_default()
    }

    pub fn accounts(&self) -> Vec<Account> {
        self.system_file("/etc/passwd")
            .lines()
            .filter_map(|line| {
                let fields: Vec<&str> = line.split(':').collect();
                let [name, _, uid, _, _, home, shell] = fields.as_slice() else {
                    return None;
                };
                Some(Account {
                    name: name.to_string(),
                    uid: uid.parse().ok()?,
                    home: home.to_string(),
                    can_log_in: shell.ends_with("sh"),
                })
            })
            .collect()
    }

    pub fn account(&self, name: &str) -> Option<Account> {
        self.accounts().into_iter().find(|a| a.name == name)
    }

    /// The user's own group, plus the ones listed in /etc/group.
    pub fn identity(&self, user: &str) -> Identity {
        let mut groups = vec![user.to_string()];
        for line in self.system_file("/etc/group").lines() {
            let fields: Vec<&str> = line.split(':').collect();
            if let [group, _, _, members] = fields.as_slice()
                && *group != user
                && members.split(',').any(|m| m == user)
            {
                groups.push(group.to_string());
            }
        }
        Identity {
            user: user.to_string(),
            groups,
        }
    }

    /// Compares a password with the MD5 hash stored in /etc/shadow.
    pub fn password_matches(&self, user: &str, password: &str) -> bool {
        self.system_file("/etc/shadow").lines().any(|line| {
            let mut fields = line.split(':');
            fields.next() == Some(user) && fields.next() == Some(md5_hex(password).as_str())
        })
    }
}

pub fn md5_hex(text: &str) -> String {
    Md5::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
