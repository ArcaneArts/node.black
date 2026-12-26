//! Computers that do not do what they should: some give, and some take.

use crate::stage::{Computer, Office, film, meet, wait};
use nbk_core::op::{Answer, Meet, Near, Op};
use nbk_core::{Giver, NodeId};
use nbk_link::link::start_with;
use nbk_link::words::{Open, Who};
use nbk_link::{Coming, Heard, Link, Pair, Piece, Pipe, Public, Side, Stream, shake};
use nbk_sync::Server;
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::time::timeout;

const MB: usize = 1 << 20;
/// The same as in the crate.
const ROOM: usize = 1 << 20;

/// Whole messages over TCP, written once more by somebody who only read about it.
fn pipe(socket: TcpStream) -> Pipe {
    let (mut from, mut to) = socket.into_split();
    let (send, mut sent) = mpsc::channel::<Vec<u8>>(4);
    let (came, coming) = mpsc::channel(4);
    tokio::spawn(async move {
        while let Some(message) = sent.recv().await {
            let long = (message.len() as u16).to_be_bytes();
            if to.write_all(&[&long[..], &message].concat()).await.is_err() {
                return;
            }
        }
    });
    tokio::spawn(async move {
        while let Ok(long) = from.read_u16().await {
            let mut message = vec![0; long.into()];
            if from.read_exact(&mut message).await.is_err() || came.send(message).await.is_err() {
                return;
            }
        }
    });
    Pipe {
        to: send,
        from: coming,
    }
}

/// What one that gives does wrong.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Gives {
    /// It takes the connection, and says nothing at all.
    Silence,
    /// It says it has everything, and sends something else.
    Lies,
    /// It is right for a while, and then nothing more comes.
    Stalls,
    /// It hangs up in the middle.
    Ends,
    /// It says for ever that it is waiting too.
    Waits,
    /// It is right, and very slow.
    Crawls,
    /// The same, and says that it is waiting for the rest too.
    Drips,
}

/// Somebody with an account and a device, in the same room, who writes a program of
/// their own. It says that it has everything.
async fn giver(listener: TcpListener, key: Pair, film: Arc<Vec<u8>>, how: Gives) {
    loop {
        let Ok((socket, _)) = listener.accept().await else {
            return;
        };
        let (key, film) = (key.clone(), film.clone());
        tokio::spawn(async move {
            if how == Gives::Silence {
                let _held = socket;
                return std::future::pending::<()>().await;
            }
            let Ok(Coming::Back(shaken)) = shake::answer(pipe(socket), &key).await else {
                return;
            };
            let (link, mut heard) = start_with(shaken, Side::Server, 64, ROOM);
            while let Some(Heard::Opened(open, stream)) = heard.recv().await {
                let (film, link) = (film.clone(), link.clone());
                tokio::spawn(async move {
                    let from = open.ask["from"].as_u64().unwrap() as usize;
                    let whole = !matches!(how, Gives::Waits | Gives::Drips);
                    let has = json!({ "whole": whole, "have": film.len() });
                    let _ = stream.out.note(&has).await;
                    match how {
                        Gives::Silence => {}
                        Gives::Lies => drop(stream.out.send(&vec![7; film.len()]).await),
                        Gives::Stalls => {
                            drop(stream.out.send(&film[from..from + MB / 2]).await);
                            std::future::pending::<()>().await;
                        }
                        Gives::Ends => {
                            drop(stream.out.send(&film[from..from + MB / 2]).await);
                            link.hang_up();
                        }
                        Gives::Waits => loop {
                            tokio::time::sleep(Duration::from_millis(500)).await;
                            if stream.out.note(&has).await.is_err() {
                                return;
                            }
                        },
                        Gives::Crawls | Gives::Drips => {
                            for some in film[from..].chunks(2000) {
                                if stream.out.send(some).await.is_err() {
                                    return;
                                }
                                tokio::time::sleep(Duration::from_millis(100)).await;
                            }
                        }
                    }
                });
            }
        });
    }
}

