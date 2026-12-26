//! The smallest web server that the real Git can talk to.

use nbk_driver::{Ask, Body};
use std::io::{BufRead, BufReader, Read, Write};

/// Gives whatever answers requests an address. Bodies are read whole, which the
/// server does not do.
pub fn open(mut answer: impl FnMut(Ask) -> (u16, Vec<u8>) + Send + 'static) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/code.git", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut to = stream.try_clone().unwrap();
            let mut from = BufReader::new(stream);
            let mut lines = Vec::new();
            loop {
                let mut line = String::new();
                from.read_line(&mut line).unwrap();
                if line.trim().is_empty() {
                    break;
                }
                lines.push(line.trim().to_owned());
            }
            let Some(first) = lines.first().cloned() else {
                continue;
            };
            let words: Vec<_> = first.split(' ').collect();
            let headers: Vec<_> = lines[1..]
                .iter()
                .filter_map(|l| l.split_once(": "))
                .collect();
            let headers: Vec<_> = headers
                .iter()
                .map(|(n, v)| (n.to_lowercase(), (*v).to_owned()))
                .collect();
            let field = |name: &str| {
                headers
                    .iter()
                    .find(|(n, _)| n == name)
                    .map(|(_, v)| v.clone())
            };
            let mut body = Vec::new();
            if let Some(length) = field("content-length") {
                from.by_ref()
                    .take(length.parse().unwrap())
                    .read_to_end(&mut body)
                    .unwrap();
            } else if field("transfer-encoding").is_some() {
                loop {
                    let mut line = String::new();
                    from.read_line(&mut line).unwrap();
                    let length = u64::from_str_radix(line.trim(), 16).unwrap();
                    from.by_ref().take(length).read_to_end(&mut body).unwrap();
                    from.read_line(&mut line).unwrap();
                    if length == 0 {
                        break;
                    }
                }
            }
            let path = words[1].trim_start_matches("/code.git/");
            let (path, query) = path.split_once('?').unwrap_or((path, ""));
            let ask = Ask {
                method: words[0].into(),
                path: path.into(),
                query: query.into(),
                headers,
                body: Body::of(body),
            };
            let (status, answer) = answer(ask);
            // Everybody's own repository is below the shared one.
            let path = path.trim_start_matches("unfinished/");
            let kind = "application/x-git-".to_owned()
                + match (path, query) {
                    ("info/refs", q) => {
                        q.trim_start_matches("service=git-").to_owned() + "-advertisement"
                    }
                    (path, _) => path.trim_start_matches("git-").to_owned() + "-result",
                }
                .as_str();
            let head = format!(
                "HTTP/1.1 {status} OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                answer.len()
            );
            let _ = to
                .write_all(head.as_bytes())
                .and_then(|()| to.write_all(&answer));
        }
    });
    address
}
