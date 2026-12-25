//! Two ends over a line in memory, and whoever stands in between.

use nbk_link::link::{ROOM, SILENCE, start};
use nbk_link::shake::{answer, come_back, join};
use nbk_link::words::{Open, Who, what};
use nbk_link::{Code, Coming, Error, Heard, Link, Pair, Piece, Pipe, Side, Stream};
use serde_json::json;
use std::time::Duration;
use tokio::sync::mpsc::Receiver;

struct Both {
    server: Link,
    computer: Link,
    at_server: Receiver<Heard>,
    at_computer: Receiver<Heard>,
}

async fn both() -> Both {
    let (server, computer) = (Pair::new().unwrap(), Pair::new().unwrap());
    let (here, there) = Pipe::pair();
    let public = server.public();
    let (coming, back) = tokio::join!(answer(here, &server), come_back(there, &computer, &public));
    let Ok(Coming::Back(coming)) = coming else {
        panic!("{coming:?}");
    };
    let back = back.unwrap();
    assert_eq!(coming.them, computer.public());
    assert_eq!(back.them, server.public());
    assert_eq!(coming.id, back.id);
    let (server, at_server) = start(coming, Side::Server, 0);
    let (computer, at_computer) = start(back, Side::Computer, 8);
    Both {
        server,
        computer,
        at_server,
        at_computer,
    }
}

fn terminal() -> Open {
    Open {
        what: what::TERMINAL.into(),
        who: Who::default(),
        ask: json!({"rows": 24}),
    }
}

impl Both {
    async fn stream(&mut self) -> (Stream, Stream) {
        let ours = self.server.open(&terminal()).await.unwrap();
        let Some(Heard::Opened(open, theirs)) = self.at_computer.recv().await else {
            panic!("nothing was opened");
        };
        assert_eq!(open, terminal());
        (ours, theirs)
    }
}

#[tokio::test]
async fn a_code_lets_a_computer_in_and_both_know_each_other_after() {
    let (server, computer) = (Pair::new().unwrap(), Pair::new().unwrap());
    let code = Code::new().unwrap();
    let typed = Code::parse(&code.shown().to_lowercase()).unwrap();
    let (here, there) = Pipe::pair();
    let let_in = async {
        let Coming::Join(joining) = answer(here, &server).await.unwrap() else {
            panic!("it did not want to join");
        };
        assert_eq!(joining.code, code.name());
        joining.let_in(&server, &code.shared()).await
    };
    let (let_in, joined) = tokio::join!(let_in, join(there, &computer, &typed));
    assert_eq!(let_in.unwrap().them, computer.public());
    assert_eq!(joined.unwrap().them, server.public());
}

#[tokio::test]
async fn whoever_only_saw_the_name_of_a_code_gets_nowhere() {
    let (server, computer) = (Pair::new().unwrap(), Pair::new().unwrap());
    let code = Code::new().unwrap();
    let other = Code::new().unwrap();
    // The right name, and somebody else's secret.
    let guess = format!("{}{}", code.name(), &other.shown().replace('-', "")[4..]);
    let guess = Code::parse(&guess).unwrap();
    let (here, there) = Pipe::pair();
    let let_in = async {
        let Coming::Join(joining) = answer(here, &server).await.unwrap() else {
            panic!("it did not want to join");
        };
        joining.let_in(&server, &code.shared()).await
    };
    let (let_in, joined) = tokio::join!(let_in, join(there, &computer, &guess));
    assert_eq!(let_in.unwrap_err(), Error::Stranger);
    assert!(matches!(joined.unwrap_err(), Error::Bye(_)));
}

#[tokio::test]
async fn a_server_with_another_key_is_not_ours() {
    let (server, other) = (Pair::new().unwrap(), Pair::new().unwrap());
    let computer = Pair::new().unwrap();
    let (here, there) = Pipe::pair();
    let public = server.public();
    let (answered, back) = tokio::join!(answer(here, &other), come_back(there, &computer, &public));
    assert_eq!(answered.unwrap_err(), Error::Stranger);
    assert!(back.is_err());
}

