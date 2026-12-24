use crate::Rig;
use nbk_driver::*;
use std::collections::BTreeSet;
use std::sync::Arc;

/// A short life of one node: how to make it, then actions to use on it. An
/// action that works on a record gets the newest record of that type.
pub struct Sample {
    /// The kind to make.
    pub kind: &'static str,
    /// What to make it with.
    pub create: Value,
    /// Actions and their input, in order. Every action needs at least one.
    pub steps: Vec<(&'static str, Value)>,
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
    let mut found_text = look(&rig, kind, &mut out).await;
    for (action, input) in sample.steps {
        let Some(def) = kind.action(action) else {
            out.push(format!(
                "{me}: a sample uses action {action}, which is not in the manifest"
            ));
            continue;
        };
        let newest = def
            .on
            .as_ref()
            .and_then(|on| rig.records(on).pop())
            .map(|r| r.id);
        let (before, ids) = (rig.state(), rig.ids());
        let first = rig
            .try_act(def.needs, action, newest.as_deref(), input.clone())
            .await;
        rig.set_ids(ids);
        let second = rig
            .try_act(def.needs, action, newest.as_deref(), input)
            .await;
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
        if !outcome.changes.is_empty() && outcome.activity.is_empty() {
            out.push(format!(
                "{me}: action {action} changes something and does not say so"
            ));
        }
        if let Err(e) = rig.save(None, outcome.clone()).await {
            out.push(format!(
                "{me}: what action {action} returned was refused: {e}"
            ));
            continue;
        }
        if def.undo == Undo::Automatic {
            rig.undo();
            if rig.state() != before {
                out.push(format!("{me}: action {action} cannot be undone"));
            }
            let _ = rig.save(None, outcome).await;
        }
        found_text |= look(&rig, kind, &mut out).await;
    }
    if !found_text {
        out.push(format!(
            "{me}: scrape finds no text anywhere, so search will never find it"
        ));
    }
    for runner in &kind.runners {
        for _ in 0..2 {
            if let Err(e) = rig.run(&runner.id).await {
                out.push(format!("{me}: runner {} failed: {e}", runner.id));
            }
            rig.wait(60_000);
        }
    }
    out.dedup();
    out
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
    if kind.sync == SyncWay::Records && !kind.extensions.is_empty() {
        for record in &records {
            on_disk(rig, kind, record, &cx, out).await;
        }
    }
    if rig.state() != before {
        out.push(format!("{me}: something changed while only looking"));
    }
    found
}

/// A record has to survive becoming a file and coming back.
async fn on_disk(rig: &Rig, kind: &Kind, record: &Record, cx: &Cx, out: &mut Vec<String>) {
    let (me, driver) = (&kind.id, rig.driver());
    let file = match driver.export(cx, record).await {
        Ok(file) => file,
        Err(e) => return out.push(format!("{me}: export failed: {e}")),
    };
    if !kind
        .extensions
        .iter()
        .any(|e| file.name.ends_with(&format!(".{e}")))
    {
        out.push(format!(
            "{me}: export named a file {:?}, which has none of its endings",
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
