//! Archives that stay where they are. A Takeout can be several files of 50 GB, and
//! a copy of each would need as much room again. So this reads the list of a zip,
//! and then only the bytes of what is wanted, many small files at a time.

use crate::hand::{Contents, Hand};
use crate::plant::Item;
use crate::work::{Did, End};
use nbk_core::{Error, Part, Ref, Rev};
use nbk_formats::archive::{Kept, Listing, TAIL};
use nbk_formats::export::bits::Bit;
use nbk_formats::{Apart, Error as Unreadable};
use std::io::Read as _;
use std::pin::Pin;

/// Files from this size on are not taken into memory.
pub(crate) const LARGE: u64 = 16 << 20;
/// How much is given to the reader at once, packed and unpacked, and how many files.
const PACKED: u64 = 48 << 20;
const UNPACKED: u64 = 96 << 20;
const MANY: usize = 400;
/// In a zip each file has a head: 30 bytes, its name, and some more that only
/// stands there. It is rarely as much as this.
const HEAD: u64 = 30 + 2048;
/// The most there can be.
const LONGEST_HEAD: u64 = 30 + 2 * 65_535;
/// How long the list of a zip may be.
const LIST: u64 = 400 << 20;

/// One of the files.
#[derive(Debug, Clone)]
pub(crate) struct Archive {
    pub file: Ref,
    pub rev: Rev,
    pub bytes: u64,
}

pub(crate) struct Archives<'a> {
    pub hand: &'a Hand,
    pub formats: &'a Apart,
    pub all: Vec<Archive>,
}

/// What was read of a file, or why it cannot be.
pub(crate) type Got<T> = std::result::Result<T, Unreadable>;
/// What the reader says about many files.
type Later<T> = Pin<Box<dyn Future<Output = Got<Vec<Got<T>>>> + Send>>;
/// A question about many files. It gets the bytes and where the files are in them,
/// and answers in the same order.
pub(crate) type Question<T> = fn(Apart, Vec<u8>, Vec<Bit>) -> Later<T>;

