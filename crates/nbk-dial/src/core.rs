//! The operations about programs.

use crate::using::Going;
use crate::{Dials, Inner, Use, hold};
use nbk_core::op::{self, Get};
use nbk_core::*;
use nbk_driver::async_trait;
use std::sync::Arc;

/// How many uses are on a page when nobody says, and at most.
const PAGE: usize = 50;
const LONGEST_PAGE: usize = 500;

impl Inner {
    async fn join_code(&self, caller: &Caller, ask: op::JoinCode) -> Result<CodeToJoin> {
        let passed = self.tree.pass(caller, &ask.into()).await?;
        // Says so if this is nothing that a program can stand for.
        self.tree.dialer(&passed.node).await?;
        let key = self.key().await?;
        let made = self.codes.make(&passed.node, passed.who, self.now());
        let (code, until) = made.map_err(|e| Error::broken(e.to_string()))?;
        Ok(CodeToJoin {
            code: code.shown().to_string(),
            until,
            server: key.public().short(),
        })
    }

    async fn use_of(&self, it: Use) -> Result<UseOf> {
        Ok(UseOf {
            id: it.id,
            what: it.what,
            who: self.tree.who_is(&it.who).await?,
            at: it.at,
            ended: it.ended,
            how: it.how,
            about: it.about,
        })
    }

    fn going_at(&self, node: &NodeId) -> Vec<Arc<Going>> {
        let going = hold(&self.everybody.going);
        let mut here: Vec<_> = going
            .values()
            .filter(|one| one.node == *node)
            .cloned()
            .collect();
        here.sort_by(|a, b| (a.at, &a.id).cmp(&(b.at, &b.id)));
        here
    }

    async fn program(&self, caller: &Caller, node: NodeId) -> Result<Program> {
        let dialer = self.tree.dialer(&node).await?;
        let here = hold(&self.everybody.here).get(&node).cloned();
        let last = hold(&self.everybody.last).get(&node).cloned();
        let last = last.filter(|_| here.is_none() && dialer.key.is_some());
        let mut uses = Vec::new();
        if self.tree.level_of(caller, &node).await? >= Some(Level::Write) {
            for one in self.going_at(&node) {
                uses.push(
                    self.use_of(Use {
                        id: one.id.clone(),
                        node: one.node.clone(),
                        what: one.what.clone(),
                        who: one.who.clone(),
                        at: one.at,
                        ended: None,
                        how: None,
                        about: one.about.clone(),
                    })
                    .await?,
                );
            }
        }
        Ok(Program {
            r#ref: node.into(),
            joined: dialer.key.is_some(),
            here: here.is_some(),
            since: match &here {
                Some(here) => Some(here.since),
                None => last.as_ref().map(|last| last.at),
            },
            why: last.map(|last| last.why),
            uses,
        })
    }

    async fn programs(&self, caller: &Caller, ask: op::Programs) -> Result<Vec<Program>> {
        let nodes = match ask.r#ref {
            Some(node) => {
                let look = Get { r#ref: node };
                vec![self.tree.pass(caller, &look.into()).await?.node]
            }
            None => self.tree.dialers(caller).await?,
        };
        let mut out = Vec::new();
        for node in nodes {
            out.push(self.program(caller, node).await?);
        }
        Ok(out)
    }

    async fn uses(&self, caller: &Caller, ask: op::Uses) -> Result<Page<UseOf>> {
        let (after, limit) = (ask.after.clone(), ask.limit);
        let node = self.tree.pass(caller, &ask.into()).await?.node;
        self.tree.dialer(&node).await?;
        let limit = limit.unwrap_or(PAGE).clamp(1, LONGEST_PAGE);
        let mut found = self.log.of(&node, after.as_deref(), limit + 1)?;
        let more = found.len() > limit;
        found.truncate(limit);
        let next = found.last().filter(|_| more).map(|last| last.id.clone());
        let mut items = Vec::new();
        for one in found {
            items.push(self.use_of(one).await?);
        }
        Ok(Page { items, next })
    }

    async fn end_use(&self, caller: &Caller, ask: op::EndUse) -> Result<Done> {
        let id = ask.id.clone();
        let passed = self.tree.pass(caller, &ask.into()).await?;
        let mut here = self.going_at(&passed.node).into_iter();
        let one = here.find(|one| one.id == id);
        let one = one.ok_or_else(|| Error::not_found(format!("use {id}")))?;
        let why = format!("{} ended it", passed.who.name);
        one.stop.send_if_modified(|stop| {
            let first = stop.is_none();
            stop.get_or_insert(why);
            first
        });
        Ok(Done {})
    }
}

#[async_trait]
impl Core for Dials {
    async fn run(&self, caller: &Caller, request: Request) -> Result<Answer> {
        let it = &self.0;
        Ok(match request.op {
            Op::JoinCode(ask) => Answer::JoinCode(it.join_code(caller, ask).await?),
            Op::Programs(ask) => Answer::Programs(it.programs(caller, ask).await?),
            Op::Uses(ask) => Answer::Uses(it.uses(caller, ask).await?),
            Op::EndUse(ask) => Answer::EndUse(it.end_use(caller, ask).await?),
            Op::CutOff(ask) => {
                let node = it.tree.pass(caller, &ask.into()).await?.node;
                it.tree.dialer(&node).await?;
                it.cut_off(&node).await?;
                Answer::CutOff(Done {})
            }
            _ => return it.core.run(caller, request).await,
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
