//! An editor for the tests. It follows the same steps as the one in the browser,
//! in `packages/editor/src/live/text.ts`.

use nbk_live::{Change, Update};
use serde_json::{Value, json};

/// One editor.
#[derive(Default)]
pub struct Editor {
    pub client: String,
    /// What the server calls it.
    pub known_as: String,
    /// Its connection, or none while it is away.
    pub connection: Option<String>,
    pub session: Option<String>,
    pub version: u64,
    /// The text everybody has at this version.
    pub known: String,
    /// What was typed since.
    pub mine: Vec<Change>,
    pub waiting: bool,
    /// How many of its changes were confirmed.
    pub confirmed: u64,
    pub ready: bool,
}

impl Editor {
    /// What somebody sees in it.
    pub fn text(&self) -> String {
        let text = self.known.clone();
        self.mine
            .iter()
            .fold(text, |text, change| change.apply(&text).unwrap())
    }

    /// Somebody else's change, or one of its own coming back.
    fn take(&mut self, update: &Update) {
        self.version += 1;
        self.known = update.change.apply(&self.known).unwrap();
        if update.client == self.known_as && !self.mine.is_empty() {
            self.mine.remove(0);
            self.confirmed += 1;
            return;
        }
        self.move_over(update.change.clone());
    }

    fn move_over(&mut self, mut other: Change) {
        for change in &mut self.mine {
            let next = change.over(&other, false).unwrap();
            other = other.over(change, true).unwrap();
            *change = next;
        }
    }

    /// Hears something from the server.
    pub fn hear(&mut self, say: &Value) {
        let updates = || serde_json::from_value::<Vec<Update>>(say["updates"].clone()).unwrap();
        match say["type"].as_str().unwrap() {
            "welcome" => {
                say["client"]
                    .as_str()
                    .unwrap()
                    .clone_into(&mut self.known_as);
                self.session = say["session"].as_str().map(str::to_owned);
                if let Some(text) = say["text"].as_str() {
                    // Some of its changes may have arrived without an answer.
                    let accepted = say["accepted"].as_u64().unwrap();
                    while self.confirmed < accepted {
                        let change = self.mine.remove(0);
                        self.known = change.apply(&self.known).unwrap();
                        self.confirmed += 1;
                    }
                    self.move_over(Change::between(&self.known, text));
                    text.clone_into(&mut self.known);
                    self.version = say["version"].as_u64().unwrap();
                } else {
                    updates().iter().for_each(|update| self.take(update));
                    assert_eq!(self.version, say["version"].as_u64().unwrap());
                }
                (self.waiting, self.ready) = (false, true);
            }
            "updates" => {
                assert_eq!(
                    say["version"].as_u64().unwrap(),
                    self.version,
                    "{} missed something",
                    self.client
                );
                let updates = updates();
                if updates.iter().any(|update| update.client == self.known_as) {
                    self.waiting = false;
                }
                updates.iter().for_each(|update| self.take(update));
            }
            "closed" => {
                self.connection = None;
                self.ready = false;
            }
            "saved" | "here" => {}
            other => panic!("{other}: {say}"),
        }
    }

    /// What it says next: whatever was typed, one batch at a time.
    pub fn next(&mut self) -> Option<Value> {
        if !self.ready || self.waiting || self.mine.is_empty() {
            return None;
        }
        self.waiting = true;
        Some(json!({ "type": "push", "version": self.version, "changes": self.mine }))
    }
}
