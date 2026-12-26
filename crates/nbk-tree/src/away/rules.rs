//! What can be put in a folder on another server, and what can be taken back.

use super::{Known, UNWANTED, write};
use crate::drivers::{Known as Kind, LINK, Work};
use crate::find::Found;
use crate::people::Me;
use crate::place::Place;
use crate::{Inner, hold, ids, stored};
use nbk_core::{Error, Level, NodeId, Result, Time};
use nbk_driver::{Cx, Fields, SyncWay, Value};
use nbk_store::{Entry as Stored, Keep, Lies, Version};

/// How much is looked through before something goes into such a folder.
const MOST: usize = 200_000;
/// How many megabytes are kept of what was replaced or removed over there, unless
/// somebody chose something else.
const KEEP: u64 = 1024;
/// The settings of such a folder that the core reads itself, if its kind has them.
const KEEP_FIELD: &str = "keep";
const INSIDE_FIELD: &str = "inside";

/// Something that was deleted for good, and is still over there.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Unwanted {
    pub at: String,
    /// The version of a file, or `None` for a folder.
    pub version: Option<String>,
    /// When somebody deleted it.
    #[serde(default)]
    pub when: Time,
    /// What it was here. Until it is gone over there, it is still known by its name,
    /// so that nobody finds it again.
    #[serde(default)]
    pub node: Option<NodeId>,
}

impl Inner {
    /// Whether nodes of a kind can be over there: files, and plain folders.
    pub(super) fn can_be_away(&self, kind: &str) -> bool {
        if kind == self.kinds.top {
            return true;
        }
        let known = self.drivers.find(kind);
        kind != LINK
            && known.is_some_and(|known| {
                let kind = &known.kind;
                kind.sync == SyncWay::File && !kind.holds_nodes && kind.input.is_empty()
            })
    }

    /// An error if something of this kind cannot be made in a folder, because that
    /// is on another server.
    pub fn fits_away(&self, folder: &Place, kind: &str) -> Result<()> {
        if folder.root_away().is_none() || self.can_be_away(kind) {
            return Ok(());
        }
        Err(only_files())
    }

    /// The same for something that is there already, with everything in it.
    pub fn may_go_away(&self, me: &Me, place: &Place, to: &Place) -> Result<()> {
        if to.root_away().is_none() {
            return Ok(());
        }
        let entry = self.place(&place.id)?.1;
        if !self.can_be_away(&entry.kind) {
            return Err(only_files());
        }
        // It was in such a folder before, so everything in it fits.
        if place.is_away().is_some() || !place.holds_nodes {
            return Ok(());
        }
        let mut open = vec![entry.id.clone()];
        let mut seen = 0;
        while let Some(folder) = open.pop() {
            let mut after: Option<String> = None;
            loop {
                let page = self.storage.all_children(&folder, after.as_deref(), 500);
                let page = page.map_err(|e| self.wrong(e))?;
                let Some(last) = page.last() else { break };
                after = Some(last.id.clone());
                seen += page.len();
                if seen > MOST {
                    return Err(Error::refused(format!(
                        "there are more than {MOST} things in it. Move them in smaller parts"
                    )));
                }
                for child in page {
                    if !self.can_be_away(&child.kind) {
                        // Its name only for those who can see it.
                        let sees = me.level(&*self.place_of(&child)?).is_some();
                        let what = if sees {
                            &*child.name
                        } else {
                            "something in it"
                        };
                        return Err(Error::refused(format!(
                            "{what} is neither a file nor a folder, and nothing else can be on \
                             another server"
                        )));
                    }
                    if self.drivers.holds_nodes(&child.kind) {
                        open.push(child.id);
                    }
                }
            }
        }
        Ok(())
    }

    /// How many bytes are kept of what somebody replaced or removed over there.
    pub(super) fn keeps(&self, root: &Place) -> u64 {
        let megabytes = root.bag.own.get(KEEP_FIELD).and_then(Value::as_f64);
        megabytes.map_or(KEEP, |some| some.max(0.0) as u64) << 20
    }

    /// Whether files may be read over there only to find words in them.
    pub(super) fn reads_inside(&self, root: &Place) -> bool {
        root.bag.own.get(INSIDE_FIELD).and_then(Value::as_bool) == Some(true)
    }

    /// Whether the contents a file has now would still be there after somebody
    /// replaced or removed it.
    pub(super) fn would_keep(&self, root: &Place, entry: &Stored) -> bool {
        let kind = root
            .elsewhere
            .as_ref()
            .and_then(|kind| self.drivers.find(kind));
        let there = kind.and_then(|kind| kind.driver.elsewhere());
        let promises = there.map(|there| there.promises(&root.bag.own));
        entry.lies == Lies::Here
            || promises.is_some_and(|promises| promises.versions)
            || entry.bytes.unwrap_or_default() <= self.keeps(root)
    }

    /// An error if something cannot go to the trash, because nothing would be left
    /// to take out of it. As far as that is known: what nobody has looked into yet
    /// is found out later, and then it comes back.
    pub fn may_throw_away(&self, at: &Found) -> Result<()> {
        let Some(root) = at.place.is_away() else {
            return Ok(());
        };
        if at.place.holds_nodes || self.would_keep(root, &at.entry) {
            return Ok(());
        }
        Err(Error::refused(too_large(&at.entry.name, self.keeps(root))))
    }

