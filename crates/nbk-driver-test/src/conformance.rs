use crate::Rig;
use nbk_driver::*;
use std::collections::BTreeSet;
use std::sync::Arc;
use tokio::io::AsyncReadExt;

/// A short life of one node: how to make it, then actions to use on it. An
/// action that works on a record gets the newest record of that type.
#[derive(Debug, Clone)]
pub struct Sample {
    /// The kind to make.
    pub kind: &'static str,
    /// What to make it with.
    pub create: Value,
    /// Actions and their input, in order. Every action needs at least one. An
    /// action that works on something the driver lists gets its path from
    /// `"at"` in the input, which is taken out again. One that works on a record
    /// that is [`closed`](nbk_driver::RecordDef::closed) gets the one that an
    /// earlier action said in its reply, as `id` or as the first of `ids`.
    pub steps: Vec<(&'static str, Value)>,
}

/// Whether a value has something under this name, however deep.
fn names(value: &Value, name: &str) -> bool {
    match value {
        Value::Object(all) => all.iter().any(|(key, v)| key == name || names(v, name)),
        Value::Array(all) => all.iter().any(|v| names(v, name)),
        _ => false,
    }
}

/// Everything wrong with a driver, in words. Empty means it passes.
pub async fn problems(driver: Arc<dyn Driver>, samples: Vec<Sample>) -> Vec<String> {
    let manifest = driver.manifest();
    let mut out = manifest.problems();
    if driver.manifest() != manifest {
        out.push("the manifest changes between calls".into());
    }
    let copied = serde_json::to_string(&manifest)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok());
    if copied.as_ref() != Some(&manifest) {
        out.push("the manifest does not survive being written as JSON".into());
    }
    for kind in &manifest.kinds {
        let mine: Vec<_> = samples.iter().filter(|s| s.kind == kind.id).collect();
        if mine.is_empty() {
            out.push(format!("{}: has no sample", kind.id));
        }
        // An action can also take anything, and set a field with it that is meant
        // to only keep count. Its definition does not say so, but its sample does.
        let counts = kind.records.iter().flat_map(|r| {
            let fields = r.fields.iter().filter(|f| f.keeps_count);
            fields.map(|f| (r.id.as_str(), f.id.as_str()))
        });
        for (record, field) in counts {
            let gives = |(_, input): &&&(&str, Value)| names(input, field);
            let steps: Vec<_> = mine.iter().flat_map(|s| s.steps.iter()).collect();
            if let Some((action, _)) = steps.iter().find(gives) {
                out.push(format!(
                    "{}: {record}.{field} keeps count, and action {action} takes it from people",
                    kind.id
                ));
            }
        }
        let tried: BTreeSet<_> = mine
            .iter()
            .flat_map(|s| s.steps.iter().map(|(a, _)| *a))
            .collect();
        for action in kind
            .actions
            .iter()
            .filter(|a| !mine.is_empty() && !tried.contains(a.id.as_str()))
        {
            out.push(format!("{}: no sample uses action {}", kind.id, action.id));
        }
    }
    for sample in samples {
        let Some(kind) = manifest.kind(sample.kind).cloned() else {
            out.push(format!(
                "there is a sample for {}, which is not in the manifest",
                sample.kind
            ));
            continue;
        };
        let name = kind.id.clone();
        let driver = driver.clone();
        // In its own task, so a panic is a finding and not the end of the test.
        match tokio::spawn(async move { live(driver, &kind, sample).await }).await {
            Ok(found) => out.extend(found),
            Err(_) => out.push(format!("{name}: the driver panicked")),
        }
    }
    out
}

