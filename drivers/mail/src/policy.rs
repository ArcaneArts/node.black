//! Whether a domain insists on being talked to in private (MTA-STS, RFC 8461).
//! Without that, somebody on the way can pretend that its server knows no
//! encryption, and read along.

use nbk_driver::{Ask, Body, Cx};
use tokio::io::AsyncReadExt;

/// The most such a page may say, in bytes.
const MOST: u64 = 64 << 10;

/// What a domain says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Policy {
    strict: bool,
    /// The names its servers may have. One can begin with `*.`.
    hosts: Vec<String>,
}

impl Policy {
    /// Its servers have to prove who they are, and to encrypt.
    pub fn is_strict(&self) -> bool {
        self.strict
    }

    /// Whether this may be one of its servers.
    pub fn allows(&self, host: &str) -> bool {
        let fits = |known: &String| match known.strip_prefix("*.") {
            // A star stands for one part, as in certificates.
            Some(rest) => host.split_once('.').is_some_and(|(_, own)| own == rest),
            None => known == host,
        };
        !self.strict || self.hosts.iter().any(fits)
    }

    fn read(text: &str) -> Self {
        let mut out = Self::default();
        let mut known = false;
        for line in text.lines() {
            let Some((name, value)) = line.split_once(':') else {
                continue;
            };
            let value = value.trim().to_lowercase();
            match name.trim() {
                "version" => known = value == "stsv1",
                "mode" => out.strict = value == "enforce",
                "mx" => out.hosts.push(value),
                _ => {}
            }
        }
        match known && !out.hosts.is_empty() {
            true => out,
            false => Self::default(),
        }
    }
}

/// Asks a domain. If it says nothing, or cannot be asked, nothing is insisted on.
pub(crate) async fn of(cx: &Cx, domain: &str) -> Policy {
    let said = cx.lookup(&format!("_mta-sts.{domain}"), "TXT").await;
    let has = |text: &String| text.replace('"', "").trim().starts_with("v=STSv1");
    if !said.is_ok_and(|all| all.iter().any(has)) {
        return Policy::default();
    }
    let ask = Ask {
        method: "GET".into(),
        path: format!("https://mta-sts.{domain}/.well-known/mta-sts.txt"),
        query: String::new(),
        headers: vec![],
        body: Body::empty(),
    };
    let Ok(mut answer) = cx.fetch_public(ask, MOST).await else {
        return Policy::default();
    };
    let mut text = String::new();
    match answer.body.from.read_to_string(&mut text).await {
        Ok(_) if answer.status == 200 => Policy::read(&text),
        _ => Policy::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_whole_policy_counts() {
        let policy = Policy::read(
            "version: STSv1\r\nmode: enforce\r\nmx: mail.x.test\r\nmx: *.y.test\r\nmax_age: 9\r\n",
        );
        assert!(policy.is_strict());
        for (host, may) in [
            ("mail.x.test", true),
            ("other.x.test", false),
            ("a.y.test", true),
            ("a.b.y.test", false),
            ("y.test", false),
        ] {
            assert_eq!(policy.allows(host), may, "{host}");
        }
        let testing = Policy::read("version: STSv1\nmode: testing\nmx: a.test\n");
        assert!(!testing.is_strict() && testing.allows("b.test"));
        for odd in [
            "",
            "mode: enforce\nmx: a.test",
            "version: STSv1\nmode: enforce",
            "x",
        ] {
            assert_eq!(Policy::read(odd), Policy::default());
        }
    }
}
