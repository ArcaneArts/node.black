//! Computers. `docs/COMPUTERS.md` says how all of it works.
//!
//! A computer is a node, and a program on it dials in. This driver only keeps
//! what the program says about the computer, and the tags people gave it. Letting
//! it in, using it and running jobs on it is done around the tree, by `nbk-dial`
//! and `nbk-jobs`, and what the computer allows is decided on the computer, by
//! `nbk-worker`.

use nbk_driver::*;

/// The kind.
pub const COMPUTER: &str = "computer";
/// The one record in it.
const ABOUT: &str = "about";
/// Its ID.
const IT: &str = "it";
/// The runner that hears from the program.
const NEWS: &str = "news";
/// How many tags a computer can have.
const TAGS: usize = 30;

/// Adds the `computer` kind.
pub struct Computers;

/// What the program says about the computer. All of it is replaced each time.
fn facts() -> Vec<FieldDef> {
    let text = |id: &str, name: &str| FieldDef::new(id, name, Holds::Text);
    let number = |id: &str, name: &str| FieldDef::new(id, name, Holds::Number);
    vec![
        text("system", "System"),
        text("version", "Version"),
        text("processor", "Processor"),
        text("host", "Name in its network"),
        text("containers", "Runs containers with"),
        text("program", "Program"),
        number("cores", "Cores"),
        number("memory", "Memory"),
        FieldDef::new("contained", "In a container", Holds::Bool),
        FieldDef::new("own", "Tags of its own", Holds::Many(Box::new(Holds::Text))),
        FieldDef::new("gives", "What it allows", Holds::Any),
    ]
}

fn tags() -> FieldDef {
    FieldDef::new("tags", "Tags", Holds::Many(Box::new(Holds::Text)))
}

/// A tag the way it is compared, or why it cannot be one.
fn tag(text: &str) -> Result<String> {
    let text = text.trim().to_lowercase();
    let fine = |c: char| c.is_alphanumeric() || "-_.:".contains(c);
    if text.is_empty() || text.chars().count() > 50 || !text.chars().all(fine) {
        let why = "are words of letters, digits, and - _ . : between them";
        return Err(Error::bad_input("tags", why));
    }
    Ok(text)
}

fn about(fields: Fields) -> Record {
    Record {
        fields,
        ..Record::new(ABOUT, IT)
    }
}

impl Computers {
    fn set_tags(call: &Call) -> Result<Outcome> {
        let given = call.input.get("tags").and_then(Value::as_array);
        let given = given.into_iter().flatten().filter_map(Value::as_str);
        let mut all = given.map(tag).collect::<Result<Vec<_>>>()?;
        all.sort();
        all.dedup();
        if all.len() > TAGS {
            let why = format!("are too many. {TAGS} is the most");
            return Err(Error::bad_input("tags", why));
        }
        let mut fields = Fields::new();
        fields.insert("tags".into(), all.clone().into());
        let mut said = Fields::new();
        said.insert("tags".into(), all.join(", ").into());
        let line = match all.is_empty() {
            true => Activity::new("untagged", said),
            false => Activity::new("tagged", said),
        };
        let mut out = Outcome::default().patch(about(fields));
        out.activity.push(line);
        Ok(out)
    }

