//! A question to the text index, before it is written the way SQLite wants it.

/// What has to hold.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Expr {
    /// Exactly this word.
    Word(String),
    /// A word that starts with this. SQLite would have to put together a list of
    /// everything with such a word first. So `Look::lower` puts it another way.
    Start(String),
    /// A title whose first word is this. With `true` the word may go on.
    First(String, bool),
    /// These words after one another. With `true` the last may go on.
    Phrase(Vec<String>, bool),
    Any(Vec<Expr>),
    All(Vec<Expr>),
}

impl Expr {
    /// The question for SQLite. `None` if nothing can hold it, or if everything
    /// does.
    pub fn sql(&self) -> Option<String> {
        let mut out = String::new();
        self.write(&mut out).then_some(out)
    }

    fn write(&self, out: &mut String) -> bool {
        // Words have only letters and digits, and what `tags` makes has no
        // quotation marks either.
        let quote = |word: &str, out: &mut String| {
            out.push('"');
            out.extend(word.chars().filter(|c| *c != '"'));
            out.push('"');
        };
        match self {
            Self::Word(word) => quote(word, out),
            Self::Start(word) => {
                quote(word, out);
                out.push('*');
            }
            Self::First(word, open) => {
                out.push_str("title : ^ ");
                quote(word, out);
                if *open {
                    out.push('*');
                }
            }
            Self::Phrase(words, open) => {
                if words.is_empty() {
                    return false;
                }
                quote(&words.join(" "), out);
                if *open {
                    out.push('*');
                }
            }
            Self::Any(all) => {
                let parts: Vec<_> = all.iter().filter_map(Self::sql).collect();
                return join(&parts, " OR ", out);
            }
            Self::All(all) => {
                let parts: Vec<_> = all.iter().filter_map(Self::sql).collect();
                return parts.len() == all.len() && join(&parts, " AND ", out);
            }
        }
        true
    }

    /// Whether it holds for something with these words, by column. A slower way
    /// to say what SQLite says, to compare the two.
    #[cfg(test)]
    pub fn holds(&self, columns: &[Vec<String>]) -> bool {
        let any = |test: &dyn Fn(&String) -> bool| columns.iter().flatten().any(test);
        match self {
            Self::Word(word) => any(&|it| it == word),
            Self::Start(word) => any(&|it| it.starts_with(word.as_str())),
            Self::First(word, open) => columns[0]
                .first()
                .is_some_and(|first| first == word || (*open && first.starts_with(word.as_str()))),
            Self::Phrase(words, open) => columns.iter().any(|column| {
                column.windows(words.len().max(1)).any(|part| {
                    let last = words.len() - 1;
                    part.iter().zip(words).enumerate().all(|(at, (it, word))| {
                        it == word || (*open && at == last && it.starts_with(word.as_str()))
                    })
                })
            }),
            Self::Any(all) => all.iter().any(|one| one.holds(columns)),
            Self::All(all) => !all.is_empty() && all.iter().all(|one| one.holds(columns)),
        }
    }
}

fn join(parts: &[String], with: &str, out: &mut String) -> bool {
    match parts {
        [] => false,
        [one] => {
            out.push_str(one);
            true
        }
        _ => {
            out.push('(');
            out.push_str(&parts.join(with));
            out.push(')');
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_written_as_sqlite_wants_it() {
        let word = |w: &str| Expr::Word(w.into());
        let all = Expr::All(vec![
            Expr::Start("har".into()),
            Expr::Any(vec![
                word("a"),
                Expr::Phrase(vec!["b".into(), "c".into()], true),
            ]),
        ]);
        assert_eq!(all.sql().unwrap(), r#"("har"* AND ("a" OR "b c"*))"#);
        assert_eq!(Expr::All(vec![word("a"), Expr::Any(vec![])]).sql(), None);
        assert_eq!(
            Expr::Any(vec![word("a"), Expr::Any(vec![])]).sql().unwrap(),
            r#""a""#
        );
        assert_eq!(Expr::All(vec![]).sql(), None);
    }
}
