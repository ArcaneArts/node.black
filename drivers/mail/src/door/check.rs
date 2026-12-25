//! Who really sent something: SPF, DKIM and DMARC, with the library of the
//! Stalwart mail server.

use mail_auth::common::crypto::Algorithm;
use mail_auth::common::headers::HeaderWriter;
use mail_auth::dmarc::Policy;
use mail_auth::dmarc::verify::DmarcParameters;
use mail_auth::hickory_resolver::config::{
    ConnectionConfig, NameServerConfig, ResolverConfig, ResolverOpts,
};
use mail_auth::spf::verify::SpfParameters;
use mail_auth::{
    AuthenticatedMessage, AuthenticationResults, DkimOutput, DkimResult, DmarcResult,
    MessageAuthenticator, SpfOutput, SpfResult,
};
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;
use tokio::time::timeout;

/// How long all questions about one letter may take together.
const PATIENCE: Duration = Duration::from_secs(20);

/// Checks letters.
#[derive(Clone)]
pub struct Checks(Option<MessageAuthenticator>);

/// What came of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Verdict {
    /// A line for the top of the letter that says what was checked.
    pub header: String,
    /// The domain it says it is from does not want such a letter to arrive.
    pub refuse: bool,
    /// It goes among the junk, and why.
    pub junk: Option<String>,
}

/// What SPF says about whoever is there.
#[derive(Debug, Clone)]
pub(super) struct Spf {
    pub output: SpfOutput,
    /// The domain says that they may send for it.
    pub pass: bool,
    /// Somebody was asked. Not for a letter from this computer itself.
    pub asked: bool,
}

impl Spf {
    /// Nobody was asked.
    pub fn nothing(domain: &str) -> Self {
        Self {
            output: SpfOutput::new(domain.to_owned()),
            pass: false,
            asked: false,
        }
    }
}

impl Checks {
    /// Asks nobody and says nothing. For a server that only talks to itself.
    pub fn none() -> Self {
        Self(None)
    }

    /// Asks this name server, or the one the computer uses.
    pub fn asking(at: Option<SocketAddr>) -> io::Result<Self> {
        let wrong = |e: mail_auth::hickory_resolver::net::NetError| io::Error::other(e.to_string());
        let auth = match at {
            None => MessageAuthenticator::new_system_conf().map_err(wrong)?,
            Some(at) => {
                let mut ways = [ConnectionConfig::udp(), ConnectionConfig::tcp()];
                ways.iter_mut().for_each(|way| way.port = at.port());
                let server = NameServerConfig::new(at.ip(), true, ways.into());
                let config = ResolverConfig::from_name_servers(vec![server]);
                let mut options = ResolverOpts::default();
                options.use_hosts_file = mail_auth::hickory_resolver::config::ResolveHosts::Never;
                MessageAuthenticator::new(config, options).map_err(wrong)?
            }
        };
        Ok(Self(Some(auth)))
    }

    /// Whether this address may send for the domain of the sender. Without a
    /// sender it is about the name of the server.
    pub(super) async fn spf(&self, ip: IpAddr, helo: &str, name: &str, from: &str) -> Spf {
        let nothing = || Spf::nothing(domain_of(from).unwrap_or(helo));
        let Some(auth) = &self.0 else {
            return nothing();
        };
        let about = parameters(ip, helo, name, from);
        match timeout(PATIENCE, auth.verify_spf(about)).await {
            Ok(output) => Spf {
                pass: output.result() == SpfResult::Pass,
                output,
                asked: true,
            },
            Err(_) => nothing(),
        }
    }

