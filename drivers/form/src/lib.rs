//! Forms: questions somebody puts together, and the answers people give.
//!
//! A form is made of records. A `question` is one thing it asks, `about` is the
//! form itself, and an `answer` is what somebody sent, with the questions as they
//! were at that moment. So a form can change, and old answers still make sense.
//!
//! Whoever fills in a form may only be able to read it, or have nothing but a link
//! and no account. They are told what is asked, and whether it worked. Never what
//! others said.

mod answers;
mod csv;
mod edit;
mod fill;
mod manifest;
mod order;
mod question;

use nbk_driver::*;

/// Adds the `form` kind.
pub struct Forms;

/// The one record about the form itself.
pub(crate) const ABOUT: &str = "about";

/// What is known about the form itself.
pub(crate) async fn about(cx: &Cx) -> Result<Record> {
    let found = cx.find(ABOUT, ABOUT).await?;
    Ok(found.unwrap_or_else(|| Record::new(ABOUT, ABOUT)))
}

/// Whether nobody with an account is asking, but somebody with a link.
pub(crate) fn is_stranger(cx: &Cx) -> bool {
    cx.caller.user.is_none()
}

#[async_trait]
impl Driver for Forms {
    fn manifest(&self) -> Manifest {
        manifest::manifest()
    }

    async fn create(&self, cx: &Cx, input: Fields) -> Result<Outcome> {
        let mut about = Record::new(ABOUT, ABOUT);
        if let Some(by) = &cx.caller.user {
            about = about.with("by", by.clone());
        }
        about.fields.extend(input);
        Ok(Outcome::default().put(about))
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Result<Outcome> {
        match (call.action.as_str(), &call.on) {
            ("add_question", None) => edit::add(cx, &call.input).await,
            ("change_question", Some(on)) => edit::change(cx, on, &call.input).await,
            ("move_question", Some(on)) => edit::move_to(cx, on, &call.input).await,
            ("remove_question", Some(on)) => edit::remove(cx, on).await,
            ("change_form", None) => edit::form(cx, &call.input).await,
            ("show_form", None) => fill::show(cx).await,
            ("fill_in", None) => fill::fill_in(cx, &call.input).await,
            ("my_answer", None) => fill::mine(cx, &call.input).await,
            ("remove_answer", Some(on)) => Ok(Outcome::default()
                .say("removed_answer", &named(on))
                .remove(on)),
            ("tell_me", None) => {
                let on = call.input.get("on").and_then(Value::as_bool);
                let bell = Record::new("bell", "me").with("on", on.unwrap_or(true));
                Ok(Outcome::default().put(bell))
            }
            (other, _) => Err(Error::unsupported(format!("action {other}"))),
        }
    }

    async fn check(&self, cx: &Cx, edits: &[Edit]) -> Result<()> {
        edit::check(cx, edits).await?;
        fill::check(cx, edits)
    }

    async fn wants(&self, cx: &Cx, _notice: &Notice) -> Result<bool> {
        if let Some(bell) = cx.find("bell", "me").await? {
            return Ok(bell.yes("on"));
        }
        // Whoever made the form is told until they say otherwise. Nobody else is
        // before they ask for it.
        let about = about(cx).await?;
        Ok(cx.caller.user.as_deref() == Some(about.text("by")))
    }

    async fn list(
        &self,
        cx: &Cx,
        at: &str,
        after: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Thing>> {
        answers::list(cx, at, after, limit).await
    }

    async fn read(&self, cx: &Cx, at: &str) -> Result<Body> {
        answers::read(cx, at).await
    }

    async fn scrape(&self, cx: &Cx, item: &Item) -> Result<Vec<Piece>> {
        answers::scrape(cx, item).await
    }

    async fn stats(&self, cx: &Cx) -> Result<Vec<Stat>> {
        Ok(vec![Stat {
            id: "answers".into(),
            name: "Answers".into(),
            count: cx.count(&Query::of("answer", 0)).await?,
        }])
    }
}

/// An answer with a name for the activity list, whatever it begins with.
fn named(answer: &Record) -> Record {
    let mut out = Record::new(&answer.kind, &answer.id);
    let label = match answer.text("label") {
        "" => "an answer",
        label => label,
    };
    out.fields.insert("label".into(), label.into());
    out
}
