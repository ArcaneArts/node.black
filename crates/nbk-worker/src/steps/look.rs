//! What the expressions of a step find.

use super::place::Place;
use nbk_workflow::expr::Scope;
use nbk_workflow::script::{End, is_theirs};
use nbk_workflow::when::fits;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Everything that can be asked for at one place of a job.
#[derive(Clone)]
pub(super) struct Look<'a> {
    pub place: &'a Place,
    /// The names that never change while the job runs: `github`, `matrix`, `runner` and
    /// so on.
    pub fixed: &'a BTreeMap<String, Value>,
    /// Paths that somebody else wrote, next to those that always are.
    pub foreign: BTreeSet<String>,
    pub env: BTreeMap<String, String>,
    pub steps: Map<String, Value>,
    /// What something ready-made was given, in place of the inputs of the workflow.
    pub inputs: Option<Map<String, Value>>,
    /// More for `github`, such as where something ready-made is.
    pub more: BTreeMap<&'static str, String>,
    /// How it went so far.
    pub so_far: End,
    pub workspace: String,
}

impl Scope for Look<'_> {
    fn context(&self, name: &str) -> Option<Value> {
        match name {
            "env" => Some(json!(self.env)),
            "steps" => Some(Value::Object(self.steps.clone())),
            "inputs" if self.inputs.is_some() => self.inputs.clone().map(Value::Object),
            // Something ready-made is code from a stranger. It gets the secrets that
            // somebody hands to it, and cannot ask for the others.
            "secrets" if self.inputs.is_some() => None,
            "github" => {
                let mut github = self.fixed.get(name)?.clone();
                for (name, value) in &self.more {
                    github[*name] = json!(value);
                }
                Some(github)
            }
            "job" => {
                let mut job = self.fixed.get(name)?.clone();
                job["status"] = json!(self.so_far.word());
                Some(job)
            }
            _ => self.fixed.get(name).cloned(),
        }
    }

    fn status(&self, which: &str) -> Option<bool> {
        Some(match which {
            "success" => self.so_far == End::Success,
            "failure" => self.so_far == End::Failure,
            _ => self.so_far == End::Cancelled,
        })
    }

    fn hash_files(&self, patterns: &[String]) -> Option<Result<String, String>> {
        let all = self.place.below(&self.workspace);
        let mut taken = BTreeSet::new();
        for pattern in patterns.iter().flat_map(|one| one.lines()).map(str::trim) {
            let (out, pattern) = match pattern.strip_prefix('!') {
                Some(pattern) => (true, pattern),
                None => (false, pattern),
            };
            let pattern = pattern.strip_prefix(&*self.workspace).unwrap_or(pattern);
            let pattern = pattern.trim_start_matches("./").trim_start_matches('/');
            if pattern.is_empty() {
                continue;
            }
            let inside = format!("{}/**", pattern.trim_end_matches('/'));
            for file in &all {
                if fits(pattern, file) || fits(&inside, file) {
                    match out {
                        true => taken.remove(file),
                        false => taken.insert(file.clone()),
                    };
                }
            }
        }
        if taken.is_empty() {
            return Some(Ok(String::new()));
        }
        let taken: Vec<String> = taken.into_iter().collect();
        Some(self.place.hash(&self.workspace, &taken))
    }

    fn foreign(&self, path: &[String]) -> bool {
        is_theirs(&self.foreign, path)
    }
}

impl Look<'_> {
    /// Adds a variable. Whether somebody else wrote it goes along.
    pub fn set(&mut self, name: &str, value: String, foreign: bool) {
        let path = format!("env.{}", name.to_lowercase());
        // There can be `TITLE` next to `title`, and they are asked for the same way.
        let other = |known: &String| known != name && known.eq_ignore_ascii_case(name);
        match foreign {
            true => self.foreign.insert(path),
            false if self.env.keys().any(other) => false,
            false => self.foreign.remove(&path),
        };
        self.env.insert(name.to_owned(), value);
    }
}