#[tokio::test]
async fn whoever_says_the_same_again_is_not_the_computer() {
    let (server, computer) = (Pair::new().unwrap(), Pair::new().unwrap());
    // Somebody writes down what the computer says, and says it again later.
    let (here, mut between) = Pipe::pair();
    let public = server.public();
    let calling = tokio::spawn(async move { come_back(here, &computer, &public).await });
    let first = between.from.recv().await.unwrap();
    calling.abort();
    let (mut again, there) = Pipe::pair();
    again.to.send(first).await.unwrap();
    let answered = tokio::spawn(async move { answer(there, &server).await });
    // The answer is for whoever has the key, and they do not.
    let _useless = again.from.recv().await.unwrap();
    let Ok(Coming::Back(shaken)) = answered.await.unwrap() else {
        panic!("the server cannot know yet");
    };
    let (link, mut heard) = start(shaken, Side::Server, 0);
    again.to.send(vec![7; 64]).await.unwrap();
    assert!(heard.recv().await.is_none());
    assert_eq!(link.over().await, Error::Stranger);
}

#[tokio::test]
async fn an_old_program_hears_which_version_it_needs() {
    let server = Pair::new().unwrap();
    let (mut old, here) = Pipe::pair();
    old.to.send(vec![0, 1, 2, 3]).await.unwrap();
    assert_eq!(answer(here, &server).await.unwrap_err(), Error::Version(0));
    assert_eq!(old.from.recv().await.unwrap(), b"no:v\x01");
}

#[tokio::test]
async fn bytes_and_notes_arrive_in_their_order() {
    let mut both = both().await;
    let (mut ours, mut theirs) = both.stream().await;
    ours.out.send(b"ls\n").await.unwrap();
    ours.out.note(&json!({"rows": 50})).await.unwrap();
    ours.out.send(b"exit\n").await.unwrap();
    ours.out.end().await.unwrap();
    assert_eq!(theirs.into.next().await, Ok(Piece::Bytes("ls\n".into())));
    assert_eq!(
        theirs.into.next().await,
        Ok(Piece::Note(json!({"rows": 50})))
    );
    assert_eq!(theirs.into.next().await, Ok(Piece::Bytes("exit\n".into())));
    assert_eq!(theirs.into.next().await, Ok(Piece::End));
    // The other way still works after that.
    theirs.out.send(b"bye").await.unwrap();
    theirs.out.end().await.unwrap();
    assert_eq!(ours.into.all(100).await.unwrap(), b"bye");
}

#[tokio::test]
async fn a_large_stream_does_not_hold_up_a_small_one() {
    let mut both = both().await;
    let (large, mut large_there) = both.stream().await;
    let (small, mut small_there) = both.stream().await;
    let bytes: Vec<u8> = (0..3_000_000_u32).map(|n| (n % 251) as u8).collect();
    let whole = bytes.clone();
    let sending = tokio::spawn(async move {
        large.out.send(&whole).await.unwrap();
        large.out.end().await.unwrap();
        large
    });
    // Nobody reads the large one, so it stops at some point, and the small one
    // does not.
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!sending.is_finished());
    for n in 0..200_u32 {
        small.out.send(&n.to_be_bytes()).await.unwrap();
        let heard = small_there.into.next().await.unwrap();
        assert_eq!(heard, Piece::Bytes(n.to_be_bytes().to_vec().into()));
    }
    assert_eq!(large_there.into.all(bytes.len()).await.unwrap(), bytes);
    sending.await.unwrap();
}

#[tokio::test]
async fn one_that_stops_a_stream_says_why() {
    let mut both = both().await;
    let (mut ours, theirs) = both.stream().await;
    theirs.stop("sam may not use the terminal here");
    let why = Error::Stopped("sam may not use the terminal here".into());
    assert_eq!(ours.into.next().await, Err(why.clone()));
    // It stays that way, and sending does not wait forever.
    assert_eq!(ours.into.next().await, Err(why));
    let mut failed = false;
    for _ in 0..100 {
        failed |= ours.out.send(&[0; 8192]).await.is_err();
    }
    assert!(failed);
    // Everything else goes on.
    let (_ours, _theirs) = both.stream().await;
}

#[tokio::test]
async fn a_dropped_stream_is_heard_of() {
    let mut both = both().await;
    let (ours, mut theirs) = both.stream().await;
    drop(ours);
    assert!(matches!(theirs.into.next().await, Err(Error::Stopped(_))));
}

#[tokio::test]
async fn a_computer_opens_nothing_at_a_server_that_did_not_ask() {
    let mut both = both().await;
    let mut stream = both.computer.open(&terminal()).await.unwrap();
    assert!(matches!(stream.into.next().await, Err(Error::Stopped(_))));
    both.computer.say(&json!({"program": "1"})).await.unwrap();
    let said = both.at_server.recv().await;
    assert!(matches!(said, Some(Heard::Said(_))), "{said:?}");
}

