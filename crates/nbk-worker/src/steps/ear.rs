//! What steps print: hidden words taken out, commands heard, and a sign in front of
//! which step it is.

use super::Shop;
use crate::jobs::mask::Mask;
use nbk_workflow::said::{Command, Mark};
use nbk_workflow::script::{End, Line, SIGN};
use std::io::Write as _;

/// The longest line that is waited for. After that it is printed as it is.
const LONGEST: usize = 64 << 10;

/// The one way out for everything that is printed.
pub(super) struct Mouth {
    hidden: Vec<String>,
    /// Which step printed last.
    last: Option<usize>,
}

impl Mouth {
    pub fn new(hidden: Vec<String>) -> Self {
        Self { hidden, last: None }
    }

    /// Hides one more from now on.
    pub fn hide(&mut self, text: &str) {
        if !text.trim().is_empty() {
            self.hidden.push(text.to_owned());
        }
    }

    pub fn masked(&self, text: &str) -> String {
        let mut mask = Mask::new(self.hidden.iter().map(String::as_str));
        let mut out = mask.next(text.as_bytes());
        out.extend(mask.end());
        String::from_utf8_lossy(&out).into_owned()
    }

    pub fn hides(&self, text: &str) -> bool {
        self.masked(text) != text
    }

    fn sign(&mut self, line: &Line) {
        let text = serde_json::to_string(line).unwrap_or_default();
        print(&format!("{SIGN}{text}"));
        self.last = Some(line.step);
    }

    pub fn begins(&mut self, step: usize, name: &str) {
        let name = Some(self.masked(name));
        self.sign(&Line {
            step,
            name,
            end: None,
            at: super::now(),
        });
    }

    pub fn ends(&mut self, step: usize, end: End) {
        self.sign(&Line {
            step,
            name: None,
            end: Some(end),
            at: super::now(),
        });
        let _ = std::io::stdout().flush();
    }

    /// Prints something of a step, or of the job before its first one.
    pub fn say(&mut self, step: Option<usize>, text: &str) {
        if let Some(step) = step.filter(|step| self.last != Some(*step)) {
            self.sign(&Line {
                step,
                name: None,
                end: None,
                at: super::now(),
            });
        }
        for line in self.masked(text).split('\n') {
            print(&not_ours(line));
        }
    }

    /// The same for the beginning of a line that is too long to wait for its end. What
    /// could be the first half of something hidden stays, and comes with the rest.
    fn masked_so_far(&self, line: &[u8]) -> (String, Vec<u8>) {
        let mut mask = Mask::new(self.hidden.iter().map(String::as_str));
        let out = mask.next(line);
        (String::from_utf8_lossy(&out).into_owned(), mask.end())
    }
}

/// A line of a step that nobody can take for one of ours. The server takes out what a
/// terminal obeys and what nobody sees, and begins a new line where the cursor goes back.
/// So whatever has our sign in it with such things in between counts as well.
fn not_ours(line: &str) -> String {
    let odd = |c: char| c.is_control() && c != '\t' || !c.is_ascii() && !c.is_alphanumeric();
    let mut signs = line.chars();
    let has_all = SIGN.chars().all(|sign| signs.any(|c| c == sign));
    if line.trim_start().starts_with(SIGN) {
        format!(".{line}")
    } else if has_all && line.contains(odd) {
        // Our sign ends with this one, right after a letter.
        line.replace(']', " ]")
    } else {
        line.to_owned()
    }
}

/// Prints a line. If nobody listens any more, whoever started us is gone. Then this must
/// not end us as well, because the containers of the job are still there.
fn print(line: &str) {
    let _ = writeln!(std::io::stdout(), "{line}");
}

/// Listens to one step.
#[derive(Default)]
pub(super) struct Ear {
    pub step: usize,
    line: Vec<u8>,
    /// Until this word, nothing is a command.
    deaf: Option<String>,
    pub outputs: Vec<(String, String)>,
    pub state: Vec<(String, String)>,
}

impl Ear {
    pub fn new(step: usize) -> Self {
        Self {
            step,
            ..Self::default()
        }
    }

    pub fn hears(&mut self, shop: &Shop, piece: &[u8]) {
        for part in piece.split_inclusive(|b| *b == b'\n') {
            self.line.extend_from_slice(part);
            let long = self.line.len() > LONGEST;
            if self.line.ends_with(b"\n") || long && self.line.starts_with(b"::") {
                self.whole(shop);
            } else if long {
                let line = std::mem::take(&mut self.line);
                let mut mouth = super::hold(&shop.mouth);
                let (text, rest) = mouth.masked_so_far(&line);
                mouth.say(Some(self.step), &text);
                self.line = rest;
            }
        }
    }

    /// It says nothing more.
    pub fn ends(&mut self, shop: &Shop) {
        if !self.line.is_empty() {
            self.whole(shop);
        }
    }

    fn whole(&mut self, shop: &Shop) {
        let line = std::mem::take(&mut self.line);
        let line = String::from_utf8_lossy(&line);
        let line = line.trim_end_matches(['\n', '\r']);
        let command = Command::read(line);
        if let Some(word) = &self.deaf {
            if command
                .as_ref()
                .is_some_and(|command| command.name == *word.to_lowercase())
            {
                self.deaf = None;
                return;
            }
        } else if let Some(command) = command {
            return self.obeys(shop, line, command);
        }
        super::hold(&shop.mouth).say(Some(self.step), line);
    }

    fn obeys(&mut self, shop: &Shop, line: &str, command: Command) {
        let say = |text: String| super::hold(&shop.mouth).say(Some(self.step), &text);
        let name = || command.get("name").unwrap_or_default().to_owned();
        let text = command.text.clone();
        match &*command.name {
            "add-mask" => super::hold(&shop.mouth).hide(&text),
            "stop-commands" => self.deaf = Some(text),
            "set-output" => self.outputs.push((name(), text)),
            "save-state" => self.state.push((name(), text)),
            // There were two more, for variables and for the path. GitHub took them away,
            // because a step that only shows what a stranger wrote then obeyed it.
            "group" => say(format!("##[group]{text}")),
            "endgroup" => say("##[endgroup]".into()),
            "debug" | "echo" | "add-matcher" | "remove-matcher" => {}
            level @ ("error" | "warning" | "notice") => {
                let number =
                    |name: &str| command.get(name).and_then(|text| text.trim().parse().ok());
                say(format!("##[{level}]{text}"));
                shop.keep_mark(Mark {
                    level: level.into(),
                    title: command.get("title").map(str::to_owned),
                    path: command.get("file").map(str::to_owned),
                    line: number("line"),
                    end: number("endline"),
                    step: self.step,
                    text,
                });
            }
            // Something else that only looks like one.
            _ => say(line.to_owned()),
        }
    }
}
