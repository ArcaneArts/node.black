//! Every question that can be asked, in one list. A line here makes the method
//! on [`Apart`], the message to the other process, and the answer there.

use super::{Apart, wire};
use crate::component::Components;
use crate::{
    Result, Source, archive, doc, export, html, ics, kind, lines, mail, markdown, mbox, media,
    notebook, office, packed, pdf, photo, rtf, script, settings, table, text, vcf,
};
use serde::{Deserialize, Serialize};

/// Bytes in an answer, such as an attachment. They travel as they are.
pub struct Bytes(pub Vec<u8>);

macro_rules! questions {
    ($(
        $(#[$doc:meta])*
        $name:ident($($arg:ident: $kind:ty),*) -> $answer:ty { |$file:ident, $limits:ident| $run:expr }
    )*) => {
        #[derive(Debug, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        #[allow(non_camel_case_types, reason = "named like the methods")]
        pub(super) enum Question {
            $($name { $($arg: $kind),* },)*
        }

        impl Question {
            /// Answers it, in the process it was sent to.
            pub(super) fn answer(self, file: Source, limits: &super::Limits) -> Result<wire::Packed> {
                match self {
                    $(Self::$name { $($arg),* } => {
                        let ($file, $limits) = (file, limits);
                        let answer: Result<$answer> = $run;
                        wire::Answer::pack(answer?)
                    })*
                }
            }
        }

        /// The readers. Each takes the bytes of a file, or an open
        /// [`File`](std::fs::File) if it is large.
        impl Apart {
            $(
                $(#[$doc])*
                pub async fn $name(&self, file: impl Into<Source>, $($arg: $kind),*) -> Result<$answer> {
                    let packed = self.ask(&Question::$name { $($arg),* }, file.into()).await?;
                    wire::Answer::unpack(packed)
                }
            )*
        }
    };
}

questions! {
    /// See [`kind::of`].
    kind(name: String) -> kind::Kind { |file, _limits| kind::of(file.parts(), &name) }
    /// See [`markdown::read`].
    markdown(name: String) -> String { |file, _limits| markdown::read(file, &name) }
    /// See [`markdown::found`].
    found(name: String) -> markdown::Found { |file, _limits| markdown::found(file, &name) }

    /// See [`text::decode`].
    text() -> text::Text { |file, limits| Ok(text::decode(&file.bytes(limits.input)?)) }

    /// See [`mail::read`].
    mail() -> mail::Mail { |file, limits| mail::read(&file.bytes(limits.input)?) }
    /// See [`mail::head`].
    mail_head() -> mail::Mail { |file, limits| mail::head(&file.bytes(limits.input)?) }
    /// See [`mail::heads`].
    mail_heads(sizes: Vec<u64>) -> Vec<Option<mail::Mail>> {
        |file, limits| mail::heads(&file.bytes(limits.input)?, &sizes)
    }
    /// A mail and its HTML made safe, in one go. See [`mail::read`] and
    /// [`html::clean`].
    mail_shown(width: u32) -> (mail::Mail, Option<html::Clean>) {
        |file, limits| mail::shown(&file.bytes(limits.input)?, width)
    }
    /// See [`mail::part`].
    mail_part(index: usize) -> Bytes {
        |file, limits| mail::part(&file.bytes(limits.input)?, index).map(Bytes)
    }

    /// See [`html::clean`]. The encoding is found out.
    html(width: u32) -> html::Clean {
        |file, limits| html::clean(&html::decode(&file.bytes(limits.input)?), width)
    }

    /// See [`html::document`].
    html_document(width: u32) -> doc::Document {
        |file, limits| html::document(&html::decode(&file.bytes(limits.input)?), width)
    }
    /// See [`table::read`].
    table(from: usize, most: usize) -> table::Rows {
        |file, limits| table::read(&file.bytes(limits.input)?, from, most)
    }
    /// See [`table::grid`].
    grid(sheet: usize, from: usize, most: usize) -> table::Grid {
        |file, _limits| table::grid(file, sheet, from, most)
    }

    /// See [`photo::read`].
    photo() -> photo::Photo { |file, _limits| photo::read(file.parts()) }
    /// See [`photo::thumbnail`].
    thumbnail(side: u32) -> photo::Small { |file, _limits| photo::thumbnail(file.parts(), side) }
    /// See [`photo::preview`].
    preview(side: u32) -> photo::Small { |file, _limits| photo::preview(file.parts(), side) }
    /// See [`media::read`].
    media() -> media::Media { |file, _limits| media::read(file.parts()) }

    /// See [`archive::list`].
    archive() -> archive::Listing { |file, _limits| archive::list(file.parts()) }
    /// See [`archive::one`].
    archive_one(index: usize) -> Bytes {
        |file, limits| archive::one(file.parts(), index, limits.output).map(Bytes)
    }
    /// See [`archive::zip_end`].
    zip_end(long: u64) -> archive::End {
        |file, limits| archive::zip_end(&file.bytes(limits.input)?, long)
    }
    /// See [`archive::zip_list`].
    zip_list(end: archive::End) -> archive::Listing {
        |file, limits| archive::zip_list(&file.bytes(limits.input)?, &end)
    }
    /// See [`packed::walk`].
    walk(from: packed::Place, last: bool, every: u64, most: u64) -> packed::Walked {
        |file, limits| packed::walk(&file.bytes(limits.input)?, &from, last, every, most)
    }
    /// See [`packed::read`].
    unpack(from: packed::Place, at: u64, most: usize) -> Bytes {
        |file, limits| packed::read(&file.bytes(limits.input)?, &from, at, most).map(Bytes)
    }
    /// See [`packed::find`].
    find_packed(from: packed::Place, last: bool, search: lines::Search) -> lines::Found {
        |file, limits| packed::find(&file.bytes(limits.input)?, &from, last, &search)
    }
    /// See [`export::service`].
    export_service() -> export::Service { |file, _limits| export::service(file.parts()) }
    /// See [`export::files`].
    export_files() -> archive::Listing { |file, _limits| export::files(file.parts()) }
    /// See [`export::part`].
    export_part(entry: usize, from: u64, most: u64) -> Bytes {
        |file, limits| export::part(file.parts(), entry, from, most.min(limits.output)).map(Bytes)
    }
    /// See [`export::notion::pages`].
    notion_pages(wanted: Vec<export::notion::Wanted>, mark: String)
        -> Vec<std::result::Result<export::notion::Page, crate::Error>>
    {
        |file, _limits| export::notion::pages(file.parts(), &wanted, &mark)
    }
    /// See [`export::notion::table`].
    notion_table(entry: usize, path: String) -> export::notion::Table {
        |file, _limits| export::notion::table(file.parts(), entry, &path)
    }
    /// See [`export::bits::list`].
    export_list(end: archive::End) -> archive::Listing {
        |file, limits| export::bits::list(&file.bytes(limits.input)?, &end)
    }
    /// See [`export::bits::several`].
    export_several(bits: Vec<export::bits::Bit>) -> export::bits::Several {
        |file, limits| Ok(export::bits::several(&file.bytes(limits.input)?, &bits, limits.output / 2))
    }
    /// See [`export::google::notes`].
    keep_notes(bits: Vec<export::bits::Bit>)
        -> Vec<std::result::Result<export::google::Note, crate::Error>>
    {
        |file, limits| Ok(export::google::notes(&file.bytes(limits.input)?, &bits))
    }
    /// See [`export::google::photos::beside`].
    photo_facts(bits: Vec<export::bits::Bit>)
        -> Vec<std::result::Result<export::google::photos::Beside, crate::Error>>
    {
        |file, limits| Ok(export::google::photos::beside(&file.bytes(limits.input)?, &bits))
    }
    /// See [`export::google::chat::group`].
    chat_group(bit: export::bits::Bit) -> export::google::chat::Group {
        |file, limits| export::google::chat::group(&file.bytes(limits.input)?, &bit)
    }
    /// See [`export::google::chat::owner`].
    chat_owner(bit: export::bits::Bit) -> String {
        |file, limits| export::google::chat::owner(&file.bytes(limits.input)?, &bit)
    }
    /// See [`export::google::chat::messages`].
    chat_messages(bit: export::bits::Bit, from: usize, most: usize) -> export::google::chat::Said {
        |file, limits| export::google::chat::messages(&file.bytes(limits.input)?, &bit, from, most)
    }
    /// See [`export::google::tasks::lists`].
    task_lists(bit: export::bits::Bit) -> Vec<export::google::tasks::List> {
        |file, limits| export::google::tasks::lists(&file.bytes(limits.input)?, &bit)
    }
    /// See [`export::slack::read`].
    slack() -> export::slack::Workspace { |file, _limits| export::slack::read(file.parts()) }
    /// See [`export::slack::count`].
    slack_count(days: Vec<usize>) -> export::slack::Count {
        |file, _limits| export::slack::count(file.parts(), &days)
    }
    /// See [`export::slack::messages`].
    slack_messages(days: Vec<usize>, from: export::slack::Place, most: usize, mark: String)
        -> export::slack::Page
    {
        |file, _limits| export::slack::messages(file.parts(), &days, from, most, &mark)
    }
    /// See [`export::trello::read`].
    trello() -> export::trello::Board { |file, _limits| export::trello::read(file.parts()) }
    /// See [`pdf::read`].
    pdf() -> doc::Document { |file, limits| pdf::read(&file.bytes(limits.input)?) }
    /// See [`rtf::read`].
    rtf() -> doc::Document { |file, limits| rtf::read(&file.bytes(limits.input)?) }
    /// See [`script::run`].
    script(kit: usize) -> String {
        |file, limits| script::run(&file.bytes(limits.input)?, kit, limits.memory / 2)
    }
    /// See [`notebook::markdown`].
    notebook() -> String { |file, limits| notebook::markdown(&file.bytes(limits.input)?) }
    /// See [`settings::change`]. The file is UTF-8.
    settings(wish: settings::Wish) -> settings::Done {
        |file, limits| {
            let file = file.bytes(limits.input)?;
            Ok(settings::change(&String::from_utf8_lossy(&file), &wish))
        }
    }
    /// See [`office::read`].
    office() -> doc::Document { |file, _limits| office::read(file.parts()) }

    /// See [`mbox::list`].
    mbox(from: u64, most: usize) -> mbox::Page { |file, _limits| mbox::list(file.parts(), from, most) }
    /// See [`mbox::one`].
    mbox_one(at: u64) -> Bytes {
        |file, limits| {
            let most = usize::try_from(limits.output).unwrap_or(usize::MAX);
            mbox::one(file.parts(), at, most).map(Bytes)
        }
    }

    /// See [`mbox::cut`].
    mbox_cut(from: u64, most: usize, bytes: u64) -> mbox::Cut {
        |file, _limits| mbox::cut(file.parts(), from, most, bytes)
    }
    /// See [`mbox::letters`].
    mbox_letters(read: bool) -> mbox::Letters {
        |file, limits| {
            let most = usize::try_from(limits.output).unwrap_or(usize::MAX);
            mbox::letters(&file.bytes(limits.input)?, read, most)
        }
    }

    /// See [`ics::read`].
    calendar() -> Components { |file, limits| ics::read(&file.bytes(limits.input)?) }
    /// See [`vcf::contacts`].
    contacts() -> Vec<vcf::Contact> { |file, limits| vcf::contacts(&file.bytes(limits.input)?) }
    /// See [`vcf::read`].
    contact_cards() -> Components { |file, limits| vcf::read(&file.bytes(limits.input)?) }
}