    /// Whether some version of a file is still to be had: here, or on a server that
    /// keeps them all.
    pub fn can_be_had(&self, node: &NodeId, version: &Version) -> Result<bool> {
        if version.lies == Lies::Here || self.storage.blob_size(&version.blob.id).is_ok() {
            return Ok(true);
        }
        Ok(self.lies_there(node, &version.blob.id)?.is_some())
    }

    /// An error if a file cannot come out of the trash, because there is no copy of
    /// it any more. A folder comes back with whatever is left in it.
    pub fn may_come_back(&self, at: &Found) -> Result<()> {
        let versions = self.storage.versions(&at.entry.id);
        let versions = versions.map_err(|e| self.wrong(e))?;
        match versions.first() {
            Some(now) if !self.can_be_had(&at.place.id, now)? => Err(Error::refused(format!(
                "{} is gone on the other server, and there is no copy of it here",
                at.entry.name
            ))),
            _ => Ok(()),
        }
    }

    /// Whether something can be deleted for good without having been in the trash:
    /// what is on another server and cannot be kept has nowhere else to go.
    pub fn goes_at_once(&self, place: &Place) -> bool {
        place
            .is_away()
            .is_some_and(|root| root.in_trash().is_none())
    }

    /// Writes down that something is not wanted over there any more, before its node is
    /// deleted for good. Nothing for a connected folder itself: letting go of that
    /// leaves everything where it is.
    pub fn is_unwanted(&self, at: &Found) -> Result<()> {
        let Some(root) = at.place.is_away().filter(|root| root.in_trash().is_none()) else {
            return Ok(());
        };
        let Some(known) = self.known_there(&at.place.id)? else {
            return Ok(());
        };
        let Some((_, way)) = self.way_there(&at.place.id)? else {
            return Ok(());
        };
        let unwanted = Unwanted {
            at: way,
            version: known.file.map(|file| file.version),
            when: (self.clock)(),
            node: Some(at.place.id.clone()),
        };
        self.keep_away(vec![Keep {
            kind: UNWANTED.into(),
            key: ids::node()?,
            owner: Some(root.id.to_string()),
            value: Some(write(&unwanted)?),
        }])
    }

    /// Everything that was deleted for good in a connected folder, and is still
    /// there, by its name in storage.
    pub(super) fn unwanted(&self, root: &NodeId) -> Result<Vec<(String, Unwanted)>> {
        let kept = self.storage.kept_by(UNWANTED, Some(root.as_str()));
        let kept = kept.map_err(|e| self.wrong(e))?;
        let one = |kept: nbk_store::Kept| Ok((kept.key, super::read(kept.value)?));
        kept.into_iter().map(one).collect()
    }
}

/// Connecting one.
impl Inner {
    /// Connects to another server with what somebody typed. The answer is what to
    /// keep as the settings. `before` are those it has now.
    pub fn meet_away(
        &self,
        kind: &Kind,
        cx: &Cx,
        mut own: Fields,
        before: Option<&Value>,
        work: &Work,
    ) -> Result<Fields> {
        let missing = || Error::broken("a folder elsewhere without a way there");
        let there = kind.driver.elsewhere().ok_or_else(missing)?;
        // What the driver found out the last time, and nobody typed.
        let typed = |id: &str| kind.kind.settings.iter().any(|def| def.id == id);
        let found = before.and_then(Value::as_object).into_iter().flatten();
        for (id, value) in found.filter(|(id, _)| !typed(id)) {
            own.entry(id.clone()).or_insert_with(|| value.clone());
        }
        let own = work.ask(self.patience, &kind.kind.name, there.meet(cx, own))?;
        let now = there.place(&Value::Object(own.clone()));
        if before.is_some_and(|before| there.place(before) != now) {
            let why = "this is another folder. Connect it as a new one, and let go of this one";
            return Err(Error::refused(why));
        }
        self.way_is_clear(&stored::id(&cx.node.id)?);
        Ok(own)
    }

    /// Once somebody made a connected folder: everything in it is over there from
    /// the start.
    pub fn is_connected(&self, root: &NodeId) -> Result<()> {
        let now = (self.clock)();
        let known = Known {
            root: root.clone(),
            folder: root.clone(),
            name: String::new(),
            shown: None,
            file: None,
            at: now,
            looked: None,
        };
        self.write_known(vec![(root.clone(), Some(known))])?;
        *hold(&self.away.any) = Some(true);
        Ok(())
    }

    /// The settings of a connected folder are for its Admins. They say where it is
    /// and with whose name.
    pub fn hides_settings(&self, kind: &str, level: Option<Level>) -> bool {
        self.drivers.is_elsewhere(kind) && level < Some(Level::Admin)
    }
}

fn only_files() -> Error {
    Error::refused("this folder is on another server, where only files and folders can be")
}

pub(super) fn too_large(name: &str, most: u64) -> String {
    format!(
        "{name} is larger than what is kept of this folder, which is {} MB. So it could not be \
         taken back. An Admin can delete it for good, or let more be kept",
        most >> 20
    )
}
