//! What people wrote in Slack, as Markdown.
//!
//! Slack has marks of its own: `*bold*`, `<https://example.org|a link>`,
//! `<@U123>`. Everything else is only text, also where Markdown would see a
//! heading or a link. So it is taken apart, and put together again with whatever
//! would mean something escaped.
//!
//! **Nothing in here can lead into node.black.** A text from outside could say
//! `[@Dana](node:dana)`, and would look like a mention of a real person. Only
//! links to the web and to a mail address become links. The one exception are
//! channels, which come out as a link to [`Names::mark`], a word that whoever
//! wrote the export cannot know.

use super::{one_line, plain, unpointed};
use crate::doc::escape;
use emojis::{Emoji, SkinTone};
use pulldown_cmark::{Event, Options, Parser, Tag};
use std::collections::BTreeMap;

/// Who and what the IDs in a text are.
#[derive(Debug, Default)]
pub(super) struct Names {
    /// People, by ID.
    pub people: BTreeMap<String, String>,
    /// Channels, by ID.
    pub channels: BTreeMap<String, String>,
    /// What a link to a channel starts with, in front of its ID.
    pub mark: String,
}

impl Names {
    /// What to call somebody.
    pub fn person(&self, id: &str) -> String {
        let known = self.people.get(id).cloned();
        known.unwrap_or_else(|| "Somebody".into())
    }
}

/// Slack writes these three this way, and nothing else.
fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// An emoji by the name Slack has for it, such as `+1` or `wave::skin-tone-3`.
pub(super) fn emoji(name: &str) -> Option<&'static str> {
    let (name, tone) = match name.split_once("::skin-tone-") {
        Some((name, tone)) => (name, tone),
        None => (name, ""),
    };
    // Slack has its own names for a few that everybody uses.
    let name = match name {
        "simple_smile" => "slightly_smiling_face",
        "thumbsup_all" => "thumbsup",
        "white_frowning_face" => "frowning_face",
        "heavy_exclamation_mark" => "exclamation",
        "the_horns" | "sign_of_the_horns" => "metal",
        "face_with_rolling_eyes" => "roll_eyes",
        "hugging_face" => "hugs",
        "shocked_face_with_exploding_head" => "exploding_head",
        "grinning_face_with_star_eyes" => "star_struck",
        "female-technologist" => "woman_technologist",
        "male-technologist" => "man_technologist",
        name => name,
    };
    let found = emojis::get_by_shortcode(name)?;
    let toned = |tone| found.with_skin_tone(tone).map(Emoji::as_str);
    let tone = match tone {
        "2" => toned(SkinTone::Light),
        "3" => toned(SkinTone::MediumLight),
        "4" => toned(SkinTone::Medium),
        "5" => toned(SkinTone::MediumDark),
        "6" => toned(SkinTone::Dark),
        _ => None,
    };
    Some(tone.unwrap_or(found.as_str()))
}

/// Turns a text into Markdown.
pub(super) fn markdown(text: &str, names: &Names) -> String {
    let text = plain(text);
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    let mut rest = text.as_str();
    // What stands between three ticks stays as it is.
    while let Some((before, after)) = rest.split_once("```") {
        let Some((code, after)) = after.split_once("```") else {
            break;
        };
        lines(before, names, &mut out);
        fenced(&in_code(code, names), &mut out);
        rest = after.strip_prefix('\n').unwrap_or(after);
    }
    lines(rest, names, &mut out);
    out.trim_matches('\n').trim_end().to_owned()
}

fn fenced(code: &str, out: &mut String) {
    let longest = code.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    let code = code.strip_prefix('\n').unwrap_or(code);
    let end = if code.ends_with('\n') { "" } else { "\n" };
    *out += &format!("{fence}\n{code}{end}{fence}\n");
}

fn lines(text: &str, names: &Names, out: &mut String) {
    // Three of them make a quote of everything that follows.
    let mut quoted = false;
    for (n, line) in text.split('\n').enumerate() {
        if n > 0 {
            out.push('\n');
        }
        let mut line = line;
        if let Some(rest) = line.strip_prefix("&gt;&gt;&gt;") {
            quoted = true;
            line = rest.trim_start();
        }
        let single = line.strip_prefix("&gt;");
        if quoted || single.is_some() {
            *out += "> ";
            line = single.unwrap_or(line).trim_start();
        }
        one(line, names, out);
    }
}

