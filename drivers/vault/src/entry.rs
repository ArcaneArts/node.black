//! One entry of an ordinary vault, in two parts: what is seen once the vault is
//! open, and what is hidden until somebody asks for it.

use crate::code::Codes;
use crate::env;
use nbk_driver::{Error, Fields, Result, Value, json};
use serde::{Deserialize, Serialize};

/// The longest name, title or address, in letters.
const LONGEST: usize = 500;
/// The most that an entry can hold altogether, in bytes.
const MOST: usize = 256 * 1024;
const MOST_FIELDS: usize = 200;

/// What an entry is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    #[default]
    Login,
    Passkey,
    Note,
    Variable,
}

impl Sort {
    pub const ALL: [&str; 4] = ["login", "passkey", "note", "variable"];
}

/// A field that a site or a program has of its own.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Extra {
    pub name: String,
    pub value: String,
    pub hidden: bool,
}

/// All of an entry, the way people and programs send it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Entry {
    pub sort: Sort,
    /// What it is called. For a variable its name.
    pub title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub section: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub user: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub addresses: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub password: String,
    /// The secret of the authenticator code, or its whole address.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub totp: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub notes: String,
    /// Of a variable.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub value: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<Extra>,
    /// A passkey, as another program wrote it down.
    #[serde(skip_serializing_if = "Value::is_null")]
    pub passkey: Value,
}

/// What is seen, and what is hidden.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Parts {
    pub show: Value,
    pub hide: Value,
}

fn text(field: &str, text: &str, most: usize) -> Result<()> {
    match text.chars().nth(most) {
        Some(_) => Err(Error::bad_input(
            field,
            format!("has more than {most} letters"),
        )),
        None => Ok(()),
    }
}

impl Entry {
    /// From what somebody sent. An error never repeats a value.
    pub fn read(input: Value) -> Result<Self> {
        // The words of the library can have a value in them.
        let wrong = |_| Error::bad_input("entry", "has something in it that does not fit");
        let entry: Self = serde_json::from_value(input).map_err(wrong)?;
        entry.check()?;
        Ok(entry)
    }

    /// The same entry with some fields changed. Null clears one.
    pub fn with(&self, changes: &Fields) -> Result<Self> {
        let wrong = |_| Error::broken("an entry cannot be written down");
        let mut all = serde_json::to_value(self).map_err(wrong)?;
        for (name, value) in changes {
            match value {
                Value::Null => drop(all.as_object_mut().map(|all| all.remove(name))),
                value => all[name] = value.clone(),
            }
        }
        Self::read(all)
    }

    fn check(&self) -> Result<()> {
        if self.title.trim().is_empty() {
            return Err(Error::bad_input("title", "is needed"));
        }
        text("title", &self.title, LONGEST)?;
        text("section", &self.section, 100)?;
        text("user", &self.user, LONGEST)?;
        for address in &self.addresses {
            text("addresses", address, 4000)?;
        }
        if self.fields.len() > MOST_FIELDS || self.addresses.len() > MOST_FIELDS {
            return Err(Error::bad_input("fields", "are too many"));
        }
        for field in &self.fields {
            text("fields", &field.name, LONGEST)?;
        }
        let size = serde_json::to_string(self).map_or(usize::MAX, |all| all.len());
        if size > MOST {
            let why = format!("is larger than {} KB", MOST / 1024);
            return Err(Error::bad_input("entry", why));
        }
        if self.sort != Sort::Variable {
            if !self.value.is_empty() {
                return Err(Error::bad_input("value", "is only for a variable"));
            }
            if !self.totp.is_empty() {
                Codes::read(&self.totp)?;
            }
            if !matches!(self.passkey, Value::Null | Value::Object(_)) {
                return Err(Error::bad_input("passkey", "does not look like one"));
            }
            return Ok(());
        }
        // Whatever makes a vault ask must not be put into one that does not, under
        // another name.
        let more = !self.password.is_empty()
            || !self.totp.is_empty()
            || !self.user.is_empty()
            || !self.addresses.is_empty()
            || !self.fields.is_empty()
            || !self.passkey.is_null();
        if more {
            let why = "says variable, and that has only a name, a value and a note";
            return Err(Error::bad_input("sort", why));
        }
        if !env::is_name(&self.title) {
            let why = "has only letters, digits, _ . and - if it is a variable";
            return Err(Error::bad_input("title", why));
        }
        Ok(())
    }

    pub fn split(&self) -> Parts {
        let some = |text: &str| (!text.is_empty()).then(|| Value::from(text));
        let mut show = json!({ "sort": self.sort, "title": self.title });
        let mut hide = json!({});
        for (name, value) in [("section", &self.section), ("user", &self.user)] {
            if let Some(value) = some(value) {
                show[name] = value;
            }
        }
        if !self.addresses.is_empty() {
            show["addresses"] = json!(self.addresses);
        }
        let mut has = Vec::new();
        for (name, value) in [
            ("password", &self.password),
            ("totp", &self.totp),
            ("notes", &self.notes),
            ("value", &self.value),
        ] {
            if let Some(value) = some(value) {
                hide[name] = value;
                has.push(name);
            }
        }
        if !self.passkey.is_null() {
            hide["passkey"] = self.passkey.clone();
            has.push("passkey");
            // Where it is for is what people look for.
            if let Some(site) = self.passkey.get("site").and_then(Value::as_str) {
                show["site"] = site.into();
            }
        }
        if !self.fields.is_empty() {
            let shown = self.fields.iter().map(|field| match field.hidden {
                true => json!({ "name": field.name, "hidden": true }),
                false => json!({ "name": field.name, "value": field.value }),
            });
            show["fields"] = shown.collect();
            // By their place, so that two with one name stay apart.
            let hidden = self.fields.iter().enumerate().filter(|(_, f)| f.hidden);
            let hidden = hidden.map(|(i, field)| (i.to_string(), field.value.clone().into()));
            hide["fields"] = Value::Object(hidden.collect());
        }
        show["has"] = json!(has);
        Parts { show, hide }
    }

