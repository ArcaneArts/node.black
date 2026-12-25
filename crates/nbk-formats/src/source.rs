use crate::{Error, Limit, Result};
use std::fs::File;
use std::io::{Cursor, Read, Seek, SeekFrom};

/// A file to read. Large ones stay on disk, and only the parts a reader asks
/// for are read.
#[derive(Debug)]
pub enum Source {
    /// The whole file, in memory.
    Bytes(Vec<u8>),
    /// An open file. It is read from its start, wherever it stands now.
    File(File),
}

impl Source {
    /// Everything in it, or an error if that is more than `most`.
    pub fn bytes(self, most: u64) -> Result<Vec<u8>> {
        let too_much = Err(Error::too_much(Limit::Input));
        match self {
            Self::Bytes(bytes) if bytes.len() as u64 > most => too_much,
            Self::Bytes(bytes) => Ok(bytes),
            Self::File(mut file) => {
                if file.seek(SeekFrom::End(0))? > most {
                    return too_much;
                }
                file.seek(SeekFrom::Start(0))?;
                let mut bytes = Vec::new();
                file.take(most).read_to_end(&mut bytes)?;
                Ok(bytes)
            }
        }
    }

    /// Something to read any part of.
    pub fn parts(self) -> Box<dyn ReadSeek> {
        match self {
            Self::Bytes(bytes) => Box::new(Cursor::new(bytes)),
            Self::File(file) => Box::new(file),
        }
    }
}

/// Something any part of which can be read.
pub trait ReadSeek: Read + Seek {}
impl<T: Read + Seek> ReadSeek for T {}

impl From<Vec<u8>> for Source {
    fn from(bytes: Vec<u8>) -> Self {
        Self::Bytes(bytes)
    }
}
impl From<&[u8]> for Source {
    fn from(bytes: &[u8]) -> Self {
        Self::Bytes(bytes.to_vec())
    }
}
impl From<&str> for Source {
    fn from(text: &str) -> Self {
        Self::Bytes(text.into())
    }
}
impl From<String> for Source {
    fn from(text: String) -> Self {
        Self::Bytes(text.into())
    }
}
impl From<File> for Source {
    fn from(file: File) -> Self {
        Self::File(file)
    }
}
