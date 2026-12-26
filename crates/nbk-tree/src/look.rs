//! How a node looks to everybody who sees it: a color, and an emoji or a small
//! picture. And whether there is anything in a folder, because that is drawn too.

use crate::find::Found;
use crate::people::Me;
use crate::place::Place;
use crate::{Inner, faces};
use nbk_core::*;
use nbk_driver::Value;
use nbk_store::{By, Entry as Stored, Held, To};
use std::io::Read;

/// The largest picture, in bytes. There may be a thousand of them in one list.
const LARGEST: u64 = 256 * 1024;
/// How wide and high one may be. A few bytes can say that they are 20,000 pixels wide,
/// and a browser then takes gigabytes to show it.
const WIDEST: u32 = 1024;
/// The longest emoji, in bytes. A family of four with skin tones has 41.
const LONGEST: usize = 64;

/// What is kept about it. Something that cannot be read is no look at all, and no
/// reason to refuse the node.
pub(crate) fn read(value: &Value) -> Look {
    match value {
        Value::Null => Look::default(),
        value => serde_json::from_value(value.clone()).unwrap_or_default(),
    }
}

/// The change that makes a node look like this.
pub(crate) fn to(look: &Look, held: Option<Held>) -> Result<To> {
    let wrong = |e| Error::broken(format!("a look cannot be written: {e}"));
    let value = match *look == Look::default() {
        true => Value::Null,
        false => serde_json::to_value(look).map_err(wrong)?,
    };
    Ok(To::Look {
        look: value,
        picture: look.picture.clone(),
        held,
    })
}

/// What somebody did, for the history.
pub(crate) fn words(was: &Look, now: &Look) -> &'static str {
    let mark = |look: &Look| (look.emoji.clone(), look.picture.clone());
    match (was.color != now.color, mark(was) != mark(now)) {
        (true, false) => match now.color {
            Some(_) => "changed its color",
            None => "took its color away",
        },
        (false, true) => match (&now.emoji, &now.picture) {
            (Some(_), _) => "gave it {emoji}",
            (None, Some(_)) => "gave it a picture",
            (None, None) if was.emoji.is_some() => "took its emoji away",
            (None, None) => "took its picture away",
        },
        _ => "changed how it looks",
    }
}

/// Whether a text is one emoji, with whatever it is put together from. It stands in front
/// of a name and in the middle of a sentence of the history, so it must not be able to turn
/// around what follows, or be there without anybody seeing it.
pub(crate) fn is_emoji(text: &str) -> bool {
    let plain = |c: char| c.is_whitespace() || c.is_control() || c.is_alphabetic();
    // Accents pile up on what is before them, as high as somebody likes.
    let accent = |c: char| {
        matches!(c, '\u{300}'..='\u{36f}' | '\u{1ab0}'..='\u{1aff}' | '\u{1dc0}'..='\u{1dff}'
            | '\u{20d0}'..='\u{20e2}' | '\u{20e4}'..='\u{20ff}' | '\u{fe20}'..='\u{fe2f}')
    };
    if text.len() > LONGEST
        || text.is_ascii()
        || text.contains(plain)
        || text.contains(accent)
        || has_invisible(text)
    {
        return false;
    }
    let (mut seen, mut joined, mut half_a_flag) = (0, false, false);
    for c in text.chars() {
        match c {
            '\u{200d}' => joined = true,
            // How the one before is drawn: as a picture, on a key, with a skin, or the
            // country of a black flag.
            '\u{fe0e}' | '\u{fe0f}' | '\u{20e3}' | '\u{1f3fb}'..='\u{1f3ff}' => {}
            '\u{e0020}'..='\u{e007f}' => {}
            // The second letter of a country.
            '\u{1f1e6}'..='\u{1f1ff}' if half_a_flag => half_a_flag = false,
            c => {
                seen += u32::from(!joined);
                joined = false;
                half_a_flag = matches!(c, '\u{1f1e6}'..='\u{1f1ff}');
            }
        }
    }
    seen == 1
}

