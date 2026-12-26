//! Expressions: what stands between `${{` and `}}`.
//!
//! They are worked out the way GitHub does it, with its odd corners: texts are equal
//! whatever their capital letters, and something that is not there is null.
//!
//! Every value also knows whether a stranger could have written it, see
//! [`Scope::foreign`]. Such a value is never put in a script.

use serde_json::{Map, Value};

/// What an expression can ask for.
pub trait Scope {
    /// Everything below a name such as `github`, or `None` if there is no such name
    /// here.
    fn context(&self, name: &str) -> Option<Value>;
    /// How it went so far: `success`, `failure` or `cancelled`. `None` where that
    /// cannot be asked.
    fn status(&self, which: &str) -> Option<bool>;
    /// A hash of files, or `None` where there are no files.
    fn hash_files(&self, _patterns: &[String]) -> Option<Result<String, String>> {
        None
    }
    /// Whether somebody who has nothing to say here could have written what is at
    /// this path.
    fn foreign(&self, _path: &[String]) -> bool {
        false
    }
}

/// What an expression came to.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// The value.
    pub value: Value,
    /// Whether some of it is by somebody else.
    pub foreign: bool,
}

/// An expression that was read.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// A value that stands there.
    Is(Value),
    /// A name, such as `github`.
    Name(String),
    /// Something below something else. The way there is an expression as well.
    At(Box<Expr>, Box<Expr>),
    /// Everything below something: `.*`.
    All(Box<Expr>),
    /// `!`
    Not(Box<Expr>),
    /// Two sides and a sign between them.
    Two(&'static str, Box<Expr>, Box<Expr>),
    /// A function.
    Call(String, Vec<Expr>),
}

type Result<T, E = String> = std::result::Result<T, E>;

#[derive(Debug, Clone, PartialEq)]
enum Word {
    Is(Value),
    Name(String),
    Sign(&'static str),
}

const SIGNS: [&str; 18] = [
    "&&", "||", "==", "!=", "<=", ">=", "<", ">", "!", "(", ")", "[", "]", ".", ",", "*", "{", "}",
];
/// The signs with two sides, the weakest first.
const LEVELS: [&[&str]; 4] = [&["||"], &["&&"], &["==", "!="], &["<", "<=", ">", ">="]];
/// How deep an expression can go.
const DEEPEST: usize = 100;
/// How long a text can become, the same as at GitHub. A few functions inside of each
/// other could otherwise make one that no computer has room for.
pub const LONGEST: usize = 10 << 20;

/// An error if a text is longer than any may be.
pub(crate) fn fits(long: usize) -> Result<()> {
    match long > LONGEST {
        true => Err(format!("it comes to more than {} MB", LONGEST >> 20)),
        false => Ok(()),
    }
}

fn words(text: &str) -> Result<Vec<Word>> {
    let mut out = Vec::new();
    let mut rest = text;
    loop {
        rest = rest.trim_start();
        let Some(first) = rest.chars().next() else {
            return Ok(out);
        };
        if first == '\'' {
            let (mut said, mut at) = (String::new(), 1);
            loop {
                let end = rest[at..].find('\'').ok_or("a text in it has no end")?;
                said += &rest[at..at + end];
                at += end + 1;
                if !rest[at..].starts_with('\'') {
                    break;
                }
                said.push('\'');
                at += 1;
            }
            out.push(Word::Is(said.into()));
            rest = &rest[at..];
            continue;
        }
        if first == '"' {
            return Err("texts in it are written 'like this', and not \"like this\"".into());
        }
        let after_dot = out.last() == Some(&Word::Sign("."));
        let second = rest[first.len_utf8()..].chars().next();
        let number = first.is_ascii_digit()
            || "+-.".contains(first) && second.is_some_and(|c| c.is_ascii_digit());
        if number && !after_dot {
            let fine = |c: char| c.is_ascii_alphanumeric() || "+-.".contains(c);
            let end = rest.find(|c| !fine(c)).unwrap_or(rest.len());
            let said = number_of(&rest[..end]);
            if said.is_nan() {
                return Err(format!("{} is no number", &rest[..end]));
            }
            out.push(Word::Is(number_value(said)));
            rest = &rest[end..];
            continue;
        }
        let letter = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
        if first.is_ascii_alphabetic() || first == '_' {
            let end = rest.find(|c| !letter(c)).unwrap_or(rest.len());
            let name = &rest[..end];
            out.push(match name {
                "true" if !after_dot => Word::Is(true.into()),
                "false" if !after_dot => Word::Is(false.into()),
                "null" if !after_dot => Word::Is(Value::Null),
                _ => Word::Name(name.into()),
            });
            rest = &rest[end..];
            continue;
        }
        let sign = SIGNS.iter().find(|sign| rest.starts_with(**sign));
        let sign = sign.ok_or_else(|| format!("{first} means nothing in it"))?;
        out.push(Word::Sign(sign));
        rest = &rest[sign.len()..];
    }
}

struct Reader {
    words: Vec<Word>,
    at: usize,
    deep: usize,
}

impl Reader {
    fn is(&mut self, sign: &str) -> bool {
        let here = matches!(self.words.get(self.at), Some(Word::Sign(found)) if *found == sign);
        self.at += usize::from(here);
        here
    }