    pub fn join(Parts { mut show, hide }: Parts) -> Result<Self> {
        let wrong = |_| Error::broken("an entry cannot be read back");
        if let Some(all) = show.as_object_mut() {
            all.remove("has");
            all.remove("site");
        }
        let hidden = hide.get("fields").cloned().unwrap_or_default();
        for (i, field) in show["fields"]
            .as_array_mut()
            .into_iter()
            .flatten()
            .enumerate()
        {
            if field["hidden"] == json!(true) {
                field["value"] = hidden[i.to_string()].clone();
            }
        }
        if show["fields"].is_null()
            && let Some(all) = show.as_object_mut()
        {
            all.remove("fields");
        }
        for name in ["password", "totp", "notes", "value", "passkey"] {
            if let Some(value) = hide.get(name) {
                show[name] = value.clone();
            }
        }
        serde_json::from_value(show).map_err(wrong)
    }

    /// One hidden thing, by its name. `fields/2` is the third field.
    pub fn hidden(&self, name: &str) -> Option<Value> {
        let text = match name {
            "password" => &self.password,
            "totp" => &self.totp,
            "notes" => &self.notes,
            "value" => &self.value,
            "passkey" => return Some(self.passkey.clone()).filter(|it| !it.is_null()),
            other => {
                let at: usize = other.strip_prefix("fields/")?.parse().ok()?;
                let field = self.fields.get(at).filter(|field| field.hidden)?;
                &field.value
            }
        };
        (!text.is_empty()).then(|| text.as_str().into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whole() -> Value {
        json!({
            "sort": "login", "title": "Harbor", "section": "Work", "user": "sam",
            "addresses": ["https://harbor.example.org", "harbor.example.com"],
            "password": "hunter2", "totp": "JBSWY3DPEHPK3PXP", "notes": "mind the gap",
            "fields": [
                { "name": "Berth", "value": "12", "hidden": false },
                { "name": "PIN", "value": "9041", "hidden": true },
                { "name": "PIN", "value": "7777", "hidden": true },
            ],
            "passkey": { "site": "harbor.example.org", "key": "MIGH-private" },
        })
    }

    #[test]
    fn what_is_hidden_is_not_in_what_is_seen() {
        let entry = Entry::read(whole()).unwrap();
        let parts = entry.split();
        let seen = parts.show.to_string();
        for hidden in [
            "hunter2",
            "JBSWY3DPEHPK3PXP",
            "mind the gap",
            "9041",
            "7777",
            "private",
        ] {
            assert!(!seen.contains(hidden), "{hidden}: {seen}");
        }
        assert_eq!(
            parts.show["has"],
            json!(["password", "totp", "notes", "passkey"])
        );
        assert_eq!(parts.show["site"], "harbor.example.org");
        assert_eq!(Entry::join(parts).unwrap(), entry);
        let hidden = |name: &str| entry.hidden(name);
        assert_eq!(hidden("fields/2"), Some(json!("7777")));
        // Not hidden, not there, and not a name at all.
        for name in ["fields/0", "fields/9", "fields/", "title", "value", ""] {
            assert_eq!(hidden(name), None, "{name}");
        }
    }

    #[test]
    fn a_change_leaves_the_rest() {
        let entry = Entry::read(whole()).unwrap();
        let change = json!({ "password": "new", "notes": null, "section": null });
        let next = entry.with(change.as_object().unwrap()).unwrap();
        assert_eq!((next.password.as_str(), next.notes.as_str()), ("new", ""));
        assert_eq!(
            (next.totp, next.fields, next.section),
            (entry.totp, entry.fields, String::new())
        );
    }

    #[test]
    fn a_variable_is_only_that() {
        let variable =
            json!({ "sort": "variable", "title": "PORT", "value": "4747", "notes": "why" });
        assert!(Entry::read(variable.clone()).is_ok());
        for (name, value) in [
            ("password", json!("hunter2")),
            ("totp", json!("JBSWY3DPEHPK3PXP")),
            ("user", json!("sam")),
            ("addresses", json!(["x"])),
            ("fields", json!([{ "name": "a", "value": "b" }])),
            ("passkey", json!({ "key": "x" })),
            ("title", json!("two words")),
        ] {
            let mut other = variable.clone();
            other[name] = value;
            assert!(Entry::read(other).is_err(), "{name}");
        }
    }

    #[test]
    fn an_error_does_not_repeat_what_was_typed() {
        // With a 1 in it, or it would be a fine secret for codes.
        let secret = "hunter1-hunter1";
        for bad in [
            json!({ "title": "x", "password": [secret] }),
            json!({ "title": "x", "password": secret, "sort": secret }),
            json!({ "title": "x", (secret): 1 }),
            json!({ "title": "x", "totp": secret }),
            json!({ "title": "x", "value": secret }),
            json!({ "title": "x", "passkey": secret }),
            json!({ "title": secret, "sort": "variable", "value": secret, "user": secret }),
            json!({ "title": format!("{secret} {secret}"), "sort": "variable" }),
            json!({ "title": secret.repeat(100) }),
            json!({ "title": "x", "notes": secret.repeat(100_000) }),
            json!(secret),
        ] {
            let e = Entry::read(bad).unwrap_err();
            let said = format!("{e} {e:?}");
            assert!(!said.contains(secret), "{said}");
        }
    }
}