impl Inner {
    pub fn customize(&self, me: &Me, by: &By, at: &Found, ask: &op::Customize) -> Result<Entry> {
        at.whole()?;
        if ask.emoji.as_ref().is_some_and(|one| !one.is_empty())
            && ask.picture.as_ref().is_some_and(|one| !one.is_empty())
        {
            let why = "choose an emoji or a picture, there is room for one";
            return Err(Error::bad_input("picture", why));
        }
        if let Some(color) = ask.color
            && (color.hue >= 360 || color.saturation > 100)
        {
            let why = "has a hue up to 359 and a saturation up to 100";
            return Err(Error::bad_input("color", why));
        }
        if let Some(emoji) = ask.emoji.as_deref().filter(|one| !one.is_empty())
            && !is_emoji(emoji)
        {
            return Err(Error::bad_input("emoji", "must be one emoji"));
        }
        // One that it has already does not have to be sent again.
        let new = ask.picture.as_deref().filter(|one| !one.is_empty());
        let new = new.filter(|one| at.place.look.picture.as_deref() != Some(one));
        let held = new.map(|one| self.small_picture(me, one)).transpose()?;

        let _along = self.along();
        let (me, at) = &self.again(me, &at.place.id, Level::Write)?;
        at.in_use(me)?;
        let place = &at.place;
        if place.bag.user.is_some() {
            let why = "an avatar has a picture of its own. Change it with set_avatar";
            return Err(Error::refused(why));
        }
        let mut look = place.look.clone();
        if let Some(color) = ask.color {
            look.color = Some(color).filter(|color| color.saturation > 0);
        }
        if let Some(emoji) = &ask.emoji {
            look.emoji = Some(emoji.clone()).filter(|one| !one.is_empty());
            look.picture = look.picture.filter(|_| look.emoji.is_none());
        }
        if let Some(picture) = &ask.picture {
            look.picture = Some(picture.clone()).filter(|one| !one.is_empty());
            look.emoji = look.emoji.filter(|_| look.picture.is_none());
        }
        // With an ID it is remembered, also if there was nothing to do. If the answer gets
        // lost and somebody else has changed it since, asking again must change nothing.
        if look == place.look && by.request.is_none() {
            return Ok(self.entry(me, place, &at.entry));
        }
        if let Some(held) = &held {
            // One that it had before is counted already.
            let blob = held.blob();
            let had = self.storage.mentions(place.id.as_str(), &blob.id);
            if !had.map_err(|e| self.wrong(e))? {
                self.has_room(me, place, blob.bytes)?;
            }
        }
        self.edit(place, by, at.entry.rev, to(&look, held)?)?;
        self.entry_now(me, &place.id)
    }

    /// A picture that somebody uploaded, if it is one that every browser shows, and
    /// small.
    fn small_picture(&self, me: &Me, blob: &str) -> Result<Held> {
        let held = self.uploads.find(me, blob)?;
        let wrong = || {
            let why = format!(
                "must be a PNG, JPEG, WebP or GIF of at most {} KB, and not wider or higher \
                 than {WIDEST} pixels",
                LARGEST / 1024
            );
            Error::bad_input("picture", why)
        };
        if held.blob().bytes > LARGEST {
            return Err(wrong());
        }
        let mut bytes = Vec::new();
        let from = self.storage.read_blob_from(&held.blob().id, 0);
        let read = from.map_err(|e| self.wrong(e))?.read_to_end(&mut bytes);
        read.map_err(|e| Error::broken(format!("reading stopped: {e}")))?;
        let size = nbk_formats::picture::size(&bytes);
        let fits = size.is_some_and(|(_, wide, high)| wide.max(high) <= WIDEST);
        match fits && faces::ending(&bytes).is_some() {
            true => Ok(held),
            false => Err(wrong()),
        }
    }

