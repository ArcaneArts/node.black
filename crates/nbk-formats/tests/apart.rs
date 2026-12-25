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

/// A zip with one file in it, that is not made smaller. `sum` is what the zip says
/// about it.
fn zipped(bytes: &[u8], sum: u32) -> std::fs::File {
    let long = u32::try_from(bytes.len()).unwrap().to_le_bytes();
    let name = b"Takeout/all.mbox";
    let named = u16::try_from(name.len()).unwrap().to_le_bytes();
    let about = [&sum.to_le_bytes()[..], &long, &long, &named, &[0, 0]].concat();
    let start = [&b"PK\x03\x04\x14\0\0\0\0\0\0\0\0\0"[..], &about, name].concat();
    let entry = [
        &b"PK\x01\x02\x14\0\x14\0\0\0\0\0\0\0\0\0"[..],
        &about,
        &[0; 14],
        name,
    ]
    .concat();
    let at = u32::try_from(start.len() + bytes.len()).unwrap();
    let mut file = tempfile::tempfile().unwrap();
    for part in [&start[..], bytes, &entry, b"PK\x05\x06\0\0\0\0\x01\0\x01\0"] {
        file.write_all(part).unwrap();
    }
    let long = u32::try_from(entry.len()).unwrap();
    let end = [&long.to_le_bytes()[..], &at.to_le_bytes(), &[0, 0]].concat();
    file.write_all(&end).unwrap();
    file
}

fn crc(bytes: &[u8]) -> u32 {
    let step = |sum: u32, byte: &u8| {
        (0..8).fold(sum ^ u32::from(*byte), |sum, _| {
            (sum >> 1) ^ (0xedb8_8320 & (sum & 1).wrapping_neg())
        })
    };
    !bytes.iter().fold(!0, step)
}

#[tokio::test]
async fn a_large_file_comes_out_of_a_zip_in_one_go() {
    let bytes: Vec<u8> = (0..1_000_000_u32).flat_map(u32::to_le_bytes).collect();
    let long = bytes.len() as u64;
    // An answer has no room for it.
    let apart = apart().with(Limits {
        output: 1 << 20,
        ..apart().limits()
    });
    let out = tempfile::tempfile().unwrap();
    let to = || out.try_clone().unwrap();
    let good = zipped(&bytes, crc(&bytes));
    let from = || good.try_clone().unwrap();
    assert_eq!(apart.unpack(from(), 0, long, to()).await, Ok(long));
    let mut got = Vec::new();
    std::io::Seek::rewind(&mut to()).unwrap();
    std::io::Read::read_to_end(&mut to(), &mut got).unwrap();
    assert!(got == bytes, "another file came out");

    let least = tempfile::tempfile().unwrap();
    let too_long = apart.unpack(from(), 0, long - 1, least).await;
    assert_eq!(too_long, Err(Error::too_much(Limit::Output)));
    let other = zipped(&bytes, 7);
    let damaged = apart.unpack(other, 0, long, tempfile::tempfile().unwrap());
    let damaged = damaged.await;
    assert!(matches!(damaged, Err(Error::Damaged { .. })), "{damaged:?}");
    let none = apart.unpack(from(), 3, long, tempfile::tempfile().unwrap());
    assert!(matches!(none.await, Err(Error::Missing { .. })));
}
