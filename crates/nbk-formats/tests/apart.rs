//! The readers in a process of their own, with the real program.

use nbk_formats::apart::{Apart, Limits};
use nbk_formats::{Error, Limit, mail};
use std::io::Write;
use std::time::Duration;

fn apart() -> Apart {
    // Tests run on busy computers.
    Apart::program(env!("CARGO_BIN_EXE_nbk-formats")).with(Limits {
        time: Duration::from_secs(60),
        ..Limits::default()
    })
}

const LETTER: &str = "From: dana@example.org\r\nSubject: Lunch\r\nContent-Type: multipart/mixed; boundary=x\r\n\r\n\
--x\r\n\r\nFriday?\r\n--x\r\nContent-Type: application/pdf; name=menu.pdf\r\nContent-Transfer-Encoding: base64\r\n\r\nAAEC/w==\r\n--x--\r\n";

#[tokio::test]
async fn gives_the_same_answers_as_a_direct_call() {
    let apart = apart();
    let there = apart.mail(LETTER).await.unwrap();
    assert_eq!(there, mail::read(LETTER.as_bytes()).unwrap());
    let menu = there.attachments().next().unwrap();
    assert_eq!(
        apart.mail_part(LETTER, menu.index).await.unwrap().0,
        [0, 1, 2, 255]
    );
    let missing = apart.mail_part(LETTER, 99).await.err();
    assert_eq!(missing, Some(Error::missing("part 99")));
    assert_eq!(
        apart.calendar(LETTER).await,
        Err(Error::not_that("a calendar file"))
    );
}

#[tokio::test]
async fn reads_parts_of_a_file_far_larger_than_its_memory() {
    let mut file = tempfile::tempfile().unwrap();
    let one = "From dana@example.org Thu Dec 24 12:00:00 2026\nSubject: Lunch\n\nFriday?\n\n";
    file.write_all(one.as_bytes()).unwrap();
    // A gigabyte that takes no room on the disk, and then one more message.
    let end = 1 << 30;
    std::io::Seek::seek(&mut file, std::io::SeekFrom::Start(end)).unwrap();
    file.write_all(one.as_bytes()).unwrap();
    let apart = apart().with(Limits {
        memory: 64 << 20,
        ..apart().limits()
    });
    let page = apart
        .mbox(file.try_clone().unwrap(), end, 10)
        .await
        .unwrap();
    assert_eq!((page.messages.len(), page.messages[0].at), (1, end));
    let piece = apart
        .mbox_cut(file.try_clone().unwrap(), end, 100, 1 << 20)
        .await
        .unwrap();
    let after = end + one.len() as u64;
    assert_eq!((piece.messages, piece.end, piece.more), (1, after, false));
    let letters = apart.mbox_letters(one.as_bytes(), true).await.unwrap();
    let (letter, bytes) = letters.each().next().unwrap();
    assert_eq!(letter.mail.unwrap().subject, "Lunch");
    assert!(bytes.starts_with(b"Subject: Lunch"));
    let whole = apart.mbox_one(file.try_clone().unwrap(), 0).await.err();
    assert_eq!(whole, Some(Error::too_much(Limit::Output)));
    // Read whole, it is refused before it fills the memory.
    assert_eq!(apart.mail(file).await, Err(Error::too_much(Limit::Input)));
}

#[tokio::test]
async fn the_limits_hold() {
    let small = apart().with(Limits {
        input: 100,
        ..apart().limits()
    });
    assert_eq!(small.mail(LETTER).await, Err(Error::too_much(Limit::Input)));
    let small = apart().with(Limits {
        output: 100,
        ..apart().limits()
    });
    assert_eq!(
        small.mail(LETTER).await,
        Err(Error::too_much(Limit::Output))
    );
}

/// A calendar of three bytes a line becomes far larger in memory.
#[cfg(unix)]
#[tokio::test]
async fn a_small_file_that_grows_in_memory_is_stopped() {
    let file = format!("BEGIN:VEVENT\n{}", "A:\n".repeat(10_000_000));
    let small = apart().with(Limits {
        memory: 100 << 20,
        ..apart().limits()
    });
    assert_eq!(
        small.calendar(file).await,
        Err(Error::too_much(Limit::Memory))
    );
}

