//! Starts processes that misbehave in every way a reader could.
//!
//! The child is this same test program, started again to run one of the ignored
//! tests below. The good answers are tested in `tests/apart.rs`, with the real
//! program.

use super::*;
use std::time::Instant;

/// Runs one of the ignored tests as if it were the reader.
fn bad(which: &str, limits: Limits) -> Apart {
    let mut apart = Apart::program(std::env::current_exe().unwrap()).with(limits);
    let test = format!("apart::tests::{which}");
    apart.arguments = [&test, "--exact", "--ignored", "--nocapture"]
        .map(OsString::from)
        .into();
    apart
}

fn small() -> Limits {
    Limits {
        time: Duration::from_secs(60),
        memory: 200 << 20,
        ..Limits::default()
    }
}

/// Whether this really is a child, and not somebody running ignored tests.
fn child() -> bool {
    std::env::var_os(ASK).is_some()
}

#[test]
#[ignore = "a child for the tests below"]
fn hangs() {
    while child() {
        std::hint::spin_loop();
    }
}

#[test]
#[ignore = "a child for the tests below"]
fn works_without_an_end() {
    if child() {
        let time = Duration::from_secs(1);
        child::confine(&Limits { time, ..small() }).unwrap();
        hangs();
    }
}

#[test]
#[ignore = "a child for the tests below"]
fn has_to_wait() {
    if child() {
        std::thread::sleep(Duration::from_millis(1500));
        eprintln!("it was my turn at last");
        std::process::exit(3);
    }
}

#[test]
#[ignore = "a child for the tests below"]
fn eats_memory_in_small_bites() {
    if child() {
        child::confine(&small()).unwrap();
        let mut all = Vec::new();
        // More than allowed, and not enough to hurt anybody if nothing stops it.
        for _ in 0..2_000_000 {
            all.push(vec![7_u8; 1000]);
        }
        std::hint::black_box(&all);
    }
}

#[test]
#[ignore = "a child for the tests below"]
fn eats_memory_at_once() {
    if child() {
        child::confine(&small()).unwrap();
        std::hint::black_box(vec![7_u8; 2 << 30]);
    }
}

#[test]
#[ignore = "a child for the tests below"]
fn goes_too_deep() {
    fn deeper(n: u64) -> u64 {
        std::hint::black_box(if n == 0 { 0 } else { 1 + deeper(n + 1) })
    }
    if child() {
        deeper(1);
    }
}

#[test]
#[ignore = "a child for the tests below"]
fn never_stops_talking() {
    use std::io::Write;
    while child() {
        let _ = std::io::stdout().write_all(&[b'x'; 65536]);
    }
}

#[test]
#[ignore = "a child for the tests below"]
fn complains_forever() {
    use std::io::Write;
    while child() {
        let _ = std::io::stderr().write_all(&[b'x'; 65536]);
    }
}

#[test]
#[ignore = "a child for the tests below"]
fn reaches_out() {
    if child() {
        child::confine(&small()).unwrap();
        assert!(std::fs::File::open("/etc/hosts").is_err(), "opened a file");
        assert!(
            std::net::UdpSocket::bind("127.0.0.1:0").is_err(),
            "used the network"
        );
        assert!(
            std::process::Command::new("/bin/ls").status().is_err(),
            "started a program"
        );
        eprintln!("could not reach anything");
        std::process::exit(3);
    }
}

#[tokio::test]
async fn a_file_that_hangs_the_reader_runs_out_of_time() {
    let time = Duration::from_millis(300);
    let started = Instant::now();
    let got = bad("hangs", Limits { time, ..small() }).mail("x").await;
    assert_eq!(got, Err(Error::too_much(Limit::Time)));
    assert!(started.elapsed() < Duration::from_secs(20));
}

/// The system counts the work, long before the parent loses its patience.
#[cfg(unix)]
#[tokio::test]
async fn work_counts_and_waiting_does_not() {
    let got = bad("works_without_an_end", small()).mail("x").await;
    assert_eq!(got, Err(Error::too_much(Limit::Time)));
    let time = Duration::from_secs(1);
    let got = bad("has_to_wait", Limits { time, ..small() })
        .mail("x")
        .await;
    assert!(
        matches!(&got, Err(Error::Crashed { how }) if how.contains("at last")),
        "{got:?}"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn a_file_that_eats_memory_runs_out_of_it() {
    let (bites, once) = (
        bad("eats_memory_in_small_bites", small()),
        bad("eats_memory_at_once", small()),
    );
    let (bites, once) = tokio::join!(bites.mail("x"), once.mail("x"));
    assert_eq!(bites, Err(Error::too_much(Limit::Memory)));
    assert_eq!(once, Err(Error::too_much(Limit::Memory)));
}

#[tokio::test]
async fn a_file_that_crashes_the_reader_is_an_error() {
    let got = bad("goes_too_deep", small()).mail("x").await;
    assert!(matches!(got, Err(Error::Crashed { .. })), "{got:?}");
}

#[tokio::test]
async fn a_reader_that_talks_forever_is_stopped() {
    let limits = Limits {
        output: 1 << 20,
        ..small()
    };
    let got = bad("never_stops_talking", limits).mail("x").await;
    assert_eq!(got, Err(Error::too_much(Limit::Output)));
    let time = Duration::from_millis(500);
    let got = bad("complains_forever", Limits { time, ..small() })
        .mail("x")
        .await;
    assert_eq!(got, Err(Error::too_much(Limit::Time)));
}

#[cfg(unix)]
#[tokio::test]
async fn a_reader_cannot_reach_anything() {
    let got = bad("reaches_out", small()).mail("x").await;
    let Err(Error::Crashed { how }) = got else {
        panic!("{got:?}");
    };
    assert!(how.contains("could not reach anything"), "{how}");
}

#[tokio::test]
async fn a_program_that_is_not_there_is_not_the_files_fault() {
    let got = Apart::program("/no/such/program").mail("x").await;
    assert!(matches!(got, Err(Error::NotWorking { .. })), "{got:?}");
}

#[test]
fn an_answer_that_was_cut_or_made_up_is_refused() {
    let mut whole = Vec::new();
    let answer = wire::Answer::pack(Bytes(b"hello".to_vec()));
    wire::send(answer, 100, &mut whole).unwrap();
    for end in 0..whole.len() {
        assert!(wire::receive(whole[..end].to_vec()).is_err(), "at {end}");
    }
    let mut huge = whole.clone();
    huge[1..17].fill(0xff);
    assert!(wire::receive(huge).is_err());
    let back: Bytes = wire::Answer::unpack(wire::receive(whole).unwrap()).unwrap();
    assert_eq!(back.0, b"hello");
}
