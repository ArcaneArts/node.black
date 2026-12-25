//! Changing one value in a file with settings, such as a `docker-compose.yml`.
//! [`nbk_settings`] does all of it, here and in the browser.

use nbk_settings::{File, Format, New, Put as Letters, Refused, apply};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Does {
    /// Give a value another one.
    #[default]
    Set,
    /// Add one at the end of a list.
    Add,
    /// Take one out of its list.
    Take,
}

/// What somebody wants changed.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Wish {
    /// The name of the file, or anything with the right ending.
    pub name: String,
    /// Where: `/server/ports/0`.
    pub at: String,
    /// What to do there.
    pub does: Does,
    /// The new value.
    pub value: Option<Value>,
    /// The new value as somebody would type it, such as `1.20`, which is spelled
    /// like that then. What is no number, day or yes is a text.
    pub typed: Option<String>,
}

/// Letters to put in the place of others, counted in bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Put {
    /// The first that goes.
    pub from: usize,
    /// The first that stays.
    pub to: usize,
    /// What comes there.
    pub text: String,
}

/// What came of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Done {
    /// The file with these is what was asked for. They are in order.
    Changed {
        /// What goes where.
        puts: Vec<Put>,
        /// The address of what was changed, or of the new one.
        at: String,
        /// Its line, from 1.
        line: usize,
    },
    /// Nothing happens.
    Refused {
        /// What in the wish is the reason.
        field: String,
        /// Why, for people. No value from the file is in it.
        why: String,
    },
}

/// Works out what to change in a text. Its lines end in `\n`.
pub fn change(text: &str, wish: &Wish) -> Done {
    try_to(text, wish).unwrap_or_else(|(field, why)| Done::Refused {
        field: field.to_owned(),
        why,
    })
}

type Tried<T> = Result<T, (&'static str, String)>;

fn try_to(text: &str, wish: &Wish) -> Tried<Done> {
    let unknown = || {
        let why = "its name does not say how it is written, so say it: json, yaml, toml, …";
        ("as", why.to_owned())
    };
    let format = Format::of(&wish.name).ok_or_else(unknown)?;
    let file = File::read(text, format).map_err(|e| ("ref", e.to_string()))?;
    let value = file.find(&wish.at).map_err(|e| ("at", e.to_string()))?;
    let why = |e: Refused| {
        let place = matches!(e, Refused::Locked(_) | Refused::NotOne | Refused::NotSimple);
        (if place { "at" } else { "value" }, e.to_string())
    };
    let (puts, now) = match wish.does {
        Does::Set => (file.set(value, &new(wish)?).map_err(why)?, value),
        Does::Add => {
            let puts = file.add(value, &new(wish)?).map_err(why)?;
            (puts, file.values()[value].next)
        }
        Does::Take => (file.take(value).map_err(why)?, file.values()[value].parent),
    };
    let after = apply(text, &puts);
    let after = File::read(&after, format).map_err(|e| ("value", e.to_string()))?;
    Ok(Done::Changed {
        at: after.path(now),
        line: after.line(now),
        puts: puts.into_iter().map(put).collect(),
    })
}

fn put(Letters { place, text }: Letters) -> Put {
    Put {
        from: place.start,
        to: place.end,
        text,
    }
}

fn new(wish: &Wish) -> Tried<New> {
    match (&wish.value, &wish.typed) {
        (None, Some(typed)) => Ok(New::Typed(typed.clone())),
        (Some(Value::String(text)), None) => Ok(New::Text(text.clone())),
        (Some(Value::Number(number)), None) => Ok(New::Written(number.to_string())),
        (Some(Value::Bool(on)), None) => Ok(New::Bool(*on)),
        (Some(Value::Null), None) => Ok(New::Nothing),
        (Some(_), None) => Err((
            "value",
            "one text, number, yes or no. For more, write the file".into(),
        )),
        (Some(_), Some(_)) => Err(("typed", "say it once, here or in value".into())),
        (None, None) => Err(("value", "say what it should be".into())),
    }
}

/// Names for [`Format`]s, as a file ends.
pub const ENDINGS: [&str; 7] = ["json", "json5", "yaml", "toml", "properties", "ini", "xml"];

/// Whether a name says that there are settings in a file.
pub fn is_known(name: &str) -> bool {
    Format::of(name).is_some()
}
