//! Contents on their way here.

use crate::{Remote, gone, query, read};
use nbk_core::op;
use nbk_core::{Contents, Result};
use nbk_driver::Blob;
use reqwest::{Method, Response, StatusCode, header};
use std::io;
use tokio::runtime::Handle;
use tokio::sync::mpsc;

impl Remote {
    /// Asks for contents, and says what comes. Without an answer to read there is
    /// nothing after the place that was asked for.
    pub(crate) fn contents(&self, mut ask: op::Read) -> Result<(Contents, Option<Response>)> {
        // Asked for in this way, the server says which contents it is a part of. A
        // revision or another format goes in the input.
        let from = ask.from.take().unwrap_or(0);
        let to = ask.to.take();
        let input = serde_json::to_value(&ask).map_err(crate::broken)?;
        let path = format!("/v1/read?{}", query(&input, None));
        let mut ask = self.ask(Method::GET, &path)?;
        if from > 0 || to.is_some() {
            let last = to.map(|to| to.saturating_sub(1).to_string());
            let range = format!("bytes={from}-{}", last.unwrap_or_default());
            ask = ask.header(header::RANGE, range);
        }
        let answer = self.wait(async move {
            let answer = ask.send().await.map_err(|_| gone())?;
            let status = answer.status();
            if status.is_success() || status == StatusCode::RANGE_NOT_SATISFIABLE {
                return Ok(answer);
            }
            Err(read(answer).await.map_or_else(|e| e, |_| gone()))
        })?;
        let part = answer.status() == StatusCode::PARTIAL_CONTENT;
        if from > 0 && answer.status() == StatusCode::OK {
            // It sent everything from the start. Taken for a part, that would end
            // up in the middle of a file.
            return Err(gone());
        }
        let said = |name: header::HeaderName| {
            let value = answer.headers().get(name)?;
            value.to_str().ok().map(str::to_owned)
        };
        let range = said(header::CONTENT_RANGE);
        let whole = range.and_then(|range| range.rsplit_once('/')?.1.parse().ok());
        let length = said(header::CONTENT_LENGTH).and_then(|length| length.parse().ok());
        let size: Option<u64> = if part { whole } else { length };
        let hash = said(header::ETAG);
        let hash = hash.map(|tag| tag.trim_start_matches("W/").trim_matches('"').to_owned());
        let name = said(header::CONTENT_DISPOSITION);
        let rev = said(header::HeaderName::from_static("nbk-rev"));
        let nothing = answer.status() == StatusCode::RANGE_NOT_SATISFIABLE;
        let contents = Contents {
            name: name.as_deref().map(named).unwrap_or_default(),
            rev: rev.and_then(|rev| rev.parse().ok()),
            blob: hash.zip(size).map(|(id, bytes)| Blob { id, bytes }),
            bytes: if nothing { Some(0) } else { length },
            text: None,
        };
        Ok((contents, (!nothing).then_some(answer)))
    }
}

/// The name in `attachment; filename="a_.txt"; filename*=UTF-8''%C3%A9.txt`.
fn named(disposition: &str) -> String {
    let mut parts = disposition.split(';').map(str::trim);
    let exact = parts
        .clone()
        .find_map(|p| p.strip_prefix("filename*=UTF-8''"));
    if let Some(exact) = exact {
        let name = percent_encoding::percent_decode_str(exact).decode_utf8_lossy();
        return name.into_owned();
    }
    let plain = parts.find_map(|part| part.strip_prefix("filename="));
    plain.unwrap_or_default().trim_matches('"').to_owned()
}

/// The bytes of an answer, to read as they come. Only a few pieces wait here, so
/// somebody who reads slowly does not fill the memory.
pub(crate) struct Arriving {
    pieces: mpsc::Receiver<io::Result<Vec<u8>>>,
    piece: Vec<u8>,
    at: usize,
    /// How many bytes have to come. Fewer means that the connection ended.
    left: Option<u64>,
}

impl Arriving {
    pub fn new(runtime: &Handle, mut answer: Response) -> Self {
        let left = answer.content_length();
        let (send, pieces) = mpsc::channel(4);
        runtime.spawn(async move {
            loop {
                let piece = match answer.chunk().await {
                    Ok(Some(piece)) => Ok(piece.to_vec()),
                    Ok(None) => return,
                    Err(e) => Err(io::Error::new(io::ErrorKind::ConnectionReset, e)),
                };
                let ends = piece.is_err();
                // Nobody reads any more.
                if send.send(piece).await.is_err() || ends {
                    return;
                }
            }
        });
        Self {
            pieces,
            piece: Vec::new(),
            at: 0,
            left,
        }
    }
}

impl io::Read for Arriving {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        while self.at == self.piece.len() {
            match self.pieces.blocking_recv() {
                Some(piece) => (self.piece, self.at) = (piece?, 0),
                None if self.left.is_some_and(|left| left > 0) => {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                None => return Ok(0),
            }
        }
        let rest = &self.piece[self.at..];
        let most = rest.len().min(into.len());
        into[..most].copy_from_slice(&rest[..most]);
        self.at += most;
        if let Some(left) = &mut self.left {
            *left = left.saturating_sub(most as u64);
        }
        Ok(most)
    }
}

#[cfg(test)]
mod tests {
    use super::named;

    #[test]
    fn a_name_comes_back_as_it_was() {
        let sent = "attachment; filename=\"_t_.txt\"; filename*=UTF-8''%C3%A9t%C3%A9.txt";
        assert_eq!(named(sent), "été.txt");
        assert_eq!(named("inline; filename=\"plan.md\""), "plan.md");
        assert_eq!(named("inline"), "");
    }
}