    fn need(&mut self, sign: &str) -> Result<()> {
        match self.is(sign) {
            true => Ok(()),
            false => Err(format!("a {sign} is missing in it")),
        }
    }

    fn level(&mut self, level: usize) -> Result<Expr> {
        let Some(signs) = LEVELS.get(level) else {
            return self.one();
        };
        let mut left = self.level(level + 1)?;
        while let Some(sign) = signs.iter().find(|sign| self.is(sign)) {
            let right = self.level(level + 1)?;
            left = Expr::Two(sign, left.into(), right.into());
        }
        Ok(left)
    }

    fn whole(&mut self) -> Result<Expr> {
        self.deep += 1;
        if self.deep > DEEPEST {
            return Err("it goes too deep".into());
        }
        let read = self.level(0);
        self.deep -= 1;
        read
    }

    fn one(&mut self) -> Result<Expr> {
        if self.is("!") {
            self.deep += 1;
            if self.deep > DEEPEST {
                return Err("it goes too deep".into());
            }
            let read = self.one();
            self.deep -= 1;
            return Ok(Expr::Not(read?.into()));
        }
        let mut it = if self.is("(") {
            let inside = self.whole()?;
            self.need(")")?;
            inside
        } else {
            let word = self.words.get(self.at).cloned();
            self.at += 1;
            match word {
                Some(Word::Is(value)) => Expr::Is(value),
                Some(Word::Name(name)) if self.is("(") => self.call(name)?,
                Some(Word::Name(name)) => Expr::Name(name),
                Some(Word::Sign(sign)) => return Err(format!("{sign} is out of place in it")),
                None => return Err("something is missing at its end".into()),
            }
        };
        loop {
            if self.is(".") {
                let word = self.words.get(self.at).cloned();
                self.at += 1;
                it = match word {
                    Some(Word::Sign("*")) => Expr::All(it.into()),
                    Some(Word::Name(name)) => Expr::At(it.into(), Expr::Is(name.into()).into()),
                    _ => return Err("there is no name after a dot in it".into()),
                };
            } else if self.is("[") {
                if self.is("*") {
                    it = Expr::All(it.into());
                } else {
                    let place = self.whole()?;
                    it = Expr::At(it.into(), place.into());
                }
                self.need("]")?;
            } else {
                return Ok(it);
            }
        }
    }

