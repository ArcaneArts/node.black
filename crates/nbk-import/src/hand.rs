//! The hand of whoever imports. Everything an import does goes through here: as
//! that person, with an ID for each step. So access, quota and history are what
//! they would be if they had done it by hand, and doing a step again gives the
//! first answer and makes nothing twice.

use nbk_core::{Ask, Caller, Core, Error, NodeId, Request, Result, Target};
use nbk_driver::{Fields, Value};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Cursor, Seek as _};
use std::sync::Arc;
use std::time::Duration;

/// How often something is tried that does not answer.
const TRIES: u32 = 6;

/// What is in a file.
pub(crate) enum Contents {
    /// All of it.
    Bytes(Vec<u8>),
    /// It is on the disk, because it is large.
    File(File),
}

impl Contents {
    /// From the start, as often as somebody asks.
    fn read(&self) -> Result<nbk_core::Bytes> {
        let disk = |e: std::io::Error| Error::broken(format!("reading a file again: {e}"));
        Ok(match self {
            Self::Bytes(bytes) => Box::new(Cursor::new(bytes.clone())),
            Self::File(file) => {
                let mut file = file.try_clone().map_err(disk)?;
                file.rewind().map_err(disk)?;
                Box::new(file)
            }
        })
    }
}

/// Does things as somebody, for one import.
#[derive(Clone)]
pub(crate) struct Hand {
    core: Arc<dyn Core>,
    caller: Caller,
    /// The ID of the import. Nobody can guess it, so nobody can guess what is
    /// made from it.
    import: String,
}

impl Hand {
    pub fn new(core: Arc<dyn Core>, caller: Caller, import: &str) -> Self {
        Self {
            core,
            caller,
            import: import.to_owned(),
        }
    }

    pub fn caller(&self) -> &Caller {
        &self.caller
    }

    /// An ID that is the same every time this import comes to the same thing, as
    /// 32 letters and digits.
    pub fn id(&self, of: &[&str]) -> String {
        let mut hash = Sha256::new();
        for part in [self.import.as_str()].iter().chain(of) {
            hash.update((part.len() as u64).to_le_bytes());
            hash.update(part);
        }
        let hash = hash.finalize();
        hash.iter().take(16).map(|b| format!("{b:02x}")).collect()
    }

    /// The same, for a node.
    pub fn node(&self, of: &[&str]) -> Result<NodeId> {
        self.id(of).parse()
    }

    /// Looks at something.
    pub async fn look<A: Ask + Send>(&self, ask: A) -> Result<A::Answer> {
        nbk_core::ask(&*self.core, &self.caller, ask).await
    }

    /// Does one step. If the server is only busy, it waits and tries again.
    pub async fn step<A: Ask + Send + Clone>(&self, step: &str, ask: A) -> Result<A::Answer> {
        let mut tried = 0;
        loop {
            let request = Request {
                op: ask.clone().into(),
                id: Some(format!("import-{}-{step}", self.import)),
            };
            let answer = match self.core.run(&self.caller, request).await {
                Ok(answer) => answer,
                Err(Error::Unavailable { .. } | Error::Conflict { .. }) if tried < TRIES => {
                    tokio::time::sleep(Duration::from_millis(250 << tried)).await;
                    tried += 1;
                    continue;
                }
                Err(e) => return Err(e),
            };
            return A::answer(answer).ok_or_else(|| Error::broken("another answer came back"));
        }
    }

    /// Uses an action, and gives what the driver replied.
    pub async fn act(&self, step: &str, on: &NodeId, action: &str, input: Value) -> Result<Value> {
        self.act_on(step, on, action, None, input).await
    }

    /// The same on a record.
    pub async fn act_on(
        &self,
        step: &str,
        node: &NodeId,
        action: &str,
        on: Option<String>,
        input: Value,
    ) -> Result<Value> {
        let call = nbk_core::op::Call {
            r#ref: Target::from(node.clone()),
            action: action.to_owned(),
            on,
            input: fields(input),
            base: None,
        };
        Ok(self.step(step, call).await?.reply)
    }

    /// Makes a file, or whatever its ending says it is, with what is in it.
    pub async fn put(
        &self,
        id: NodeId,
        folder: &NodeId,
        name: &str,
        contents: Contents,
    ) -> Result<nbk_core::Entry> {
        let mut tried = 0;
        loop {
            let request = Request {
                id: Some(format!("import-{}-put-{id}", self.import)),
                op: nbk_core::op::Create {
                    r#in: Target::from(folder.clone()),
                    id: Some(id.clone()),
                    name: name.to_owned(),
                    kind: None,
                    input: Fields::new(),
                    text: None,
                    blob: None,
                    rename: true,
                }
                .into(),
            };
            match self
                .core
                .send(&self.caller, request, contents.read()?)
                .await
            {
                Ok(nbk_core::Answer::Create(made)) => return Ok(made.entry),
                Ok(_) => return Err(Error::broken("another answer came back")),
                Err(Error::Unavailable { .. } | Error::Conflict { .. }) if tried < TRIES => {
                    tokio::time::sleep(Duration::from_millis(250 << tried)).await;
                    tried += 1;
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Stores bytes, to be named in the action that follows.
    pub async fn upload(&self, contents: &Contents) -> Result<String> {
        let ask = nbk_core::op::Upload { label: None };
        let request = Request::from(nbk_core::Op::from(ask));
        match self
            .core
            .send(&self.caller, request, contents.read()?)
            .await?
        {
            nbk_core::Answer::Upload(blob) => Ok(blob.id),
            _ => Err(Error::broken("another answer came back")),
        }
    }

    /// Makes a node.
    pub async fn make(
        &self,
        id: NodeId,
        folder: &NodeId,
        name: &str,
        kind: &str,
        input: Value,
    ) -> Result<nbk_core::Entry> {
        let step = format!("make-{id}");
        let create = nbk_core::op::Create {
            r#in: Target::from(folder.clone()),
            id: Some(id),
            name: name.to_owned(),
            kind: Some(kind.to_owned()),
            input: fields(input),
            text: None,
            blob: None,
            rename: true,
        };
        Ok(self.step(&step, create).await?.entry)
    }
}

/// Named values, from a piece of JSON.
pub(crate) fn fields(input: Value) -> Fields {
    match input {
        Value::Object(fields) => fields,
        _ => Fields::new(),
    }
}
