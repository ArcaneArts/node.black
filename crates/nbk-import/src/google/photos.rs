//! Google Photos. A picture is there once for its year, and again in every album it
//! is in. Here it is one file with its date, and an album has links to it.

use super::{Lost, ending, is_media, last, stem};
use crate::archives::{Archives, Got};
use crate::plant::{Folders, Item, only_this};
use crate::work::{Did, End, Work, name_or};
use nbk_core::{NodeId, op};
use nbk_formats::export::google::photos::{Beside, Facts, pairs};
use std::collections::{BTreeMap, BTreeSet};

/// A folder of pictures.
#[derive(Default)]
pub(super) struct Folder {
    /// Its path.
    path: String,
    /// What it is called.
    pub name: String,
    /// Not a year, but something somebody put together.
    pub album: bool,
    /// The pictures and films, by their numbers among the items, with what is
    /// known about each.
    pub all: Vec<(usize, Facts)>,
}

impl Folder {
    pub fn path(&self) -> &str {
        &self.path
    }
}

/// Everything in Google Photos.
#[derive(Default)]
pub(super) struct Photos {
    pub folders: Vec<Folder>,
    /// How many there are, the ones in the trash left out.
    pub count: u64,
    pub trashed: u64,
    /// For a picture in an album, the same one in a year.
    pub same: BTreeMap<usize, usize>,
}

/// Whether the files of a service are pictures with something about each beside it.
/// The names of the folders are in the language of the account.
pub(super) fn is_one(items: &[Item]) -> bool {
    let names: BTreeSet<&str> = items.iter().map(|item| item.path.as_str()).collect();
    let about = |item: &&Item| ending(&item.path) == "json";
    items.iter().filter(about).any(|item| {
        let mut name = stem(&item.path);
        // `boat.jpg.json`, `boat.jpg.supplemental-metadata.json`
        for _ in 0..2 {
            if names.contains(name) && is_media(name) {
                return true;
            }
            name = stem(name);
        }
        false
    })
}

/// `Photos from 2019`, `Vuosi 2026`: whatever comes before the year.
fn is_year(name: &str) -> bool {
    let year = name.get(name.len().saturating_sub(4)..).unwrap_or_default();
    let digits = year.len() == 4 && year.bytes().all(|b| b.is_ascii_digit());
    digits && (year.starts_with("19") || year.starts_with("20"))
}

/// Finds out what is what.
pub(super) async fn read(archives: &Archives<'_>, items: &[Item]) -> Did<Photos> {
    let mut by: BTreeMap<&str, (Vec<usize>, Vec<usize>)> = BTreeMap::new();
    for (n, item) in items.iter().enumerate() {
        let (pictures, about) = by.entry(item.split().0).or_default();
        match ending(&item.path) == "json" {
            true => about.push(n),
            false => pictures.push(n),
        }
    }
    let about: Vec<usize> = by.values().flat_map(|(_, about)| about).copied().collect();
    let asked: Vec<&Item> = about.iter().map(|n| &items[*n]).collect();
    let read: Vec<Got<Beside>> = archives
        .read(&asked, |formats, given, bits| {
            Box::pin(async move { formats.photo_facts(given, bits).await })
        })
        .await?;
    let known: BTreeMap<usize, Beside> = about
        .into_iter()
        .zip(read)
        .filter_map(|(n, read)| Some((n, read.ok()?)))
        .collect();

    let mut out = Photos::default();
    for (path, (pictures, about)) in by {
        let album = about.iter().find_map(|n| match known.get(n) {
            Some(Beside::Album { name }) => Some(name.clone()),
            _ => None,
        });
        let about: Vec<usize> = about
            .into_iter()
            .filter(|n| matches!(known.get(n), Some(Beside::Photo(_))))
            .collect();
        let name = |n: &usize| items[*n].split().1;
        let names: Vec<&str> = pictures.iter().map(name).collect();
        let beside: Vec<&str> = about.iter().map(name).collect();
        let pairs = pairs(&names, &beside);
        let mut folder = Folder {
            path: path.to_owned(),
            album: album.is_some() || !is_year(last(path)),
            name: album.unwrap_or_else(|| last(path).to_owned()),
            ..Folder::default()
        };
        for (n, pair) in pictures.into_iter().zip(pairs) {
            let facts = pair.and_then(|at| known.get(&about[at]));
            let facts = match facts {
                Some(Beside::Photo(facts)) => facts.clone(),
                _ => Facts::default(),
            };
            match facts.trashed {
                true => out.trashed += 1,
                false => folder.all.push((n, facts)),
            }
        }
        // What somebody put away is in a folder that is no album.
        let away = folder.all.iter().filter(|(_, facts)| facts.archived);
        if !folder.all.is_empty() && away.count() * 2 > folder.all.len() {
            folder.album = false;
        }
        if !folder.all.is_empty() {
            out.count += folder.all.len() as u64;
            out.folders.push(folder);
        }
    }
    // The same bytes, as the list of the archive says it.
    let bytes = |n: usize| Some((items[n].kept.as_ref()?.sum, items[n].bytes));
    let years = out.folders.iter().filter(|folder| !folder.album);
    let years: BTreeMap<_, _> = years
        .flat_map(|folder| &folder.all)
        .filter_map(|(n, _)| Some((bytes(*n)?, *n)))
        .collect();
    let albums = out.folders.iter().filter(|folder| folder.album);
    let same = albums
        .flat_map(|folder| &folder.all)
        .filter_map(|(n, _)| Some((*n, *years.get(&bytes(*n)?)?)));
    out.same = same.collect();
    // First the files, and then what leads to them.
    out.folders.sort_by_key(|folder| folder.album);
    Ok(out)
}