/// What the parent uses must not count for the child.
#[tokio::test]
async fn a_large_parent_does_not_use_up_the_childs_memory() {
    let mine = vec![7_u8; 700 << 20];
    let small = apart().with(Limits {
        memory: 64 << 20,
        ..apart().limits()
    });
    assert!(small.mail(LETTER).await.is_ok());
    std::hint::black_box(mine);
}

#[tokio::test]
async fn many_at_once_all_get_their_own_answer() {
    let apart = apart();
    let all: Vec<_> = (0..40)
        .map(|n| {
            let apart = apart.clone();
            tokio::spawn(async move {
                let letter = format!("Subject: Number {n}\r\n\r\nHi");
                apart.mail(letter.as_str()).await.unwrap().subject
            })
        })
        .collect();
    for (n, one) in all.into_iter().enumerate() {
        assert_eq!(one.await.unwrap(), format!("Number {n}"));
    }
}

#[tokio::test]
async fn cleans_a_page_and_reads_many_heads() {
    let apart = apart();
    let page = "<p>Hi <span hidden>robot</span><img src=https://e.example/a><script>x</script>";
    let made = apart.html(page, 600).await.unwrap();
    assert_eq!(made, nbk_formats::html::clean(page, 600).unwrap());
    assert_eq!((made.text.as_str(), made.hidden.as_str()), ("Hi", "robot"));

    let mail = format!("Subject: Hello\r\nContent-Type: text/html\r\n\r\n{page}");
    let (read, clean) = apart.mail_shown(mail.as_str(), 600).await.unwrap();
    assert_eq!((read.subject.as_str(), read.text.as_str()), ("Hello", "Hi"));
    assert_eq!(clean, Some(made));

    // As many as an import asks for at once, and one that is not a mail.
    let one = |n: usize| format!("Subject: Number {n}\r\n\r\nHello.\r\n");
    let mut all: Vec<String> = (0..2_000).map(one).collect();
    all[1_234] = "nothing like a mail".into();
    let sizes = all.iter().map(|m| m.len() as u64).collect();
    let found = apart.mail_heads(all.concat(), sizes).await.unwrap();
    assert_eq!(found.iter().filter(|m| m.is_none()).count(), 1);
    assert_eq!(found[1_999].as_ref().unwrap().subject, "Number 1999");
}

/// A Word file of a few hundred kilobytes that wants to be gigabytes.
#[tokio::test]
async fn a_word_file_that_unpacks_to_far_more_is_stopped() {
    use flate2::{Compression, write::DeflateEncoder};
    let mut packed = DeflateEncoder::new(Vec::new(), Compression::fast());
    let start = b"<w:document xmlns:w=\"w\"><w:body><w:p><w:r><w:t>";
    packed.write_all(start).unwrap();
    let much = vec![b'a'; 1 << 20];
    for _ in 0..400 {
        packed.write_all(&much).unwrap();
    }
    let packed = packed.finish().unwrap();
    let name = b"word/document.xml";
    let mut file = b"PK\x03\x04\x14\0\0\0\x08\0\0\0\0\0\0\0\0\0".to_vec();
    file.extend((packed.len() as u32).to_le_bytes());
    file.extend(100_u32.to_le_bytes());
    file.extend([name.len() as u8, 0, 0, 0]);
    file.extend(name);
    file.extend(&packed);
    let at = file.len() as u32;
    file.extend(b"PK\x01\x02\x14\0\x14\0\0\0\x08\0\0\0\0\0\0\0\0\0");
    file.extend((packed.len() as u32).to_le_bytes());
    file.extend(100_u32.to_le_bytes());
    file.extend([name.len() as u8, 0]);
    file.extend([0; 16]);
    file.extend(name);
    let size = file.len() as u32 - at;
    file.extend(b"PK\x05\x06\0\0\0\0\x01\0\x01\0");
    file.extend(size.to_le_bytes());
    file.extend(at.to_le_bytes());
    file.extend([0, 0]);
    assert!(file.len() < 5_000_000);
    let apart = apart();
    assert_eq!(apart.archive(file.clone()).await.unwrap().entries.len(), 1);
    let got = apart.markdown(file, "a.docx".into()).await;
    assert!(matches!(got, Err(Error::TooMuch { .. })), "{got:?}");
}