/// One line that is not in code.
fn one(line: &str, names: &Names, out: &mut String) {
    let bare = line.trim_start_matches([' ', '\t']);
    let blank = line.len() - bare.len();
    let bullet = ["• ", "◦ ", "▪︎ ", "▪ ", "- "];
    if let Some(item) = bullet.iter().find_map(|b| bare.strip_prefix(b)) {
        *out += &" ".repeat(blank.min(12));
        *out += "- ";
        return inline(item, names, out);
    }
    // Four of them would make it code.
    *out += &" ".repeat(blank.min(3));
    let underline = |mark: char| !bare.is_empty() && bare.chars().all(|c| c == mark || c == ' ');
    if bare.starts_with('#') || bare.starts_with('+') || underline('-') || underline('=') {
        out.push('\\');
        // It stands in front of the first character, and `inline` does the rest.
        out.push_str(&bare[..1]);
        return inline(&bare[1..], names, out);
    }
    inline(bare, names, out);
}

/// Words in code: links without their brackets, and nothing else changed.
fn in_code(code: &str, names: &Names) -> String {
    let mut out = String::new();
    let mut rest = code;
    while let Some((before, after)) = rest.split_once('<') {
        out += before;
        let Some((inside, after)) = after.split_once('>').filter(|(i, _)| !i.contains('\n')) else {
            out.push('<');
            rest = after;
            continue;
        };
        let (what, label) = inside.split_once('|').unwrap_or((inside, ""));
        match what.strip_prefix('@') {
            Some(person) => out += &format!("@{}", names.person(person)),
            None if label.is_empty() => out += what,
            None => out += label,
        }
        rest = after;
    }
    unpointed(&unescape(&(out + rest)))
}

fn inline(text: &str, names: &Names, out: &mut String) {
    // Plain text is collected and escaped in one go, because what a character
    // means depends on the ones beside it.
    let mut words = String::new();
    let mut last = ' ';
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        let step = match c {
            '<' => link(after, names),
            '`' => ticked(after, names),
            ':' => smile(after, last),
            '*' | '_' | '~' => mark(c, last, after, names),
            _ => None,
        };
        match step {
            Some((made, after)) => {
                flush(&mut words, out);
                *out += &made;
                last = rest[..rest.len() - after.len()]
                    .chars()
                    .last()
                    .unwrap_or(' ');
                rest = after;
            }
            None => {
                words.push(c);
                last = c;
                rest = after;
            }
        }
    }
    flush(&mut words, out);
}

fn flush(words: &mut String, out: &mut String) {
    *out += &words_only(&unescape(words));
    words.clear();
}

/// Text that means nothing but itself.
pub(super) fn words_only(text: &str) -> String {
    let escaped = escape(&unpointed(text), false);
    let mut out = String::with_capacity(escaped.len());
    let mut all = escaped.chars().peekable();
    while let Some(c) = all.next() {
        // `&copy;` would become another character.
        let means = |c: &char| c.is_ascii_alphanumeric() || *c == '#';
        if c == '&' && all.peek().is_some_and(means) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// What something becomes, and what comes after it.
type Step<'a> = Option<(String, &'a str)>;

/// `<https://example.org|label>`, `<@U123>`, `<#C123|general>`, `<!here>`.
fn link<'a>(after: &'a str, names: &Names) -> Step<'a> {
    let (inside, after) = after.split_once('>')?;
    if inside.contains(['<', '\n']) {
        return None;
    }
    let (what, label) = inside.split_once('|').unwrap_or((inside, ""));
    let label = one_line(&unescape(label));
    let says = words_only;
    let made = if let Some(id) = what.strip_prefix('@') {
        let name = match names.people.get(id) {
            Some(name) => name.clone(),
            None if label.is_empty() => names.person(id),
            None => label.trim_start_matches('@').to_owned(),
        };
        says(&format!("@{name}"))
    } else if let Some(id) = what.strip_prefix('#') {
        match names.channels.get(id) {
            Some(name) => format!("[#{}]({}{id})", bracketed(name), names.mark),
            None if label.is_empty() => "a closed channel".into(),
            None => says(&format!("#{label}")),
        }
    } else if let Some(special) = what.strip_prefix('!') {
        let word = special.split('^').next().unwrap_or_default();
        match word {
            "here" | "channel" | "everyone" => format!("@{word}"),
            _ if !label.is_empty() => says(&label),
            _ => "@a group".into(),
        }
    } else {
        let to = unescape(what);
        let bare = to.strip_prefix("mailto:").unwrap_or(&to);
        match address(&to) {
            None => says(&if label.is_empty() { to } else { label }),
            Some(_) if label == bare || (label.is_empty() && bare != to) => says(bare),
            Some(to) if label.is_empty() => format!("<{to}>"),
            Some(to) => format!("[{}](<{to}>)", bracketed(&label)),
        }
    };
    Some((made, after))
}

