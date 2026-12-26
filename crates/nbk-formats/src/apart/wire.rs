//! What goes between the two processes. The answer is one byte for good or bad,
//! two lengths, some JSON, and bytes that are not JSON, such as an attachment.

use super::ask::Bytes;
use crate::mbox::Letters;
use crate::export::bits::Several;
use crate::photo::Small;
use crate::{Error, Limit, Result};
use serde::{Serialize, de::DeserializeOwned};
use std::io::Write;

/// An answer, ready to travel.
pub(super) struct Packed {
    json: Vec<u8>,
    bytes: Vec<u8>,
}

impl Packed {
    /// For a person to read.
    pub(super) fn show(&self) -> Result<String> {
        if self.json.is_empty() {
            return Ok(format!("{} bytes", self.bytes.len()));
        }
        let value: serde_json::Value =
            serde_json::from_slice(&self.json).map_err(Error::not_working)?;
        serde_json::to_string_pretty(&value).map_err(Error::not_working)
    }
}

/// Something that can be an answer.
pub(super) trait Answer: Sized {
    fn pack(self) -> Result<Packed>;
    fn unpack(packed: Packed) -> Result<Self>;
}

impl<T: Serialize + DeserializeOwned> Answer for T {
    fn pack(self) -> Result<Packed> {
        Ok(Packed {
            json: serde_json::to_vec(&self).map_err(Error::not_working)?,
            bytes: Vec::new(),
        })
    }
    fn unpack(packed: Packed) -> Result<Self> {
        serde_json::from_slice(&packed.json).map_err(Error::not_working)
    }
}

impl Answer for Bytes {
    fn pack(self) -> Result<Packed> {
        Ok(Packed {
            json: Vec::new(),
            bytes: self.0,
        })
    }
    fn unpack(packed: Packed) -> Result<Self> {
        Ok(Self(packed.bytes))
    }
}

impl Answer for Several {
    fn pack(self) -> Result<Packed> {
        Ok(Packed {
            bytes: self.bytes,
            ..self.sizes.pack()?
        })
    }
    fn unpack(mut packed: Packed) -> Result<Self> {
        let bytes = std::mem::take(&mut packed.bytes);
        let sizes = Answer::unpack(packed)?;
        Ok(Self { sizes, bytes })
    }
}

impl Answer for Small {
    fn pack(self) -> Result<Packed> {
        Ok(Packed {
            bytes: self.bytes,
            ..self.about.pack()?
        })
    }
    fn unpack(mut packed: Packed) -> Result<Self> {
        let bytes = std::mem::take(&mut packed.bytes);
        let about = Answer::unpack(packed)?;
        Ok(Self { about, bytes })
    }
}

impl Answer for Letters {
    fn pack(self) -> Result<Packed> {
        Ok(Packed {
            bytes: self.bytes,
            ..self.list.pack()?
        })
    }
    fn unpack(mut packed: Packed) -> Result<Self> {
        let bytes = std::mem::take(&mut packed.bytes);
        let list = Answer::unpack(packed)?;
        Ok(Self { list, bytes })
    }
}

/// How much comes before the JSON.
pub(super) const START: usize = 1 + 8 + 8;

/// Writes an answer, or the reason there is none.
pub(super) fn send(answer: Result<Packed>, most: u64, mut to: impl Write) -> std::io::Result<()> {
    let long = |p: &Packed| (p.json.len() + p.bytes.len()) as u64;
    let (good, packed) = match answer {
        Ok(packed) if long(&packed) <= most => (true, Ok(packed)),
        Ok(_) => (false, Error::too_much(Limit::Output).pack()),
        Err(e) => (false, e.pack()),
    };
    let packed = packed.map_err(std::io::Error::other)?;
    to.write_all(&[u8::from(good)])?;
    to.write_all(&(packed.json.len() as u64).to_le_bytes())?;
    to.write_all(&(packed.bytes.len() as u64).to_le_bytes())?;
    to.write_all(&packed.json)?;
    to.write_all(&packed.bytes)?;
    to.flush()
}

/// Understands what the other process wrote. Nothing in it is trusted.
pub(super) fn receive(mut all: Vec<u8>) -> Result<Packed> {
    let wrong = || Error::not_working("its answer was cut short");
    let length = |at: usize| {
        let bytes = all.get(at..at + 8)?.try_into().ok()?;
        usize::try_from(u64::from_le_bytes(bytes)).ok()
    };
    let (json, bytes) = length(1).zip(length(9)).ok_or_else(wrong)?;
    let fits = json.checked_add(bytes).and_then(|n| n.checked_add(START));
    if fits != Some(all.len()) {
        return Err(wrong());
    }
    let good = all[0] == 1;
    let bytes = all.split_off(START + json);
    all.drain(..START);
    let packed = Packed { json: all, bytes };
    match good {
        true => Ok(packed),
        false => Err(Error::unpack(packed)?),
    }
}