async fn live(driver: Arc<dyn Driver>, kind: &Kind, sample: Sample) -> Vec<String> {
    let me = &kind.id;
    let mut out = Vec::new();
    let rig = match Rig::create(driver, me, sample.create).await {
        Ok(rig) => rig,
        Err(e) => return vec![format!("{me}: could not be made: {e}")],
    };
    // Whoever tries this is there. That a driver asks for it, its own tests say.
    rig.proves("sam");
    let mut found_text = look(&rig, kind, &mut out).await;
    for (action, mut input) in sample.steps {
        // People may have defined something in the step before.
        let kind = &rig.kind().unwrap_or_else(|_| kind.clone());
        let Some(def) = kind.action(action) else {
            out.push(format!(
                "{me}: a sample uses action {action}, which is not in the manifest"
            ));
            continue;
        };
        let on = match &def.on {
            Some(on) => rig.records(on).pop().map(|r| r.id),
            None if def.below => input
                .as_object_mut()
                .and_then(|input| input.remove("at"))
                .and_then(|at| at.as_str().map(str::to_owned)),
            None => None,
        };
        let cx = rig.cx("sam", def.needs);
        let again = input.clone();
        let (before, ids) = (rig.state(), rig.ids());
        let first = rig.try_act(&cx, action, on.as_deref(), input.clone()).await;
        // What reaches outside, or changes a folder, cannot be tried twice.
        let twice = def.undo == Undo::Automatic && kind.sync != SyncWay::Own;
        let second = if twice {
            rig.set_ids(ids);
            rig.try_act(&cx, action, on.as_deref(), input).await
        } else {
            first.clone()
        };
        if first != second {
            out.push(format!(
                "{me}: action {action} gives a different answer the second time"
            ));
        }
        let outcome = match first {
            Ok(outcome) => outcome,
            Err(e) => {
                out.push(format!("{me}: action {action} failed on its sample: {e}"));
                continue;
            }
        };
        let seen_by_others = outcome.changes.iter().any(|c| !is_personal(kind, c));
        if def.anyone {
            let input = again.clone();
            if let Err(e) = rig.act_from_outside("dana", action, input).await {
                out.push(format!(
                    "{me}: action {action} fails for somebody without access: {e}"
                ));
            }
            rig.reset(before.clone());
        }
        if def.by_link {
            if let Err(e) = rig.act_by_link(action, again.clone()).await {
                out.push(format!(
                    "{me}: action {action} fails for somebody with a link: {e}"
                ));
            }
            rig.reset(before.clone());
        }
        if seen_by_others && outcome.activity.is_empty() {
            out.push(format!(
                "{me}: action {action} changes something and does not say so"
            ));
        }
        if !seen_by_others && !outcome.changes.is_empty() && !outcome.activity.is_empty() {
            out.push(format!(
                "{me}: action {action} tells everyone about something personal"
            ));
        }
        if let Err(e) = rig.save_as(&cx, None, outcome.clone()).await {
            out.push(format!(
                "{me}: what action {action} returned was refused: {e}"
            ));
            continue;
        }
        if def.undo == Undo::Driver {
            let level = def.needs.max(Level::Write);
            if let Err(e) = rig.undo_by_driver_as(level).await {
                out.push(format!("{me}: action {action} could not be undone: {e}"));
            } else if rig.state() != before {
                out.push(format!("{me}: action {action} cannot be undone"));
            }
        }
        if def.undo == Undo::Automatic {
            rig.undo();
            if rig.state() != before {
                out.push(format!("{me}: action {action} cannot be undone"));
            }
            let _ = rig.save_as(&cx, None, outcome).await;
        }
        found_text |= look(&rig, kind, &mut out).await;
    }
    if kind.sync == SyncWay::File && !kind.holds_nodes {
        found_text |= written(&rig, kind, &mut out).await;
    }
    // A folder has only a name, and the core knows that one.
    let only_a_name =
        kind.records.iter().all(|r| r.closed) && (kind.holds_nodes || !kind.records.is_empty());
    if !found_text && !only_a_name {
        out.push(format!(
            "{me}: scrape finds no text anywhere, so search will never find it"
        ));
    }
    if kind.sync == SyncWay::Own {
        // The first brings the records up to date. The second finds nothing.
        for again in [false, true] {
            let before = rig.state();
            if let Err(e) = rig.settle().await {
                out.push(format!("{me}: settle failed: {e}"));
            }
            if again && rig.state() != before {
                out.push(format!("{me}: settling twice changes something twice"));
            }
        }
    }
    // One for what arrives has nothing to do by itself.
    let by_itself = |runner: &&RunnerDef| runner.when != When::Arrives;
    for runner in kind.runners.iter().filter(by_itself) {
        for _ in 0..2 {
            let before = match runner.beside {
                true => rig.in_folder().await.ok(),
                false => None,
            };
            if let Err(e) = rig.run(&runner.id).await {
                out.push(format!("{me}: runner {} failed: {e}", runner.id));
            }
            if before.is_some() && rig.in_folder().await.ok() != before {
                let id = &runner.id;
                out.push(format!(
                    "{me}: runner {id} changes the folder, and others work on it at the same time"
                ));
            }
            rig.wait(60_000);
        }
    }
    out.dedup();
    out
}

