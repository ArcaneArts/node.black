//! Codes that let a program join. They are only in memory: after a restart of the
//! server, whoever still had one makes another.

use crate::hold;
use nbk_core::{NodeId, Time};
use nbk_link::Code;
use nbk_tree::Asker;
use std::collections::HashMap;
use std::sync::Mutex;
use zeroize::Zeroizing;

/// How long a code works.
pub(crate) const LASTS: Time = 15 * 60 * 1000;
/// How many there can be at once. Each is somebody with Write who asked for it.
const MOST: usize = 1000;

/// Somebody waits for a program.
pub(crate) struct Waiting {
    pub shared: Zeroizing<[u8; 32]>,
    pub node: NodeId,
    /// Whoever made the code. If they have no access any more when it is used, it
    /// does not work.
    pub by: Asker,
    pub until: Time,
}

#[derive(Default)]
pub(crate) struct Codes(Mutex<HashMap<String, Waiting>>);

impl Codes {
    /// Makes a code for a node. An earlier one for the same node ends.
    pub fn make(&self, node: &NodeId, by: Asker, now: Time) -> nbk_link::Result<(Code, Time)> {
        let mut all = hold(&self.0);
        all.retain(|_, one| one.until > now && one.node != *node);
        if all.len() >= MOST {
            let oldest = all.iter().min_by_key(|(_, one)| one.until);
            let oldest = oldest.map(|(name, _)| name.clone());
            oldest.and_then(|name| all.remove(&name));
        }
        // Two that start the same are rare, and would keep each other out.
        let code = loop {
            let code = Code::new()?;
            if !all.contains_key(code.name()) {
                break code;
            }
        };
        let until = now + LASTS;
        let waiting = Waiting {
            shared: code.shared(),
            node: node.clone(),
            by,
            until,
        };
        all.insert(code.name().to_owned(), waiting);
        Ok((code, until))
    }

    /// What a program has to know to come in with the code of this name. It is
    /// still there after that, because whoever only knows the name must not be able
    /// to use it up.
    pub fn shared(&self, name: &str, now: Time) -> Option<Zeroizing<[u8; 32]>> {
        let all = hold(&self.0);
        let one = all.get(name).filter(|one| one.until > now);
        one.map(|one| one.shared.clone())
    }

    /// Uses a code up. Of two programs that come with the same one at the same
    /// moment, one gets it.
    pub fn take(&self, name: &str, now: Time) -> Option<Waiting> {
        let mut all = hold(&self.0);
        all.remove(name).filter(|one| one.until > now)
    }

    /// Ends the codes for a node.
    pub fn end(&self, node: &NodeId) {
        hold(&self.0).retain(|_, one| one.node != *node);
    }
}