    /// Looks at a whole letter.
    pub(super) async fn judge(
        &self,
        ip: IpAddr,
        helo: &str,
        name: &str,
        from: &str,
        spf: &Spf,
        bytes: &[u8],
    ) -> Verdict {
        let Some(auth) = &self.0 else {
            return Verdict {
                header: format!("Authentication-Results: {name}; none\r\n"),
                ..Verdict::default()
            };
        };
        if let Some(why) = too_much(bytes) {
            return Verdict {
                header: format!("Authentication-Results: {name}; none\r\n"),
                junk: Some(why.into()),
                refuse: false,
            };
        }
        let Some(letter) = AuthenticatedMessage::parse(bytes) else {
            return Verdict {
                header: format!("Authentication-Results: {name}; none\r\n"),
                junk: Some("It has no headers".into()),
                refuse: false,
            };
        };
        let looking = async {
            let mut dkim = auth.verify_dkim(&letter).await;
            dkim.retain(is_proof);
            let domain = domain_of(from).unwrap_or(helo);
            let about = DmarcParameters::new(&letter, &dkim, domain, &spf.output);
            let dmarc = auth.verify_dmarc(about).await;
            (dkim, dmarc)
        };
        let Ok((dkim, dmarc)) = timeout(PATIENCE, looking).await else {
            return Verdict {
                header: format!("Authentication-Results: {name}; none\r\n"),
                ..Verdict::default()
            };
        };
        let shown = letter.from().to_owned();
        let header = AuthenticationResults::new(name);
        let header = match from {
            _ if !spf.asked => header,
            "" => header.with_spf_ehlo_result(&spf.output, ip, helo),
            from => header.with_spf_mailfrom_result(&spf.output, ip, from, helo),
        };
        let header = header
            .with_dkim_results(&dkim, &shown)
            .with_dmarc_result(&dmarc)
            .to_header();
        let failed = matches!(dmarc.result(), DmarcResult::Fail(_));
        let signed = dkim.iter().any(|one| *one.result() == DkimResult::Pass);
        let whom = domain_of(&shown).unwrap_or("nobody").to_owned();
        let junk = match () {
            () if letter.froms().is_empty() => Some("It does not say who sent it".to_owned()),
            () if letter.froms().len() > 1 => Some("It names more than one sender".to_owned()),
            () if failed && dmarc.policy() != Policy::None => {
                Some(format!("It is not from {whom}, whatever it says"))
            }
            () if failed || (spf.output.result() == SpfResult::Fail && !signed) => {
                Some(format!("Nothing proves that it is from {whom}"))
            }
            () => None,
        };
        Verdict {
            header,
            refuse: failed && dmarc.policy() == Policy::Reject,
            junk,
        }
    }
}

/// Whether a signature says anything about who wrote it. One that leaves out the
/// sender stays right when somebody puts another one there, and SHA-1 can be made to
/// fit something else (RFC 8301).
fn is_proof(one: &DkimOutput<'_>) -> bool {
    one.signature().is_none_or(|it| {
        let names_sender =
            it.h.iter()
                .any(|name| name.trim().eq_ignore_ascii_case("from"));
        names_sender && it.a != Algorithm::RsaSha1
    })
}

/// How many signatures a letter may have, and how long one of them may be. A real
/// one has one or two, with a few names of headers. Thousands of names in one would
/// keep this computer busy for seconds.
const SIGNATURES: usize = 16;
const SIGNATURE: usize = 8 * 1024;
/// For all headers together.
const HEADERS: usize = 512 * 1024;

/// Whether looking at a letter would be more work than anybody honest asks for.
fn too_much(bytes: &[u8]) -> Option<&'static str> {
    let end = bytes.windows(4).position(|w| w == b"\r\n\r\n");
    let head = &bytes[..end.map_or(bytes.len(), |end| end + 2)];
    if head.len() > HEADERS {
        return Some("It has far too many headers");
    }
    let (mut count, mut long) = (0, None);
    for line in head.split_inclusive(|b| *b == b'\n') {
        if line.starts_with(b" ") || line.starts_with(b"\t") {
            if let Some(long) = &mut long {
                *long += line.len();
            }
        } else {
            let name = line.split(|b| *b == b':').next().unwrap_or_default();
            let name = name.trim_ascii_end();
            let is_signature = [
                &b"dkim-signature"[..],
                b"dkim2-signature",
                b"message-instance",
            ];
            let is_signature = is_signature.iter().any(|it| name.eq_ignore_ascii_case(it));
            long = is_signature.then_some(line.len());
            count += usize::from(is_signature);
        }
        if count > SIGNATURES || long.is_some_and(|long| long > SIGNATURE) {
            return Some("It has more signatures than anybody needs");
        }
    }
    None
}

fn parameters<'a>(ip: IpAddr, helo: &'a str, name: &'a str, from: &'a str) -> SpfParameters<'a> {
    match from {
        "" => SpfParameters::verify_ehlo(ip, helo, name),
        from => SpfParameters::verify_mail_from(ip, helo, name, from),
    }
}

/// What comes after the `@`.
pub(super) fn domain_of(address: &str) -> Option<&str> {
    let (_, domain) = address.rsplit_once('@')?;
    Some(domain).filter(|domain| !domain.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_that_is_only_work_is_not_looked_at() {
        let fine = "DKIM-Signature: v=1; h=from:to\r\nFrom: a@b.test\r\n\r\nDKIM-Signature: x\r\n";
        assert_eq!(too_much(fine.as_bytes()), None);
        for (what, text) in [
            (
                "names",
                format!("Dkim-Signature: h={}\r\n\r\n", "x:".repeat(5000)),
            ),
            (
                "lines",
                format!("DKIM-Signature : h=\r\n{}\r\n", " x:\r\n".repeat(5000)),
            ),
            (
                "many",
                format!("{}\r\n", "DKIM-Signature: v=1\r\n".repeat(17)),
            ),
            ("headers", format!("X: {}\r\n\r\n", "x".repeat(600_000))),
            ("no end", "X: y\r\n".repeat(100_000)),
        ] {
            assert!(too_much(text.as_bytes()).is_some(), "{what}");
        }
    }
}
