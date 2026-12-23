//! The six ways to start. Like the rest of the solver, this only reads the screen.

use crate::{Solver, Step, shown};

impl Solver {
    /// Works out where to start. Returns the name or the address of the first
    /// public server, reachable from the current shell.
    pub(crate) fn find_door(&mut self) -> Step<String> {
        let briefing = shown(&self.game.briefing());
        let domain = briefing
            .split(['(', ')'])
            .nth(1)
            .ok_or("no domain in the briefing")?
            .to_string();
        let files = self.run("ls lead");
        let note = self.run("cat lead/note.txt");
        let file = |end: &str| {
            let mut names = files.split_whitespace();
            names.find(|name| name.ends_with(end)).map(str::to_string)
        };
        if let Some(name) = file(".pcap") {
            self.read_capture(&name, &domain)
        } else if file(".sh").is_some() {
            self.knock(&domain)
        } else if let Some(name) = [".jpg", ".pdf", ".eml"].into_iter().find_map(file) {
            self.search_file(&name, &domain)
        } else if note.contains("name server") {
            self.question_name_server(&note, &domain)
        } else if note.contains("bait") {
            self.compare_keys(&note)
        } else {
            self.cross_box(&note)
        }
    }

    fn read_capture(&mut self, file: &str, domain: &str) -> Step<String> {
        let text = self.run(&format!("tcpdump -A -r lead/{file}"));
        if let Some((name, _)) = site(&text, domain) {
            return Ok(name);
        }
        // No name with its port: the answer of a name server gives the address.
        text.lines()
            .find(|line| line.contains(domain) && line.contains(". A "))
            .and_then(|line| line.split_whitespace().last())
            .map(str::to_string)
            .ok_or("nothing about the target in the capture".to_string())
    }

    fn knock(&mut self, domain: &str) -> Step<String> {
        let script = self.run("cat lead/knock.sh");
        let (name, _) = site(&script, domain).ok_or("no address in the script")?;
        let line = script
            .lines()
            .find_map(|line| line.strip_prefix("knock "))
            .ok_or("no knock in the script")?;
        let wanted: Vec<&str> = line.split_whitespace().skip(1).collect();
        let known = wanted.iter().find(|port| **port != "????");
        let known = known.ok_or("no known port")?;
        let field = |line: &str, name: &str| -> Option<String> {
            let value = line.split(name).nth(1)?.split_whitespace().next()?;
            Some(value.to_string())
        };
        let hits = self.run(&format!("grep DPT={known} lead/firewall.log"));
        for visitor in hits.lines().filter_map(|line| field(line, "SRC=")) {
            let log = self.run(&format!("grep 'SRC={visitor} ' lead/firewall.log"));
            let ports: Vec<String> = log.lines().filter_map(|l| field(l, "DPT=")).collect();
            let followed = ports.len() == wanted.len()
                && (ports.iter().zip(&wanted)).all(|(port, w)| *w == "????" || port == w);
            if followed {
                self.run(&format!("knock {name} {}", ports.join(" ")));
                return Ok(name);
            }
        }
        Err("nobody followed the script".to_string())
    }

    fn search_file(&mut self, file: &str, domain: &str) -> Step<String> {
        for tool in ["exiftool", "strings"] {
            let text = self.run(&format!("{tool} lead/{file}"));
            if let Some((name, _)) = site(&text, domain) {
                return Ok(name);
            }
            let is_coded = |word: &&str| word.len() > 40 && !word.contains([':', '.', '-']);
            if let Some(block) = text.split_whitespace().find(is_coded) {
                let text = self.run(&format!("echo {block} | base64 -d"));
                if let Some((name, _)) = site(&text, domain) {
                    return Ok(name);
                }
            }
        }
        Err("nothing in the file".to_string())
    }

    fn question_name_server(&mut self, note: &str, domain: &str) -> Step<String> {
        let server = address(note).ok_or("no address in the note")?;
        let main = self.run(&format!("dig @{server} {domain} ANY"));
        let zone = main
            .split("moved to ")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .ok_or("no other zone")?;
        let text = self.run(&format!("dig @{server} {zone} AXFR"));
        let records: Vec<Vec<&str>> = text
            .lines()
            .map(|line| line.split_whitespace().collect())
            .filter(|words: &Vec<&str>| words.len() > 4)
            .collect();
        let bare = |name: &str| name.trim_matches(['.', '"']).to_string();
        for words in &records {
            if words[3] == "SRV" {
                return Ok(bare(words[words.len() - 1]));
            }
            if words[3] == "TXT" && words.contains(&"listens") {
                // Said about the record itself, or about another name.
                let about = bare(words[4]);
                if !about.ends_with(zone) {
                    return Ok(bare(words[0]));
                }
                let alias = |words: &&Vec<&str>| words[3] == "CNAME" && bare(words[0]) == about;
                let target = records.iter().find(alias).ok_or("no such name")?;
                return Ok(bare(target[4]));
            }
        }
        Err("no record gives a port".to_string())
    }