/// An address that leads to the web or to a mailbox, and cannot end the link it
/// is in. Anything else is none.
pub(super) fn address(to: &str) -> Option<String> {
    let low = to.to_ascii_lowercase();
    let good = ["https://", "http://", "mailto:", "tel:"];
    if !good.iter().any(|start| low.starts_with(start)) || to.len() > 4000 {
        return None;
    }
    let mut out = String::with_capacity(to.len());
    for c in to.chars() {
        match c {
            ' ' => out += "%20",
            // So that it is not taken for a pointer into our own tree.
            ':' if out.ends_with("node") => out += "%3A",
            '<' => out += "%3C",
            '>' => out += "%3E",
            '\\' => out += "%5C",
            c if c.is_control() || c.is_whitespace() => {}
            c => out.push(c),
        }
    }
    Some(out)
}

/// A label for a link. Brackets in it could end it.
pub(super) fn bracketed(label: &str) -> String {
    let label = words_only(label).replace("\\]", "]");
    label.replace('[', "\\[").replace(']', "\\]")
}

fn ticked<'a>(after: &'a str, names: &Names) -> Step<'a> {
    let (code, after) = after.split_once('`')?;
    if code.is_empty() || code.contains('\n') {
        return None;
    }
    Some((format!("`{}`", in_code(code, names)), after))
}

/// `:wave:`, also with a tone of skin after it.
fn smile(after: &str, last: char) -> Step<'_> {
    // The colon in `10:30:15` belongs to a time.
    if last.is_alphanumeric() {
        return None;
    }
    let (name, mut after) = after.split_once(':')?;
    let plain = |c: char| c.is_ascii_alphanumeric() || "_-+'".contains(c);
    if name.is_empty() || name.len() > 60 || !name.chars().all(plain) {
        return None;
    }
    let mut name = name.to_owned();
    if let Some((tone, rest)) = after
        .strip_prefix(":skin-tone-")
        .and_then(|rest| rest.split_once(':'))
        .filter(|(tone, _)| tone.len() == 1)
    {
        name = format!("{name}::skin-tone-{tone}");
        after = rest;
    }
    Some((emoji(&name)?.to_owned(), after))
}

/// Bold, italic and struck out. Slack only sees them around whole words.
fn mark<'a>(mark: char, last: char, after: &'a str, names: &Names) -> Step<'a> {
    let starts = !last.is_alphanumeric() && last != mark;
    let first = after.chars().next()?;
    if !starts || first.is_whitespace() || first == mark {
        return None;
    }
    let line = after.split('\n').next().unwrap_or_default();
    let mut before = first;
    let mut end = None;
    for (at, c) in line.char_indices().skip(1) {
        let next = line[at + c.len_utf8()..].chars().next().unwrap_or(' ');
        if c == mark && !before.is_whitespace() && !next.is_alphanumeric() && next != mark {
            end = Some(at);
            break;
        }
        before = c;
    }
    let end = end?;
    let mut inside = String::new();
    inline(&after[..end], names, &mut inside);
    let around = match mark {
        '*' => "**",
        '_' => "_",
        _ => "~~",
    };
    Some((format!("{around}{inside}{around}"), &after[end + 1..]))
}

