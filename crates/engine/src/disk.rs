//! The files that every simulated machine starts with.

use crate::fs::{FileSystem, NodeKind};
use crate::program::Program;
use crate::soc::{AUTH_LOG, LOG_MARK};

/// Files that every machine has.
pub fn base_disk(hostname: &str, people: &[(&str, u32)]) -> FileSystem {
    let mut disk = FileSystem::default();
    disk.install("/", "root", 0o755, NodeKind::Dir);
    for dir in [
        "/etc",
        "/home",
        "/opt",
        "/usr/local/bin",
        "/var/log",
        "/var/backups",
    ] {
        disk.install(dir, "root", 0o755, NodeKind::Dir);
    }
    disk.install("/root", "root", 0o700, NodeKind::Dir);
    disk.install("/tmp", "root", 0o1777, NodeKind::Dir);
    disk.install("/bin", "root", 0o777, NodeKind::Link("usr/bin".to_string()));
    disk.install_text("/etc/hostname", "root", 0o644, &format!("{hostname}\n"));

    let mut passwd = "root:x:0:0:root:/root:/bin/bash\n\
        daemon:x:1:1:daemon:/usr/sbin:/usr/sbin/nologin\n\
        www-data:x:33:33:www-data:/var/www:/usr/sbin/nologin\n"
        .to_string();
    for (name, uid) in people {
        passwd += &format!("{name}:x:{uid}:{uid}::/home/{name}:/bin/bash\n");
        disk.install(&format!("/home/{name}"), name, 0o750, NodeKind::Dir);
    }
    disk.install_text("/etc/passwd", "root", 0o644, &passwd);
    disk.install_text(
        "/etc/sudoers",
        "root",
        0o440,
        "# Managed by IT\nroot ALL=(ALL) ALL\n",
    );
    disk.install_text(
        "/etc/crontab",
        "root",
        0o644,
        "# minute hour day month weekday user command\n*/30 * * * * root /usr/bin/df -h\n",
    );
    disk.install_text(
        AUTH_LOG,
        "root",
        0o640,
        &format!("{LOG_MARK}\nsshd: listening on port 22\n"),
    );

    let programs = [
        ("ls", Program::Ls),
        ("cat", Program::Cat),
        ("id", Program::Id),
        ("whoami", Program::Whoami),
        ("hostname", Program::Hostname),
        ("find", Program::Find),
        ("strings", Program::Strings),
        ("chmod", Program::Chmod),
        ("cp", Program::Cp),
        ("rm", Program::Rm),
        ("mkdir", Program::Mkdir),
        ("sh", Program::Shell),
        ("bash", Program::Shell),
        ("curl", Program::Curl),
        ("ssh", Program::Ssh),
        ("ip", Program::Ip),
        ("grep", Program::Grep),
        ("ping", Program::Ping),
        ("tar", Program::Inert),
        ("gzip", Program::Inert),
        ("df", Program::Inert),
        ("systemctl", Program::Inert),
    ];
    for (name, program) in programs {
        disk.install(
            &format!("/usr/bin/{name}"),
            "root",
            0o755,
            NodeKind::Binary(program),
        );
    }
    for (name, program) in [
        ("su", Program::Su),
        ("sudo", Program::Sudo),
        ("passwd", Program::Inert),
    ] {
        disk.install(
            &format!("/usr/bin/{name}"),
            "root",
            0o4755,
            NodeKind::Binary(program),
        );
    }
    disk
}

/// Tools of the player, that no target has.
pub fn install_recon_tools(disk: &mut FileSystem) {
    for (name, program) in [
        ("tcpdump", Program::Tcpdump),
        ("exiftool", Program::Exiftool),
        ("base64", Program::Base64),
        ("dig", Program::Dig),
        ("ssh-keyscan", Program::Keyscan),
        ("knock", Program::Knock),
    ] {
        let path = format!("/usr/bin/{name}");
        disk.install(&path, "root", 0o755, NodeKind::Binary(program));
    }
}
