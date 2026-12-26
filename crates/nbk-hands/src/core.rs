//! The operations about using a computer.

use crate::Hands;
use nbk_core::*;
use nbk_driver::async_trait;

/// What became of something that may be about the files of a computer.
#[allow(clippy::large_enum_variant, reason = "there is one at a time")]
enum Files {
    Done(Answer),
    /// It is about something else. Here it is again.
    NotOurs(Request, Option<Bytes>),
}

impl Hands {
    /// Does an operation if it is about a file on a computer. What the tree cannot do
    /// with one says so there.
    async fn on_files(
        &self,
        caller: &Caller,
        request: Request,
        bytes: Option<Bytes>,
    ) -> Result<Files> {
        let id = request.id.as_deref();
        let at = |at: &Target| {
            let at = at.clone();
            async move { self.on_computer(caller, &at).await }
        };
        Ok(Files::Done(match &request.op {
            Op::Get(ask) => match at(&ask.r#ref).await? {
                Some(it) => Answer::Get(self.get_file(caller, &it).await?),
                None => return Ok(Files::NotOurs(request, bytes)),
            },
            Op::List(ask) => {
                // The computer itself is listed too, for whoever may use it.
                let it = self.0.dials.tree().inside(caller, &ask.r#ref).await?;
                match it.filter(|it| it.level >= Level::Write) {
                    Some(it) => Answer::List(self.list_files(caller, &it, ask.clone()).await?),
                    None => return Ok(Files::NotOurs(request, bytes)),
                }
            }
            Op::Read(ask) => match at(&ask.r#ref).await? {
                Some(it) => Answer::Read(self.read_file(caller, &it, ask).await?),
                None => return Ok(Files::NotOurs(request, bytes)),
            },
            Op::Write(ask) => match at(&ask.r#ref).await? {
                Some(it) => {
                    let ask = ask.clone();
                    Answer::Write(self.write_file(caller, &it, ask, bytes, id).await?)
                }
                None => return Ok(Files::NotOurs(request, bytes)),
            },
            Op::Create(ask) => match at(&ask.r#in).await? {
                Some(it) => {
                    let ask = ask.clone();
                    Answer::Create(self.create_file(caller, &it, ask, bytes, id).await?)
                }
                None => return Ok(Files::NotOurs(request, bytes)),
            },
            Op::Move(ask) => {
                let to = match &ask.to {
                    Some(to) => Some(at(to).await?),
                    None => None,
                };
                match (at(&ask.r#ref).await?, to) {
                    (Some(it), None) => Answer::Move(self.move_file(caller, &it, None, ask).await?),
                    (Some(it), Some(Some(to))) => {
                        Answer::Move(self.move_file(caller, &it, Some(to), ask).await?)
                    }
                    (None, None | Some(None)) => return Ok(Files::NotOurs(request, bytes)),
                    (Some(_), Some(None)) | (None, Some(Some(_))) => {
                        return Err(crate::files::elsewhere());
                    }
                }
            }
            Op::Comment(ask) if at(&ask.r#ref).await?.is_some() => {
                return Err(Error::unsupported("comments on files of a computer"));
            }
            Op::Trash(ask) => match at(&ask.r#ref).await? {
                Some(it) => {
                    self.trash_file(caller, &it).await?;
                    Answer::Trash(Done {})
                }
                None => return Ok(Files::NotOurs(request, bytes)),
            },
            _ => return Ok(Files::NotOurs(request, bytes)),
        }))
    }
}

#[async_trait]
impl Core for Hands {
    async fn run(&self, caller: &Caller, request: Request) -> Result<Answer> {
        let id = request.id.clone();
        let request = match self.on_files(caller, request, None).await? {
            Files::Done(answer) => return Ok(answer),
            Files::NotOurs(request, _) => request,
        };
        Ok(match request.op {
            Op::SeeScreen(ask) => {
                let (node, screen) = (ask.r#ref, ask.screen);
                Answer::SeeScreen(self.screen(caller, &node, screen, vec![]).await?)
            }
            Op::UseScreen(ask) => {
                let (node, screen) = (ask.r#ref, ask.screen);
                Answer::UseScreen(self.screen(caller, &node, screen, ask.acts).await?)
            }
            Op::Copy(ask) => Answer::Copy(self.copy(caller, ask.from, ask.to).await?),
            Op::Copies(_) => {
                // Says so if they are signed out.
                self.0.dials.tree().dialers(caller).await?;
                Answer::Copies(self.copies_of(caller))
            }
            Op::StopCopy(ask) => {
                self.0.dials.tree().dialers(caller).await?;
                self.stop_copy(caller, &ask.id)?;
                Answer::StopCopy(Done {})
            }
            Op::RunCommand(ask) => Answer::RunCommand(self.run_command(caller, ask, id).await?),
            Op::Terminals(ask) => {
                let dials = &self.0.dials;
                let passed = dials.tree().pass(caller, &ask.into()).await?;
                dials.tree().dialer(&passed.node).await?;
                Answer::Terminals(self.terminals_of(&passed.who.user, &passed.node))
            }
            _ => return self.0.core.run(caller, request).await,
        })
    }

    async fn send(&self, caller: &Caller, request: Request, bytes: Bytes) -> Result<Answer> {
        match self.on_files(caller, request, Some(bytes)).await? {
            Files::Done(answer) => Ok(answer),
            Files::NotOurs(request, bytes) => {
                let bytes = bytes.unwrap_or_else(|| Box::new(std::io::empty()));
                self.0.core.send(caller, request, bytes).await
            }
        }
    }

    async fn write_late(
        &self,
        caller: &Caller,
        write: op::Write,
        id: String,
        bytes: Bytes,
    ) -> Result<Entry> {
        self.0.core.write_late(caller, write, id, bytes).await
    }

    async fn open(&self, caller: &Caller, read: op::Read) -> Result<(Contents, Bytes)> {
        if let Some(it) = self.on_computer(caller, &read.r#ref).await? {
            return self.open_file(caller, &it, &read).await;
        }
        self.0.core.open(caller, read).await
    }

    async fn answer(
        &self,
        caller: &Caller,
        node: &Target,
        ask: nbk_driver::Ask,
    ) -> Result<nbk_driver::Answer> {
        self.0.core.answer(caller, node, ask).await
    }

    async fn watch(&self, caller: &Caller, watch: op::Watch) -> Result<Box<dyn Events>> {
        self.0.core.watch(caller, watch).await
    }
}
