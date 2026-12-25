//! Connecting an address, and who writes from here.

use crate::Mail;
use crate::address;
use crate::net::Trouble;
use crate::net::find::{Servers, servers};
use crate::net::smtp::Smtp;
use crate::sync::{self, ACCOUNT};
use crate::work::{Set, Work};
use nbk_driver::*;

fn tls(text: &str) -> Tls {
    match text {
        "later" => Tls::Later,
        "never" => Tls::Never,
        _ => Tls::Always,
    }
}

fn tls_name(tls: Tls) -> &'static str {
    match tls {
        Tls::Always => "always",
        Tls::Later => "later",
        Tls::Never | Tls::Open => "never",
    }
}

/// What to do about a password that was refused, where that is not obvious.
fn hint(host: &str) -> &'static str {
    match host {
        "imap.gmail.com" => {
            " Google wants an app password here, which you make in your Google account under \
             security."
        }
        "outlook.office365.com" => {
            " Microsoft does not take passwords from other programs any more, so this account \
             cannot be connected yet."
        }
        "imap.mail.me.com" | "imap.fastmail.com" | "imap.mail.yahoo.com" => {
            " This provider wants a password made for one app, from its security settings."
        }
        _ => "",
    }
}

/// Signs in to both servers before anything is saved, so that a wrong password
/// is known at once.
pub(crate) async fn connect(mail: &Mail, work: &mut Work<'_>, input: &Fields) -> Result<()> {
    let cx = work.cx;
    let text = |field: &str| {
        input
            .get(field)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
    };
    let address = text("address").to_owned();
    if let Some(why) = address::wrong(&address) {
        return Err(Error::bad_input("address", why));
    }
    let old = work.find(ACCOUNT, ACCOUNT).await?;
    if let Some(old) = &old
        && !old.text("address").eq_ignore_ascii_case(&address)
    {
        let why = format!(
            "this inbox belongs to {}. Make a new one for another address.",
            old.text("address")
        );
        return Err(Error::bad_input("address", why));
    }
    let given = |which: &str| {
        let host = text(&format!("{which}_host"));
        let port = input.get(&format!("{which}_port")).and_then(Value::as_u64);
        let tls = tls(text(&format!("{which}_tls")));
        let usual = match (which, tls) {
            ("imap", Tls::Always) => 993,
            ("imap", _) => 143,
            (_, Tls::Always) => 465,
            (_, _) => 587,
        };
        let port = port.and_then(|p| u16::try_from(p).ok()).unwrap_or(usual);
        (!host.is_empty()).then(|| Server {
            host: host.to_owned(),
            port,
            tls,
        })
    };
    let found = match (given("imap"), given("smtp")) {
        (Some(imap), Some(smtp)) => Servers { imap, smtp },
        (imap, smtp) => {
            let found = servers(cx, &address, mail.limits).await;
            let missing = || {
                Error::bad_input(
                    "imap_host",
                    "the servers of this address could not be found. Please type them in.",
                )
            };
            let found = found.ok_or_else(missing)?;
            Servers {
                imap: imap.unwrap_or(found.imap),
                smtp: smtp.unwrap_or(found.smtp),
            }
        }
    };
    let user = match text("user") {
        "" => address.as_str(),
        user => user,
    };
    let mut account = old.unwrap_or_else(|| Record::new(ACCOUNT, ACCOUNT));
    account.set("address", Some(address.as_str()));
    account.set("user", Some(user));
    let name = Some(text("name")).filter(|n| !n.is_empty());
    if name.is_some() || account.text("name").is_empty() {
        account.set("name", name);
    }
    for (which, server) in [("imap", &found.imap), ("smtp", &found.smtp)] {
        account.set(&format!("{which}_host"), Some(server.host.as_str()));
        account.set(&format!("{which}_port"), Some(server.port));
        account.set(&format!("{which}_tls"), Some(tls_name(server.tls)));
    }
    account.set("state", Some("new"));
    account.set("problem", None::<&str>);
    account.set("since", Some(cx.now));

    // What went wrong belongs to the field somebody can change.
    let hint = hint(&found.imap.host);
    let says = |field: &'static str| {
        move |trouble: Trouble| match &trouble {
            Trouble::SignIn(_) => {
                Error::bad_input("password", format!("{}{hint}", trouble.words()))
            }
            // The core says why it does not go there.
            Trouble::Ours(Error::BadInput { why, .. }) => Error::bad_input(field, why.as_str()),
            Trouble::Ours(e) => e.clone(),
            _ => Error::bad_input(field, trouble.words()),
        }
    };
    let imap = sync::connect(mail, cx, &account).await;
    let imap = imap.map_err(says("imap_host"))?;
    account.flag("gmail", imap.is_gmail());
    imap.close().await;
    let password = cx.secret("password").await?.unwrap_or_default();
    let smtp = Smtp::open(cx, &found.smtp, user, &password, mail.limits).await;
    smtp.map_err(says("smtp_host"))?;

    let identities = work.all(Query::of("identity", 0)).await?;
    if identities.is_empty() {
        let mut identity = Record::new("identity", cx.new_id())
            .with("address", address.as_str())
            .with("first", true);
        identity.set("name", account.fields.get("name").cloned());
        work.put(identity);
    }
    work.say("connected", &account);
    work.put(account);
    work.wake("sync", cx.now);
    work.wake("send", cx.now);
    Ok(())
}

pub(crate) async fn disconnect(work: &mut Work<'_>) -> Result<()> {
    let mut account = work.get(ACCOUNT, ACCOUNT).await?;
    account.set("state", Some("away"));
    account.set("problem", None::<&str>);
    account.set("since", Some(work.cx.now));
    work.say("disconnected", &account);
    work.put(account);
    Ok(())
}

pub(crate) async fn save_identity(work: &mut Work<'_>, input: &Fields) -> Result<()> {
    let text = |field: &str| {
        input
            .get(field)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
    };
    if let Some(why) = address::wrong(text("address")) {
        return Err(Error::bad_input("address", why));
    }
    let mut identity = match text("id") {
        "" => Record::new("identity", work.cx.new_id()),
        id => work.get("identity", id).await?,
    };
    let same = text("address").eq_ignore_ascii_case(identity.text("address"));
    if identity.yes(crate::own::OWN) && !same {
        let why = "belongs to a domain that is kept here. Its page has the addresses";
        return Err(Error::bad_input("address", why));
    }
    for field in ["address", "name", "signature"] {
        if input.contains_key(field) {
            identity.set(field, Some(text(field)).filter(|t| !t.is_empty()));
        }
    }
    if input.get("first") == Some(&Value::Bool(true)) {
        for mut other in work.all(Query::of("identity", 0)).await? {
            other.flag("first", false);
            work.put(other);
        }
        identity.flag("first", true);
    }
    work.out.reply = json!({ "id": identity.id });
    work.say("identity", &identity);
    work.put(identity);
    Ok(())
}
