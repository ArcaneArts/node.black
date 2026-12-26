//! Texts with expressions in them: `test on ${{ matrix.os }}`.

use crate::expr::{self, Expr, Found, Scope, shown};
use serde_json::Value;

type Result<T, E = String> = std::result::Result<T, E>;

/// A piece of such a text.
#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    /// It stays as it is.
    Text(String),
    /// It is worked out.
    Expr(Expr),
}

/// Cuts a text into its pieces.
pub fn pieces(text: &str) -> Result<Vec<Piece>> {
    let (mut out, mut rest) = (Vec::new(), text);
    while let Some(start) = rest.find("${{") {
        if start > 0 {
            out.push(Piece::Text(rest[..start].into()));
        }
        let inside = &rest[start + 3..];
        // Braces in a text of its own do not end it.
        let (mut quoted, mut end) = (false, None);
        for (at, sign) in inside.char_indices() {
            match sign {
                '\'' => quoted = !quoted,
                '}' if !quoted && inside[at..].starts_with("}}") => {
                    end = Some(at);
                    break;
                }
                _ => {}
            }
        }
        let end = end.ok_or_else(|| format!("`{}` has no end", first_line(&rest[start..])))?;
        out.push(Piece::Expr(expr::read(&inside[..end])?));
        rest = &inside[end + 2..];
    }
    if !rest.is_empty() {
        out.push(Piece::Text(rest.into()));
    }
    Ok(out)
}

fn first_line(text: &str) -> String {
    text.lines().next().unwrap_or("").chars().take(80).collect()
}

/// Works out a text. If it is one expression and nothing else, this is its value and
/// not a text.
pub fn found(text: &str, scope: &dyn Scope) -> Result<Found> {
    let pieces = pieces(text)?;
    if let [Piece::Expr(one)] = &*pieces {
        return one.find(scope);
    }
    let (mut out, mut foreign) = (String::new(), false);
    for piece in pieces {
        match piece {
            Piece::Text(text) => out += &text,
            Piece::Expr(one) => {
                let one = one.find(scope)?;
                foreign |= one.foreign;
                out += &shown(&one.value);
            }
        }
        expr::fits(out.len())?;
    }
    Ok(Found {
        value: out.into(),
        foreign,
    })
}

/// Works out a text, as a text.
pub fn text(text: &str, scope: &dyn Scope) -> Result<String> {
    Ok(shown(&found(text, scope)?.value))
}

/// Works out every text in something larger.
pub fn value(of: &Value, scope: &dyn Scope) -> Result<Value> {
    Ok(match of {
        Value::String(text) if text.contains("${{") => found(text, scope)?.value,
        Value::Array(all) => {
            let all = all.iter().map(|one| value(one, scope));
            Value::Array(all.collect::<Result<_>>()?)
        }
        Value::Object(all) => {
            let all = all.iter().map(|(name, one)| {
                let name = match name.contains("${{") {
                    true => text(name, scope)?,
                    false => name.clone(),
                };
                Ok((name, value(one, scope)?))
            });
            Value::Object(all.collect::<Result<_>>()?)
        }
        other => other.clone(),
    })
}

/// Reads what stands behind `if`. The braces can be left out there.
pub fn condition(text: &str) -> Result<Expr> {
    let pieces = pieces(text)?;
    match &*pieces {
        [] => Ok(Expr::Is(Value::Null)),
        [Piece::Expr(one)] => Ok(one.clone()),
        [Piece::Text(text)] => expr::read(text),
        // GitHub makes one text out of it, which always counts as yes. Nobody who
        // writes this wants that.
        _ => Err(format!(
            "`{}` has something next to its braces, so it would always be true. Put all of it in \
             the braces, or leave them out",
            first_line(text)
        )),
    }
}

/// Whether a condition says itself when it holds after something failed. If not, it
/// only holds while everything went well.
pub fn asks_for_status(of: &Expr) -> bool {
    let status = ["success(", "failure(", "always(", "cancelled("];
    of.asks().iter().any(|ask| status.contains(&&**ask))
}

