//! Protected branches.
//!
//! Who may push at all is the node's own access. These rules go further, for
//! some branches: what nobody may do to them, whatever their level. The same
//! rules hold for a push and for every action that moves a branch.

use super::kind::{MIRROR, RULE};
use super::releases;
use super::tips::HEADS;
use crate::git::{Id, RefChange, Repo};
use nbk_driver::*;

#[derive(PartialEq)]
struct Rule {
    branches: String,
    keep_history: bool,
    keep: bool,
    through_pull: bool,
    approvals: i64,
    fresh: bool,
    checks: Vec<String>,
    ways: Vec<String>,
}

/// What a pull request needs before it can go into a branch.
#[derive(Default)]
pub struct Gate {
    /// How many people have to approve.
    pub approvals: i64,
    /// Whether an approval is only good for the commit it was given for.
    pub fresh: bool,
    /// Which checks have to pass.
    pub checks: Vec<String>,
    /// How it may be merged, or nothing if that does not matter.
    pub ways: Vec<String>,
}

/// The rules that hold for one person, and the tags that releases are about.
#[derive(PartialEq)]
pub struct Rules(Vec<Rule>, Vec<String>);

impl Rules {
    pub async fn of(cx: &Cx) -> Result<Self> {
        let me = cx.caller.user.as_deref();
        let all = cx.all(Query::of(RULE, 0)).await?;
        let mine = all.iter().filter(|rule| {
            let except = rule.texts("except");
            !me.is_some_and(|me| except.contains(&me))
        });
        Ok(Self(
            mine.map(|rule| Rule {
                branches: rule.text("branches").to_owned(),
                keep_history: rule.yes("keep_history"),
                keep: rule.yes("keep"),
                through_pull: rule.yes("through_pull"),
                approvals: rule.number("approvals").unwrap_or(0),
                fresh: rule.yes("fresh"),
                checks: texts(rule, "checks"),
                ways: texts(rule, "ways"),
            })
            .collect(),
            releases::tags(cx).await?,
        ))
    }

    /// The same, but the releases of these tags do not hold them.
    pub fn without(mut self, tags: &[String]) -> Self {
        self.1.retain(|tag| !tags.contains(tag));
        self
    }

    fn on(&self, branch: &str) -> impl Iterator<Item = &Rule> {
        self.0
            .iter()
            .filter(move |rule| fits(&rule.branches, branch))
    }

    /// What all rules for a branch ask for together.
    pub fn gate(&self, branch: &str) -> Gate {
        let mut gate = Gate::default();
        for rule in self.on(branch) {
            gate.approvals = gate.approvals.max(rule.approvals);
            gate.fresh |= rule.fresh;
            gate.checks.extend(rule.checks.iter().cloned());
            if gate.ways.is_empty() {
                gate.ways.clone_from(&rule.ways);
            } else if !rule.ways.is_empty() {
                gate.ways.retain(|way| rule.ways.contains(way));
            }
        }
        gate.checks.sort();
        gate.checks.dedup();
        gate
    }

    /// Whether a branch or tag may change like this. The text is for whoever
    /// wanted it.
    pub fn allow(&self, repo: &Repo, change: &RefChange) -> std::result::Result<(), String> {
        let Some(branch) = change.branch_name() else {
            if let Some(tag) = change.tag_name()
                && change.old.is_some()
                && self.1.iter().any(|released| released == tag)
            {
                return Err(format!("{tag} is a release, so it stays where it is"));
            }
            let known = change.tag_name().is_some() || change.name.starts_with("refs/notes/");
            return if known {
                Ok(())
            } else {
                Err("only branches, tags and notes can be pushed".into())
            };
        };
        for rule in self.on(branch) {
            match (change.old, change.new) {
                // Or somebody could remove it and make it again with anything in
                // it.
                (Some(_), None) if rule.keep || rule.keep_history || rule.through_pull => {
                    return Err(format!("{branch} cannot be removed"));
                }
                (None, Some(new)) if rule.through_pull => match self.is_settled(repo, new) {
                    Ok(true) => {}
                    Ok(false) => {
                        return Err(format!(
                            "{branch} changes through a pull request, so it has to start from \
                             a commit that is on the main branch or another protected one"
                        ));
                    }
                    Err(e) => return Err(e.to_string()),
                },
                (Some(_), Some(_)) if rule.through_pull => {
                    return Err(format!("{branch} changes through a pull request"));
                }
                (Some(old), Some(new)) if rule.keep_history => match repo.is_part_of(old, new) {
                    Ok(true) => {}
                    Ok(false) => return Err(format!("this would take commits out of {branch}")),
                    Err(e) => return Err(e.to_string()),
                },
                _ => {}
            }
        }
        Ok(())
    }

