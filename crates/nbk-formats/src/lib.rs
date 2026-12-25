//! Reads and writes file formats: bytes in, plain data out, for a screen, the
//! search index and an AI alike.
//!
//! Every reader is a plain function and can be called directly. **For a file
//! that came from somebody else, use [`Apart`]**, which has the
//! same readers as methods. It runs them in a process of its own with limits on
//! time, memory and output, so a file made to break the reader gives an
//! [`Error`] and nothing else.
//!
//! ```no_run
//! # async fn example(bytes: Vec<u8>) -> nbk_formats::Result<()> {
//! let formats = nbk_formats::Apart::this_program()?;
//! let mail = formats.mail(bytes).await?;
//! println!("{}: {}", mail.subject, mail.text);
//! # Ok(()) }
//! ```
//!
//! `docs/FORMATS.md` lists what is read, what is refused and why.

#[cfg(feature = "apart")]
pub mod apart;
pub mod archive;
pub mod component;
pub mod doc;
mod draw;
mod error;
pub mod export;
#[cfg(feature = "apart")]
pub mod film;
pub mod html;
pub mod ics;
pub mod kind;
pub mod lines;
pub mod mail;
pub mod markdown;
pub mod mbox;
pub mod media;
mod name;
pub mod notebook;
pub mod office;
pub mod packed;
pub mod pdf;
pub mod photo;
pub mod picture;
pub mod rtf;
pub mod script;
pub mod settings;
mod source;
pub mod table;
pub mod text;
pub mod vcf;

#[cfg(feature = "apart")]
pub use apart::Apart;
pub use error::{Error, Limit, Result};
pub use name::safe_name;
pub use source::Source;

#[cfg(test)]
mod tests;
