//! Forms in the test kit: putting one together, filling it in, and what somebody
//! who only has a link can do.

use nbk_driver::*;
use nbk_driver_test::{Rig, Sample, problems};
use nbk_form::Forms;
use std::sync::Arc;

const HOUR: i64 = 60 * 60 * 1000;

struct Form {
    rig: Rig,
}

impl Form {
    async fn new() -> Self {
        let rig = Rig::create(Arc::new(Forms), "form", json!({ "intro": "Hello" }));
        Self {
            rig: rig.await.unwrap(),
        }
    }

    async fn ask(&self, label: &str, of: &str, more: Value) -> String {
        let mut input = json!({ "label": label, "type": of });
        for (key, value) in more.as_object().into_iter().flatten() {
            input[key] = value.clone();
        }
        let made = self
            .rig
            .act(Level::Write, "add_question", None, input)
            .await;
        made.unwrap()["id"].as_str().unwrap().to_owned()
    }

    async fn fill(&self, who: &str, values: Value) -> Result<Value> {
        let input = json!({ "values": values });
        self.rig
            .act_as(who, Level::Read, "fill_in", None, input)
            .await
    }

    /// As somebody who has a link and nothing else.
    async fn link(&self, action: &str, input: Value) -> Result<Value> {
        self.rig.act_by_link(action, input).await
    }

    async fn read(&self, path: &str) -> String {
        let cx = self.rig.cx("sam", Level::Read);
        let body = Forms.read(&cx, path).await.unwrap();
        let mut out = String::new();
        let mut from = body.from;
        tokio::io::AsyncReadExt::read_to_string(&mut from, &mut out)
            .await
            .unwrap();
        out
    }

    fn labels(&self) -> Vec<String> {
        let mut all = self.rig.records("question");
        all.sort_by(|a, b| a.text("pos").cmp(b.text("pos")));
        all.iter().map(|one| one.text("label").to_owned()).collect()
    }
}

