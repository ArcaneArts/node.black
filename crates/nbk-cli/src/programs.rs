//! Between the doors and whoever holds the connections to programs that dial in.
//! Neither knows the other.

use nbk_core::{Caller, Error, Target};
use nbk_dial::Dials;
use nbk_driver::{Value, async_trait};
use nbk_hands::Hands;
use nbk_link::Pipe;
use nbk_server::{Opened, Programs};

pub struct Between(pub Dials, pub Hands);

#[async_trait]
impl Programs for Between {
    async fn came(&self, pipe: Pipe, known: Box<dyn FnOnce() + Send>) {
        self.0.came(pipe, known).await;
    }

    async fn open(
        &self,
        caller: &Caller,
        node: &Target,
        what: &str,
        ask: Value,
    ) -> Result<Opened, Error> {
        let session = self.1.open(caller, node, what, ask).await?;
        Ok(Opened {
            id: session.id,
            ready: session.ready,
            to: session.to,
            from: session.from,
        })
    }
}
