//! Which folders and labels there are, on both sides.

use super::{Base, Sync};
use crate::message::id;
use crate::net::imap::Listed;
use crate::net::{Heard, Trouble, utf7};
use crate::work::Set;
use nbk_driver::*;

/// What a folder is for, from its marks or from its name. Many older servers
/// only have the name.
fn role(folder: &Listed, name: &str) -> &'static str {
    if folder.path.eq_ignore_ascii_case("INBOX") {
        return "inbox";
    }
    let marks = [
        ("\\Archive", "archive"),
        ("\\All", "archive"),
        ("\\Sent", "sent"),
        ("\\Drafts", "drafts"),
        ("\\Junk", "spam"),
        ("\\Trash", "trash"),
    ];
    for (mark, role) in marks {
        if folder.marks.iter().any(|m| m.eq_ignore_ascii_case(mark)) {
            return role;
        }
    }
    match name.to_lowercase().as_str() {
        "archive" | "archives" | "archiv" => "archive",
        "sent" | "sent items" | "sent messages" | "sent mail" | "gesendet"
        | "gesendete elemente" | "envoyés" | "enviados" => "sent",
        "drafts" | "draft" | "entwürfe" | "brouillons" | "borradores" => "drafts",
        "spam" | "junk" | "junk e-mail" | "junk email" | "bulk mail" => "spam",
        "trash"
        | "deleted"
        | "deleted items"
        | "deleted messages"
        | "bin"
        | "papierkorb"
        | "gelöschte elemente"
        | "corbeille"
        | "papelera" => "trash",
        _ => "other",
    }
}

/// Flags that programs set for themselves and nobody made up as a label.
fn is_label(flag: &str) -> bool {
    let known = ["junk", "nonjunk", "notjunk", "recent"];
    !flag.starts_with(['\\', '$']) && !known.contains(&flag.to_lowercase().as_str())
}

