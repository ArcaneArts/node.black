//! Finding out which servers an address uses, without asking anybody but the
//! owner of its domain.

use super::smtp::{NOBODY, Smtp};
use super::{Limits, imap::Imap};
use nbk_driver::{Ask, Body, Cx, Server, Tls};
use tokio::io::AsyncReadExt;

/// The servers of an account.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Servers {
    pub imap: Server,
    pub smtp: Server,
}

/// Servers that do not have to be looked for, with the domains that use them.
/// `true` means that sending starts in the open and is protected after.
const KNOWN: &[(&[&str], &str, &str, bool)] = &[
    (
        &["gmail.com", "googlemail.com"],
        "imap.gmail.com",
        "smtp.gmail.com",
        false,
    ),
    (
        &["icloud.com", "me.com", "mac.com"],
        "imap.mail.me.com",
        "smtp.mail.me.com",
        true,
    ),
    (
        &["yahoo.com", "ymail.com"],
        "imap.mail.yahoo.com",
        "smtp.mail.yahoo.com",
        false,
    ),
    (&["aol.com"], "imap.aol.com", "smtp.aol.com", false),
    (
        &["fastmail.com", "fastmail.fm"],
        "imap.fastmail.com",
        "smtp.fastmail.com",
        false,
    ),
    (&["gmx.com"], "imap.gmx.com", "mail.gmx.com", false),
    (
        &["gmx.net", "gmx.de", "gmx.at", "gmx.ch"],
        "imap.gmx.net",
        "mail.gmx.net",
        false,
    ),
    (&["web.de"], "imap.web.de", "smtp.web.de", true),
    (
        &["t-online.de"],
        "secureimap.t-online.de",
        "securesmtp.t-online.de",
        false,
    ),
    (
        &["posteo.de", "posteo.net"],
        "posteo.de",
        "posteo.de",
        false,
    ),
    (
        &["mailbox.org"],
        "imap.mailbox.org",
        "smtp.mailbox.org",
        false,
    ),
    (&["zoho.com"], "imap.zoho.com", "smtp.zoho.com", false),
    (
        &["outlook.com", "hotmail.com", "live.com", "msn.com"],
        "outlook.office365.com",
        "smtp-mail.outlook.com",
        true,
    ),
];

fn server(host: &str, port: u16, tls: Tls) -> Server {
    Server {
        host: host.into(),
        port,
        tls,
    }
}

fn known(domain: &str) -> Option<Servers> {
    let found = KNOWN.iter().find(|(domains, ..)| domains.contains(&domain));
    let (_, imap, smtp, later) = found?;
    Some(Servers {
        imap: server(imap, 993, Tls::Always),
        smtp: match later {
            true => server(smtp, 587, Tls::Later),
            false => server(smtp, 465, Tls::Always),
        },
    })
}

/// The servers for an address, if they can be found.
pub(crate) async fn servers(cx: &Cx, address: &str, limits: Limits) -> Option<Servers> {
    let (_, domain) = address.rsplit_once('@')?;
    let domain = domain.to_lowercase();
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '.' || c == '-';
    if domain.is_empty() || !domain.chars().all(plain) {
        return None;
    }
    if let Some(found) = known(&domain) {
        return Some(found);
    }
    // Many domains say it themselves. The address stays with us.
    for place in [
        format!("https://autoconfig.{domain}/mail/config-v1.1.xml"),
        format!("https://{domain}/.well-known/autoconfig/mail/config-v1.1.xml"),
    ] {
        if let Some(found) = published(cx, place).await {
            return Some(found);
        }
    }
    // Then the names nearly everybody uses. No password is sent here.
    let mut imap = None;
    for host in [
        format!("imap.{domain}"),
        format!("mail.{domain}"),
        domain.clone(),
    ] {
        let to = server(&host, 993, Tls::Always);
        if let Ok(it) = Imap::greet(cx, &to, limits).await {
            it.close().await;
            imap = Some(to);
            break;
        }
    }
    let imap = imap?;
    for host in [format!("smtp.{domain}"), format!("mail.{domain}"), domain] {
        for (port, tls) in [(465, Tls::Always), (587, Tls::Later)] {
            let smtp = server(&host, port, tls);
            if Smtp::greet(cx, &smtp, NOBODY, limits).await.is_ok() {
                return Some(Servers { imap, smtp });
            }
        }
    }
    None
}

async fn published(cx: &Cx, path: String) -> Option<Servers> {
    let ask = Ask {
        method: "GET".into(),
        path,
        query: String::new(),
        headers: Vec::new(),
        body: Body::empty(),
    };
    let answer = cx.fetch_public(ask, 256 * 1024).await.ok()?;
    let mut text = Vec::new();
    let mut from = answer.body.from.take(256 * 1024);
    from.read_to_end(&mut text).await.ok()?;
    (answer.status == 200).then(|| read(&String::from_utf8_lossy(&text)))?
}

/// Reads the little there is to know from the file Thunderbird made popular.
fn read(text: &str) -> Option<Servers> {
    let part = |tag: &str, kind: &str| {
        let start = format!("<{tag}");
        let mut rest = text;
        while let Some((_, after)) = rest.split_once(start.as_str()) {
            let (one, next) = after.split_once(&format!("</{tag}>"))?;
            rest = next;
            let value = |name: &str| {
                let (_, after) = one.split_once(&format!("<{name}>"))?;
                Some(after.split_once('<')?.0.trim().to_owned())
            };
            let (head, _) = one.split_once('>')?;
            let tls = match value("socketType").as_deref() {
                Some("SSL") => Tls::Always,
                Some("STARTTLS") => Tls::Later,
                // Never without protection.
                _ => continue,
            };
            if head.contains(kind) {
                let host = value("hostname").filter(|h| !h.is_empty() && !h.contains(' '))?;
                return Some(server(&host, value("port")?.parse().ok()?, tls));
            }
        }
        None
    };
    Some(Servers {
        imap: part("incomingServer", "imap")?,
        smtp: part("outgoingServer", "smtp")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_a_domain_says() {
        let text = r#"<clientConfig><emailProvider id="x">
            <incomingServer type="pop3"><hostname>pop.x.test</hostname><port>995</port>
              <socketType>SSL</socketType></incomingServer>
            <incomingServer type="imap"><hostname>open.x.test</hostname><port>143</port>
              <socketType>plain</socketType></incomingServer>
            <incomingServer type="imap"><hostname>in.x.test</hostname><port>993</port>
              <socketType>SSL</socketType></incomingServer>
            <outgoingServer type="smtp"><hostname>out.x.test</hostname><port>587</port>
              <socketType>STARTTLS</socketType></outgoingServer></emailProvider>"#;
        let found = read(text).unwrap();
        assert_eq!(found.imap, server("in.x.test", 993, Tls::Always));
        assert_eq!(found.smtp, server("out.x.test", 587, Tls::Later));
        for cut in 0..text.len() {
            let _ = read(&text[..cut]);
        }
    }

    #[test]
    fn each_domain_is_listed_once() {
        let all: Vec<_> = KNOWN.iter().flat_map(|(d, ..)| d.iter()).collect();
        let once: std::collections::BTreeSet<_> = all.iter().collect();
        assert_eq!(all.len(), once.len());
        assert_eq!(known("gmail.com").unwrap().smtp.port, 465);
    }
}
