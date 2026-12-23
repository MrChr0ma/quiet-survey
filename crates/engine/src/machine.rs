//! One simulated computer.
//!
//! Accounts are not stored in a separate list: they are read from the simulated
//! /etc/passwd, /etc/group and /etc/shadow. Changing those files really changes
//! who can log in.

use md5::{Digest, Md5};

use crate::fs::{FileSystem, Identity};
use crate::recon::DnsZone;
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
    Dns(Vec<DnsZone>),
    /// Listens, but offers nothing to do. Holds the name of the protocol.
    Other(&'static str),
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
            ServiceKind::Dns(_) => "domain",
            ServiceKind::Other(name) => name,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Machine {
    pub hostname: String,
    pub ip: String,
    /// Address on the network behind, for machines with two network cards.
    pub inner_ip: Option<String>,
    /// The name that the whole world can look up, if there is one.
    pub public_name: Option<String>,
    /// What its ssh server shows to prove who it is.
    pub host_key: String,
    pub zone: Zone,
    pub fs: FileSystem,
    pub services: Vec<Service>,
    /// Indexes of the machines that can be reached from this one.
    pub links: Vec<usize>,
    /// A trap: any visit warns the SOC.
    pub honeypot: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub name: String,
    pub uid: u32,
    pub home: String,
    pub can_log_in: bool,
}

impl Machine {
    pub fn system_file(&self, path: &str) -> String {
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

    pub fn has_address(&self, name: &str) -> bool {
        [&self.inner_ip, &self.public_name]
            .iter()
            .any(|known| known.as_deref() == Some(name))
            || self.ip == name
    }

    /// Commands the user may run as root, from /etc/sudoers.
    pub fn sudo_rules(&self, user: &str) -> Vec<String> {
        self.system_file("/etc/sudoers")
            .lines()
            .filter(|line| line.split_whitespace().next() == Some(user))
            .filter_map(|line| line.split_once('=').map(|(_, rule)| rule))
            .flat_map(|rule| {
                // Drops "(root)" and "NOPASSWD:".
                let commands = rule.rsplit([')', ':']).next().unwrap_or(rule);
                commands.split(',').map(|c| c.trim().to_string())
            })
            .filter(|command| !command.is_empty())
            .collect()
    }

    /// Compares a password with the MD5 hash stored in /etc/shadow.
    pub fn password_matches(&self, user: &str, password: &str) -> bool {
        self.system_file("/etc/shadow").lines().any(|line| {
            let mut fields = line.split(':');
            let same_user = fields.next() == Some(user);
            // An empty hash means an account without password, as on Linux.
            let hash = fields.next();
            same_user && (hash == Some("") || hash == Some(md5_hex(password).as_str()))
        })
    }
}

/// An ssh key that looks like a real one, always the same for a machine.
pub fn host_key(hostname: &str, ip: &str) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut key = "AAAAC3NzaC1lZDI1NTE5AAAAI".to_string();
    for part in 0..3 {
        let digest = Md5::digest(format!("{part} {hostname} {ip}").as_bytes());
        key.extend((digest.iter()).map(|byte| char::from(LETTERS[usize::from(byte % 64)])));
    }
    key.truncate(68);
    key
}

pub fn md5_hex(text: &str) -> String {
    Md5::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