    async fn news(cx: &Cx, news: Value) -> Result<Outcome> {
        // Whoever wakes this runner without news has nothing to say.
        let Ok(news) = serde_json::from_value::<DialNews>(news) else {
            return Ok(Outcome::default());
        };
        let before = cx
            .find(ABOUT, IT)
            .await?
            .unwrap_or_else(|| about(Fields::new()));
        Ok(match news {
            DialNews::Joined { by, key, at } => {
                let mut fields = Fields::new();
                fields.insert("joined_by".into(), by.into());
                fields.insert("joined".into(), at.into());
                fields.insert("key".into(), key.into());
                let said = about(fields);
                Outcome::default().say("joined", &said).patch(said)
            }
            DialNews::CutOff => {
                let gone = ["joined_by", "joined", "key"];
                let fields = gone.map(|field| (field.to_owned(), Value::Null));
                let said = about(Fields::new());
                Outcome::default()
                    .say("cut_off", &said)
                    .patch(about(fields.into_iter().collect()))
            }
            DialNews::About { it } => {
                let mut fields = Fields::new();
                for def in facts() {
                    let new = it.get(&def.id).filter(|new| !new.is_null());
                    // Something of the wrong sort is left out. The program may be
                    // newer than this, or not ours at all.
                    let one = Fields::from_iter(new.map(|new| (def.id.clone(), new.clone())));
                    let new = match check_fields(std::slice::from_ref(&def), &one) {
                        Ok(()) => new.cloned().unwrap_or_default(),
                        Err(_) => Value::Null,
                    };
                    if before.fields.get(&def.id).unwrap_or(&Value::Null) != &new {
                        fields.insert(def.id, new);
                    }
                }
                if fields.is_empty() {
                    return Ok(Outcome::default());
                }
                Outcome::default().patch(about(fields))
            }
        })
    }
}

#[async_trait]
impl Driver for Computers {
    fn manifest(&self) -> Manifest {
        let mut fields = facts();
        fields.extend([
            tags(),
            FieldDef::new("joined", "Joined", Holds::Time),
            FieldDef::new("joined_by", "Added by", Holds::User),
            FieldDef::new("key", "Key", Holds::Text),
        ]);
        let shared = [
            "system",
            "tags",
            "own",
            "version",
            "processor",
            "cores",
            "memory",
        ];
        Manifest {
            id: COMPUTER.into(),
            version: "0.1.0".into(),
            contract: CONTRACT,
            kinds: vec![Kind {
                records: vec![RecordDef::new(ABOUT, fields)],
                actions: vec![
                    ActionDef::new("set_tags", "Set tags").input(vec![tags().required()]),
                ],
                activity: vec![
                    ActivityDef::new(
                        "joined",
                        "let the computer in, with a code from {joined_by}",
                    ),
                    ActivityDef::new("cut_off", "cut the computer off"),
                    ActivityDef::new("tagged", "set its tags to {tags}"),
                    ActivityDef::new("untagged", "took all of its tags away"),
                ],
                runners: vec![RunnerDef::new(NEWS, When::Asked)],
                provides: vec![Provides {
                    shape: "machines".into(),
                    record: ABOUT.into(),
                    fields: shared.map(|f| (f.into(), f.into())).into(),
                }],
                dials: Some(DialDef { news: NEWS.into() }),
                ..Kind::records(COMPUTER, "Computer")
            }],
        }
    }

    async fn create(&self, _cx: &Cx, _input: Fields) -> Result<Outcome> {
        let mut fields = Fields::new();
        fields.insert("tags".into(), json!([]));
        Ok(Outcome::default().put(about(fields)))
    }

    async fn act(&self, _cx: &Cx, call: &Call) -> Result<Outcome> {
        match call.action.as_str() {
            "set_tags" => Self::set_tags(call),
            other => Err(Error::unsupported(format!("action {other}"))),
        }
    }

    async fn run(&self, cx: &Cx, runner: &str, memo: Value) -> Result<Outcome> {
        match runner {
            NEWS => Self::news(cx, memo).await,
            other => Err(Error::unsupported(format!("runner {other}"))),
        }
    }

    /// Whoever looks for `arm64` or `gpu` finds the computers that have it.
    async fn scrape(&self, cx: &Cx, item: &Item) -> Result<Vec<Piece>> {
        let Item::Record(it) = item else {
            return Ok(vec![]);
        };
        let list = |field: &str| {
            let all = it.fields.get(field).and_then(Value::as_array);
            let all = all.into_iter().flatten().filter_map(Value::as_str);
            all.map(str::to_owned).collect::<Vec<_>>()
        };
        let mut words = vec![
            it.text("version").to_owned(),
            it.text("system").to_owned(),
            it.text("processor").to_owned(),
            it.text("host").to_owned(),
        ];
        words.extend(list("tags"));
        words.extend(list("own"));
        words.retain(|word| !word.is_empty());
        Ok(vec![Piece {
            title: cx.node.name.clone(),
            text: words.join("\n"),
            ..Piece::default()
        }])
    }
}