/// People, their programs and strangers put anything in a file, with no action
/// involved. Whatever it is, a driver has to get through it. Returns whether any
/// text was found.
async fn written(rig: &Rig, kind: &Kind, out: &mut Vec<String>) -> bool {
    let cx = rig.cx("sam", Level::Write);
    let mut found = false;
    for (what, bytes) in [
        ("nothing", vec![]),
        ("words", b"# Roof\n\nThe roof is done.\n".to_vec()),
        (
            "no text at all",
            b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\xff\xfe".to_vec(),
        ),
        ("a letter cut in half", "Caf\u{e9}".as_bytes()[..4].to_vec()),
        ("a long text", "The roof is done. ".repeat(120_000).into()),
    ] {
        let mut wrong = Vec::new();
        let wrote = async {
            let blob = cx.put_blob("", bytes).await?;
            let wrote = Outcome::default().change(Change::Contents(blob));
            rig.save_for_test(&cx, wrote).await
        };
        match wrote.await {
            Ok(()) => found |= look(rig, kind, &mut wrong).await,
            Err(e) => wrong.push(format!("{}: could not be written: {e}", kind.id)),
        }
        out.extend(wrong.iter().map(|one| format!("{one}, with {what} in it")));
    }
    found
}

/// Asks everything that only reads. Returns whether any text was found.
async fn look(rig: &Rig, kind: &Kind, out: &mut Vec<String>) -> bool {
    let (me, cx, driver) = (&kind.id, rig.cx("sam", Level::Read), rig.driver());
    let before = rig.state();
    if let Err(e) = driver.stats(&cx).await {
        out.push(format!("{me}: stats failed: {e}"));
    }
    match driver.health(&cx).await {
        Ok(Health::Stuck { fix: Some(fix), .. }) if kind.action(&fix).is_none() => {
            out.push(format!(
                "{me}: health suggests action {fix}, which is not in the manifest"
            ));
        }
        Err(e) => out.push(format!("{me}: health failed: {e}")),
        Ok(_) => {}
    }
    below(rig, me, &cx, out).await;
    let records: Vec<_> = kind
        .records
        .iter()
        .flat_map(|r| rig.records(&r.id))
        .collect();
    let mut items: Vec<_> = records.iter().cloned().map(Item::Record).collect();
    if before.contents.is_some() {
        items.push(Item::Contents);
    }
    let mut found = false;
    for item in &items {
        let first = driver.scrape(&cx, item).await;
        if let Item::Record(record) = item
            && kind.record(&record.kind).is_some_and(|def| def.closed)
            && first.as_ref().is_ok_and(|pieces| !pieces.is_empty())
        {
            let of = &record.kind;
            out.push(format!(
                "{me}: scrape gives a text for a {of}, which is closed, and everybody finds it"
            ));
        }
        match &first {
            Ok(pieces) => {
                found |= pieces
                    .iter()
                    .any(|p| !p.text.trim().is_empty() || !p.title.trim().is_empty())
            }
            Err(e) => out.push(format!("{me}: scrape failed: {e}")),
        }
        if driver.scrape(&cx, item).await != first {
            out.push(format!(
                "{me}: scrape gives a different answer the second time"
            ));
        }
    }
    for record in &records {
        let def = kind.record(&record.kind);
        if let Some(ending) = def.and_then(|d| d.file.as_deref()) {
            on_disk(rig, me, ending, record, &cx, out).await;
        }
    }
    if rig.state() != before {
        out.push(format!("{me}: something changed while only looking"));
    }
    found
}