/// Whether a condition holds, with what [goes without saying](asks_for_status).
pub fn holds(of: &Expr, scope: &dyn Scope) -> Result<bool> {
    if !asks_for_status(of) && !scope.status("success").unwrap_or(true) {
        return Ok(false);
    }
    Ok(expr::is_yes(&of.find(scope)?.value))
}

/// A script that is ready to run.
#[derive(Debug, Clone, PartialEq)]
pub struct Script {
    /// The script.
    pub text: String,
    /// Variables it needs, for texts that somebody else wrote.
    pub env: Vec<(String, String)>,
}

/// Where the shell is while it reads a script, as far as quotes go.
#[derive(Clone, Copy, PartialEq)]
enum Quote {
    None,
    Single,
    Double,
}

/// Follows the quotes through a script, piece by piece. If it is wrong somewhere, a
/// text ends up with quotes it should not have, or without some. It never ends up as
/// something the shell obeys.
struct Shell {
    quote: Quote,
    before: char,
    /// The command it is in, as it stands there, up to here.
    said: String,
    /// The line it is in, which can have several of them.
    line_of: String,
    /// What somebody else wrote in that command, by what it was asked for as.
    theirs: Option<String>,
    /// The first of those that another program would take for code.
    code: Option<String>,
    /// Here-documents that begin with the next line: their last line, and whether the
    /// shell fills in variables.
    next: Vec<(String, bool)>,
    /// The one it is in, and what is in its line so far.
    here: Option<(String, bool)>,
    line: String,
    /// Whether what is in there is read by a program that takes it for code.
    here_is_code: bool,
}

/// Programs that run what they are given, and the letters of the options for that. A text
/// that comes to one of them in a variable is a part of its code all the same.
fn runs_code(word: &str) -> Option<&'static str> {
    let name = word.rsplit('/').next().unwrap_or(word);
    let name = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    Some(match name {
        "sh" | "bash" | "dash" | "zsh" | "ksh" | "ash" | "fish" => "c",
        "su" | "python" | "pwsh" | "powershell" => "c",
        "node" | "nodejs" | "deno" | "bun" => "ep",
        "perl" => "eE",
        "ruby" | "lua" | "osascript" => "e",
        "php" => "r",
        _ => return None,
    })
}

/// The words of a command, whatever quotes are around them.
fn words(command: &str) -> impl Iterator<Item = &str> {
    let between = |c: char| c.is_whitespace() || "'\"`$();|&<>{}=".contains(c);
    command.split(between).filter(|word| !word.is_empty())
}

/// Whether a program is given code. `rest` are the words after its name.
fn gets_code(word: &str, rest: &[&str]) -> bool {
    let Some(signs) = runs_code(word) else {
        return false;
    };
    let is_file = |word: &str| !word.starts_with('-');
    let mut rest = rest.iter().peekable();
    while let Some(word) = rest.next() {
        let long = ["--command", "--eval", "--print", "-command"];
        let short = word.strip_prefix('-').filter(|rest| !rest.starts_with('-'));
        if long.contains(&&*word.to_lowercase())
            || short.is_some_and(|short| short.len() < 6 && short.contains(|c| signs.contains(c)))
        {
            return true;
        }
        // Such as `-eo pipefail`. After the name of a file, all of it is for that one.
        if short.is_some_and(|short| short.ends_with(['o', 'u', 'W', 'r'])) {
            let _ = rest.next_if(|word| is_file(word));
        } else if is_file(word) && !["su", "-"].contains(word) && signs != "c" {
            return false;
        } else if is_file(word) && word.contains(['.', '/']) {
            return false;
        }
    }
    false
}

