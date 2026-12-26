//! Jobs that drivers asked for, for whoever gives them out, and what that one has to
//! know about nodes. See `nbk-jobs`.

use crate::dials::Asker;
use crate::live::Bell;
use crate::runs::Told;
use crate::{Inner, Tree, stored};
use nbk_core::{Bytes, Crumb, Error, Hidden, Level, NodeId, Result};
use nbk_driver::{JobAsk, JobOver, Query};
use nbk_store::{By, JOBS, Keep};
use serde::Deserialize;
use std::path::PathBuf;

/// The shape of a computer. It has the tags that people gave it.
const MACHINES: &str = "machines";

/// A job that a driver asked for. It was saved together with everything else that
/// the driver wanted.
#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    /// The node it is for.
    pub node: NodeId,
    /// Whoever called the driver.
    pub who: Asker,
    /// What to run. In place of each secret stands its name.
    pub job: JobAsk,
}

#[derive(Deserialize)]
struct Written {
    node: NodeId,
    by: By,
    /// See [`By::way`], which is not written with the rest.
    #[serde(default)]
    way: Option<String>,
    job: JobAsk,
}

impl Inner {
    fn asker(&self, by: &By) -> Result<Asker> {
        let user = by
            .user
            .as_deref()
            .ok_or_else(|| Error::broken("a job of nobody"))?;
        let user = stored::id(user)?;
        let who = self.who(by);
        let person = self.person(user.as_str()).ok();
        Ok(Asker {
            through: by.through.clone(),
            way: by.way.clone(),
            really: by.really.as_deref().map(stored::id).transpose()?,
            // Whoever is gone by now runs nothing, and that is found out later.
            handle: person
                .as_ref()
                .map_or_else(String::new, |it| it.handle.clone()),
            person: person.map(|it| it.mark()),
            name: who.user.map(|user| user.name).unwrap_or_default(),
            user,
        })
    }

    fn tags_of(&self, node: &NodeId) -> Result<Vec<String>> {
        let (_, entry) = self.place(node)?;
        let known = self.drivers.get(&entry.kind)?;
        let provides = known.kind.provides.iter().find(|it| it.shape == MACHINES);
        let Some((provides, field)) = provides.and_then(|it| Some((it, it.fields.get("tags")?)))
        else {
            return Ok(vec![]);
        };
        let found = self
            .storage
            .records(node.as_str(), &Query::of(&provides.record, 10));
        let found = found.map_err(|e| self.wrong(e))?.it;
        let tags = found
            .iter()
            .filter_map(|it| it.fields.get(field)?.as_array());
        let tags = tags.flatten().filter_map(|tag| tag.as_str());
        Ok(tags.map(str::to_owned).collect())
    }
}

/// For whoever gives out jobs. As with programs that dial in, none of these asks who
/// is calling.
impl Tree {
    /// The jobs that drivers asked for and nobody has taken yet, whichever node they
    /// are for.
    pub async fn jobs_asked(&self) -> Result<Vec<Asked>> {
        self.wait(|tree, _| {
            let kept = tree.storage.kept_by(JOBS, None);
            let kept = kept.map_err(|e| tree.wrong(e))?;
            let read = |kept: nbk_store::Kept| {
                let it: Written = serde_json::from_value(kept.value)
                    .map_err(|e| Error::broken(format!("a job that cannot be read: {e}")))?;
                let by = match &it.job.runs_for {
                    // It was a runner, and this is whom it did it for.
                    Some(it) => By {
                        user: Some(it.user.clone()),
                        through: it.through.clone(),
                        ..By::default()
                    },
                    None => By {
                        way: it.way,
                        ..it.by
                    },
                };
                let who = tree.asker(&by)?;
                Ok(Asked {
                    node: it.node,
                    who,
                    job: it.job,
                })
            };
            kept.into_iter().map(read).collect()
        })
        .await
    }

    /// Somebody has the job now, safely on disk.
    pub async fn job_taken(&self, id: &str) -> Result<()> {
        let forget = Keep {
            kind: JOBS.into(),
            key: id.to_owned(),
            owner: None,
            value: None,
        };
        self.wait(move |tree, _| tree.storage.keep(vec![forget]).map_err(|e| tree.wrong(e)))
            .await
    }