    /// Whether somebody would find anything in a folder. It is never more than a list of
    /// it would tell them, and never less.
    pub fn filled(
        &self,
        me: &Me,
        place: &Place,
        stored: &Stored,
        away: Option<&Away>,
    ) -> Option<bool> {
        if !place.holds_nodes {
            return None;
        }
        if !stored.filled {
            // Nobody knows before somebody has looked there.
            let unknown = away.is_some_and(|away| away.looked.is_none());
            return (!unknown).then_some(false);
        }
        let thrown = place.in_trash().is_some();
        // Whoever has a level in a folder sees that something in it is closed to them.
        // Somebody with a link does not, and neither does anybody in the trash.
        if !me.is_link() && !thrown {
            return Some(true);
        }
        let mut after: Option<String> = None;
        loop {
            let id = place.id.as_str();
            let page = self.storage.children(id, after.as_deref(), 100).ok()?;
            for child in &page {
                let child = self.place_of(child).ok()?;
                let is_there = match thrown {
                    true => me.sees(&child),
                    false => me.level(&child).is_some(),
                };
                if is_there {
                    return Some(true);
                }
            }
            match page.last() {
                Some(last) if page.len() == 100 => after = Some(last.name.clone()),
                _ => return Some(false),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_emoji_is_no_word() {
        for one in [
            "⛵",
            "🧑\u{200d}💻",
            "❤\u{fe0f}",
            "🇩🇪",
            "👨\u{200d}👩\u{200d}👧\u{200d}👦",
            "1\u{fe0f}\u{20e3}",
            "👍🏽",
            "🏳\u{fe0f}\u{200d}🌈",
            // The flag of Scotland.
            "🏴\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f}",
        ] {
            assert!(is_emoji(one), "{one}");
        }
        let long = "⛵".repeat(30);
        for other in [
            "",
            "a",
            "12",
            "#",
            "ab⛵",
            "⛵ ",
            "é",
            "<b>",
            "\u{1b}[31m",
            &long,
            // More than one.
            "⛵⛵",
            "🇩🇪🇫🇷",
            // An accent, by itself and on top.
            "\u{301}",
            "⛵\u{301}\u{301}",
        ] {
            assert!(!is_emoji(other), "{other}");
        }
        // Nobody can see these, and some turn around what comes after them.
        let hidden = ['\u{200b}', '\u{200c}', '\u{200e}', '\u{200f}', '\u{feff}'];
        let more = ('\u{202a}'..='\u{202e}').chain('\u{2060}'..='\u{206f}');
        for c in hidden.into_iter().chain(more) {
            for text in [c.to_string(), format!("⛵{c}"), format!("{c}⛵")] {
                assert!(!is_emoji(&text), "{text:?}");
            }
        }
        // Only what holds an emoji together, and no emoji.
        for text in [
            "\u{200d}",
            "\u{200d}\u{200d}",
            "\u{fe0f}",
            "\u{fe0f}\u{20e3}",
            "\u{200d}\u{fe0f}\u{200d}",
            "\u{e0067}\u{e007f}",
        ] {
            assert!(!is_emoji(text), "{text:?}");
        }
    }

    #[test]
    fn the_history_says_what_somebody_did() {
        let color = Some(Shade {
            hue: 30,
            saturation: 80,
        });
        let none = Look::default();
        let red = Look {
            color,
            ..none.clone()
        };
        let boat = Look {
            emoji: Some("⛵".into()),
            ..none.clone()
        };
        let face = Look {
            picture: Some("a".into()),
            ..none.clone()
        };
        let both = Look {
            color,
            ..boat.clone()
        };
        assert_eq!(words(&none, &red), "changed its color");
        assert_eq!(words(&red, &none), "took its color away");
        assert_eq!(words(&red, &both), "gave it {emoji}");
        assert_eq!(words(&boat, &face), "gave it a picture");
        assert_eq!(words(&boat, &none), "took its emoji away");
        assert_eq!(words(&face, &none), "took its picture away");
        assert_eq!(words(&both, &none), "changed how it looks");
    }
}