impl Sync<'_> {
    /// Asks which folders there are.
    pub(super) async fn list(&mut self) -> Heard<()> {
        let mut listed = self.imap.list().await?;
        if listed.is_empty() {
            return Err(Trouble::Nonsense("it has no folders at all".into()));
        }
        listed.sort_by_key(|l| !l.path.eq_ignore_ascii_case("INBOX"));
        self.memo.between = listed[0].between.clone();
        let below = format!("INBOX{}", listed[0].between);
        let others = || listed.iter().skip(1);
        let all_below = others().all(|l| l.path.starts_with(&below)) && others().count() > 0;
        self.memo.prefix = match all_below && !listed[0].between.is_empty() {
            true => below,
            false => String::new(),
        };
        let mut seen = Vec::new();
        for one in &listed {
            let name = self.name(&one.path);
            let known = self.memo.folders.iter().find(|(_, b)| b.path == one.path);
            let folder = match known {
                Some((id, _)) => id.clone(),
                None => self.found(one, &name).await?,
            };
            seen.push(folder);
        }
        // What is not there any more. Labels that are only flags stay.
        let flags_only = |b: &Base| b.label && !self.folders.gmail;
        let gone = self.memo.folders.iter();
        let gone = gone.filter(|(id, b)| !seen.contains(id) && !flags_only(b));
        let gone: Vec<_> = gone.map(|(id, _)| id.clone()).collect();
        for folder in gone {
            self.forget(&folder).await?;
        }
        self.memo.listed = self.cx.now;
        self.save().await
    }

    /// The name people see: `Work/Clients`.
    fn name(&self, path: &str) -> String {
        let own = path.strip_prefix(&self.memo.prefix).unwrap_or(path);
        let own = own.strip_prefix("[Gmail]/").unwrap_or(own);
        let name = utf7::read(own);
        match self.memo.between.as_str() {
            "" | "/" => name,
            between => name.replace(between, "/"),
        }
    }

    /// The name the server gets.
    fn path(&self, name: &str) -> String {
        let name = match self.memo.between.as_str() {
            "" | "/" => name.to_owned(),
            between => name.replace('/', between),
        };
        format!("{}{}", self.memo.prefix, utf7::write(&name))
    }

    /// Adds a folder the server has and we do not. Returns its ID.
    async fn found(&mut self, one: &Listed, name: &str) -> Heard<String> {
        let mut role = role(one, name);
        let gmail = self.folders.gmail;
        // On Gmail only three folders are real. The others stand for a label.
        let real = !gmail || matches!(role, "archive" | "trash" | "spam");
        let taken = self.memo.folders.contains_key(role);
        if taken || (role == "archive" && gmail && !one.marks.iter().any(|m| m == "\\All")) {
            role = "other";
        }
        let folder = match role {
            "other" => id("f", &[&one.path]),
            role => role.to_owned(),
        };
        let label = gmail && role == "other";
        let base = Base {
            path: one.path.clone(),
            label: !real || label,
            ..Base::default()
        };
        if label {
            // Labels go by their name, and not by the path of their folder.
            self.folders
                .labels
                .insert(utf7::read(&one.path), folder.clone());
        }
        self.memo.folders.insert(folder.clone(), base);
        let old = self.work.find("folder", &folder).await?;
        let mut record = old.unwrap_or_else(|| Record::new("folder", &folder));
        record.set("name", Some(name));
        record.set("role", Some(role));
        record.set("path", Some(one.path.as_str()));
        record.flag("label", label);
        self.work.put(record);
        Ok(folder)
    }

    /// Adds a label for a flag that somebody made up in another program.
    pub(super) async fn learn(&mut self, flags: &[String]) -> Heard<()> {
        for flag in flags.iter().filter(|f| is_label(f)) {
            if self.folders.labels.contains_key(flag) || self.folders.labels.len() >= 500 {
                continue;
            }
            let label = id("l", &[flag]);
            self.folders.labels.insert(flag.clone(), label.clone());
            let base = Base {
                path: flag.clone(),
                label: true,
                ..Base::default()
            };
            self.memo.folders.insert(label.clone(), base);
            if self.work.find("folder", &label).await?.is_none() {
                let record = Record::new("folder", label)
                    .with("name", flag.as_str())
                    .with("role", "other")
                    .with("path", flag.as_str())
                    .with("label", true);
                self.work.put(record);
            }
        }
        Ok(())
    }

    /// Lets go of a folder that is gone from the server. Its messages may turn
    /// up in another one.
    async fn forget(&mut self, folder: &str) -> Heard<()> {
        let base = self.base(folder).clone();
        let mut old = base.old;
        old.push(base.validity);
        for validity in old {
            self.drop_numbering(folder, validity).await?;
        }
        self.memo.folders.remove(folder);
        self.folders.labels.retain(|_, id| id != folder);
        if self.work.find("folder", folder).await?.is_some() {
            self.work.remove("folder", folder);
        }
        self.save().await
    }

    /// Makes, renames and removes folders on the server, as people did here.
    pub(super) async fn push_folders(&mut self) -> Heard<()> {
        loop {
            let moved = self.cx.changed("folder", self.memo.folder_rev, 100).await?;
            let Some(last) = moved.last() else {
                return Ok(());
            };
            self.memo.folder_rev = last.rev;
            for one in &moved {
                let base = self.memo.folders.get(&one.id).cloned();
                let record = self.work.find("folder", &one.id).await?;
                let done = match (base, record) {
                    (None, Some(record)) => self.make(record).await,
                    (Some(base), Some(record)) => self.rename(base, record).await,
                    (Some(_), None) => {
                        // Its messages may still have to be moved out of it.
                        self.memo.drops.insert(one.id.clone());
                        Ok(())
                    }
                    (None, None) => Ok(()),
                };
                match done {
                    Err(Trouble::Refused(why)) => self.refused = Some(why),
                    other => other?,
                }
            }
            self.save().await?;
        }
    }

    async fn make(&mut self, mut record: Record) -> Heard<()> {
        let name = record.text("name").to_owned();
        let label = record.yes("label");
        let path = match label && !self.folders.gmail {
            // Only a flag, which exists as soon as a message has it. It cannot
            // have spaces or anything but plain letters.
            true => utf7::write(&name).replace([' ', '(', ')', '{', '%', '*', '"', '\\', ']'], "_"),
            false => self.path(&name),
        };
        if !label || self.folders.gmail {
            self.imap.create(&path).await?;
        }
        let known = match self.folders.gmail {
            true => utf7::read(&path),
            false => path.clone(),
        };
        if label {
            self.folders.labels.insert(known, record.id.clone());
        }
        let base = Base {
            path: path.clone(),
            label,
            ..Base::default()
        };
        self.memo.folders.insert(record.id.clone(), base);
        record.set("path", Some(path));
        self.work.put(record);
        Ok(())
    }

    async fn rename(&mut self, base: Base, mut record: Record) -> Heard<()> {
        let flag = base.label && !self.folders.gmail;
        if flag || record.text("role") != "other" {
            // The name is ours alone. A flag cannot be renamed on the server.
            return Ok(());
        }
        let name = record.text("name").to_owned();
        if self.name(&base.path) == name {
            return Ok(());
        }
        let path = self.path(&name);
        self.imap.rename(&base.path, &path).await?;
        if base.label {
            self.folders.labels.retain(|_, id| *id != record.id);
            self.folders
                .labels
                .insert(utf7::read(&path), record.id.clone());
        }
        self.base(&record.id).path.clone_from(&path);
        record.set("path", Some(path));
        self.work.put(record);
        Ok(())
    }

    /// Removes folders from the server that somebody removed here. Servers throw
    /// away what is in them, so only an empty one goes. If there is something in
    /// it that we did not know of, it comes back.
    pub(super) async fn drop_folders(&mut self) -> Heard<()> {
        for folder in std::mem::take(&mut self.memo.drops) {
            let Some(base) = self.memo.folders.get(&folder).cloned() else {
                continue;
            };
            if self.work.find("folder", &folder).await?.is_some() {
                // Somebody took it back.
                continue;
            }
            if !base.label {
                self.imap.leave().await?;
                let path = base.path.as_str();
                let now = self.imap.status(&[path]).await?;
                if now.get(path).is_none_or(|s| s.count > 0) {
                    let name = self.name(path);
                    let record = Record::new("folder", &folder)
                        .with("name", name)
                        .with("role", "other")
                        .with("path", path);
                    self.work.put(record);
                    self.base(&folder).said = None;
                    self.save().await?;
                    continue;
                }
            }
            if !base.label || self.folders.gmail {
                match self.imap.delete(&base.path).await {
                    Err(Trouble::Refused(why)) => self.refused = Some(why),
                    other => other?,
                }
            }
            self.forget(&folder).await?;
        }
        Ok(())
    }
}
