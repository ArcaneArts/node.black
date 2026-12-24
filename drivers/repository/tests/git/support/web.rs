//! A very small web server that hosts one repository, so that the real `git`
//! can talk to it.

use nbk_repository::git::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

type Rule = dyn Fn(&Repo, &RefChange) -> std::result::Result<(), String> + Send + Sync;

pub struct Web {
    pub address: String,
    pub seen: Arc<Mutex<Seen>>,
}

/// What came by.
#[derive(Default)]
pub struct Seen {
    pub requests: Vec<String>,
    pub compressed: usize,
    pub pushed: Vec<RefChange>,
    pub errors: Vec<Error>,
}

/// Everything about a request except its body.
struct Head {
    method: String,
    path: String,
    query: String,
    fields: Vec<(String, String)>,
}

impl Head {
    fn read(from: &mut impl BufRead) -> Option<Self> {
        let mut line = String::new();
        from.read_line(&mut line).ok()?;
        let mut words = line.split_whitespace();
        let (method, target) = (words.next()?.to_owned(), words.next()?.to_owned());
        let (path, query) = target.split_once('?').unwrap_or((&target, ""));
        let mut fields = Vec::new();
        loop {
            let mut line = String::new();
            from.read_line(&mut line).ok()?;
            let Some((name, value)) = line.split_once(':') else {
                break;
            };
            fields.push((name.to_lowercase(), value.trim().to_owned()));
        }
        Some(Self {
            method,
            path: path.into(),
            query: query.into(),
            fields,
        })
    }
    fn field(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| &v[..])
    }
}

/// A body that comes in parts, each with its length before it.
struct Chunks<R> {
    from: R,
    left: usize,
    over: bool,
}

impl<R: BufRead> Read for Chunks<R> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        if self.left == 0 && !self.over {
            let mut line = String::new();
            self.from.read_line(&mut line)?;
            self.left = usize::from_str_radix(line.trim(), 16).unwrap_or(0);
            self.over = self.left == 0;
            if self.over {
                self.from.read_line(&mut line)?;
            }
        }
        let most = into.len().min(self.left);
        let read = self.from.read(&mut into[..most])?;
        self.left -= read;
        if self.left == 0 && !self.over {
            self.from.read_exact(&mut [0; 2])?;
        }
        Ok(read)
    }
}

impl Web {
    /// Hosts it until the test ends. `door` is how everyone is served, and
    /// `rule` decides about pushes.
    pub fn host(
        repo: &Arc<Repo>,
        door: Door,
        rule: impl Fn(&Repo, &RefChange) -> std::result::Result<(), String> + Send + Sync + 'static,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/code.git", listener.local_addr().unwrap());
        let seen = Arc::<Mutex<Seen>>::default();
        let (repo, rule) = (
            Arc::clone(repo),
            Arc::<Rule>::from(Box::new(rule) as Box<Rule>),
        );
        let notes = Arc::clone(&seen);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (repo, rule) = (Arc::clone(&repo), Arc::clone(&rule));
                let (notes, door) = (Arc::clone(&notes), door.clone());
                std::thread::spawn(move || {
                    if let Err(e) = serve(stream, &repo, &door, &rule, &notes) {
                        notes.lock().unwrap().errors.push(e);
                    }
                });
            }
        });
        Self { address, seen }
    }

    pub fn open(repo: &Arc<Repo>) -> Self {
        Self::host(repo, Door::new(Style::Ask), |_, _| Ok(()))
    }

    pub fn pushed(&self) -> Vec<RefChange> {
        std::mem::take(&mut self.seen.lock().unwrap().pushed)
    }
}

fn serve(
    stream: TcpStream,
    repo: &Arc<Repo>,
    door: &Door,
    rule: &Arc<Rule>,
    seen: &Mutex<Seen>,
) -> Result<()> {
    let mut to = stream.try_clone().unwrap();
    let mut from = BufReader::new(stream);
    let Some(head) = Head::read(&mut from) else {
        return Ok(());
    };
    seen.lock()
        .unwrap()
        .requests
        .push(format!("{} {}?{}", head.method, head.path, head.query));
    let door = Door {
        protocol: head.field("git-protocol").map(Into::into),
        ..door.clone()
    };
    if head.field("expect").is_some() {
        let _ = to.write_all(b"HTTP/1.1 100 Continue\r\n\r\n");
    }
    // Without a length, closing the connection is the end of the answer.
    let start = |to: &mut TcpStream, kind: &str| {
        let head = format!("HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nConnection: close\r\n\r\n");
        let _ = to.write_all(head.as_bytes());
    };
    if head.path.ends_with("/info/refs") {
        let name = head.query.trim_start_matches("service=");
        let Some(service) = Service::from_name(name) else {
            let _ = to.write_all(b"HTTP/1.1 403 Forbidden\r\nConnection: close\r\n\r\n");
            return Ok(());
        };
        let greeting = repo.greet(service, &door)?;
        start(&mut to, &service.greeting_type());
        let _ = to.write_all(&greeting);
        return Ok(());
    }
    let service = Service::from_name(head.path.rsplit('/').next().unwrap()).unwrap();
    assert_eq!(
        head.field("content-type"),
        Some(&service.question_type()[..])
    );
    let body: Box<dyn Read + Send> = match head.field("content-length") {
        Some(length) => Box::new(from.take(length.parse().unwrap())),
        None => Box::new(Chunks {
            from,
            left: 0,
            over: false,
        }),
    };
    let compressed = head.field("content-encoding") == Some("gzip");
    seen.lock().unwrap().compressed += usize::from(compressed);
    let body: Box<dyn Read + Send> = if compressed {
        Box::new(gunzip_box(body))
    } else {
        body
    };
    let session = match service {
        Service::Fetch => repo.fetch(&door)?,
        Service::Push => {
            let rule = Arc::clone(rule);
            repo.push(&door, move |repo, change| rule(repo, change))?
        }
    };
    start(&mut to, &service.answer_type());
    let pushed = session.answer(body, &mut to)?;
    seen.lock().unwrap().pushed.extend(pushed);
    Ok(())
}

fn gunzip_box(body: Box<dyn Read + Send>) -> impl Read + Send {
    gunzip(body)
}