/// Whether some text in a command is not only a text for it, but something that it runs or
/// works out. This knows the usual ways, and is wrong rather for one too many.
fn is_code(command: &str) -> bool {
    let all: Vec<&str> = words(command).collect();
    // These need no option for it.
    let always = |word: &&str| {
        let name = word.rsplit('/').next().unwrap_or(word);
        ["eval", "ssh", "sed", "gsed", "awk", "gawk", "mawk"].contains(&name)
    };
    // Bash works out what is in there, and runs what stands in `a[$(…)]`.
    let numbers = ["-eq", "-ne", "-lt", "-le", "-gt", "-ge"];
    let compares = all.iter().any(|word| numbers.contains(word));
    let plain = all.iter().any(|word| ["[", "test"].contains(word));
    let counts = matches!(
        all[..],
        ["let", ..] | ["declare" | "typeset" | "local", "-i", ..]
    );
    let given = |at: usize| gets_code(all[at], &all[at + 1..]);
    (0..all.len()).any(given)
        || all.iter().any(always)
        || compares && !plain
        || counts
        || is_open(command)
}

/// Whether a command is inside of `((`, where a text is a sum.
fn is_open(command: &str) -> bool {
    command.matches("((").count() > command.matches("))").count()
}

/// Whether the lines that follow a command are code for it: `ssh there <<END`, or
/// `python - <<END`. With the name of a file, the lines are something for that.
fn takes_lines_as_code(command: &str) -> bool {
    command.split(['|', ';', '&', '(']).any(|part| {
        let part = part.split("<<").next().unwrap_or(part);
        let mut all =
            words(part).skip_while(|word| runs_code(word).is_none() && !word.ends_with("ssh"));
        match all.next() {
            Some(word) if word.ends_with("ssh") => true,
            Some(_) => all.all(|word| word.starts_with('-')),
            None => false,
        }
    })
}

impl Shell {
    fn new() -> Self {
        Self {
            quote: Quote::None,
            before: '\n',
            next: vec![],
            here: None,
            line: String::new(),
            here_is_code: false,
            said: String::new(),
            line_of: String::new(),
            theirs: None,
            code: None,
        }
    }

    /// A command is over. Only now is it known what it does with what it was given.
    fn ends(&mut self) {
        let said = std::mem::take(&mut self.said);
        if let Some(theirs) = self.theirs.take().filter(|_| is_code(&said)) {
            self.code.get_or_insert(theirs);
        }
    }

    /// Something that somebody else wrote stands here. `what` is how it was asked for.
    fn takes(&mut self, what: &str) {
        let in_a_list = |said: &str| {
            let name = said.trim_end_matches(['"', '\'']).strip_suffix('[');
            name.is_some_and(|name| name.ends_with(|c: char| c.is_alphanumeric() || c == '_'))
        };
        let code = match &self.here {
            Some(_) => self.here_is_code,
            // It may be closed by the time the command is over.
            None => is_open(&self.said) || in_a_list(&self.said),
        };
        if code {
            self.code.get_or_insert(what.to_owned());
        }
        if self.here.is_none() {
            self.theirs.get_or_insert(what.to_owned());
            self.said.push('T');
        }
    }

    fn follow(&mut self, piece: &str) {
        let mut signs = piece.chars().peekable();
        while let Some(sign) = signs.next() {
            if let Some((end, _)) = &self.here {
                if sign != '\n' {
                    self.line.push(sign);
                } else {
                    if self.line.trim_start_matches('\t') == end {
                        self.next.remove(0);
                        self.here = self.next.first().cloned();
                    }
                    self.line.clear();
                }
                self.before = sign;
                continue;
            }
            let over = matches!(sign, ';' | '|' | '&') && !is_open(&self.said);
            if self.quote == Quote::None && over {
                self.ends();
            }
            self.said.push(sign);
            self.line_of.push(sign);
            match (self.quote, sign) {
                (Quote::None | Quote::Double, '\\') => {
                    self.before = signs.next().unwrap_or(' ');
                    // A line that goes on in the next one is one.
                    self.said.push(if self.before == '\n' {
                        ' '
                    } else {
                        self.before
                    });
                    continue;
                }
                (Quote::None, '\'') => self.quote = Quote::Single,
                (Quote::None, '"') => self.quote = Quote::Double,
                (Quote::Single, '\'') | (Quote::Double, '"') => self.quote = Quote::None,
                // An apostrophe in a comment opens nothing.
                (Quote::None, '#') if self.before.is_whitespace() => {
                    while signs.next_if(|sign| *sign != '\n').is_some() {}
                }
                (Quote::None, '<') if signs.next_if_eq(&'<').is_some() => {
                    self.said.push('<');
                    self.line_of.push('<');
                    // Three of them are something else.
                    if signs.next_if_eq(&'<').is_some() {
                        continue;
                    }
                    let _ = signs.next_if_eq(&'-');
                    while signs.next_if_eq(&' ').is_some() {}
                    let (mut end, mut open) = (String::new(), true);
                    let of_word = |c: &char| !c.is_whitespace() && !";&|<>()".contains(*c);
                    while let Some(sign) = signs.next_if(of_word) {
                        match sign {
                            '\'' | '"' | '\\' => open = false,
                            sign => end.push(sign),
                        }
                    }
                    self.next.push((end, open));
                }
                (Quote::None, '\n') => {
                    self.here = self.next.first().cloned();
                    self.here_is_code = self.here.is_some() && takes_lines_as_code(&self.line_of);
                    self.line_of.clear();
                    self.ends();
                }
                _ => {}
            }
            self.before = sign;
        }
    }
}