    /// Tells the driver of a node how a job went that ran for `who`. `files` are what it
    /// left, one for each of [`JobOver::left`].
    pub async fn job_over(
        &self,
        node: &NodeId,
        runner: &str,
        over: &JobOver,
        who: &Asker,
        files: Vec<PathBuf>,
    ) -> Result<()> {
        let it = serde_json::to_value(over)
            .map_err(|e| Error::broken(format!("a job that cannot be written: {e}")))?;
        let (node, runner, who) = (node.clone(), runner.to_owned(), who.clone());
        let place = |(at, file)| (format!("/left/{at}/blob"), file);
        let files = files.into_iter().enumerate().map(place).collect();
        self.wait(move |tree, _| {
            let (_, entry) = tree.place(&node)?;
            let known = tree.drivers.get(&entry.kind)?;
            if known.kind.runners.iter().all(|def| def.id != runner) {
                return Err(Error::unsupported(format!("runner {runner}")));
            }
            // A node that acts for somebody has its own way to do so. Whoever cannot
            // write any more cannot go on with anything here, and the driver still has
            // to hear of it.
            let itself = crate::errands::acts_as(who.through.as_deref()).is_some();
            let there = match tree.me(&who.caller()) {
                Ok(me) => me.level(&tree.place(&node)?.0) >= Some(Level::Write),
                Err(Error::SignedOut | Error::CutOff) => false,
                Err(e) => return Err(e),
            };
            let caller = who.caller();
            let user = (there && !itself).then(|| (caller.user.to_string(), caller.connection));
            tree.tell_runner(Told {
                node: node.to_string(),
                runner,
                it,
                user,
                files,
            })
        })
        .await
    }

    /// Bytes that a driver saved for a job.
    pub async fn bytes_for_job(&self, blob: &str) -> Result<Bytes> {
        let blob = blob.to_owned();
        self.wait(move |tree, _| tree.storage.read_blob(&blob).map_err(|e| tree.wrong(e)))
            .await
    }

    /// A secret of a node, for a job that its driver asked for. Nobody ever sees it
    /// but the computer that runs the job.
    pub async fn secret_of(&self, node: &NodeId, name: &str) -> Result<Option<Hidden>> {
        let (node, name) = (node.clone(), name.to_owned());
        self.wait(move |tree, _| Ok(tree.owned(node.as_str(), &name)?.secret))
            .await
    }

    /// Whether a request in a protocol of a node's own needs Write there. An error if its
    /// driver does not answer it.
    pub async fn needs_write(
        &self,
        node: &NodeId,
        method: String,
        path: String,
        query: String,
    ) -> Result<bool> {
        let ask = nbk_driver::Ask {
            method,
            path,
            query,
            headers: vec![],
            body: nbk_driver::Body::empty(),
        };
        let node = node.clone();
        self.wait(move |tree, _| {
            let known = tree.drivers.get(&tree.place(&node)?.1.kind)?;
            let needs = known.driver.answers(&ask);
            let needs = needs.ok_or_else(|| Error::not_found(ask.path.clone()))?;
            Ok(needs >= nbk_driver::Level::Write)
        })
        .await
    }

    /// The tags that people gave a computer.
    pub async fn tags_of(&self, node: &NodeId) -> Result<Vec<String>> {
        let node = node.clone();
        self.wait(move |tree, _| tree.tags_of(&node)).await
    }

    /// Whether a job of a node may go on: whoever it runs for still has Write there. If
    /// the node started it by itself, they still have to stand behind it. That is
    /// enough, because it is one of the places they never had to name.
    pub async fn may_go_on(&self, who: &Asker, node: &NodeId) -> Result<bool> {
        let (who, node) = (who.clone(), node.clone());
        self.wait(move |tree, _| {
            let me = match tree.me(&who.caller()) {
                Ok(me) => me,
                Err(Error::SignedOut | Error::CutOff) => return Ok(false),
                Err(e) => return Err(e),
            };
            let place = match tree.place(&node) {
                Ok((place, _)) => place,
                Err(Error::NotFound { .. }) => return Ok(false),
                Err(e) => return Err(e),
            };
            let itself = crate::errands::acts_as(who.through.as_deref());
            let may = itself.as_ref() == Some(&node) || me.level(&place) >= Some(Level::Write);
            Ok(may && place.in_trash().is_none())
        })
        .await
    }

    /// The user whose folder a node is in, if it is in one.
    pub async fn in_whose_folder(&self, node: &NodeId) -> Result<Option<NodeId>> {
        let node = node.clone();
        self.wait(move |tree, _| Ok(tree.place(&node)?.0.owner().cloned()))
            .await
    }

    /// Whether a node was removed for good.
    pub async fn is_gone(&self, node: &NodeId) -> Result<bool> {
        let node = node.clone();
        self.wait(move |tree, _| match tree.place(&node) {
            Ok(_) => Ok(false),
            Err(Error::NotFound { .. }) => Ok(true),
            Err(e) => Err(e),
        })
        .await
    }

    /// What a node is called, for somebody who can open it.
    pub async fn name_for(&self, who: &nbk_core::Caller, node: &NodeId) -> Result<Option<Crumb>> {
        let (who, node) = (who.clone(), node.clone());
        self.wait(move |tree, _| {
            let me = tree.me(&who)?;
            match tree.place(&node) {
                Ok((place, _)) if me.sees(&place) => Ok(Some(place.crumb())),
                Ok(_) | Err(Error::NotFound { .. }) => Ok(None),
                Err(e) => Err(e),
            }
        })
        .await
    }

    /// Tells whoever watches that something about a job is different now.
    pub fn ring_job(&self, node: &NodeId, id: &str) {
        self.0.live.ring(Bell::Job(node.clone(), id.to_owned()));
    }
}
