//! Where everything of an export is now, and texts whose links lead there.

use nbk_core::Ref;
use nbk_formats::export::notion::{LED, Lead, Page, name_and_id};
use std::collections::BTreeMap;

/// Where everything is now, by its path in the export and by its ID at Notion.
#[derive(Default)]
pub(super) struct Places {
    paths: BTreeMap<String, Ref>,
    ids: BTreeMap<String, Ref>,
}

impl Places {
    pub fn add(&mut self, path: &str, to: &Ref) {
        self.paths.insert(path.to_owned(), to.clone());
        let name = path.rsplit('/').next().unwrap_or_default();
        if let (_, Some(id)) = name_and_id(super::stem(name).0) {
            self.ids.insert(id.to_ascii_lowercase(), to.clone());
        }
        // A link leads to one of the two, whichever Notion took.
        if let Some(path) = path.strip_suffix("_all.csv") {
            self.paths.insert(format!("{path}.csv"), to.clone());
        }
    }

    /// Where something leads now, if that came along. The path of a file can be out
    /// of date, and then the ID in it still counts.
    pub fn find(&self, lead: &Lead) -> Option<&Ref> {
        match lead {
            Lead::Page { id, .. } => self.ids.get(&id.to_ascii_lowercase()),
            Lead::File(path) => self.paths.get(path).or_else(|| {
                let name = path.rsplit('/').next().unwrap_or_default();
                let id = name_and_id(super::stem(name).0).1?;
                self.ids.get(&id.to_ascii_lowercase())
            }),
        }
    }

    /// Puts the real places into a text. A link to something that did not come
    /// along is only its words.
    pub fn lead(&self, page: &Page, mark: &str) -> String {
        let start = format!("]({LED}{mark}-");
        let mut out = String::with_capacity(page.text.len());
        let mut rest = page.text.as_str();
        while let Some((before, after)) = rest.split_once(&start) {
            let Some((number, after)) = after.split_once(')') else {
                break;
            };
            out += before;
            rest = after;
            let lead = number.parse::<usize>().ok();
            let lead = lead.and_then(|n| page.links.get(n));
            match (lead.and_then(|lead| self.find(lead)), lead) {
                (Some(to), _) => out += &format!("]({to})"),
                (None, Some(Lead::Page { address, .. })) => out += &format!("](<{address}>)"),
                _ => without_link(&mut out),
            }
        }
        out + rest
    }
}

/// Takes away the bracket that a link began with. What was written up to here ends
/// with its words.
fn without_link(out: &mut String) {
    let mut depth = 0;
    let bytes = out.as_bytes();
    for at in (0..bytes.len()).rev() {
        let escaped = at > 0 && bytes[at - 1] == b'\\';
        match bytes[at] {
            b']' if !escaped => depth += 1,
            b'[' if !escaped && depth > 0 => depth -= 1,
            b'[' if !escaped => {
                out.remove(at);
                if at > 0 && out.as_bytes()[at - 1] == b'!' {
                    out.remove(at - 1);
                }
                return;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nbk_core::NodeId;

    const A: &str = "0123456789abcdef0123456789abcdef";
    const B: &str = "fedcba9876543210fedcba9876543210";

    #[test]
    fn links_lead_to_what_came_along() {
        let mut places = Places::default();
        let node: NodeId = "n1".parse().unwrap();
        places.add(&format!("Home/Tasks {A}_all.csv"), &node.clone().into());
        places.add(&format!("Plan {B}.md"), &Ref::record(node, "row", "r1"));
        let page = Page {
            text: "[t](led-m-0) ![pic [x] \\]](led-m-1) [p](led-m-2) [q](led-m-3) [r](led-m-9) [s](led-m-4)"
                .into(),
            links: vec![
                Lead::File(format!("Home/Tasks {A}.csv")),
                Lead::File("gone.png".into()),
                Lead::Page {
                    id: B.into(),
                    address: "https://www.notion.so/x".into(),
                },
                Lead::Page {
                    id: "0".repeat(32),
                    address: "https://www.notion.so/y".into(),
                },
                // It was moved since that link was written.
                Lead::File(format!("Old place/Plan {B}.md")),
            ],
            ..Page::default()
        };
        let expected = "[t](node:n1) pic [x] \\] [p](node:n1#row/r1) [q](<https://www.notion.so/y>) r [s](node:n1#row/r1)";
        assert_eq!(places.lead(&page, "m"), expected);
    }
}
