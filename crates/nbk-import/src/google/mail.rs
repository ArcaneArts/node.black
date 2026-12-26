//! Gmail. All mail is one file, which can be larger than everything else together.
//! So it is never unpacked: it comes out of the archive as a stream, is cut into
//! pieces with whole letters in them, and each piece goes to the inbox. The same
//! piece again changes nothing there.
//!
//! Mail is private, so the inbox is in the folder that only whoever imports can
//! open, wherever the rest of the Takeout goes.

use super::{Lost, NAME, ending};
use crate::archives::Archives;
use crate::jobs::count;
use crate::plant::{Item, only_this};
use crate::slack::closed_folder;
use crate::work::{Did, End, Work, name_or, part};
use nbk_core::{Bytes, Error, ImportPart};
use nbk_driver::{Value, json};
use std::io::Read as _;

const MEGABYTE: u64 = 1 << 20;
/// How much is cut at once, and how many letters go to the inbox in one step.
const PIECE: usize = 16 << 20;
const LETTERS: usize = 400;
/// The largest letter. Gmail takes none above 50 MB.
const LARGEST: usize = 96 << 20;
/// What stands in front of every letter.
const START: &[u8] = b"\nFrom ";

pub(super) const UNREAD: (&str, &str) = (
    "letters that cannot be read",
    "They are damaged in the file, or far too large.",
);

/// Whether something in there is a mailbox.
pub(super) fn is_one(items: &[Item]) -> bool {
    items.iter().any(is_box)
}

fn is_box(item: &Item) -> bool {
    ending(&item.path) == "mbox"
}

fn megabytes(items: &[Item]) -> u64 {
    let boxes = items.iter().filter(|item| is_box(item));
    boxes.map(|item| item.bytes.div_ceil(MEGABYTE)).sum()
}

/// The part of the import for a mailbox. How many letters there are takes going
/// through all of it, so it is counted in megabytes.
pub(super) fn one(name: &str, items: &[Item]) -> (ImportPart, u64) {
    let all = megabytes(items);
    let mut one = part(name, name, "inbox", all);
    one.holds = vec![count("megabytes, only for you", all)];
    (one, all)
}

/// Letters on their way out of an archive.
struct Stream {
    from: Option<Bytes>,
    /// What came out and is not in the inbox yet.
    held: Vec<u8>,
    /// Where that begins in the mailbox.
    at: u64,
}

impl Stream {
    /// Reads until so much is held, or to the end.
    async fn fill(&mut self, most: usize) -> Did<()> {
        let Some(mut from) = self.from.take() else {
            return Ok(());
        };
        let mut held = std::mem::take(&mut self.held);
        let read = tokio::task::spawn_blocking(move || {
            let want = most.saturating_sub(held.len()) as u64;
            let read = from.by_ref().take(want).read_to_end(&mut held)?;
            // Fewer than that are the end of it.
            Ok::<_, std::io::Error>((held, ((read as u64) == want).then_some(from)))
        });
        let read = read.await.map_err(|e| Error::broken(e.to_string()))?;
        let read = read.map_err(|e| Error::bad_input("file", format!("is damaged: {e}")));
        (self.held, self.from) = read?;
        Ok(())
    }

    fn drop_first(&mut self, bytes: usize) -> Vec<u8> {
        let rest = self.held.split_off(bytes.min(self.held.len()));
        self.at += self.held.len() as u64;
        std::mem::replace(&mut self.held, rest)
    }
}

