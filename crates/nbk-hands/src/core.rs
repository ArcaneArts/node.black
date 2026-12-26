//! The operations about using a computer.

use crate::Hands;
use nbk_core::*;
use nbk_driver::async_trait;

#[async_trait]
impl Core for Hands {
    async fn run(&self, caller: &Caller, request: Request) -> Result<Answer> {
        let id = request.id.clone();
        Ok(match request.op {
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
        self.0.core.send(caller, request, bytes).await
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