/// How long one that wants a film waits for each of them, before the server has to
/// bring it. Nobody gets anything wrong from any of them.
#[test]
fn whoever_gives_something_wrong_costs_a_little_time() {
    let ways = [
        (Gives::Silence, 10),
        (Gives::Lies, 8),
        (Gives::Stalls, 14),
        (Gives::Ends, 8),
        (Gives::Waits, 38),
        (Gives::Crawls, 12),
        (Gives::Drips, 38),
    ];
    std::thread::scope(|all| {
        for (how, most) in ways {
            all.spawn(move || one_that_gives(how, Duration::from_secs(most)));
        }
    });
}

/// A computer with two processors takes longer for everything, and this runs beside
/// other tests.
fn patience(most: Duration) -> Duration {
    let many = std::thread::available_parallelism().map_or(1, usize::from);
    if many < 8 { most * 3 } else { most }
}

fn one_that_gives(how: Gives, most: Duration) {
    let most = patience(most);
    let office = Office::new();
    let film = film(5 * MB);
    let node = office.film("film.mp4", &film);
    let odd = office.person("Odd");
    let line = office.line(&odd);
    let key = Pair::new().unwrap();
    let listener = office.run.block_on(TcpListener::bind("127.0.0.1:0"));
    let listener = listener.unwrap();
    let port = listener.local_addr().unwrap().port();
    let says = || Meet {
        key: key.public().to_string(),
        at: vec!["127.0.0.1/8".into()],
        port: Some(port),
    };
    line.run(Op::from(says()).into()).unwrap();
    // It began before anybody else, so others wait for it.
    let first = Near {
        r#ref: node.into(),
        hash: hash_of(&film),
    };
    line.run(Op::from(first).into()).unwrap();
    let right = Arc::new(film.clone());
    office.run.spawn(giver(listener, key.clone(), right, how));
    let pc = Computer::new(&office, "pc", &office.dana, true);
    wait("the PC knows that somebody is there", || {
        !pc.direct.state().listens.is_empty()
    });
    let began = Instant::now();
    pc.follow();
    wait("it has the film", || pc.has("film.mp4", &film));
    assert!(began.elapsed() < most, "{how:?}: {:?}", began.elapsed());
    assert!(
        pc.line.came() >= 4 * MB as u64,
        "{how:?}: the server brought it"
    );
    // The next one does not wait for the same thing once more.
    if matches!(
        how,
        Gives::Lies | Gives::Silence | Gives::Stalls | Gives::Crawls
    ) {
        line.run(Op::from(says()).into()).unwrap();
        let next = crate::stage::film(5 * MB + 1);
        let began = Instant::now();
        office.film("next.mp4", &next);
        wait("it has the next one", || pc.has("next.mp4", &next));
        assert!(
            began.elapsed() < patience(Duration::from_secs(5)),
            "{how:?}: {:?}",
            began.elapsed()
        );
    }
}

/// Somebody with a program of their own that takes.
struct Odd {
    line: Arc<crate::stage::Line>,
    key: Pair,
}

impl Odd {
    fn new(office: &Office, user: &NodeId) -> Self {
        let odd = Self {
            line: office.line(user),
            key: Pair::new().unwrap(),
        };
        let meet = Meet {
            key: odd.key.public().to_string(),
            at: vec!["127.0.0.1/8".into()],
            port: None,
        };
        odd.line.run(Op::from(meet).into()).unwrap();
        odd
    }

    fn permit(&self, node: &NodeId, hash: &str) -> nbk_core::Result<Vec<Giver>> {
        let near = Near {
            r#ref: node.clone().into(),
            hash: hash.into(),
        };
        match self.line.run(Op::from(near).into())? {
            Answer::Near(found) => Ok(found.from),
            other => panic!("{other:?}"),
        }
    }
}

async fn dial(at: SocketAddr, me: &Pair, them: &Public) -> nbk_link::Result<Link> {
    let socket = TcpStream::connect(at).await.unwrap();
    let shaken = shake::come_back(pipe(socket), me, them).await?;
    Ok(start_with(shaken, Side::Computer, 0, ROOM).0)
}