fn is_personal(kind: &Kind, change: &Change) -> bool {
    let of = match change {
        Change::Put(r) | Change::Patch(r) => &r.kind,
        Change::Remove { kind, .. } => kind,
        Change::Contents(_) => return false,
    };
    kind.record(of).is_some_and(|r| r.personal)
}

/// Something the driver lists from a byte on, and how long it says all of it is.
async fn read(
    driver: &dyn Driver,
    cx: &Cx,
    path: &str,
    from: u64,
) -> Result<(Vec<u8>, Option<u64>)> {
    let mut body = match from {
        0 => driver.read(cx, path).await?,
        from => driver.read_from(cx, path, from).await?,
    };
    let mut bytes = Vec::new();
    let read = body.from.read_to_end(&mut bytes).await;
    read.map_err(|e| Error::broken(e.to_string()))?;
    Ok((bytes, body.bytes))
}

/// Walks through what the driver lists: every folder can be listed, every file
/// can be read, also from the middle, page by page gives the same as all at
/// once, and a path that tries to get out finds nothing.
async fn below(rig: &Rig, me: &str, cx: &Cx, out: &mut Vec<String>) {
    let driver = rig.driver();
    let mut folders = vec![String::new()];
    let mut seen = 0;
    while let Some(at) = folders.pop() {
        let all = match driver.list(cx, &at, None, 200).await {
            Ok(all) => all,
            Err(e) => {
                out.push(format!("{me}: could not list {at:?}: {e}"));
                continue;
            }
        };
        let mut paged: Vec<Thing> = Vec::new();
        while paged.len() < all.len() {
            let after = paged.last().map(|t| t.path.clone());
            match driver.list(cx, &at, after.as_deref(), 2).await {
                Ok(page) if !page.is_empty() => paged.extend(page),
                _ => break,
            }
        }
        if paged != all {
            out.push(format!(
                "{me}: {at:?} is different when listed page by page"
            ));
        }
        for thing in all {
            let inside = at.is_empty() || thing.path.starts_with(&format!("{at}/"));
            if !inside || thing.path.starts_with('/') {
                out.push(format!("{me}: listing {at:?} gave {:?}", thing.path));
                continue;
            }
            seen += 1;
            if seen < 100 {
                past(&**driver, me, cx, &thing.path, out).await;
            }
            match thing.what {
                What::Folder if seen < 100 => folders.push(thing.path),
                What::File if seen < 100 => match read(&**driver, cx, &thing.path, 0).await {
                    Err(e) => out.push(format!("{me}: could not read {:?}: {e}", thing.path)),
                    Ok((all, long)) => {
                        let from = all.len() / 2;
                        let part = read(&**driver, cx, &thing.path, from as u64).await;
                        if part != Ok((all[from..].to_vec(), long)) {
                            out.push(format!(
                                "{me}: {:?} is different when read from the middle",
                                thing.path
                            ));
                        }
                    }
                },
                _ => {}
            }
        }
    }
    match driver.names(cx).await {
        Ok(names) => {
            for path in names.iter().take(20) {
                if let Err(e) = driver.read(cx, path).await {
                    out.push(format!("{me}: named {path:?}, which cannot be read: {e}"));
                }
            }
        }
        Err(e) => out.push(format!("{me}: could not name what it lists: {e}")),
    }
    for path in ["..", "../..", "a/../../b", "/etc/passwd", "no such thing"] {
        if driver.read(cx, path).await.is_ok() {
            out.push(format!("{me}: read something at {path:?}"));
        }
        if driver
            .list(cx, path, None, 10)
            .await
            .is_ok_and(|l| !l.is_empty())
        {
            out.push(format!("{me}: listed something at {path:?}"));
        }
        if driver
            .past(cx, path, None, 10)
            .await
            .is_ok_and(|p| !p.is_empty())
        {
            out.push(format!("{me}: knows what happened to {path:?}"));
        }
    }
}

