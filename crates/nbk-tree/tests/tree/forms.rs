//! Reading something as Markdown.

use crate::stage::Stage;
use nbk_core::{Error, Level};
use nbk_driver::json;

#[tokio::test(flavor = "multi_thread")]
async fn whatever_has_a_text_can_be_read_as_markdown() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    let new =
        |name: &str, kind: &str| json!({ "in": "/", "name": name, "kind": kind, "text": "Hello" });
    for (name, kind) in [
        ("plan.txt", "text"),
        ("notes.MD", "file"),
        ("photo.jpg", "file"),
    ] {
        stage.ok(&stage.dana, "create", new(name, kind)).await;
    }
    let read = async |at: &str, form: &str| {
        let ask = json!({ "ref": at, "as": form });
        let read = stage.run(&stage.dana, "read", ask).await?;
        let field = |name: &str| read[name].as_str().unwrap_or_default().to_owned();
        nbk_core::Result::Ok((field("name"), field("text")))
    };
    let made = ("plan.md".to_owned(), "# As Markdown\n\nHello".to_owned());
    for form in ["md", ".MD"] {
        assert_eq!(read("/plan.txt", form).await, Ok(made.clone()), "{form}");
    }
    // It is Markdown already, so nobody has to be asked.
    let same = Ok(("notes.MD".to_owned(), "Hello".to_owned()));
    assert_eq!(read("/notes.MD", "md").await, same);
    for (at, form) in [("/photo.jpg", "md"), ("/plan.txt", "rtf"), ("/", "md")] {
        let answer = read(at, form).await;
        assert!(
            matches!(answer, Err(Error::Unsupported { .. })),
            "{at}: {answer:?}"
        );
    }
    let odd = read("/plan.txt", "../secret").await;
    assert!(matches!(odd, Err(Error::BadInput { .. })), "{odd:?}");
    let part = json!({ "ref": "/plan.txt", "as": "md", "from": 2, "to": 4 });
    assert_eq!(stage.ok(&stage.dana, "read", part).await["text"], "As");

    // It is another way to look at the same thing, and no other door to it.
    let closed = json!({ "ref": "/plan.txt", "as": "md" });
    let no = Err(Error::NoAccess { needs: Level::Read });
    assert_eq!(stage.run(&sam, "read", closed).await, no);

    // The driver of a calendar has no Markdown. The file it would be has all of
    // it.
    let at = stage.make("/", "launch", "example_calendar").await;
    let event = json!({ "title": "Launch", "start": stage.now(), "end": stage.now() + 60_000 });
    let add = json!({ "ref": at, "action": "add", "input": event });
    let made = stage.ok(&stage.dana, "call", add).await;
    let event = format!("{at}#event/{}", made["reply"]["id"].as_str().unwrap());
    let (name, text) = read(&event, "md").await.unwrap();
    assert!(name.ends_with(".md"), "{name}");
    assert!(
        text.starts_with("```ics\nBEGIN:VCALENDAR") && text.contains("Launch"),
        "{text}"
    );
    assert!(read(&format!("{at}#event/nothing"), "md").await.is_err());
}
