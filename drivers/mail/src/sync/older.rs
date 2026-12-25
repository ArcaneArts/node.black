//! The mail that was there before: headers first, newest first, and then the
//! messages themselves.

use super::Sync;
use crate::message;
use crate::net::Heard;
use nbk_driver::*;

/// How many headers to take in one step.
const HEADS: usize = 500;
/// How many whole messages to take in one step, and how large they may be
/// together.
const WHOLE: usize = 100;
const TOGETHER: i64 = 16 << 20;

impl Sync<'_> {
    /// Takes in some more headers. Returns whether there was anything to do.
    pub(super) async fn older(&mut self) -> Heard<bool> {
        let real = self.real();
        let next = real.into_iter().find_map(|(folder, path)| {
            let low = self.memo.folders.get(&folder)?.low?;
            Some((folder, path, low))
        });
        let Some((folder, path, mut low)) = next else {
            return Ok(false);
        };
        self.imap.select(&path, false).await?;
        // Numbers have gaps, sometimes of millions. So look further each time
        // nothing is found.
        while low > 1 {
            let step = self.base(&folder).step.max(HEADS as u32);
            let from = low.saturating_sub(step).max(1);
            let mut uids = self.imap.numbers(from, low - 1).await?;
            let found = uids.len();
            if found > HEADS {
                uids.drain(..found - HEADS);
            }
            low = match found > HEADS {
                true => uids[0],
                false => from,
            };
            let base = self.base(&folder);
            base.step = match found {
                n if n < HEADS / 2 => step.saturating_mul(4),
                n if n > HEADS * 2 => step / 2,
                _ => step,
            };
            base.low = Some(low);
            if !uids.is_empty() {
                let heads = self.imap.heads(&uids).await?;
                self.add(&folder, heads, false).await?;
                return Ok(true);
            }
        }
        let old = std::mem::take(&mut self.base(&folder).old);
        for validity in old {
            self.drop_numbering(&folder, validity).await?;
        }
        self.base(&folder).low = None;
        self.save().await?;
        Ok(true)
    }

    /// Forgets how a folder was numbered before.
    pub(super) async fn drop_numbering(&mut self, folder: &str, validity: u32) -> Heard<()> {
        loop {
            let of = format!("{folder}.{validity}");
            let some = Query::of("page", 20).only("of", Is::Equal, of);
            let pages = self.cx.records(&some).await?;
            if pages.is_empty() {
                return Ok(());
            }
            for page in &pages {
                self.work.find("page", &page.id).await?;
                self.work.remove("page", &page.id);
                let uids = page.fields.get("uids").and_then(Value::as_object);
                let uids = uids.into_iter().flatten();
                let all: Vec<_> = uids
                    .filter_map(|(uid, id)| Some((uid.parse().ok()?, id.as_str()?)))
                    .collect();
                let ids = all.iter().map(|(_, id)| (*id).to_owned());
                self.work.load("message", ids).await?;
                for (uid, id) in all {
                    self.gone(id, &message::place(folder, validity, uid))
                        .await?;
                }
            }
            self.save().await?;
        }
    }

    /// Fetches some whole messages, the newest first. Returns whether there were
    /// any left.
    pub(super) async fn bodies(&mut self) -> Heard<bool> {
        let some = Query::of("message", WHOLE)
            .only("wanted", Is::There, ())
            .down("wanted");
        let mut all = self.cx.records(&some).await?;
        let mut size = 0;
        let mut fits = 0;
        for message in &all {
            size += message.number("bytes").unwrap_or_default();
            if fits > 0 && size > TOGETHER {
                break;
            }
            fits += 1;
        }
        all.truncate(fits);
        if all.is_empty() {
            return Ok(false);
        }
        let ids: Vec<_> = all.iter().map(|m| m.id.clone()).collect();
        self.work.load("message", ids.iter().cloned()).await?;
        self.fetch(all).await?;
        // One that is in no place we know cannot be fetched, and must not be
        // asked for forever.
        for id in ids {
            if let Some(mut message) = self.work.find("message", &id).await?
                && message.fields.remove("wanted").is_some()
            {
                self.work.put(message);
            }
        }
        Ok(true)
    }
}
