//! Reading mail that strangers wrote, in a process of its own where that is
//! possible.

use nbk_driver::Result;
use nbk_formats::component::Components;
use nbk_formats::html::Clean;
use nbk_formats::mail::{self, Mail};
use nbk_formats::{Apart, ics, mbox};

/// Who reads the files.
#[derive(Debug, Clone)]
pub enum Reader {
    /// A process for each file. For a server.
    Apart(Apart),
    /// This program itself. For tests, and for phones, which cannot start
    /// another.
    Here,
}

impl Reader {
    /// The headers of several messages. `None` for one that cannot be read, so
    /// that it does not stop the others.
    pub(crate) async fn heads(&self, all: Vec<Vec<u8>>) -> Result<Vec<Option<Mail>>> {
        let sizes: Vec<_> = all.iter().map(|b| b.len() as u64).collect();
        let read = match self {
            Self::Here => mail::heads(&all.concat(), &sizes),
            Self::Apart(apart) => apart.mail_heads(all.concat(), sizes).await,
        };
        if let Some(heads) = unless_broken(read)? {
            return Ok(heads);
        }
        // One of them keeps the reader busy. The others should not suffer.
        let mut out = Vec::with_capacity(all.len());
        for bytes in all {
            let read = match self {
                Self::Here => mail::head(&bytes),
                Self::Apart(apart) => apart.mail_head(bytes).await,
            };
            out.push(unless_broken(read)?);
        }
        Ok(out)
    }

    /// One whole message, and its page made safe for a screen this wide. A page
    /// that is too much work is left out.
    pub(crate) async fn shown(
        &self,
        bytes: &[u8],
        width: u32,
    ) -> Result<Option<(Mail, Option<Clean>)>> {
        let both = unless_broken(match self {
            Self::Here => mail::shown(bytes, width),
            Self::Apart(apart) => apart.mail_shown(bytes, width).await,
        })?;
        match both {
            Some(both) => Ok(Some(both)),
            None => Ok(self.mail(bytes).await?.map(|letter| (letter, None))),
        }
    }

    /// One whole message, or `None` if it cannot be read.
    pub(crate) async fn mail(&self, bytes: &[u8]) -> Result<Option<Mail>> {
        unless_broken(match self {
            Self::Here => mail::read(bytes),
            Self::Apart(apart) => apart.mail(bytes).await,
        })
    }

    async fn letters(&self, piece: &[u8], read: bool) -> Result<Option<mbox::Letters>> {
        const MOST: usize = 64 << 20;
        unless_broken(match self {
            Self::Here => mbox::letters(piece, read, MOST),
            Self::Apart(apart) => apart.mbox_letters(piece, read).await,
        })
    }

    /// The messages of a mailbox, or of a piece of one, each with its bytes.
    /// Those without a mail cannot be read. `None` if it is no mailbox.
    pub(crate) async fn mailbox(
        &self,
        piece: &[u8],
    ) -> Result<Option<Vec<(Option<Mail>, Vec<u8>)>>> {
        if let Some(all) = self.letters(piece, true).await? {
            return Ok(Some(all.each().map(|(l, bytes)| (l.mail, bytes)).collect()));
        }
        // One of them keeps the reader busy. The others should not suffer.
        let Some(all) = self.letters(piece, false).await? else {
            return Ok(None);
        };
        let mut out = Vec::with_capacity(all.list.len());
        for (_, bytes) in all.each() {
            let mail = match bytes.is_empty() {
                true => None,
                false => match self.mail(&bytes).await? {
                    Some(mail) => Some(mail),
                    None => self.heads(vec![bytes.clone()]).await?.pop().flatten(),
                },
            };
            out.push((mail, bytes));
        }
        Ok(Some(out))
    }

    /// One part of a message, as a file.
    pub(crate) async fn part(&self, bytes: &[u8], index: usize) -> Result<Vec<u8>> {
        Ok(match self {
            Self::Here => mail::part(bytes, index)?,
            Self::Apart(apart) => apart.mail_part(bytes, index).await?.0,
        })
    }

    /// A calendar file.
    pub(crate) async fn calendar(&self, bytes: Vec<u8>) -> Result<Option<Components>> {
        unless_broken(match self {
            Self::Here => ics::read(&bytes),
            Self::Apart(apart) => apart.calendar(bytes).await,
        })
    }
}

/// A file that cannot be read is something to live with. A reader that does not
/// start is not.
fn unless_broken<T>(read: nbk_formats::Result<T>) -> Result<Option<T>> {
    match read {
        Ok(it) => Ok(Some(it)),
        Err(e @ nbk_formats::Error::NotWorking { .. }) => Err(e.into()),
        Err(_) => Ok(None),
    }
}