#[tokio::test]
async fn too_many_streams_are_refused_one_by_one() {
    let mut both = both().await;
    let mut kept = Vec::new();
    for _ in 0..8 {
        kept.push(both.stream().await);
    }
    let mut more = both.server.open(&terminal()).await.unwrap();
    assert!(matches!(more.into.next().await, Err(Error::Stopped(_))));
    kept.pop();
    // The end of that one may still be on its way.
    tokio::time::sleep(Duration::from_millis(50)).await;
    both.stream().await;
}

#[tokio::test]
async fn hanging_up_with_a_word_ends_everything() {
    let mut both = both().await;
    let (_ours, mut theirs) = both.stream().await;
    both.server.bye("this computer was removed");
    let why = Error::Bye("this computer was removed".into());
    assert_eq!(both.computer.over().await, why);
    assert_eq!(theirs.into.next().await, Err(why));
    both.server.over().await;
}

#[tokio::test(start_paused = true)]
async fn silence_ends_it_and_nothing_else_does() {
    // Two that are there stay connected for a day.
    let quiet = both().await;
    tokio::time::sleep(Duration::from_secs(24 * 3600)).await;
    assert_eq!(quiet.server.is_over(), None);

    // One whose words do not arrive any more.
    let (server, computer) = (Pair::new().unwrap(), Pair::new().unwrap());
    let (here, mut between) = Pipe::pair();
    let (mut other, there) = Pipe::pair();
    let passing = tokio::spawn(async move {
        loop {
            tokio::select! {
                Some(it) = between.from.recv() => drop(other.to.send(it).await),
                Some(it) = other.from.recv() => drop(between.to.send(it).await),
            }
        }
    });
    let public = server.public();
    let (coming, back) = tokio::join!(answer(here, &server), come_back(there, &computer, &public));
    let Ok(Coming::Back(coming)) = coming else {
        panic!("it did not come back");
    };
    let (link, _heard) = start(coming, Side::Server, 0);
    let _other = start(back.unwrap(), Side::Computer, 8);
    // The line stays open, and nothing comes through it.
    let (_keep, stuck) = tokio::sync::oneshot::channel::<()>();
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(link.is_over(), None);
    passing.abort();
    let _ = tokio::time::timeout(Duration::from_millis(1), stuck).await;
    let since = tokio::time::Instant::now();
    link.over().await;
    assert!(since.elapsed() <= SILENCE + Duration::from_secs(1));
}

/// Somebody who has the keys and does not follow the rules.
#[tokio::test]
async fn more_than_there_is_room_for_ends_the_connection() {
    let mut both = both().await;
    let (ours, theirs) = both.stream().await;
    // As much as fits waits for whoever reads it, and no more is taken.
    let sending = tokio::spawn(async move {
        let _ = ours.out.send(&vec![1; ROOM * 4]).await;
        ours
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!sending.is_finished());
    assert_eq!(both.server.is_over(), None);
    drop(theirs);
    let ours = tokio::time::timeout(Duration::from_secs(5), sending).await;
    ours.expect("it does not wait for somebody who left")
        .unwrap();
}

#[test]
fn a_code_is_read_the_way_people_type_it() {
    let code = Code::parse("7k3q m2zd-81vx r9ta-cw5e").unwrap();
    assert_eq!(&*code.shown(), "7K3Q-M2ZD-81VX-R9TA-CW5E");
    // An O is a zero, and an l is a one.
    assert_eq!(
        Code::parse("7K3QM2ZDolVXR9TACW5E").unwrap().shown()[10..12],
        *"01"
    );
    for wrong in [
        "",
        "7K3Q",
        "7K3Q-M2ZD-81VX-R9TA-CW5!",
        "7K3Q-M2ZD-81VX-R9TA-CW5EE",
    ] {
        assert!(Code::parse(wrong).is_none(), "{wrong}");
    }
    assert!(!format!("{code:?}").contains("M2ZD"));
}

#[test]
fn a_key_is_read_as_it_was_written() {
    let pair = Pair::new().unwrap();
    let read = Pair::read(&pair.write()).unwrap();
    assert_eq!(read.public(), pair.public());
    let public = pair.public().to_string();
    assert_eq!(nbk_link::Public::parse(&public), Some(pair.public()));
    // Nothing that is printed for finding mistakes has the secret half.
    let secret = pair.write()[..64].to_owned();
    assert!(!format!("{pair:?}").contains(&secret[..8]));
}
