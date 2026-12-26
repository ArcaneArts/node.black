//! What CalDAV needs from the core, all of it as whoever signed in. So the core
//! decides what they see and may do, as it does everywhere else.

use crate::door::Door;
use nbk_calendar::dav::{self, Calendar, Someone};
use nbk_core::op::{Call, Create, Customize, Find, GetMe, Move, Trash};
use nbk_core::{Caller, Level, NodeId, Request, Target};
use nbk_driver::{Answer, Ask, Error, Result, Value, async_trait};
use serde_json::Map;

/// The calendars of one person, for one request.
pub(super) struct Shelf<'a> {
    door: &'a Door,
    caller: Caller,
    me: NodeId,
    name: String,
}

/// What the core says, in the words of a driver.
fn told(e: nbk_core::Error) -> Error {
    use nbk_core::Error as Core;
    match e {
        // The same for both, or somebody could find out what there is.
        Core::NoAccess { needs: Level::Read } => Error::not_found("this calendar"),
        Core::NotFound { what } => Error::NotFound { what },
        Core::NoAccess { needs } => Error::NoAccess { needs },
        Core::BadInput { field, why } => Error::BadInput { field, why },
        Core::Conflict { what, .. } => Error::Conflict { what },
        Core::Unsupported { what } => Error::Unsupported { what },
        Core::Unavailable { what } => Error::Unavailable { what },
        Core::Prove => Error::Prove,
        e @ (Core::Refused { .. } | Core::Taken { .. }) => Error::bad_input("name", e.to_string()),
        // Asking again later may work, once somebody made room.
        e @ Core::Full { .. } => Error::Unavailable {
            what: e.to_string(),
        },
        e @ (Core::SignedOut | Core::CutOff | Core::Broken { .. }) => Error::broken(e.to_string()),
    }
}

fn node(id: &str) -> Result<Target> {
    let id: NodeId = id.parse().map_err(|_| Error::not_found("this calendar"))?;
    Ok(id.into())
}

impl<'a> Shelf<'a> {
    pub(super) async fn of(door: &'a Door, caller: Caller) -> nbk_core::Result<Self> {
        let me = nbk_core::ask(&*door.core, &caller, GetMe {}).await?.user;
        Ok(Self {
            door,
            caller,
            me: me.id,
            name: me.name,
        })
    }

    /// Does something to the end, even if the app hangs up.
    async fn run<A: nbk_core::Ask>(&self, ask: A) -> Result<A::Answer> {
        let answer = self.door.run(&self.caller, Request::from(ask.into()));
        let answer = answer.await.map_err(told)?;
        A::answer(answer).ok_or_else(|| Error::broken("the answer of another operation"))
    }
}

#[async_trait]
impl dav::Shelf for Shelf<'_> {
    fn me(&self) -> Someone {
        Someone {
            id: self.me.to_string(),
            name: self.name.clone(),
            email: String::new(),
        }
    }

    async fn calendars(&self) -> Result<Vec<Calendar>> {
        let (mut all, mut after) = (Vec::new(), None);
        loop {
            let find = Find {
                kind: Some("calendar".into()),
                shape: None,
                under: None,
                after,
                limit: None,
            };
            let page = self.run(find).await?;
            all.extend(page.items.into_iter().filter_map(|it| {
                Some(Calendar {
                    id: it.r#ref.node.to_string(),
                    name: it.name,
                    level: it.level?,
                    revision: it.inside.unwrap_or_default(),
                    color: it
                        .look
                        .and_then(|look| look.color)
                        .map(|color| (color.hue, color.saturation)),
                })
            }));
            after = page.next;
            if after.is_none() {
                return Ok(all);
            }
        }
    }

    async fn ask(&self, calendar: &str, ask: Ask) -> Result<Answer> {
        let node = node(calendar)?;
        let answer = self.door.core.answer(&self.caller, &node, ask).await;
        answer.map_err(told)
    }

    async fn call(&self, calendar: &str, action: &str, input: Value) -> Result<Value> {
        let input = match input {
            Value::Object(input) => input,
            _ => Map::new(),
        };
        let call = Call {
            r#ref: node(calendar)?,
            action: action.into(),
            on: None,
            input,
            base: None,
        };
        Ok(self.run(call).await?.reply)
    }

    async fn make(&self, asked: &str, name: &str) -> Result<String> {
        let create = Create {
            r#in: self.me.clone().into(),
            // Or it gets one of ours, and the answer says so.
            id: asked.parse().ok(),
            name: name.into(),
            kind: Some("calendar".into()),
            input: Map::new(),
            text: None,
            blob: None,
            rename: true,
            dated: None,
        };
        Ok(self.run(create).await?.entry.r#ref.node.to_string())
    }

    async fn rename(&self, calendar: &str, name: &str) -> Result<()> {
        let to = Move {
            r#ref: node(calendar)?,
            to: None,
            name: Some(name.into()),
            base: None,
            rename: false,
        };
        self.run(to).await.map(drop)
    }

    async fn paint(&self, calendar: &str, hue: u16, saturation: u8) -> Result<()> {
        let look = Customize {
            r#ref: node(calendar)?,
            color: Some(nbk_core::Shade { hue, saturation }),
            emoji: None,
            picture: None,
        };
        self.run(look).await.map(drop)
    }

    async fn remove(&self, calendar: &str) -> Result<()> {
        let trash = Trash {
            r#ref: node(calendar)?,
            base: None,
        };
        self.run(trash).await.map(drop)
    }
}