/// Where a link leads instead.
pub(super) enum Leads {
    /// Here, as it stands in the text.
    To(String),
    /// Nowhere. It is taken apart, and is only text then.
    Nowhere,
}

/// Markdown that somebody else wrote, with every link in it that leads anywhere
/// but to the web taken apart. The rest stays as it was written.
pub(super) fn outside(text: &str) -> String {
    linked(text, |_| Leads::Nowhere)
}

/// The same, but `ask` can say for a link that it leads somewhere else, also for
/// one to the web. It gets the address the way a browser would read it.
pub(super) fn linked(text: &str, mut ask: impl FnMut(&str) -> Leads) -> String {
    let mut text = unpointed(&plain(text)).trim().to_owned();
    // Taking one apart can make another one of what is around it.
    for round in 0..6 {
        let links = Parser::new_ext(&text, Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS)
            .into_offset_iter()
            .filter_map(|(event, at)| match event {
                Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) => {
                    Some((dest_url.into_string(), at))
                }
                _ => None,
            });
        // What to put where, from the start of the text to its end.
        let mut changes: Vec<(std::ops::Range<usize>, String)> = Vec::new();
        let (mut apart, mut end) = (false, 0);
        for (to, at) in links {
            // One in another was taken apart with it.
            if at.start < end {
                continue;
            }
            let new = match round {
                0 => ask(&to),
                _ => Leads::Nowhere,
            };
            // Only one that stands in the text as `[label](address)` can be led
            // elsewhere, and what was led elsewhere is not looked at again.
            let place = text[at.clone()].rfind("](").map(|n| at.start + n + 2);
            let place = place.filter(|_| text[at.clone()].ends_with(')'));
            match (new, place) {
                (Leads::To(to), Some(from)) => changes.push((from..at.end - 1, to)),
                _ if address(&to).is_some() || to.starts_with(LED) => {}
                _ => {
                    (apart, end) = (true, at.end);
                    let mut out = String::new();
                    for c in text[at.clone()].chars() {
                        if matches!(c, '[' | ']' | '<' | '(' | '!') {
                            out.push('\\');
                        }
                        out.push(c);
                    }
                    changes.push((at, out));
                }
            }
        }
        changes.sort_by_key(|(at, _)| at.start);
        let mut out = String::with_capacity(text.len());
        let mut done = 0;
        for (at, new) in changes {
            out += &text[done..at.start];
            out += &new;
            done = at.end;
        }
        text = out + &text[done..];
        if !apart {
            return text;
        }
    }
    // Made to be endless work. Then it is only text.
    words_only(&text)
}

/// What the address begins with of a link that was led elsewhere. Whoever leads
/// one puts something behind it that nobody can guess.
pub(super) const LED: &str = "led-";