#[tokio::test]
async fn a_part_of_what_is_packed_is_read_and_searched() {
    use flate2::{Compression, write::GzEncoder};
    use nbk_formats::lines::Search;
    use nbk_formats::packed::Place;
    use std::io::Write;
    let lines = (0..60_000).map(|n| format!("{} tide {}\n", n, n * 7919 % 10_007));
    let text = lines.collect::<String>();
    let mut packed = GzEncoder::new(Vec::new(), Compression::default());
    packed.write_all(text.as_bytes()).unwrap();
    let packed = packed.finish().unwrap();
    let formats = Apart::program(env!("CARGO_BIN_EXE_nbk-formats"));
    let walked = formats.walk(packed.clone(), Place::gzip(), true, 200_000, u64::MAX);
    let walked = walked.await.unwrap();
    assert!(walked.done && walked.reached == text.len() as u64);
    let place = walked.places.last().unwrap().clone();
    let rest = packed[place.packed as usize..].to_vec();
    let end = text.len() as u64 - 50;
    let part = formats.unpack(rest.clone(), place.clone(), end, 1000).await;
    assert_eq!(part.unwrap().0, &text.as_bytes()[end as usize..]);
    let search = Search {
        words: "59999 TIDE".into(),
        exact: false,
        from: place.at + 1,
        to: u64::MAX,
        most: 10,
        text: 0,
    };
    let found = formats
        .find_packed(rest, place, true, search)
        .await
        .unwrap();
    assert_eq!(found.hits, [text.find("59999 tide").unwrap() as u64]);
}

/// Only where somebody installed ffmpeg. Our builder may not have it.
#[tokio::test]
async fn a_film_becomes_one_that_plays_everywhere() {
    use nbk_formats::film::{Films, State};
    let films = Films::default();
    if !films.work().await {
        eprintln!("there is no ffmpeg here, so nothing was tried");
        return;
    }
    let made = std::process::Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x180:rate=25:duration=3",
        ])
        .args(["-c:v", "mpeg4", "-f", "avi", "pipe:1"])
        .output()
        .unwrap();
    assert!(made.status.success() && made.stdout.len() > 10_000);
    let film = std::io::Cursor::new(made.stdout);
    let ready = async |id: &str| loop {
        match films.state(id) {
            Some(State::Making(_)) => tokio::time::sleep(Duration::from_millis(100)).await,
            state => break state,
        }
    };
    films.make("a", film, Some(3.0), false).await.unwrap();
    assert_eq!(ready("a").await, Some(State::Ready));
    let copy = std::fs::read(films.file("a").unwrap()).unwrap();
    let about = nbk_formats::media::read(std::io::Cursor::new(copy)).unwrap();
    assert_eq!(
        (about.picture.as_deref(), about.width),
        (Some("avc1"), Some(320))
    );

    // A list of other files is no film. ffmpeg would open them if it were let.
    let secret = tempfile::NamedTempFile::new().unwrap();
    for text in [
        format!("ffconcat version 1.0\nfile {}\n", secret.path().display()),
        "#EXTM3U\n#EXTINF:1,\nhttp://127.0.0.1:9/a.ts\n".to_owned(),
        "no film at all".to_owned(),
    ] {
        films
            .make(
                &text,
                std::io::Cursor::new(text.clone().into_bytes()),
                None,
                false,
            )
            .await
            .unwrap();
        assert!(
            matches!(ready(&text).await, Some(State::Failed(_))),
            "{text}"
        );
        assert!(films.file(&text).is_none());
    }
    assert_eq!(films.state("never asked for"), None);
}