    fn call(&mut self, name: String) -> Result<Expr> {
        let mut all = Vec::new();
        if !self.is(")") {
            loop {
                all.push(self.whole()?);
                if self.is(")") {
                    break;
                }
                self.need(",")?;
            }
        }
        let name = name.to_lowercase();
        let (least, most) = match name.as_str() {
            "contains" | "startswith" | "endswith" => (2, 2),
            "format" => (1, 255),
            "join" => (1, 2),
            "tojson" | "fromjson" => (1, 1),
            "hashfiles" => (1, 255),
            "success" | "failure" | "always" | "cancelled" => (0, 0),
            "case" => (3, 255),
            _ => return Err(format!("{name}() is no function that is known here")),
        };
        if !(least..=most).contains(&all.len()) {
            return Err(format!("{name}() is given {} values", all.len()));
        }
        Ok(Expr::Call(name, all))
    }
}

/// Reads an expression, without the braces around it.
pub fn read(text: &str) -> Result<Expr> {
    let of = |why: String| format!("`{}` cannot be read: {why}", text.trim());
    let words = words(text).map_err(of)?;
    let mut reader = Reader {
        words,
        at: 0,
        deep: 0,
    };
    let it = reader.whole().map_err(of)?;
    match reader.at == reader.words.len() {
        true => Ok(it),
        false => Err(of("there is something left after its end".into())),
    }
}

fn number_of(text: &str) -> f64 {
    let text = text.trim();
    if text.is_empty() {
        return 0.0;
    }
    let whole = |digits: &str, base| i64::from_str_radix(digits, base).map(|n| n as f64);
    if let Some(digits) = text.strip_prefix("0x") {
        return whole(digits, 16).unwrap_or(f64::NAN);
    }
    if let Some(digits) = text.strip_prefix("0o") {
        return whole(digits, 8).unwrap_or(f64::NAN);
    }
    let fine = |c: char| c.is_ascii_digit() || "+-.eE".contains(c);
    match text.chars().all(fine) {
        true => text.parse().unwrap_or(f64::NAN),
        false => f64::NAN,
    }
}

/// The largest number of which every smaller whole one can be written exactly.
const EXACT: f64 = 9_007_199_254_740_992.0;

fn number_value(number: f64) -> Value {
    match number.fract() == 0.0 && number.abs() < EXACT {
        true => (number as i64).into(),
        false => serde_json::Number::from_f64(number).map_or(Value::Null, Value::Number),
    }
}

fn number(value: &Value) -> f64 {
    match value {
        Value::Null => 0.0,
        Value::Bool(yes) => f64::from(u8::from(*yes)),
        Value::Number(number) => number.as_f64().unwrap_or(f64::NAN),
        Value::String(text) => number_of(text),
        Value::Array(_) | Value::Object(_) => f64::NAN,
    }
}

/// Whether something counts as yes.
pub fn is_yes(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(yes) => *yes,
        Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// A value inside of a text.
pub fn shown(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Bool(yes) => yes.to_string(),
        Value::Number(number) => match number.as_f64() {
            Some(whole) if whole.fract() == 0.0 && whole.abs() < EXACT => {
                (whole as i64).to_string()
            }
            Some(other) => other.to_string(),
            None => number.to_string(),
        },
        Value::String(text) => text.clone(),
        Value::Array(_) => "Array".into(),
        Value::Object(_) => "Object".into(),
    }
}

fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::String(a), Value::String(b)) => a.to_lowercase() == b.to_lowercase(),
        (Value::Null, Value::Null) => true,
        // Two of them are never the same one here.
        (Value::Array(_) | Value::Object(_), _) | (_, Value::Array(_) | Value::Object(_)) => false,
        _ => number(a) == number(b),
    }
}

fn compared(sign: &str, a: &Value, b: &Value) -> bool {
    let order = match (a, b) {
        (Value::String(a), Value::String(b)) => Some(a.to_uppercase().cmp(&b.to_uppercase())),
        _ => number(a).partial_cmp(&number(b)),
    };
    match sign {
        "<" => order.is_some_and(std::cmp::Ordering::is_lt),
        "<=" => order.is_some_and(std::cmp::Ordering::is_le),
        ">" => order.is_some_and(std::cmp::Ordering::is_gt),
        _ => order.is_some_and(std::cmp::Ordering::is_ge),
    }
}

/// What is below a name, whatever its capital letters.
pub fn below<'a>(all: &'a Map<String, Value>, name: &str) -> Option<&'a Value> {
    let found = all.get(name);
    found.or_else(|| {
        let mut all = all.iter();
        all.find(|(known, _)| known.eq_ignore_ascii_case(name))
            .map(|(_, value)| value)
    })
}

/// What an expression came to on the way. A list of everything below something is
/// not an ordinary list: a name after it is looked for in each of its values.
struct Now {
    value: Value,
    foreign: bool,
    each: bool,
    /// Where it is, for as long as it is only a path.
    path: Option<Vec<String>>,
}

impl Now {
    fn is(value: impl Into<Value>, foreign: bool) -> Self {
        Self {
            value: value.into(),
            foreign,
            each: false,
            path: None,
        }
    }
}