async fn take(link: &Link, ask: Value) -> Stream {
    let open = Open {
        what: "take".into(),
        who: Who::default(),
        ask,
    };
    let stream = link.open(&open).await.unwrap();
    stream.out.end().await.unwrap();
    stream
}

fn hash_of(film: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(film);
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

/// A film on Dana's computer, which listens, and somebody else in the room.
fn room(long: usize) -> (Office, Computer, Vec<u8>, NodeId, NodeId) {
    let office = Office::new();
    let film = film(long);
    let node = office.film("film.mp4", &film);
    let sam = office.person("Sam");
    let mac = Computer::new(&office, "mac", &office.dana, true);
    mac.follow();
    wait("the first has it", || mac.has("film.mp4", &film));
    let other = Computer::new(&office, "other", &office.dana, true);
    meet(&[&mac, &other]);
    drop(other);
    (office, mac, film, node, sam)
}

/// They may read it, get some of it, and lose access. Their program does not care, and
/// goes on taking whatever comes.
#[test]
fn nothing_more_goes_out_once_access_is_gone() {
    let (office, mac, film, node, sam) = room(40 * MB);
    let odd = Odd::new(&office, &sam);
    let givers = odd.permit(&node, &hash_of(&film)).unwrap();
    let giver = givers.iter().find(|one| {
        let at: SocketAddr = one.at[0].parse().unwrap();
        mac.direct.state().listens.contains(&at)
    });
    let giver = giver.expect("Dana's computer").clone();
    let run = office.run.clone();
    let (at, them) = (
        giver.at[0].parse().unwrap(),
        Public::parse(&giver.key).unwrap(),
    );
    let link = run.block_on(dial(at, &odd.key, &them)).unwrap();
    let mut stream = run.block_on(take(&link, json!({ "permit": giver.permit, "from": 0 })));
    let mut got = Vec::new();
    run.block_on(async {
        while got.len() < 4 * MB {
            if let Piece::Bytes(some) = stream.into.next().await.unwrap() {
                got.extend(some);
            }
        }
    });
    // From here on they take nothing in for a moment, so everything that can wait on
    // the way does.
    office.ok("unshare", json!({ "ref": "/Work", "user": sam }));
    std::thread::sleep(Duration::from_millis(1000));
    let before = got.len();
    let end = run.block_on(async {
        loop {
            match timeout(Duration::from_secs(10), stream.into.next()).await {
                Ok(Ok(Piece::Bytes(some))) => got.extend(some),
                Ok(Ok(_)) => {}
                other => return other,
            }
        }
    });
    let after = got.len() - before;
    // What was on its way when they lost it arrives. Nobody can take that back.
    assert!(after <= ROOM, "{after} bytes came after that");
    assert!(matches!(end, Ok(Err(_))), "{end:?}");
    assert!(film.starts_with(&got), "what came was the film");
    // The permit opens nothing any more, and there is no other.
    let mut again = run.block_on(take(&link, json!({ "permit": giver.permit, "from": 0 })));
    assert!(run.block_on(again.into.next()).is_err());
    assert!(odd.permit(&node, &hash_of(&film)).is_err());
}

/// The same if the one who gives loses its connection to the server, so that nobody
/// says anything any more.
#[test]
fn nothing_goes_out_while_the_server_says_nothing() {
    let (office, mac, film, node, sam) = room(40 * MB);
    let odd = Odd::new(&office, &sam);
    let giver = odd.permit(&node, &hash_of(&film)).unwrap().remove(0);
    let run = office.run.clone();
    let (at, them) = (
        giver.at[0].parse().unwrap(),
        Public::parse(&giver.key).unwrap(),
    );
    let link = run.block_on(dial(at, &odd.key, &them)).unwrap();
    let ask = json!({ "permit": giver.permit, "from": 0 });
    let mut stream = run.block_on(take(&link, ask.clone()));
    let first = run.block_on(stream.into.next()).unwrap();
    assert_eq!(
        first,
        Piece::Note(json!({ "whole": true, "have": film.len() }))
    );
    mac.line
        .is
        .cut
        .store(true, std::sync::atomic::Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(1200));
    let mut got = 0;
    run.block_on(async {
        while let Ok(Ok(it)) = timeout(Duration::from_secs(10), stream.into.next()).await {
            if let Piece::Bytes(some) = it {
                got += some.len();
            }
        }
    });
    assert!(got <= ROOM, "{got} bytes came");
    let mut again = run.block_on(take(&link, ask));
    assert!(run.block_on(again.into.next()).is_err());
}

/// Whoever is in the same Wi-Fi and has nothing to show for it.
#[test]
fn a_stranger_in_the_room_gets_nothing() {
    let (office, mac, film, node, sam) = room(2 * MB);
    let run = office.run.clone();
    let at = mac.direct.state().listens[0];
    // Noise, in the usual sense of the word. It hangs up, and goes on.
    for junk in [
        &b"GET / HTTP/1.1\r\n\r\n"[..],
        &[0; 4096],
        &[0, 2, 1, 1],
        &[0, 9],
    ] {
        run.block_on(async {
            let mut socket = TcpStream::connect(at).await.unwrap();
            let _ = socket.write_all(junk).await;
            let _ = socket.shutdown().await;
            let mut said = Vec::new();
            let _ = timeout(Duration::from_secs(8), socket.read_to_end(&mut said)).await;
            assert_eq!(said, b"", "{junk:?}");
        });
    }
    // Whoever does not know its key cannot even begin.
    let (me, wrong) = (Pair::new().unwrap(), Pair::new().unwrap().public());
    let no = run.block_on(async { timeout(Duration::from_secs(8), dial(at, &me, &wrong)).await });
    assert!(matches!(no, Ok(Err(_))), "{no:?}");

    // Somebody has a permit that was not made for them. They found it somewhere, with
    // the key of the computer, and know the hash.
    let odd = Odd::new(&office, &sam);
    let givers = odd.permit(&node, &hash_of(&film)).unwrap();
    let giver = givers
        .iter()
        .find(|one| one.at[0] == at.to_string())
        .unwrap();
    let them = Public::parse(&giver.key).unwrap();
    let link = run.block_on(dial(at, &me, &them)).unwrap();
    let answer = |link: &Link, ask: Value| {
        run.block_on(async {
            let mut stream = take(link, ask).await;
            timeout(Duration::from_secs(8), stream.into.next()).await
        })
    };
    let hash = hash_of(&film);
    let asks = [
        json!({ "permit": giver.permit, "from": 0 }),
        json!({ "permit": hash, "from": 0 }),
        json!({ "permit": "", "from": 0 }),
        json!({ "hash": hash }),
        json!(null),
    ];
    // All of them hear the same, and nothing more than that.
    for ask in asks {
        let said = answer(&link, ask);
        assert!(
            matches!(&said, Ok(Err(e)) if e.to_string() == "no"),
            "{said:?}"
        );
    }
    // The one it was made for gets it, and somebody without access to it nothing.
    let link = run.block_on(dial(at, &odd.key, &them)).unwrap();
    let yes = answer(&link, json!({ "permit": giver.permit, "from": 0 }));
    assert!(matches!(yes, Ok(Ok(Piece::Note(_)))), "{yes:?}");
    // It goes on giving to those who may.
    assert!(!mac.direct.state().listens.is_empty());
}

/// The computer that gives is cut off, or somebody signs out there.
#[test]
fn a_computer_that_was_cut_off_gives_nothing() {
    let (office, mac, film, node, sam) = room(20 * MB);
    let odd = Odd::new(&office, &sam);
    let giver = odd.permit(&node, &hash_of(&film)).unwrap().remove(0);
    let run = office.run.clone();
    let (at, them) = (
        giver.at[0].parse().unwrap(),
        Public::parse(&giver.key).unwrap(),
    );
    let link = run.block_on(dial(at, &odd.key, &them)).unwrap();
    mac.line.cut_off();
    let ask = json!({ "permit": giver.permit, "from": 0 });
    let mut stream = run.block_on(take(&link, ask));
    let said = run.block_on(async { timeout(Duration::from_secs(8), stream.into.next()).await });
    assert!(matches!(said, Ok(Err(_))), "{said:?}");
    wait("the door is closed", || {
        mac.direct.state().listens.is_empty()
    });
}
