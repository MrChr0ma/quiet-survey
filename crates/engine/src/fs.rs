//! A small Unix file system: owners, groups, permission bits, symbolic links.

use std::collections::BTreeMap;

use crate::data::Data;
use crate::program::Program;

pub const SUID: u16 = 0o4000;

/// Who is asking. `groups` contains the primary group too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub user: String,
    pub groups: Vec<String>,
}

impl Identity {
    pub fn is_root(&self) -> bool {
        self.user == "root"
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeKind {
    Dir,
    Text(String),
    Binary(Program),
    Data(Data),
    Link(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub owner: String,
    pub group: String,
    pub mode: u16,
    pub kind: NodeKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
    Execute,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FsError {
    NotFound,
    Denied,
    IsDir,
    NotDir,
    NotPermitted,
    LinkLoop,
}

impl FsError {
    pub fn message(self) -> &'static str {
        match self {
            FsError::NotFound => "No such file or directory",
            FsError::Denied => "Permission denied",
            FsError::IsDir => "Is a directory",
            FsError::NotDir => "Not a directory",
            FsError::NotPermitted => "Operation not permitted",
            FsError::LinkLoop => "Too many levels of symbolic links",
        }
    }
}

/// Maps an absolute path without a trailing slash to its node. A `BTreeMap`
/// keeps paths sorted, so listings always come out in the same order.
#[derive(Debug, Clone, Default)]
pub struct FileSystem {
    nodes: BTreeMap<String, Node>,
}

/// Makes a path absolute. `..` is kept here, and handled in `resolve`.
pub fn absolute(cwd: &str, path: &str) -> String {
    if path.starts_with('/') {
        path.to_string()
    } else {
        format!("{cwd}/{path}")
    }
}

/// Splits `/a/b/c` into (`/a/b`, `c`).
pub fn split_parent(path: &str) -> (&str, &str) {
    match path.rsplit_once('/') {
        Some(("", name)) => ("/", name),
        Some((parent, name)) => (parent, name),
        None => ("/", path),
    }
}

pub fn join(dir: &str, name: &str) -> String {
    if dir == "/" {
        format!("/{name}")
    } else {
        format!("{dir}/{name}")
    }
}

impl Node {
    pub fn allows(&self, who: &Identity, access: Access) -> bool {
        let bit = match access {
            Access::Read => 4,
            Access::Write => 2,
            Access::Execute => 1,
        };
        if who.is_root() {
            // Root still needs at least one execute bit to run a file.
            let is_dir = matches!(self.kind, NodeKind::Dir);
            return access != Access::Execute || is_dir || self.mode & 0o111 != 0;
        }
        let shift = if self.owner == who.user {
            6
        } else if who.groups.contains(&self.group) {
            3
        } else {
            0
        };
        (self.mode >> shift) & bit != 0
    }

    pub fn is_dir(&self) -> bool {
        matches!(self.kind, NodeKind::Dir)
    }

    pub fn is_suid(&self) -> bool {
        self.mode & SUID != 0
    }

    /// `-rwsr-xr-x`, as `ls -l` prints it.
    pub fn mode_string(&self) -> String {
        let mut text = String::new();
        text.push(match self.kind {
            NodeKind::Dir => 'd',
            NodeKind::Link(_) => 'l',
            NodeKind::Text(_) | NodeKind::Binary(_) | NodeKind::Data(_) => '-',
        });
        for shift in [6, 3, 0] {
            let bits = self.mode >> shift;
            text.push(if bits & 4 != 0 { 'r' } else { '-' });
            text.push(if bits & 2 != 0 { 'w' } else { '-' });
            let run = bits & 1 != 0;
            let special = match shift {
                6 if self.is_suid() => Some('s'),
                0 if self.mode & 0o1000 != 0 => Some('t'),
                _ => None,
            };
            text.push(match (special, run) {
                (Some(letter), true) => letter,
                (Some(letter), false) => letter.to_ascii_uppercase(),
                (None, true) => 'x',
                (None, false) => '-',
            });
        }
        text
    }

    pub fn size(&self) -> usize {
        match &self.kind {
            NodeKind::Dir => 4096,
            NodeKind::Text(text) => text.len(),
            NodeKind::Binary(_) => 16_048,
            NodeKind::Data(data) => data.size(),
            NodeKind::Link(target) => target.len(),
        }
    }
}

impl FileSystem {
    /// Adds a node without any check, and creates missing parents as root.
    /// Used to build machines, never by the player's commands.
    pub fn install(&mut self, path: &str, owner: &str, mode: u16, kind: NodeKind) {
        let (parent, _) = split_parent(path);
        if path != "/" && !self.nodes.contains_key(parent) {
            self.install(parent, "root", 0o755, NodeKind::Dir);
        }
        let node = Node {
            owner: owner.to_string(),
            group: owner.to_string(),
            mode,
            kind,
        };
        self.nodes.insert(path.to_string(), node);
    }

    pub fn install_text(&mut self, path: &str, owner: &str, mode: u16, text: &str) {
        self.install(path, owner, mode, NodeKind::Text(text.to_string()));
    }

    pub fn set_group(&mut self, path: &str, group: &str) {
        if let Some(node) = self.nodes.get_mut(path) {
            node.group = group.to_string();
        }
    }

    /// Every path of the disk with its node.
    pub fn all(&self) -> impl Iterator<Item = (&String, &Node)> {
        self.nodes.iter()
    }

    pub fn node(&self, real_path: &str) -> Option<&Node> {
        self.nodes.get(real_path)
    }

    /// Walks a path one component at a time, like a real kernel: every folder on
    /// the way must exist and be traversable, and links are followed.
    /// The last component may be missing, so that files can be created.
    fn walk(&self, path: &str, who: &Identity, follow_last: bool) -> Result<String, FsError> {
        let mut todo: Vec<String> = components(path);
        let mut here = "/".to_string();
        let mut links = 0;
        while let Some(name) = todo.pop() {
            let dir = self.nodes.get(&here).ok_or(FsError::NotFound)?;
            if !dir.is_dir() {
                return Err(FsError::NotDir);
            }
            if !dir.allows(who, Access::Execute) {
                return Err(FsError::Denied);
            }
            if name == ".." {
                here = split_parent(&here).0.to_string();
                continue;
            }
            let next = join(&here, &name);
            match self.nodes.get(&next).map(|node| &node.kind) {
                Some(NodeKind::Link(target)) if follow_last || !todo.is_empty() => {
                    links += 1;
                    if links > 8 {
                        return Err(FsError::LinkLoop);
                    }
                    if target.starts_with('/') {
                        here = "/".to_string();
                    }
                    todo.extend(components(target));
                }
                Some(_) => here = next,
                None if todo.is_empty() => here = next,
                None => return Err(FsError::NotFound),
            }
        }
        Ok(here)
    }

    /// Finds an existing node and its real path.
    pub fn find(&self, path: &str, who: &Identity) -> Result<(String, &Node), FsError> {
        let real = self.walk(path, who, true)?;
        let node = self.nodes.get(&real).ok_or(FsError::NotFound)?;
        Ok((real, node))
    }

    pub fn read_text(&self, path: &str, who: &Identity) -> Result<String, FsError> {
        let (_, node) = self.find(path, who)?;
        if !node.is_dir() && !node.allows(who, Access::Read) {
            return Err(FsError::Denied);
        }
        match &node.kind {
            NodeKind::Dir => Err(FsError::IsDir),
            NodeKind::Text(text) => Ok(text.clone()),
            NodeKind::Binary(program) => Ok(program.raw_content()),
            NodeKind::Data(data) => Ok(data.raw_content()),
            NodeKind::Link(_) => Err(FsError::LinkLoop),
        }
    }

    /// Names inside a folder, sorted.
    pub fn list(&self, path: &str, who: &Identity) -> Result<Vec<String>, FsError> {
        let (real, node) = self.find(path, who)?;
        if !node.is_dir() {
            return Err(FsError::NotDir);
        }
        if !node.allows(who, Access::Read) {
            return Err(FsError::Denied);
        }
        Ok(self.children(&real))
    }

    /// Same as `list`, without permission checks and for a real path.
    pub fn children(&self, real: &str) -> Vec<String> {
        let prefix = if real == "/" {
            "/".to_string()
        } else {
            format!("{real}/")
        };
        self.nodes
            .range(prefix.clone()..)
            .take_while(|(path, _)| path.starts_with(&prefix))
            .filter_map(|(path, _)| {
                let name = &path[prefix.len()..];
                (!name.is_empty() && !name.contains('/')).then(|| name.to_string())
            })
            .collect()
    }

    /// Creates or replaces a file. An existing file keeps its owner and mode,
    /// which is what makes a writable root script dangerous.
    pub fn write(&mut self, path: &str, who: &Identity, kind: NodeKind) -> Result<(), FsError> {
        let real = self.walk(path, who, true)?;
        if let Some(node) = self.nodes.get_mut(&real) {
            if node.is_dir() {
                return Err(FsError::IsDir);
            }
            if !node.allows(who, Access::Write) {
                return Err(FsError::Denied);
            }
            node.kind = kind;
            return Ok(());
        }
        self.create(&real, who, 0o644, kind)
    }

    pub fn append(&mut self, path: &str, who: &Identity, extra: &str) -> Result<(), FsError> {
        let old = match self.find(path, who) {
            Ok((_, node)) => match &node.kind {
                NodeKind::Text(text) => text.clone(),
                NodeKind::Binary(program) => program.raw_content(),
                NodeKind::Data(data) => data.raw_content(),
                NodeKind::Dir | NodeKind::Link(_) => return Err(FsError::IsDir),
            },
            Err(FsError::NotFound) => String::new(),
            Err(error) => return Err(error),
        };
        self.write(path, who, NodeKind::Text(old + extra))
    }

    fn create(
        &mut self,
        real: &str,
        who: &Identity,
        mode: u16,
        kind: NodeKind,
    ) -> Result<(), FsError> {
        let (parent, _) = split_parent(real);
        let dir = self.nodes.get(parent).ok_or(FsError::NotFound)?;
        if !dir.is_dir() {
            return Err(FsError::NotDir);
        }
        if !dir.allows(who, Access::Write) {
            return Err(FsError::Denied);
        }
        self.install(real, &who.user, mode, kind);
        Ok(())
    }

    pub fn make_dir(&mut self, path: &str, who: &Identity) -> Result<bool, FsError> {
        let real = self.walk(path, who, true)?;
        if self.nodes.contains_key(&real) {
            return Ok(false);
        }
        self.create(&real, who, 0o755, NodeKind::Dir)?;
        Ok(true)
    }

    pub fn remove(&mut self, path: &str, who: &Identity) -> Result<(), FsError> {
        let real = self.walk(path, who, false)?;
        let node = self.nodes.get(&real).ok_or(FsError::NotFound)?;
        if node.is_dir() {
            return Err(FsError::IsDir);
        }
        let (parent, _) = split_parent(&real);
        let dir = self.nodes.get(parent).ok_or(FsError::NotFound)?;
        if !dir.allows(who, Access::Write) {
            return Err(FsError::Denied);
        }
        // The sticky bit (as on /tmp) protects other people's files.
        let sticky = dir.mode & 0o1000 != 0;
        if sticky && !who.is_root() && node.owner != who.user && dir.owner != who.user {
            return Err(FsError::NotPermitted);
        }
        self.nodes.remove(&real);
        Ok(())
    }

    pub fn set_mode(&mut self, path: &str, who: &Identity, mode: u16) -> Result<(), FsError> {
        let (real, _) = self.find(path, who)?;
        let node = self.nodes.get_mut(&real).ok_or(FsError::NotFound)?;
        if !who.is_root() && node.owner != who.user {
            return Err(FsError::NotPermitted);
        }
        node.mode = mode;
        Ok(())
    }
}

/// Components of a path in reverse order, so that `pop` gives the next one.
fn components(path: &str) -> Vec<String> {
    path.split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .rev()
        .map(str::to_string)
        .collect()
}