fn step(value: &Value, place: &Value) -> Option<Value> {
    match value {
        Value::Object(all) => match place {
            Value::Array(_) | Value::Object(_) => None,
            place => below(all, &shown(place)).cloned(),
        },
        Value::Array(all) => {
            let at = number(place);
            let fits = at >= 0.0 && at < all.len() as f64;
            fits.then(|| all[at as usize].clone())
        }
        _ => None,
    }
}

impl Expr {
    /// Works it out.
    pub fn find(&self, scope: &dyn Scope) -> Result<Found> {
        let Now { value, foreign, .. } = self.now(scope)?;
        Ok(Found { value, foreign })
    }

    fn now(&self, scope: &dyn Scope) -> Result<Now> {
        Ok(match self {
            Self::Is(value) => Now::is(value.clone(), false),
            Self::Name(name) => {
                let name = name.to_lowercase();
                let value = scope.context(&name);
                let value = value.ok_or_else(|| format!("{name} is not known at this place"))?;
                let path = vec![name];
                Now {
                    foreign: scope.foreign(&path),
                    path: Some(path),
                    value,
                    each: false,
                }
            }
            Self::At(of, place) => {
                let (of, place) = (of.now(scope)?, place.find(scope)?);
                let value = match (&of.value, of.each) {
                    (Value::Array(all), true) => all
                        .iter()
                        .filter_map(|one| step(one, &place.value))
                        .collect(),
                    (value, _) => step(value, &place.value).unwrap_or(Value::Null),
                };
                let path = of.path.map(|mut path| {
                    path.push(shown(&place.value).to_lowercase());
                    path
                });
                Now {
                    foreign: match &path {
                        Some(path) => scope.foreign(path),
                        None => of.foreign,
                    } || place.foreign,
                    path,
                    value,
                    each: of.each,
                }
            }
            Self::All(of) => {
                let of = of.now(scope)?;
                let inside = |value: &Value| -> Vec<Value> {
                    match value {
                        Value::Array(all) => all.clone(),
                        Value::Object(all) => all.values().cloned().collect(),
                        _ => vec![],
                    }
                };
                let value = match (&of.value, of.each) {
                    (Value::Array(all), true) => all.iter().flat_map(inside).collect(),
                    (value, _) => inside(value).into(),
                };
                let path = of.path.map(|mut path| {
                    path.push("*".into());
                    path
                });
                Now {
                    foreign: match &path {
                        Some(path) => scope.foreign(path),
                        None => of.foreign,
                    },
                    path,
                    value,
                    each: true,
                }
            }
            Self::Not(of) => {
                let of = of.find(scope)?;
                Now::is(!is_yes(&of.value), false)
            }
            Self::Two(sign, a, b) => {
                let a = a.find(scope)?;
                match (*sign, is_yes(&a.value)) {
                    ("&&", false) | ("||", true) => return Ok(Now::is(a.value, a.foreign)),
                    ("&&", true) | ("||", false) => {
                        let b = b.find(scope)?;
                        return Ok(Now::is(b.value, b.foreign));
                    }
                    _ => {}
                }
                let b = b.find(scope)?;
                Now::is(
                    match *sign {
                        "==" => same(&a.value, &b.value),
                        "!=" => !same(&a.value, &b.value),
                        sign => compared(sign, &a.value, &b.value),
                    },
                    false,
                )
            }
            Self::Call(name, given) => return call(name, given, scope),
        })
    }

    /// Everything in it that asks for something: names with the way after them, and
    /// functions with a `(`.
    pub fn asks(&self) -> Vec<String> {
        let mut out = Vec::new();
        self.collect(&mut out);
        out
    }

    fn path(&self) -> Option<String> {
        match self {
            Self::Name(name) => Some(name.to_lowercase()),
            Self::At(of, place) => match &**place {
                Self::Is(place) => Some(format!("{}.{}", of.path()?, shown(place))),
                _ => Some(format!("{}.*", of.path()?)),
            },
            Self::All(of) => Some(format!("{}.*", of.path()?)),
            _ => None,
        }
    }