/// Brings in everything in a folder of mail, from where it stopped.
pub(super) async fn bring(
    work: &Work<'_>,
    archives: &Archives<'_>,
    name: &str,
    items: &[Item],
    lost: &mut Lost,
) -> Did<()> {
    let hand = work.hand;
    let job = work.job()?;
    let folder = closed_folder(work, &job.import.name).await?;
    let inbox = hand.node(&["inbox", name])?;
    let called = name_or(name, "Mail");
    hand.make(inbox.clone(), &folder, &called, "inbox", Value::Null)
        .await?;
    work.became(name, &inbox)?;
    let at = job.at.get(name).cloned().unwrap_or_default();
    let (first, mut from) = (at[0].as_u64().unwrap_or(0), at[1].as_u64().unwrap_or(0));
    let boxes: Vec<&Item> = items.iter().filter(|item| is_box(item)).collect();
    let mut before = 0;
    for (n, item) in boxes.into_iter().enumerate() {
        let n = n as u64;
        let long = item.bytes.div_ceil(MEGABYTE);
        if n < first {
            before += long;
            continue;
        }
        let contents = archives.there(item)?;
        let mut stream = Stream {
            from: Some(hand.open_from(&contents, from).await?),
            held: Vec::new(),
            at: from,
        };
        loop {
            work.go_on()?;
            let piece = match piece(archives, &mut stream).await {
                Ok(Some(piece)) => piece,
                Ok(None) => break,
                // The rest of it cannot be had. What came before is here.
                Err(end) if only_this(&end) => {
                    lost.files += 1;
                    break;
                }
                Err(end) => return Err(end),
            };
            let step = format!("mail-{inbox}-{n}-{}", stream.at);
            let mut unread = 1;
            if let Some(piece) = piece {
                let blob = hand.upload(&piece.into()).await?;
                let input = json!({ "file": blob, "source": NAME });
                match hand.act(&step, &inbox, "bring_in", input).await {
                    Ok(reply) => unread = reply["left_out"].as_u64().unwrap_or(0),
                    Err(e) if only_this(&End::Core(e.clone())) => {}
                    Err(e) => return Err(e.into()),
                }
            }
            let done = before + (stream.at / MEGABYTE).min(long);
            work.done(name, done, json!([n, stream.at]), &[(UNREAD.0, unread)])?;
        }
        before += long;
        from = 0;
        let gone = [(super::UNREADABLE.0, std::mem::take(&mut lost.files))];
        work.done(name, before, json!([n + 1, 0]), &gone)?;
    }
    Ok(())
}

/// The next whole letters. `Some(None)` stands for one that was too large, and
/// `None` for the end.
async fn piece(archives: &Archives<'_>, stream: &mut Stream) -> Did<Option<Option<Vec<u8>>>> {
    let mut most = PIECE;
    loop {
        stream.fill(most).await?;
        if stream.held.is_empty() {
            return Ok(None);
        }
        let all = stream.from.is_none();
        // The last one may go on after what is here, unless this is the end.
        let bytes = stream.held.len() as u64 - u64::from(!all);
        let formats = &archives.formats;
        let cut = formats.mbox_cut(stream.held.clone(), 0, LETTERS, bytes);
        let cut = cut.await?;
        let end = usize::try_from(cut.end).unwrap_or(usize::MAX);
        if all || end < stream.held.len() {
            // Something in front of the first letter belongs to none.
            let end = if cut.messages == 0 {
                stream.held.len()
            } else {
                end
            };
            return Ok(Some(Some(stream.drop_first(end))));
        }
        if stream.held.len() >= LARGEST {
            skip(stream).await?;
            return Ok(Some(None));
        }
        most = (most * 2).min(LARGEST);
    }
}

/// Goes on to the next letter, without keeping anything of this one.
async fn skip(stream: &mut Stream) -> Did<()> {
    loop {
        let found = stream.held.windows(START.len()).skip(1);
        let mut found = found.enumerate().filter(|(_, some)| *some == START);
        if let Some((at, _)) = found.next() {
            // After the end of the line before it.
            stream.drop_first(at + 2);
            return Ok(());
        }
        if stream.from.is_none() {
            stream.drop_first(usize::MAX);
            return Ok(());
        }
        // Its start can be cut in two.
        let keep = stream.held.len().saturating_sub(START.len());
        stream.drop_first(keep);
        stream.fill(PIECE).await?;
    }
}