/// Plain text as Markdown that shows just that, line by line.
pub(super) fn as_plain_markdown(text: &str) -> String {
    let names = Names::default();
    let mut out = String::new();
    for (n, line) in text.split('\n').enumerate() {
        if n > 0 {
            out.push('\n');
        }
        let bare = line.trim_start();
        let odd = bare.starts_with(['#', '>', '+', '-', '=']) || bare.starts_with("• ");
        match odd {
            // The same rules as for a line from Slack, which has no marks here.
            true => one(
                &bare
                    .replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('*', "\u{2217}"),
                &names,
                &mut out,
            ),
            false => out += &words_only(line),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> Names {
        let one = |id: &str, name: &str| BTreeMap::from([(id.to_owned(), name.to_owned())]);
        Names {
            people: one("U1", "Kim Park"),
            channels: one("C1", "general"),
            mark: "mark:".into(),
        }
    }

    /// Where every link in a text leads.
    fn leads(text: &str) -> Vec<String> {
        let links = Parser::new(text).filter_map(|event| match event {
            Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) => {
                Some(dest_url.into_string())
            }
            _ => None,
        });
        links.collect()
    }

    #[test]
    fn what_slack_means_is_kept() {
        for (slack, ours) in [
            (
                "*bold* and _slanted_ and ~gone~",
                "**bold** and _slanted_ and ~~gone~~",
            ),
            ("*_both_*", "**_both_**"),
            (
                "ask <@U1> in <#C1|general>",
                "ask @Kim Park in [#general](mark:C1)",
            ),
            ("<#C9|secret> and <#C9>", "#secret and a closed channel"),
            ("<!here> <!channel>", "@here @channel"),
            (
                "<!date^1392734382^{date}|18 February 2014>",
                "18 February 2014",
            ),
            (
                "<https://example.org/a_b|the plan>",
                "[the plan](<https://example.org/a_b>)",
            ),
            ("<https://example.org>", "<https://example.org>"),
            (
                "<mailto:kim@example.org|kim@example.org>",
                "kim@example.org",
            ),
            ("a &lt;b&gt; &amp;amp; c & d", "a \\<b> \\&amp; c & d"),
            ("&gt; said\nnot said", "> said\nnot said"),
            ("&gt;&gt;&gt; one\ntwo", "> one\n> two"),
            ("• one\n    ◦ two", "- one\n    - two"),
            (":wave: :+1::skin-tone-2: :tidewater:", "👋 👍🏻 :tidewater:"),
            ("at 10:30:15", "at 10:30:15"),
            ("`a <https://x.org|x.org> *b*`", "`a x.org *b*`"),
            (
                "look:```\nif a &lt; b {\n```done",
                "look:\n```\nif a < b {\n```\ndone",
            ),
            (
                "snake_case_name and 2 * 3 * 4",
                "snake_case_name and 2 * 3 * 4",
            ),
        ] {
            assert_eq!(markdown(slack, &names()), ours, "{slack:?}");
        }
    }

    /// What is only text there must not become something here.
    #[test]
    fn what_markdown_would_see_is_only_text() {
        for (slack, ours) in [
            ("# not a heading", "\\# not a heading"),
            ("title\n===", "title\n\\==="),
            ("title\n---", "title\n\\---"),
            ("[Sam](https://example.org)", "[Sam\\](https://example.org)"),
            ("a ``` b", "a \\`\\`\\` b"),
            ("    indented", "   indented"),
        ] {
            assert_eq!(markdown(slack, &names()), ours, "{slack:?}");
        }
    }

    /// Nothing from outside may point at somebody or something here.
    #[test]
    fn nothing_leads_into_our_own_tree() {
        for slack in [
            "[@Dana](node:dana)",
            "@node:dana look",
            "<node:dana|@Dana>",
            "<node:dana>",
            "<javascript:alert(1)|click>",
            "*node:dana*",
            "<https://example.org|x](node:dana)[y>",
            "<@U7|x](node:dana)>",
            "<#C7|x](node:dana)>",
            "`@node:dana` and ```node:dana```",
            "<https://example.org/node:dana>",
        ] {
            let made = markdown(slack, &names());
            assert!(
                leads(&made).iter().all(|to| to.starts_with("https://")),
                "{slack:?} became {made:?}"
            );
            assert!(!made.contains("node:dana"), "{slack:?} became {made:?}");
        }
    }

    #[test]
    fn markdown_from_outside_keeps_everything_but_links_that_lead_here() {
        let fine = "# Title\n\n- [x] one\n- [a](https://example.org/a_(b)) `code` **b**";
        assert_eq!(outside(fine), fine);
        for (theirs, ours) in [
            ("[a](javascript:alert)", "\\[a\\]\\(javascript:alert)"),
            // A browser reads `&colon;` as a colon.
            ("[@D](node&colon;dana)", "\\[@D\\]\\(node&colon;dana)"),
        ] {
            let made = outside(theirs);
            assert_eq!(made, ours, "{theirs:?}");
        }
        for hostile in [
            "[a]: node&colon;dana\n\n[a] and [b][a]",
            "[[a](node&colon;x)](node&colon;y)",
            "![x](node&colon;dana)",
            "<node&colon;dana>",
            "[x](n\\ode&colon;dana \"t\")",
        ] {
            let made = outside(hostile);
            assert!(leads(&made).is_empty(), "{hostile:?} became {made:?}");
        }
    }

    #[test]
    fn names_of_emoji() {
        assert_eq!(emoji("+1"), Some("👍"));
        assert_eq!(emoji("simple_smile"), Some("🙂"));
        assert_eq!(emoji("tidewater"), None);
    }
}