/// Reads what happened to something, if the driver knows that: twice it is the
/// same, page by page it is the same, and it ends.
async fn past(driver: &dyn Driver, me: &str, cx: &Cx, at: &str, out: &mut Vec<String>) {
    let all = match driver.past(cx, at, None, 200).await {
        Ok(all) => all,
        Err(Error::Unsupported { .. }) => return,
        Err(e) => return out.push(format!("{me}: what happened to {at:?} is not known: {e}")),
    };
    if driver.past(cx, at, None, 200).await.as_ref() != Ok(&all) {
        out.push(format!("{me}: asked twice, {at:?} has another history"));
    }
    let mut paged: Vec<Past> = Vec::new();
    // One page more than there is, which has to be empty.
    while paged.len() <= all.len() {
        let after = paged.last().map(|past| past.id.clone());
        match driver.past(cx, at, after.as_deref(), 2).await {
            Ok(page) if page.is_empty() => break,
            Ok(page) => paged.extend(page),
            Err(e) => return out.push(format!("{me}: the history of {at:?} stops: {e}")),
        }
    }
    if all.len() < 200 && paged != all {
        out.push(format!(
            "{me}: the history of {at:?} is different when read page by page"
        ));
    }
    let mut ids: Vec<_> = all.iter().map(|past| &past.id).collect();
    ids.sort();
    ids.dedup();
    if ids.len() < all.len() {
        out.push(format!(
            "{me}: two things in the history of {at:?} have one ID"
        ));
    }
    if all.iter().any(|past| past.who.name.trim().is_empty()) {
        out.push(format!(
            "{me}: somebody in the history of {at:?} has no name"
        ));
    }
}

/// A record has to survive becoming a file and coming back.
async fn on_disk(
    rig: &Rig,
    me: &str,
    ending: &str,
    record: &Record,
    cx: &Cx,
    out: &mut Vec<String>,
) {
    let driver = rig.driver();
    let file = match driver.export(cx, record).await {
        Ok(file) => file,
        Err(e) => return out.push(format!("{me}: export failed: {e}")),
    };
    if !file.name.ends_with(&format!(".{ending}")) || file.name.contains('/') {
        out.push(format!(
            "{me}: export named a file {:?}, which should end in .{ending}",
            file.name
        ));
    }
    match driver.import(cx, &file, Some(record)).await {
        Ok(outcome) => {
            if let Err(e) = rig.save(None, outcome).await {
                out.push(format!("{me}: importing its own export was refused: {e}"));
            } else {
                let after = rig
                    .records(&record.kind)
                    .into_iter()
                    .find(|r| r.id == record.id);
                if after.as_ref() != Some(record) {
                    out.push(format!(
                        "{me}: a {} is different after export and import",
                        record.kind
                    ));
                }
                rig.undo();
            }
        }
        Err(e) => out.push(format!("{me}: could not import its own export: {e}")),
    }
    // Half-written and damaged files. An error is right, a panic is not.
    for cut in (0..file.bytes.len()).step_by((file.bytes.len() / 200).max(1)) {
        let mut bytes = file.bytes.clone();
        bytes[cut] = 0xff;
        let _ = driver
            .import(
                cx,
                &File {
                    name: file.name.clone(),
                    bytes: bytes.clone(),
                },
                None,
            )
            .await;
        bytes.truncate(cut);
        let _ = driver
            .import(
                cx,
                &File {
                    name: file.name.clone(),
                    bytes,
                },
                None,
            )
            .await;
    }
}