    fn compare_keys(&mut self, note: &str) -> Step<String> {
        let range = note
            .split_whitespace()
            .find(|word| word.contains(".0/24"))
            .ok_or("no range in the note")?
            .trim_end_matches(',');
        let found = self.sweep(range)?;
        let known = if note.contains("known_hosts") {
            self.run("cat lead/known_hosts")
        } else {
            String::new()
        };
        let text = self.run(&format!("ssh-keyscan {}", found.join(" ")));
        let lines: Vec<&str> = text.lines().collect();
        // Address, version, key.
        let servers: Vec<(&str, &str, &str)> = lines
            .as_chunks::<2>()
            .0
            .iter()
            .filter_map(|pair| {
                let (ip, key) = pair[1].split_once(" ssh-ed25519 ")?;
                Some((ip, pair[0].split(" SSH-").nth(1)?, key))
            })
            .collect();
        let alone = |value: &str, pick: fn(&(&str, &str, &str)) -> String| {
            servers.iter().filter(|s| pick(s) == value).count() == 1
        };
        let version = |s: &(&str, &str, &str)| s.1.to_string();
        let key = |s: &(&str, &str, &str)| s.2.to_string();
        let same_version = servers.iter().all(|s| s.1 == servers[0].1);
        let real: Vec<&str> = servers
            .iter()
            .filter(|server| {
                if !known.is_empty() {
                    known.contains(server.2)
                } else if same_version {
                    alone(server.2, key)
                } else {
                    alone(server.1, version)
                }
            })
            .map(|server| server.0)
            .collect();
        match real[..] {
            [ip] => Ok(ip.to_string()),
            _ => Err(format!("{} machines look real", real.len())),
        }
    }

    fn cross_box(&mut self, note: &str) -> Step<String> {
        let ip = address(note).ok_or("no address in the note")?;
        let mut page = self.run(&format!("curl http://{ip}/"));
        // Follows what each page names, until an account shows up.
        for _ in 0..3 {
            let field = |name: &str| page.split(name).nth(1)?.split_whitespace().next();
            if let (Some(user), Some(password)) = (field("user: "), field("password: ")) {
                let password = password.to_string();
                let user = user.to_string();
                self.run(&format!("ssh {user}@{ip}"));
                self.run(&password);
                self.expect_prompt(&format!("{user}@"))?;
                let range = self.inner_range()?;
                let found = self.sweep(&range)?;
                return found.into_iter().next().ok_or("nothing behind".to_string());
            }
            let next = if page.contains("robots.txt") {
                "/robots.txt".to_string()
            } else if let Some(path) = field("Disallow: ") {
                path.to_string()
            } else if page.contains("Index of ") {
                "/backup/settings.old".to_string()
            } else if page.contains("/backup/") {
                "/backup/".to_string()
            } else {
                let link = page
                    .split("href=\"")
                    .nth(1)
                    .and_then(|l| l.split('"').next());
                link.ok_or("no path on the page")?.to_string()
            };
            page = self.run(&format!("curl http://{ip}{next}"));
        }
        Err("no account on the box".to_string())
    }
}

/// The first `name:port` of the domain in a text.
fn site(text: &str, domain: &str) -> Option<(String, u16)> {
    text.split(|c: char| c.is_whitespace() || "<>()/\"".contains(c))
        .filter_map(|word| word.rsplit_once(':'))
        .filter(|(name, _)| name.ends_with(domain))
        .find_map(|(name, port)| Some((name.to_string(), port.parse().ok()?)))
}

/// The first full address in a text.
fn address(text: &str) -> Option<String> {
    text.split_whitespace()
        .map(|word| word.trim_end_matches(['.', ',']))
        .find(|word| {
            word.split('.').count() == 4 && word.split('.').all(|n| n.parse::<u8>().is_ok())
        })
        .map(str::to_string)
}