    fn collect(&self, out: &mut Vec<String>) {
        out.extend(self.path());
        match self {
            Self::Is(_) | Self::Name(_) => {}
            Self::At(of, place) => {
                if self.path().is_none() {
                    of.collect(out);
                }
                place.collect(out);
            }
            Self::All(of) | Self::Not(of) => {
                if self.path().is_none() {
                    of.collect(out);
                }
            }
            Self::Two(_, a, b) => {
                a.collect(out);
                b.collect(out);
            }
            Self::Call(name, given) => {
                out.push(format!("{name}("));
                given.iter().for_each(|one| one.collect(out));
            }
        }
    }
}

fn call(name: &str, given: &[Expr], scope: &dyn Scope) -> Result<Now> {
    if matches!(name, "success" | "failure" | "always" | "cancelled") {
        if name == "always" {
            return Ok(Now::is(true, false));
        }
        let status = scope.status(name);
        let status = status.ok_or_else(|| format!("{name}() is not known at this place"))?;
        return Ok(Now::is(status, false));
    }
    if name == "case" {
        // Only what counts is worked out.
        let mut rest = given;
        while let [when, then, more @ ..] = rest {
            if is_yes(&when.find(scope)?.value) {
                let then = then.find(scope)?;
                return Ok(Now::is(then.value, then.foreign));
            }
            rest = more;
        }
        let [last] = rest else {
            return Err("case() needs a last value for when nothing else fits".into());
        };
        let last = last.find(scope)?;
        return Ok(Now::is(last.value, last.foreign));
    }
    let found: Result<Vec<_>> = given.iter().map(|one| one.find(scope)).collect();
    let found = found?;
    let foreign = found.iter().any(|one| one.foreign);
    let all: Vec<&Value> = found.iter().map(|one| &one.value).collect();
    let low = |value: &Value| shown(value).to_lowercase();
    let value: Value = match name {
        "contains" => {
            let yes = match all[0] {
                Value::Array(inside) => inside.iter().any(|one| same(one, all[1])),
                Value::Object(_) => false,
                one => low(one).contains(&low(all[1])),
            };
            return Ok(Now::is(yes, false));
        }
        "startswith" => return Ok(Now::is(low(all[0]).starts_with(&low(all[1])), false)),
        "endswith" => return Ok(Now::is(low(all[0]).ends_with(&low(all[1])), false)),
        "format" => format(&shown(all[0]), &all[1..])?.into(),
        "join" => {
            let between = all.get(1).map_or(",".into(), |one| shown(one));
            match all[0] {
                Value::Array(all) => {
                    let mut out = String::new();
                    for (at, one) in all.iter().enumerate() {
                        if at > 0 {
                            out += &between;
                        }
                        out += &shown(one);
                        fits(out.len())?;
                    }
                    out.into()
                }
                one => shown(one).into(),
            }
        }
        "tojson" => {
            let text = serde_json::to_string_pretty(all[0]);
            let text = text.map_err(|e| e.to_string())?;
            fits(text.len())?;
            text.into()
        }
        "fromjson" => {
            let text = shown(all[0]);
            let read = serde_json::from_str(&text);
            read.map_err(|e| format!("fromJSON() was given something that is no JSON: {e}"))?
        }
        _ => {
            let patterns: Vec<String> = all.into_iter().map(shown).collect();
            let hash = scope.hash_files(&patterns);
            hash.ok_or("hashFiles() only works in the steps of a job")??
                .into()
        }
    };
    Ok(Now::is(value, foreign))
}

fn format(text: &str, given: &[&Value]) -> Result<String> {
    let mut out = String::new();
    let mut signs = text.chars().peekable();
    while let Some(sign) = signs.next() {
        match sign {
            '{' if signs.next_if_eq(&'{').is_some() => out.push('{'),
            '}' if signs.next_if_eq(&'}').is_some() => out.push('}'),
            '{' => {
                let mut which = String::new();
                for sign in signs.by_ref() {
                    if sign == '}' {
                        break;
                    }
                    which.push(sign);
                }
                let one = which.parse::<usize>().ok().and_then(|at| given.get(at));
                let one = one.ok_or_else(|| format!("format() has no value for {{{which}}}"))?;
                out += &shown(one);
                fits(out.len())?;
            }
            '}' => return Err("format() has a } that nothing begins".into()),
            sign => out.push(sign),
        }
    }
    Ok(out)
}
