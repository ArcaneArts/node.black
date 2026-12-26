//! Where a job runs: what `runs-on` means here.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Where a job runs.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Place {
    /// What a computer needs to have.
    pub tags: Vec<String>,
    /// The image that stands for the machine GitHub would have used. `None` if the
    /// steps run on the computer itself, or in a container that the job names.
    pub image: Option<String>,
}

/// The images for names such as `ubuntu-latest`, unless an Admin says something else.
/// They have what most workflows expect to be there.
pub const IMAGES: [(&str, &str); 4] = [
    ("ubuntu-latest", "ghcr.io/catthehacker/ubuntu:act-24.04"),
    ("ubuntu-24.04", "ghcr.io/catthehacker/ubuntu:act-24.04"),
    ("ubuntu-22.04", "ghcr.io/catthehacker/ubuntu:act-22.04"),
    ("ubuntu-slim", "ghcr.io/catthehacker/ubuntu:act-24.04"),
];

/// The labels in a value that has no expressions in it any more.
pub fn labels(of: &Value) -> Vec<String> {
    match of {
        Value::Array(all) => all.iter().map(crate::expr::shown).collect(),
        Value::Object(all) => all.get("labels").map(labels).unwrap_or_default(),
        Value::Null => vec![],
        one => vec![crate::expr::shown(one)],
    }
}

/// Where a job with these labels runs. `contained` is whether it names a container
/// itself, and `images` are those that somebody chose.
pub fn place(labels: &[String], contained: bool, images: &[(String, String)]) -> Place {
    let mut out = Place::default();
    let chosen = |label: &str| {
        let own = images
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(label));
        own.map(|(_, image)| image.clone())
    };
    for label in labels {
        let low = label.trim().to_lowercase();
        let image = chosen(&low).or_else(|| {
            let usual = IMAGES.iter().find(|(name, _)| *name == low);
            // Larger ones, and those for another processor, have more in their name.
            let usual = usual.or_else(|| {
                let old = low.contains("22.04");
                low.starts_with("ubuntu-")
                    .then(|| &IMAGES[if old { 2 } else { 0 }])
            });
            usual.map(|(_, image)| (*image).to_owned())
        });
        if image.is_some() {
            out.image = image;
            if low.ends_with("-arm") || low.ends_with("-arm64") {
                out.tags.push("arm64".into());
            }
        } else if low.starts_with("macos-") {
            out.tags.push("macos".into());
        } else if low.starts_with("windows-") {
            out.tags.push("windows".into());
        } else if low != "self-hosted" && !low.is_empty() {
            out.tags.push(low);
        }
    }
    if contained || out.image.is_some() {
        out.tags.push("containers".into());
    }
    if contained {
        out.image = None;
    }
    out.tags.sort();
    out.tags.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(labels: &[&str], contained: bool) -> (Vec<String>, bool) {
        let labels: Vec<_> = labels.iter().map(|one| (*one).to_owned()).collect();
        let place = place(&labels, contained, &[("box".into(), "my/box:1".into())]);
        (place.tags, place.image.is_some())
    }

    #[test]
    fn labels_become_tags() {
        let tags = |all: &[&str]| all.iter().map(|one| (*one).to_owned()).collect::<Vec<_>>();
        assert_eq!(at(&["ubuntu-latest"], false), (tags(&["containers"]), true));
        assert_eq!(at(&["ubuntu-latest"], true), (tags(&["containers"]), false));
        assert_eq!(
            at(&["ubuntu-24.04-arm"], false),
            (tags(&["arm64", "containers"]), true)
        );
        assert_eq!(
            at(&["ubuntu-latest-16-cores"], false),
            (tags(&["containers"]), true)
        );
        assert_eq!(at(&["macos-14"], false), (tags(&["macos"]), false));
        assert_eq!(
            at(&["self-hosted", "Linux", "X64", "builder"], false),
            (tags(&["builder", "linux", "x64"]), false)
        );
        assert_eq!(
            at(&["self-hosted", "linux"], true),
            (tags(&["containers", "linux"]), false)
        );
        assert_eq!(at(&["box"], false), (tags(&["containers"]), true));
    }
}