/// Brings in the pictures from `from` on, in the order of the folders.
pub(super) async fn bring(
    work: &Work<'_>,
    archives: &Archives<'_>,
    folders: &mut Folders<'_>,
    items: &[Item],
    some: &[(&Folder, usize, &Facts)],
    photos: &Photos,
    lost: &mut Lost,
) -> Did<()> {
    let hand = work.hand;
    let own = |n: usize| hand.node(&["item", &items[n].path]);
    let files: Vec<_> = some
        .iter()
        .filter(|(_, n, _)| !photos.same.contains_key(n))
        .collect();
    let asked: Vec<&Item> = files.iter().map(|(_, n, _)| &items[*n]).collect();
    for ((folder, n, facts), got) in files.iter().zip(archives.take(&asked).await?) {
        let contents = match got {
            Ok(contents) => contents,
            Err(e) if only_this(&End::File(e.clone())) => {
                lost.files += 1;
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        let item = &items[*n];
        let into = folders.at(&folder.path).await?;
        let node = own(*n)?;
        let name = name_or(item.split().1, "Picture");
        let dated = facts.taken.or(item.dated);
        let put = hand.put(node.clone(), &into, &name, contents, dated).await;
        match put.map_err(End::from) {
            Ok(_) => {}
            Err(end) if only_this(&end) => {
                lost.files += 1;
                continue;
            }
            Err(end) => return Err(end),
        }
    }
    for (folder, n, facts) in some {
        let Some(same) = photos.same.get(n) else {
            continue;
        };
        let to: NodeId = own(*same)?;
        let get = op::Get {
            r#ref: to.clone().into(),
        };
        // The one it leads to can be damaged, or was thrown away since.
        if hand.look(get).await.is_err() {
            lost.files += 1;
            continue;
        }
        let into = folders.at(&folder.path).await?;
        let link = op::Link {
            to: to.into(),
            r#in: into.into(),
            name: Some(name_or(items[*n].split().1, "Picture")),
            rename: true,
            dated: facts.taken.or(items[*n].dated),
        };
        let step = format!("link-{}", hand.id(&["item", &items[*n].path]));
        hand.step(&step, link).await?;
    }
    Ok(())
}

/// What somebody wrote under their pictures, as one note in each folder. A comment
/// on the picture would be nearer to it, but then it would count as changed today.
pub(super) async fn said(
    work: &Work<'_>,
    folders: &mut Folders<'_>,
    items: &[Item],
    photos: &Photos,
) -> Did<()> {
    let hand = work.hand;
    for folder in &photos.folders {
        let mut text = String::new();
        for (n, facts) in &folder.all {
            // In an album it would be there once more.
            if facts.said.is_empty() || photos.same.contains_key(n) {
                continue;
            }
            let name = nbk_formats::export::as_text(items[*n].split().1);
            let node = hand.node(&["item", &items[*n].path])?;
            text += &format!("\n[{name}](node:{node})\n\n{}\n", facts.said);
        }
        if text.is_empty() {
            continue;
        }
        let text = format!("# What was written under them\n\n*From Google Photos*\n{text}");
        let into = folders.at(&folder.path).await?;
        let node = hand.node(&["said", &folder.path])?;
        let name = "What was written under them.md";
        hand.put(node, &into, name, text.into_bytes().into(), None)
            .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_of_a_year() {
        for year in ["Photos from 2019", "Vuosi 2026", "2019", "Fotos von 1998"] {
            assert!(is_year(year), "{year}");
        }
        for not in [
            "Trip 201",
            "Lisbon",
            "Photos from 2019 (1)",
            "Ü 3019",
            "é20",
        ] {
            assert!(!is_year(not), "{not}");
        }
    }
}
