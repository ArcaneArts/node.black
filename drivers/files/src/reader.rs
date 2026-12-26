//! Taking files apart: in a process of its own, or right here.

use nbk_formats::apart::Limits;
use nbk_formats::archive::{self, End, Listing};
use nbk_formats::html::Clean;
use nbk_formats::kind::{self, Kind};
use nbk_formats::lines::{Found as Lines, Search};
use nbk_formats::mail::{self, Mail};
use nbk_formats::markdown::{self, Found};
use nbk_formats::mbox::{self, Page};
use nbk_formats::media::{self, Media};
use nbk_formats::packed::{self, Place, Walked};
use nbk_formats::photo::{self, Photo, Small};
use nbk_formats::settings::{self, Done, Wish};
use nbk_formats::table::{self, Grid};
use nbk_formats::vcf::{self, Contact};
use nbk_formats::{Apart, Result, Source};
use std::io::Cursor;
use std::time::Duration;

/// For a picture. One of 48 megapixels, as phones take them, needs 430 MB, and on a
/// small computer much more time than any other file.
fn roomy(apart: &Apart) -> Apart {
    let usual = apart.limits();
    apart.with(Limits {
        time: usual.time.max(Duration::from_secs(30)),
        memory: usual.memory.max(768 << 20),
        ..usual
    })
}

/// Where files are taken apart.
#[derive(Debug, Clone, Default)]
pub(crate) enum Reader {
    /// In this process. Only for phones and tests.
    #[default]
    Here,
    /// In one of its own, so a file made to break it breaks nothing else.
    Apart(Apart),
}

impl Reader {
    /// What a file is, from its beginning.
    pub async fn kind(&self, start: &[u8], name: &str) -> Result<Kind> {
        if let Some(kind) = kind::at_a_glance(start, name) {
            return Ok(kind);
        }
        // A zip says what it is at its end, so it takes all of it.
        match self {
            Self::Here => kind::of(Cursor::new(start), name),
            Self::Apart(apart) => apart.kind(start, name.into()).await,
        }
    }
    pub async fn found(&self, file: Vec<u8>, name: &str) -> Result<Found> {
        match self {
            Self::Here => markdown::found(Source::from(file), name),
            Self::Apart(apart) => apart.found(file, name.into()).await,
        }
    }
    pub async fn markdown(&self, file: Vec<u8>, name: &str) -> Result<String> {
        match self {
            Self::Here => markdown::read(Source::from(file), name),
            Self::Apart(apart) => apart.markdown(file, name.into()).await,
        }
    }
    pub async fn photo(&self, file: Vec<u8>) -> Result<Photo> {
        match self {
            Self::Here => photo::read(Cursor::new(file)),
            Self::Apart(apart) => apart.photo(file).await,
        }
    }
    pub async fn media(&self, file: Vec<u8>) -> Result<Media> {
        match self {
            Self::Here => media::read(Cursor::new(file)),
            Self::Apart(apart) => apart.media(file).await,
        }
    }
    pub async fn small(&self, file: Vec<u8>, side: u32) -> Result<Small> {
        match self {
            Self::Here => photo::thumbnail(Cursor::new(file), side),
            Self::Apart(apart) => roomy(apart).thumbnail(file, side).await,
        }
    }
    pub async fn preview(&self, file: Vec<u8>, side: u32) -> Result<Small> {
        match self {
            Self::Here => photo::preview(Cursor::new(file), side),
            Self::Apart(apart) => roomy(apart).preview(file, side).await,
        }
    }
    pub async fn grid(
        &self,
        file: Vec<u8>,
        sheet: usize,
        from: usize,
        most: usize,
    ) -> Result<Grid> {
        match self {
            Self::Here => table::grid(Source::from(file), sheet, from, most),
            Self::Apart(apart) => apart.grid(file, sheet, from, most).await,
        }
    }
    pub async fn mail(&self, file: Vec<u8>) -> Result<Mail> {
        match self {
            Self::Here => mail::read(&file),
            Self::Apart(apart) => apart.mail(file).await,
        }
    }
    /// A letter, and its page made safe.
    pub async fn letter(&self, file: Vec<u8>, width: u32) -> Result<(Mail, Option<Clean>)> {
        match self {
            Self::Here => mail::shown(&file, width),
            Self::Apart(apart) => apart.mail_shown(file, width).await,
        }
    }
    pub async fn mail_part(&self, file: Vec<u8>, index: usize) -> Result<Vec<u8>> {
        match self {
            Self::Here => mail::part(&file, index),
            Self::Apart(apart) => Ok(apart.mail_part(file, index).await?.0),
        }
    }
    pub async fn mailbox(&self, file: Vec<u8>, from: u64, most: usize) -> Result<Page> {
        match self {
            Self::Here => mbox::list(Cursor::new(file), from, most),
            Self::Apart(apart) => apart.mbox(file, from, most).await,
        }
    }
    pub async fn mailbox_one(&self, file: Vec<u8>, at: u64) -> Result<Vec<u8>> {
        match self {
            Self::Here => mbox::one(Cursor::new(file), at, 64 << 20),
            Self::Apart(apart) => Ok(apart.mbox_one(file, at).await?.0),
        }
    }
    /// What to change in a file with settings.
    pub async fn settings(&self, text: &str, wish: Wish) -> Result<Done> {
        match self {
            Self::Here => Ok(settings::change(text, &wish)),
            Self::Apart(apart) => apart.settings(text.as_bytes().to_vec(), wish).await,
        }
    }
    pub async fn people(&self, file: Vec<u8>) -> Result<Vec<Contact>> {
        match self {
            Self::Here => vcf::contacts(&file),
            Self::Apart(apart) => apart.contacts(file).await,
        }
    }
    pub async fn archive(&self, file: Vec<u8>) -> Result<Listing> {
        match self {
            Self::Here => archive::list(Cursor::new(file)),
            Self::Apart(apart) => apart.archive(file).await,
        }
    }
    pub async fn zip_end(&self, tail: Vec<u8>, long: u64) -> Result<End> {
        match self {
            Self::Here => archive::zip_end(&tail, long),
            Self::Apart(apart) => apart.zip_end(tail, long).await,
        }
    }
    pub async fn zip_list(&self, list: Vec<u8>, end: End) -> Result<Listing> {
        match self {
            Self::Here => archive::zip_list(&list, &end),
            Self::Apart(apart) => apart.zip_list(list, end).await,
        }
    }
    pub async fn walk(
        &self,
        packed: Vec<u8>,
        from: &Place,
        last: bool,
        every: u64,
        most: u64,
    ) -> Result<Walked> {
        match self {
            Self::Here => packed::walk(&packed, from, last, every, most),
            Self::Apart(apart) => apart.walk(packed, from.clone(), last, every, most).await,
        }
    }
    pub async fn unpack(
        &self,
        packed: Vec<u8>,
        from: &Place,
        at: u64,
        most: usize,
    ) -> Result<Vec<u8>> {
        match self {
            Self::Here => packed::read(&packed, from, at, most),
            Self::Apart(apart) => Ok(apart.unpack(packed, from.clone(), at, most).await?.0),
        }
    }
    pub async fn find_packed(
        &self,
        packed: Vec<u8>,
        from: &Place,
        last: bool,
        search: Search,
    ) -> Result<Lines> {
        match self {
            Self::Here => packed::find(&packed, from, last, &search),
            Self::Apart(apart) => {
                let found = apart.find_packed(packed, from.clone(), last, search);
                found.await
            }
        }
    }
}
