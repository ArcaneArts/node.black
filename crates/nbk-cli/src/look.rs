//! `nbk look`: a color, and an emoji or a picture for something in the tree.

use crate::acts::{How, plain_or_json, target, upload};
use crate::show::plain;
use crate::there::{run, words};
use clap::Args;
use nbk_core::op::{self, Op};
use nbk_core::{Answer, Shade};
use std::path::PathBuf;

type Result<T> = std::result::Result<T, String>;

/// The colors that have a name. The screens have the same, in `colors.ts`.
const NAMED: [(&str, u16, u8); 8] = [
    ("red", 24, 82),
    ("orange", 48, 90),
    ("yellow", 84, 100),
    ("green", 145, 88),
    ("teal", 180, 100),
    ("blue", 255, 88),
    ("purple", 292, 78),
    ("pink", 356, 76),
];

#[derive(Args)]
pub struct Look {
    #[command(flatten)]
    how: How,
    /// What to change
    at: String,
    /// red, orange, yellow, green, teal, blue, purple, pink, a hue and a saturation
    /// such as 200,60, or none
    #[arg(long)]
    color: Option<String>,
    /// One emoji, or none
    #[arg(long, conflicts_with = "picture")]
    emoji: Option<String>,
    /// A PNG, JPEG, WebP or GIF of at most 256 KB, best a square, or none
    #[arg(long, value_name = "FILE")]
    picture: Option<PathBuf>,
}

fn shade(text: &str) -> Result<Shade> {
    let of = |hue, saturation| Shade { hue, saturation };
    if text == "none" {
        return Ok(of(0, 0));
    }
    if let Some((_, hue, saturation)) = NAMED.iter().find(|(name, ..)| *name == text) {
        return Ok(of(*hue, *saturation));
    }
    let two = text.split_once(',');
    let two =
        two.and_then(|(hue, much)| Some((hue.trim().parse().ok()?, much.trim().parse().ok()?)));
    let names = NAMED.map(|(name, ..)| name).join(", ");
    let (hue, saturation) = two.ok_or_else(|| {
        format!("{text} is no color. Use {names}, none, or a hue and a saturation such as 200,60")
    })?;
    Ok(of(hue, saturation))
}

impl Look {
    pub fn run(self) -> Result<()> {
        if self.color.is_none() && self.emoji.is_none() && self.picture.is_none() {
            return Err("say what to change: --color, --emoji or --picture".into());
        }
        let color = self.color.as_deref().map(shade).transpose()?;
        let remote = self.how.there.remote()?;
        let given = |text: String| match text == "none" {
            true => String::new(),
            false => text,
        };
        let picture = match self.picture {
            None => None,
            Some(path) if path.as_os_str() == "none" => Some(String::new()),
            Some(path) => upload(&remote, &path)?.as_str().map(str::to_owned),
        };
        let ask = op::Customize {
            r#ref: target(&self.at)?,
            color,
            emoji: self.emoji.map(given),
            picture,
        };
        let done = run(&remote, Op::from(ask)).map_err(words)?;
        let name = match &done {
            Answer::Customize(entry) => plain(&entry.name).to_string(),
            _ => plain(&self.at).to_string(),
        };
        plain_or_json(&done, self.how.json, || {
            format!("{name} looks different now")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_color_has_a_name_or_two_numbers() {
        let of = |hue, saturation| Ok(Shade { hue, saturation });
        assert_eq!(shade("teal"), of(180, 100));
        assert_eq!(shade("none"), of(0, 0));
        assert_eq!(shade("200, 60"), of(200, 60));
        for wrong in ["", "mauve", "200", "a,b", "-1,5"] {
            assert!(shade(wrong).is_err(), "{wrong}");
        }
    }
}
