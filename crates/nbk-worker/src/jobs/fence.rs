//! Keeping a program out of one folder on Linux, with [Landlock][landlock]. It needs
//! no right that an ordinary user may not have. Current versions of Ubuntu do not
//! let them make a view of the disk of their own, which is the other way.
//!
//! Landlock can only say what is allowed. So everything next to the way to the folder
//! is, and the folder is not. What this costs: in the folders on that way, such as
//! somebody's home, a command cannot make something new right in them. In everything
//! that is in them it can.
//!
//! [landlock]: https://docs.kernel.org/userspace-api/landlock.html

use crate::Result;
use landlock::{
    ABI, Access, AccessFs, CompatLevel, Compatible, Ruleset, RulesetAttr, RulesetCreatedAttr,
    RulesetStatus, path_beneath_rules,
};
use std::path::{Component, Path, PathBuf};

/// Whether this system has it. Asks for a set of rules, and drops it.
pub(super) fn is_there() -> bool {
    let rules = Ruleset::default().set_compatibility(CompatLevel::HardRequirement);
    let rules = rules.handle_access(AccessFs::from_all(ABI::V1));
    rules.and_then(Ruleset::create).is_ok()
}

/// From now on, neither this process nor anything it starts gets into a folder. The
/// path has no links in it.
pub(crate) fn keep_out(folder: &Path) -> Result<()> {
    let wrong = |why: String| format!("the key of this computer cannot be hidden: {why}");
    let mut open = Vec::new();
    let mut at = PathBuf::from("/");
    for step in folder.components() {
        let Component::Normal(step) = step else {
            continue;
        };
        let inside = std::fs::read_dir(&at);
        let inside = inside.map_err(|e| wrong(format!("{}: {e}", at.display())))?;
        for entry in inside.flatten() {
            // A link could lead to the folder, or to something it is in. Nothing is
            // lost without them: what they lead to is next to the way by itself.
            let is_link = entry.file_type().is_ok_and(|kind| kind.is_symlink());
            if entry.file_name() != step && !is_link {
                open.push(entry.path());
            }
        }
        at.push(step);
    }
    let all = AccessFs::from_all(ABI::V5);
    let fenced = Ruleset::default()
        .handle_access(all)
        .and_then(Ruleset::create)
        .and_then(|rules| rules.add_rules(path_beneath_rules(&open, all)))
        // Names can be seen everywhere. What is in the folder cannot be opened.
        .and_then(|rules| rules.add_rules(path_beneath_rules(["/"], AccessFs::ReadDir)))
        .and_then(|rules| rules.restrict_self());
    match fenced {
        Ok(done) if done.ruleset != RulesetStatus::NotEnforced => Ok(()),
        Ok(_) => Err(wrong("this system did not take the rules".into())),
        Err(e) => Err(wrong(e.to_string())),
    }
}