fn why(got: Result<Value>) -> String {
    match got {
        Err(Error::BadInput { field, why }) => format!("{field}: {why}"),
        other => panic!("{other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn keeps_the_contract() {
    let sample = || Sample {
        kind: "form",
        create: json!({ "intro": "Who comes?" }),
        steps: vec![
            (
                "add_question",
                json!({ "label": "Name", "type": "text", "must": true }),
            ),
            (
                "add_question",
                json!({ "label": "Zz", "type": "one_of", "options": ["A", "B"] }),
            ),
            ("change_question", json!({ "help": "As on your papers" })),
            ("move_question", json!({ "before": "Name" })),
            ("change_form", json!({ "thanks": "See you" })),
            ("show_form", json!({})),
            ("fill_in", json!({ "values": { "Name": "Rosa Blum" } })),
            ("my_answer", json!({})),
            ("tell_me", json!({ "on": true })),
            ("remove_answer", Value::Null),
            ("fill_in", json!({ "values": { "Name": "Ada" } })),
            ("remove_question", Value::Null),
        ],
    };
    let found = problems(Arc::new(Forms), vec![sample()]).await;
    assert_eq!(found, Vec::<String>::new());
    let found = nbk_tree_test::problems(Arc::new(Forms), vec![sample()]).await;
    assert_eq!(found, Vec::<String>::new());
}

#[tokio::test]
async fn questions_have_an_order_and_can_depend_on_earlier_ones() {
    let form = Form::new().await;
    let coming = form.ask("Coming", "yes_no", json!({ "must": true })).await;
    let depends = json!({ "question": coming, "is": "is", "value": true });
    let food = form
        .ask(
            "Food",
            "one_of",
            json!({ "options": ["Fish", "Soup"], "show": depends, "must": true }),
        )
        .await;
    form.ask("Name", "text", json!({ "before": "Coming" }))
        .await;
    assert_eq!(form.labels(), ["Name", "Coming", "Food"]);
    // Nobody could answer it if it came first.
    let first = json!({ "before": "Name" });
    let moved = form
        .rig
        .act(Level::Write, "move_question", Some(&food), first)
        .await;
    // Read as a sentence, with the name of the field in front.
    let said = "question: “Food” depends on “Coming”, so it has to come after it";
    assert_eq!(why(moved), said);
    for (label, of, more, wrong) in [
        (
            "X",
            "text",
            json!({ "show": { "question": "nope", "is": "filled" } }),
            "not there",
        ),
        (
            "X",
            "text",
            json!({ "show": { "question": coming, "is": "has", "value": 1 } }),
            "cannot look",
        ),
        ("X", "one_of", json!({}), "at least one choice"),
        ("  ", "text", json!({}), "has to ask something"),
    ] {
        let mut input = json!({ "label": label, "type": of });
        for (key, value) in more.as_object().unwrap() {
            input[key] = value.clone();
        }
        let got = form
            .rig
            .act(Level::Write, "add_question", None, input)
            .await;
        assert!(why(got).contains(wrong), "{wrong}");
    }

    // Asked and needed only if they come. What is not asked is not kept.
    let sent = form.fill("sam", json!({ coming.clone(): true })).await;
    assert_eq!(why(sent), "Food: needs an answer");
    form.fill("sam", json!({ "Coming": false, "Food": "Fish" }))
        .await
        .unwrap();
    let kept = form.rig.records("answer").remove(0);
    assert_eq!(kept.fields["values"], json!({ coming.clone(): false }));
    let asked = kept.fields["asked"].as_array().unwrap();
    assert_eq!(asked.len(), 2, "{asked:?}");

    // Without the question it looks at, it is always asked.
    form.rig
        .act(Level::Write, "remove_question", Some(&coming), json!({}))
        .await
        .unwrap();
    let left = form.rig.records("question");
    assert!(
        left.iter().all(|one| !one.fields.contains_key("show")),
        "{left:?}"
    );
    // The answer still says what was asked then.
    assert!(form.read("answers.csv").await.contains("Coming"));
}

#[tokio::test]
async fn every_type_takes_what_fits_and_nothing_else() {
    let form = Form::new().await;
    form.rig.keep_blob("b1", b"hello");
    let options = json!({ "options": ["Red", "Blue"] });
    let fits = [
        (
            "text",
            json!({}),
            json!("one\ntwo"),
            json!("one two"),
            json!(7),
        ),
        (
            "long_text",
            json!({}),
            json!("one\r\ntwo"),
            json!("one\ntwo"),
            json!("x".repeat(20_001)),
        ),
        ("number", json!({}), json!(2.5), json!(2.5), json!("two")),
        (
            "date",
            json!({}),
            json!("2026-12-24"),
            json!("2026-12-24"),
            json!("2026-02-30"),
        ),
        (
            "time",
            json!({}),
            json!(1_798_128_000_000_i64),
            json!(1_798_128_000_000_i64),
            json!("noon"),
        ),
        (
            "yes_no",
            json!({}),
            json!(false),
            json!(false),
            json!("maybe"),
        ),
    ];
    for (of, more, good, kept, bad) in fits {
        let id = form.ask(of, of, more).await;
        let got = form.fill("sam", json!({ id.clone(): bad })).await;
        assert!(why(got).starts_with(of), "{of}");
        form.fill("sam", json!({ id.clone(): good })).await.unwrap();
        let last = form
            .rig
            .records("answer")
            .into_iter()
            .max_by_key(|one| one.number("at"))
            .unwrap();
        assert_eq!(last.fields["values"][&id], kept, "{of}");
    }
    let several = form.ask("Colors", "several_of", options).await;
    let got = form
        .fill("sam", json!({ several.clone(): ["Red", "Green"] }))
        .await;
    assert!(why(got).contains("not one of the choices"));
    form.fill("sam", json!({ several.clone(): ["Blue", "Red", "Red"] }))
        .await
        .unwrap();
    assert!(form.read("answers.csv").await.contains("\"Red, Blue\""));
    let unknown = form.fill("sam", json!({ "Nope": 1 })).await;
    assert!(why(unknown).contains("is not asked here"));
    assert!(why(form.fill("sam", json!({ several: [] })).await).contains("no answer"));
}

#[tokio::test]
async fn files_are_in_the_answer_they_came_with() {
    let form = Form::new().await;
    form.rig.keep_blob("b1", b"hello");
    form.rig.keep_blob("b2", b"there");
    let papers = form.ask("Papers", "files", json!({ "must": true })).await;
    let values = json!({ papers: [{ "blob": "b1", "name": "../../a.txt" }, { "blob": "b2", "name": "a.txt" }] });
    // Not a file whose hash somebody only knows.
    let got = form
        .link("fill_in", json!({ "values": values, "files": ["b1"] }))
        .await;
    assert!(why(got).contains("was not sent along"));
    let extra =
        json!({ "values": { "Papers": [{ "blob": "b1", "name": "a" }] }, "files": ["b1", "b2"] });
    assert!(why(form.link("fill_in", extra).await).contains("in no answer"));
    form.link(
        "fill_in",
        json!({ "values": values, "files": ["b1", "b2"] }),
    )
    .await
    .unwrap();
    let cx = form.rig.cx("sam", Level::Read);
    let answers = Forms.list(&cx, "", None, 10).await.unwrap();
    assert_eq!(answers.len(), 1);
    let inside = Forms.list(&cx, &answers[0].path, None, 10).await.unwrap();
    let names: Vec<_> = inside
        .iter()
        .map(|one| one.path.rsplit('/').next().unwrap())
        .collect();
    assert_eq!(names, ["a.txt", "2 a.txt"]);
}

#[tokio::test]
async fn somebody_with_a_link_learns_nothing_and_can_change_theirs_for_an_hour() {
    let form = Form::new().await;
    let name = form.ask("Name", "text", json!({ "must": true })).await;
    let which = form
        .ask(
            "Calendar",
            "node",
            json!({ "kind": "calendar", "must": true }),
        )
        .await;
    form.ask(
        "Until",
        "date",
        json!({ "show": { "question": which, "is": "filled" } }),
    )
    .await;
    form.rig
        .act(
            Level::Write,
            "change_form",
            None,
            json!({ "thanks": "See you" }),
        )
        .await
        .unwrap();

    // Choosing something in here is only for people who are.
    let shown = form.link("show_form", json!({})).await.unwrap();
    let text = shown.to_string();
    assert!(
        text.contains("Name") && !text.contains("Calendar") && !text.contains("Until"),
        "{text}"
    );
    let tried = form
        .link(
            "fill_in",
            json!({ "values": { "Name": "Rosa", which: "node:x" } }),
        )
        .await;
    assert!(why(tried).contains("is not asked here"));

    let first = form
        .link("fill_in", json!({ "values": { "Name": "Rosa" } }))
        .await
        .unwrap();
    let second = form
        .link("fill_in", json!({ "values": { "Name": "Noor" } }))
        .await
        .unwrap();
    assert_eq!(first["thanks"], "See you");
    let mut keys: Vec<_> = first.as_object().unwrap().keys().cloned().collect();
    keys.sort_unstable();
    assert_eq!(keys, ["answer", "key", "thanks", "until"]);
    // The key is nowhere in the form, so nobody who reads it can speak for them.
    let records = format!("{:?}", form.rig.records("answer"));
    assert!(!records.contains(first["key"].as_str().unwrap()));

    let mine = |of: &Value, key: &Value| json!({ "answer": of["answer"], "key": key["key"] });
    let got = form.link("my_answer", mine(&first, &first)).await.unwrap();
    assert_eq!(got["values"], json!({ name.clone(): "Rosa" }));
    // Not with another key, and not without one.
    for wrong in [
        mine(&second, &first),
        json!({ "answer": second["answer"] }),
        json!({}),
        json!({ "answer": second["answer"], "key": "" }),
    ] {
        assert_eq!(
            form.link("my_answer", wrong.clone()).await.unwrap(),
            Value::Null,
            "{wrong}"
        );
        let mut change = wrong;
        change["values"] = json!({ "Name": "Eve" });
        let done = form.link("fill_in", change.clone()).await;
        match change["answer"].is_null() {
            true => drop(done.unwrap()),
            false => assert!(why(done).contains("cannot be changed")),
        }
    }
    let mut change = mine(&first, &first);
    change["values"] = json!({ "Name": "Rosa Blum" });
    form.link("fill_in", change.clone()).await.unwrap();
    let said = form.read("answers.csv").await;
    assert!(
        said.contains("Rosa Blum") && said.contains("Noor"),
        "{said}"
    );

    form.rig.wait(HOUR);
    assert_eq!(
        form.link("my_answer", mine(&first, &first)).await.unwrap(),
        Value::Null
    );
    assert!(why(form.link("fill_in", change).await).contains("cannot be changed"));

    // Closed, it says so and nothing else.
    let close = json!({ "closed": true, "closed_text": "Too late" });
    form.rig
        .act(Level::Write, "change_form", None, close)
        .await
        .unwrap();
    let shown = form.link("show_form", json!({})).await.unwrap();
    assert_eq!(
        (&shown["text"], &shown["questions"]),
        (&json!("Too late"), &Value::Null)
    );
    assert!(
        why(form
            .link("fill_in", json!({ "values": { "Name": "Ada" } }))
            .await)
        .contains("no answers")
    );
}

#[tokio::test]
async fn nobody_changes_what_somebody_else_said() {
    let form = Form::new().await;
    form.ask("Name", "text", json!({})).await;
    form.fill("lee", json!({ "Name": "Lee" })).await.unwrap();
    let answer = form.rig.records("answer").remove(0);
    let mut forged = answer.clone();
    forged.fields.insert("label".into(), "Not Lee".into());
    let patch = Change::Patch(forged.clone());
    // Also with Write, from a device that skips the actions.
    let got = form.rig.from_device_of("sam", patch.clone()).await;
    assert!(why(got.map(|()| Value::Null)).contains("somebody else"));
    form.rig.wait(2 * HOUR);
    let got = form.rig.from_device_of("lee", patch).await;
    assert!(why(got.map(|()| Value::Null)).contains("cannot be changed"));
    // Lee cannot take it back any more, and Write deletes it, with a way back.
    let gone = || Change::Remove {
        kind: "answer".into(),
        id: answer.id.clone(),
    };
    let as_lee = form.rig.cx("lee", Level::Read);
    let got = form
        .rig
        .save_for_test(&as_lee, Outcome::default().change(gone()))
        .await;
    let needs = Level::Write;
    assert_eq!(got, Err(Error::NoAccess { needs }));
    let before = form.rig.records("answer");
    form.rig
        .act(Level::Write, "remove_answer", Some(&answer.id), json!({}))
        .await
        .unwrap();
    assert!(form.rig.records("answer").is_empty());
    form.rig.undo();
    assert_eq!(form.rig.records("answer"), before);
}

#[tokio::test]
async fn junk_stays_words() {
    let form = Form::new().await;
    form.ask("Name", "text", json!({})).await;
    form.ask("More", "long_text", json!({})).await;
    let junk = json!({ "Name": "=HYPERLINK(\"http://evil.example\")", "More": "# Not a heading\n<script>alert(1)</script>\n\u{202e}gnp.exe" });
    form.link("fill_in", json!({ "values": junk }))
        .await
        .unwrap();
    let csv = form.read("answers.csv").await;
    assert!(
        csv.contains("'=HYPERLINK") && !csv.contains(",=") && !csv.contains(",\"="),
        "{csv}"
    );
    let cx = form.rig.cx("sam", Level::Read);
    let path = Forms.list(&cx, "", None, 1).await.unwrap().remove(0).path;
    assert!(!path.contains('/'), "{path}");
    let page = form.read(&path).await;
    assert!(
        page.contains("> # Not a heading") && !page.contains('\u{202e}'),
        "{page}"
    );
    assert!(
        page.lines().all(|line| !line.starts_with("<script")),
        "{page}"
    );
    // Far too much of it.
    let long = json!({ "values": { "More": "x".repeat(20_001) } });
    assert!(why(form.link("fill_in", long).await).contains("more than 20000 characters"));
}

#[tokio::test]
async fn whoever_wants_to_hears_of_a_new_answer() {
    let form = Form::new().await;
    form.ask("Name", "text", json!({})).await;
    for user in ["sam", "lee", "noor"] {
        form.rig.give(user, Some(Level::Read));
    }
    form.rig
        .act_as("lee", Level::Read, "tell_me", None, json!({ "on": true }))
        .await
        .unwrap();
    form.link("fill_in", json!({ "values": { "Name": "Rosa" } }))
        .await
        .unwrap();
    // Sam made it. Noor never asked.
    assert_eq!(form.rig.told("sam"), ["My form has a new answer"]);
    assert_eq!(form.rig.told("lee"), ["My form has a new answer"]);
    assert_eq!(form.rig.told("noor"), Vec::<String>::new());
    // A flood of junk does not become a flood of notices.
    for _ in 0..40 {
        form.link("fill_in", json!({ "values": { "Name": "junk" } }))
            .await
            .unwrap();
    }
    assert!(
        form.rig.told("lee").len() <= 20,
        "{}",
        form.rig.told("lee").len()
    );
    assert_eq!(form.rig.records("answer").len(), 41);
}