/// Whether a text means nothing to any shell, wherever it is put.
fn harmless(text: &str) -> bool {
    let fine = |c: char| c.is_alphanumeric() || " _-./:@+,=".contains(c);
    text.chars().all(fine) && !text.starts_with('-')
}

/// Whether some of its words could be options for a program, once a shell cuts it.
fn has_options(text: &str) -> bool {
    let is_option = |word: &str| word.len() > 1 && word.starts_with(['-', '/']);
    text.split(' ').skip(1).any(is_option)
}

/// Works out a script. What [somebody else wrote](Scope::foreign) never becomes a
/// part of it. `posix` is whether the shell is `sh` or `bash`, which can take it from
/// a variable.
pub fn script(of: &str, scope: &dyn Scope, posix: bool) -> Result<Script> {
    let (mut out, mut env) = (String::new(), Vec::<(String, String)>::new());
    let mut shell = Shell::new();
    for piece in pieces(of)? {
        let one = match piece {
            Piece::Text(text) => {
                shell.follow(&text);
                out += &text;
                continue;
            }
            Piece::Expr(one) => one,
        };
        let found = one.find(scope)?;
        let text = shown(&found.value);
        expr::fits(out.len() + text.len())?;
        // Outside of quotes, several words are several things for a program.
        let quoted = shell.quote != Quote::None || shell.here.is_some();
        let one_thing = match posix {
            true => quoted || !text.contains(' '),
            false => !has_options(&text),
        };
        if !found.foreign || harmless(&text) && one_thing {
            shell.follow(&text);
            out += &text;
            continue;
        }
        // A here-document with its last word in quotes takes everything as it is.
        let as_it_is = shell.here.as_ref().is_some_and(|(_, open)| !open);
        if !posix || as_it_is {
            let what = asked(&one);
            return Err(format!(
                "{what} has signs in it that a shell could obey, and somebody else wrote it. Give \
                 it to the script as a variable, with `env`"
            ));
        }
        shell.takes(&asked(&one));
        let name = match env.iter().find(|(_, known)| *known == text) {
            Some((name, _)) => name.clone(),
            None => {
                let name = format!("NBK_TEXT_{}", env.len() + 1);
                env.push((name.clone(), text));
                name
            }
        };
        out += &match shell.quote {
            _ if shell.here.is_some() => format!("${{{name}}}"),
            Quote::Single => format!("'\"${{{name}}}\"'"),
            Quote::Double => format!("${{{name}}}"),
            Quote::None => format!("\"${{{name}}}\""),
        };
    }
    shell.ends();
    if let Some(what) = shell.code {
        return Err(format!(
            "{what} would be code for another program there, such as `sh -c`, and somebody else \
             wrote it. Give it to that program as a variable, with `env`"
        ));
    }
    Ok(Script { text: out, env })
}