    /// Whether a commit is somewhere already where not everybody can put
    /// something: on the main branch, or on one that only changes through a pull
    /// request. Which one is the main branch is for an Admin to say. In a new
    /// repository, everything is fine.
    fn is_settled(&self, repo: &Repo, commit: Id) -> crate::git::Result<bool> {
        let main = repo.default_branch()?;
        let mut new = true;
        for (name, tip) in repo.refs()? {
            let Some(branch) = name.strip_prefix(HEADS) else {
                continue;
            };
            new = false;
            let counts = branch == main || self.on(branch).any(|rule| rule.through_pull);
            if counts && repo.is_part_of(commit, tip)? {
                return Ok(true);
            }
        }
        Ok(new)
    }

    /// The same, for an action.
    pub fn check(&self, repo: &Repo, changes: &[RefChange]) -> crate::git::Result<()> {
        for change in changes {
            self.allow(repo, change).map_err(|why| {
                let what = "branch".into();
                crate::git::Error::BadInput { what, why }
            })?;
        }
        Ok(())
    }
}

fn texts(record: &Record, field: &str) -> Vec<String> {
    record.texts(field).into_iter().map(str::to_owned).collect()
}

/// Only an Admin decides what is protected, also from a device that was offline.
pub fn check(cx: &Cx, edits: &[Edit]) -> Result<()> {
    // Where a password is sent is decided by an Admin as well.
    let moved = |edit: &Edit| {
        let address = |r: &Option<Record>| r.as_ref().map(|r| r.text("address").to_owned());
        address(&edit.before) != address(&edit.after)
    };
    let rules = edits.iter().any(|edit| {
        let kind = edit.record().map_or("", |record| record.kind.as_str());
        kind == RULE || kind == MIRROR && moved(edit)
    });
    if rules && cx.caller.user.is_some() && cx.caller.level < Level::Admin {
        let needs = Level::Admin;
        return Err(Error::NoAccess { needs });
    }
    let empty = |e: &Edit| {
        let rule = e.after.as_ref().filter(|r| r.kind == RULE);
        rule.is_some_and(|r| r.text("branches").trim().is_empty())
    };
    if edits.iter().any(empty) {
        return Err(Error::bad_input(
            "branches",
            "is empty, so it protects nothing",
        ));
    }
    Ok(())
}

/// Whether a name fits a pattern, where `*` stands for anything.
pub fn fits(pattern: &str, name: &str) -> bool {
    let mut parts = pattern.trim().split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = name.strip_prefix(first) else {
        return false;
    };
    let mut parts = parts.peekable();
    if parts.peek().is_none() {
        return rest.is_empty();
    }
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            return rest.ends_with(part);
        }
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::fits;

    #[test]
    fn patterns() {
        let yes = [
            ("main", "main"),
            ("*", "any/thing"),
            ("release/*", "release/1/2"),
            ("*-stable", "v1-stable"),
            ("a*b*c", "aXXbYYbc"),
            ("a*a", "aa"),
        ];
        let no = [
            ("main", "mainly"),
            ("main", "my/main"),
            ("release/*", "release"),
            ("a*b*c", "acb"),
            ("a*a", "a"),
            ("", "main"),
        ];
        assert!(yes.iter().all(|(pattern, name)| fits(pattern, name)));
        assert!(!no.iter().any(|(pattern, name)| fits(pattern, name)));
    }
}