impl Archives<'_> {
    fn nth(&self, n: usize) -> Did<&Archive> {
        let archive = self.all.get(n);
        Ok(archive.ok_or_else(|| Error::broken("there is no such archive"))?)
    }

    /// Some bytes of an archive.
    async fn bytes(&self, n: usize, from: u64, to: u64) -> Did<Vec<u8>> {
        let archive = self.nth(n)?;
        let to = to.min(archive.bytes);
        if from >= to {
            return Ok(Vec::new());
        }
        let bytes = self
            .hand
            .range(&archive.file, archive.rev, from, to)
            .await?;
        let read = tokio::task::spawn_blocking(move || {
            let mut bytes = bytes;
            let mut out = Vec::new();
            bytes.read_to_end(&mut out).map(|_| out)
        });
        let read = read.await.map_err(|e| Error::broken(e.to_string()))?;
        Ok(read.map_err(|e| Error::broken(format!("reading the file: {e}")))?)
    }

    /// Everything in one of them.
    pub async fn list(&self, n: usize) -> Did<Listing> {
        let long = self.nth(n)?.bytes;
        let tail = self.bytes(n, long.saturating_sub(TAIL), long).await?;
        let end = self.formats.zip_end(tail, long).await?;
        if end.long > LIST {
            return Err(Unreadable::too_much(nbk_formats::Limit::Input).into());
        }
        let list = self.bytes(n, end.at, end.at.saturating_add(end.long));
        Ok(self.formats.export_list(list.await?, end).await?)
    }

    /// Reads many files with one question for each handful.
    pub async fn read<T>(&self, items: &[&Item], ask: Question<T>) -> Did<Vec<Got<T>>> {
        let mut order: Vec<usize> = (0..items.len()).collect();
        order.sort_by_key(|n| (items[*n].archive, items[*n].kept.as_ref().map(|k| k.at)));
        let mut out: Vec<Option<Got<T>>> = items.iter().map(|_| None).collect();
        let mut rest = &order[..];
        while let Some(first) = rest.first() {
            let archive = items[*first].archive;
            let (mut packed, mut unpacked) = (0, 0);
            let fits = rest.iter().take(MANY).take_while(|n| {
                let item = items[**n];
                packed += item.kept.as_ref().map_or(0, |kept| kept.long);
                unpacked += item.bytes;
                item.archive == archive && packed <= PACKED && unpacked <= UNPACKED
            });
            let (some, more) = rest.split_at(fits.count().max(1));
            rest = more;
            let got = self.handful(archive, items, some, HEAD, ask).await?;
            for (n, got) in some.iter().zip(got) {
                // The head was longer than that, if there is one at all.
                let far = matches!(&got, Err(Unreadable::Damaged { .. }));
                out[*n] = Some(match far {
                    false => got,
                    true => {
                        let only = [*n];
                        let one = self.handful(archive, items, &only, LONGEST_HEAD, ask);
                        one.await?.pop().unwrap_or(got)
                    }
                });
            }
        }
        let missing = || Unreadable::not_working("the reader left one out");
        let all = out
            .into_iter()
            .map(|one| one.unwrap_or_else(|| Err(missing())));
        Ok(all.collect())
    }

    async fn handful<T>(
        &self,
        archive: usize,
        items: &[&Item],
        some: &[usize],
        head: u64,
        ask: Question<T>,
    ) -> Did<Vec<Got<T>>> {
        let nowhere = Kept {
            at: u64::MAX,
            ..Kept::default()
        };
        // Neighbors are read in one go.
        let mut given: Vec<u8> = Vec::new();
        let mut bits = Vec::new();
        let ends = |kept: &Kept| kept.at.saturating_add(head).saturating_add(kept.long);
        let mut n = 0;
        while n < some.len() {
            let Some(kept) = items[some[n]].kept.as_ref() else {
                bits.push(Bit {
                    kept: nowhere.clone(),
                    bytes: 0,
                });
                n += 1;
                continue;
            };
            let (from, mut to, mut last) = (kept.at, ends(kept), n + 1);
            while let Some(next) = some.get(last).and_then(|n| items[*n].kept.as_ref())
                && next.at <= to
            {
                to = to.max(ends(next));
                last += 1;
            }
            let base = given.len() as u64;
            given.extend(self.bytes(archive, from, to).await?);
            for n in &some[n..last] {
                let kept = items[*n].kept.as_ref().unwrap_or(&nowhere);
                bits.push(Bit {
                    kept: Kept {
                        at: base + kept.at.saturating_sub(from),
                        ..kept.clone()
                    },
                    bytes: items[*n].bytes,
                });
            }
            n = last;
        }
        let asked = bits.len();
        let got = ask(self.formats.clone(), given, bits)
            .await
            .map_err(End::from)?;
        match got.len() == asked {
            true => Ok(got),
            false => Err(Unreadable::not_working("the reader gave another number").into()),
        }
    }

    /// Where a file can be read from any place in it.
    pub fn there(&self, item: &Item) -> Did<Contents> {
        let archive = self.nth(item.archive)?;
        let at = Ref {
            node: archive.file.node.clone(),
            part: Some(Part::Path(format!("inside/{}", item.whole))),
        };
        Ok(Contents::There(at, archive.rev))
    }

    /// Whole files. A small one is in memory, and a large one stays where it is.
    pub async fn take(&self, items: &[&Item]) -> Did<Vec<Got<Contents>>> {
        let small: Vec<usize> = (0..items.len())
            .filter(|n| items[*n].bytes < LARGE)
            .collect();
        let asked: Vec<&Item> = small.iter().map(|n| items[*n]).collect();
        let read = self.read(&asked, |formats, given, bits| {
            Box::pin(async move { Ok(formats.export_several(given, bits).await?.split()) })
        });
        let mut out: Vec<Got<Contents>> = Vec::new();
        for item in items {
            out.push(Ok(self.there(item)?));
        }
        for (n, got) in small.into_iter().zip(read.await?) {
            out[n] = got.map(Contents::Bytes);
        }
        Ok(out)
    }

    /// One small file, for a question of its own.
    pub async fn one(&self, item: &Item) -> Did<(Vec<u8>, Bit)> {
        let kept = item.kept.as_ref();
        let kept = kept.ok_or_else(|| Unreadable::damaged("a file in it is nowhere"))?;
        let to = kept.at.saturating_add(LONGEST_HEAD);
        let given = self
            .bytes(item.archive, kept.at, to.saturating_add(kept.long))
            .await?;
        let bit = Bit {
            kept: Kept {
                at: 0,
                ..kept.clone()
            },
            bytes: item.bytes,
        };
        Ok((given, bit))
    }
}