/// How something was asked for, in the words of whoever wrote it.
fn asked(one: &Expr) -> String {
    one.asks().into_iter().next().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::process::Command;

    struct Said(&'static str);

    impl Scope for Said {
        fn context(&self, name: &str) -> Option<Value> {
            let github = json!({ "title": self.0, "sha": "abc" });
            match name {
                "github" => Some(github),
                "env" => Some(json!({ "A": "a b" })),
                _ => None,
            }
        }
        fn status(&self, _: &str) -> Option<bool> {
            Some(true)
        }
        fn foreign(&self, path: &[String]) -> bool {
            path[0] == "github" && path.get(1).is_none_or(|name| name != "sha")
        }
    }

    const EVIL: [&str; 6] = [
        "$(touch owned)",
        "`touch owned`",
        "\"; touch owned; \"",
        "'; touch owned; '",
        "x\ntouch owned\nEOF\ntouch owned\n",
        "*",
    ];

    /// Runs a script with every sort of title, and gives back what it printed.
    fn runs(of: &str) {
        for title in EVIL {
            let folder = std::env::temp_dir().join(format!("nbk-fill-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).unwrap();
            let script = script(of, &Said(title), true).unwrap();
            let mut shell = Command::new("sh");
            shell.args(["-c", &script.text]).current_dir(&folder);
            let said = shell.envs(script.env).output().unwrap();
            let said = String::from_utf8(said.stdout).unwrap();
            let owned = folder.join("owned").exists();
            std::fs::remove_dir_all(&folder).unwrap();
            assert!(!owned, "{of}: {title}");
            assert_eq!(said.trim_end(), format!("<{title}>").trim_end(), "{of}");
        }
    }

    #[test]
    fn what_somebody_else_wrote_is_never_obeyed() {
        runs("printf '%s' \"<${{ github.title }}>\"");
        runs("printf '%s' '<${{ github.title }}>'");
        runs("printf '%s' '<'${{ github.title }}'>'");
        runs("# don't\nprintf '%s' \"<\"'${{ github.title }}'\">\"");
        runs("cat <<EOF\n<${{ github.title }}>\nEOF\n");
        runs("cat <<EOF | cat\n<${{ format('{0}', github.title) }}>\nEOF\nx='${{ github.sha }}'");
        // Everything at once has it inside as well.
        let all = script("echo ${{ toJSON(github) }}", &Said("$(x)"), true).unwrap();
        assert_eq!(all.text, "echo \"${NBK_TEXT_1}\"");
    }

    #[test]
    fn a_shell_that_cannot_take_it_from_a_variable_stops() {
        let of = "Write-Host '${{ github.title }} ${{ env.A }}'";
        assert!(
            script(of, &Said("$(x)"), false)
                .unwrap_err()
                .contains("github.title")
        );
        let fine = script(of, &Said("Fix the parser"), false).unwrap();
        assert_eq!(fine.text, "Write-Host 'Fix the parser a b'");
        let quoted = "cat <<'EOF'\n${{ github.title }}\nEOF\n";
        assert!(script(quoted, &Said("$(x)"), true).is_err());
        assert!(script(quoted, &Said("fine"), true).is_ok());
    }

    #[test]
    fn a_text_alone_keeps_what_it_is() {
        let scope = Said("x");
        assert_eq!(found("${{ 1 }}", &scope).unwrap().value, json!(1));
        assert_eq!(found("a${{ 1 }}", &scope).unwrap().value, json!("a1"));
        let braces = "${{ format('{0}}}', 'a') }}";
        assert_eq!(text(braces, &scope).unwrap(), "a}");
        assert!(text("a ${{ 1", &scope).is_err());
        let all = value(&json!({ "a": ["${{ github.sha }}"] }), &scope).unwrap();
        assert_eq!(all, json!({ "a": ["abc"] }));
    }

    #[test]
    fn a_condition_can_leave_out_its_braces() {
        let scope = Said("x");
        for (text, yes) in [
            ("github.sha == 'ABC'", true),
            ("${{ github.sha != 'abc' }}", false),
            ("always()", true),
            ("", false),
        ] {
            assert_eq!(
                holds(&condition(text).unwrap(), &scope).unwrap(),
                yes,
                "{text}"
            );
        }
        assert!(condition("${{ true }} && false").is_err());
    }
}
