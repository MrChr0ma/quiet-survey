//! Web applications. Routes read the simulated disk of their machine with the
//! rights of the web server, so a hole in a route is only a missing check.

use crate::fs::{FileSystem, FsError};
use crate::machine::Machine;

#[derive(Debug, Clone)]
pub struct WebApp {
    /// Account that runs the web server.
    pub run_as: String,
    pub server: String,
    pub routes: Vec<Route>,
}

#[derive(Debug, Clone)]
pub struct Route {
    pub path: String,
    pub handler: Handler,
}

#[derive(Debug, Clone)]
pub enum Handler {
    /// Always serves the same file.
    Static { file: String },
    /// Serves `folder/<value of param>`. Nobody checks that the result is still
    /// inside the folder: this is a local file inclusion.
    FileParam { param: String, folder: String },
}

pub struct Response {
    pub status: &'static str,
    pub body: String,
}

/// An address split into the parts the game cares about.
#[derive(Debug, PartialEq, Eq)]
pub struct Url {
    pub host: String,
    pub port: u16,
    pub path: String,
    pub query: Vec<(String, String)>,
}

impl Url {
    pub fn parse(text: &str) -> Result<Url, String> {
        let rest = match text.split_once("://") {
            Some(("http", rest)) => rest,
            Some((scheme, _)) => return Err(format!("(1) Protocol \"{scheme}\" not supported")),
            None => text,
        };
        let rest = rest.split('#').next().unwrap_or(rest);
        let end = rest.find(['/', '?']).unwrap_or(rest.len());
        let (authority, tail) = rest.split_at(end);
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) => match port.parse() {
                Ok(port) => (host, port),
                Err(_) => return Err("(3) URL rejected: bad port number".to_string()),
            },
            None => (authority, 80),
        };
        if host.is_empty() {
            return Err("(3) URL rejected: no host part in the URL".to_string());
        }
        let (path, query) = tail.split_once('?').unwrap_or((tail, ""));
        Ok(Url {
            host: host.to_string(),
            port,
            path: if path.is_empty() {
                "/".to_string()
            } else {
                decode(path)
            },
            query: query
                .split('&')
                .filter(|pair| !pair.is_empty())
                .map(|pair| {
                    let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
                    (decode(key), decode(&value.replace('+', " ")))
                })
                .collect(),
        })
    }

    /// True when the request would stand out in the logs of the target.
    pub fn looks_like_an_attack(&self) -> bool {
        const MARKS: [&str; 7] = ["..", "'", "\"", ";", "{{", "$(", "/etc/"];
        self.query
            .iter()
            .any(|(_, value)| MARKS.iter().any(|mark| value.contains(mark)))
    }
}

/// Decodes `%2e` and friends. Anything invalid is kept as it is.
fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut result = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |at: usize| bytes.get(at).and_then(|b| char::from(*b).to_digit(16));
        if bytes[i] == b'%'
            && let (Some(high), Some(low)) = (hex(i + 1), hex(i + 2))
        {
            result.push((high * 16 + low) as u8);
            i += 3;
            continue;
        }
        result.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&result).into_owned()
}

impl WebApp {
    pub fn respond(&self, machine: &Machine, url: &Url) -> Response {
        let Some(route) = self.routes.iter().find(|r| r.path == url.path) else {
            return page("404 Not Found", "<h1>Not Found</h1>");
        };
        match &route.handler {
            Handler::Static { file } => self.serve(machine, file),
            Handler::FileParam { param, folder } => {
                match url.query.iter().find(|(key, _)| key == param) {
                    Some((_, value)) if !value.is_empty() => {
                        self.serve(machine, &format!("{folder}/{value}"))
                    }
                    _ => page(
                        "400 Bad Request",
                        &format!("<h1>Bad Request</h1>\n<p>Missing parameter: {param}</p>"),
                    ),
                }
            }
        }
    }

    fn serve(&self, machine: &Machine, path: &str) -> Response {
        let disk: &FileSystem = &machine.fs;
        match disk.read_text(path, &machine.identity(&self.run_as)) {
            Ok(body) => Response {
                status: "200 OK",
                body,
            },
            // The error page repeats the path it tried: careless, and helpful.
            Err(error) => {
                let status = match error {
                    FsError::NotFound | FsError::NotDir => "404 Not Found",
                    FsError::Denied => "403 Forbidden",
                    FsError::IsDir | FsError::NotPermitted | FsError::LinkLoop => {
                        "500 Internal Server Error"
                    }
                };
                let text = format!("<p>open({path}): {}</p>", error.message());
                page(status, &text)
            }
        }
    }
}

fn page(status: &'static str, body: &str) -> Response {
    Response {
        status,
        body: body.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_are_split_and_decoded() {
        let url = Url::parse("http://10.0.0.1:8080/docs?page=%2e%2e/a&x=1").expect("valid");
        assert_eq!((url.host.as_str(), url.port), ("10.0.0.1", 8080));
        assert_eq!(url.query[0], ("page".to_string(), "../a".to_string()));
        assert!(url.looks_like_an_attack());
        assert_eq!(Url::parse("10.0.0.1").expect("valid").path, "/");
    }

    #[test]
    fn odd_urls_do_not_panic() {
        for text in ["", "http://", "ftp://a", "http://a:zz/", "a?%", "a?%é=%f"] {
            let _ = Url::parse(text);
        }
    }
}
