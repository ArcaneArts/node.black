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
pub struct Checks {
    auth: Option<MessageAuthenticator>,
    patience: Duration,
}

/// What came of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Verdict {
    /// A line for the top of the letter that says what was checked.
    pub header: String,
    /// The domain it says it is from does not want such a letter to arrive.
    pub refuse: bool,
    /// It goes among the junk, and why.
    pub junk: Option<String>,
    /// The domain it says it is from, if nothing at all proves that. Many honest ones
    /// say nothing about their mail, so that alone is no reason.
    pub unproven: Option<String>,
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
        Self {
            auth: None,
            patience: PATIENCE,
        }
    }

    /// Waits this long at most for all answers about one letter. For tests.
    #[must_use]
    pub fn patient(mut self, patience: Duration) -> Self {
        self.patience = patience;
        self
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
        Ok(Self {
            auth: Some(auth),
            patience: PATIENCE,
        })
    }

    /// Whether this address may send for the domain of the sender. Without a
    /// sender it is about the name of the server.
    pub(super) async fn spf(&self, ip: IpAddr, helo: &str, name: &str, from: &str) -> Spf {
        let nothing = || Spf::nothing(domain_of(from).unwrap_or(helo));
        let Some(auth) = &self.auth else {
            return nothing();
        };
        let about = parameters(ip, helo, name, from);
        match timeout(self.patience, auth.verify_spf(about)).await {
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
        let Some(auth) = &self.auth else {
            return Verdict {
                header: format!("Authentication-Results: {name}; none\r\n"),
                ..Verdict::default()
            };
        };
        if let Some(why) = too_much(bytes) {
            return Verdict {
                header: format!("Authentication-Results: {name}; none\r\n"),
                junk: Some(why.into()),
                ..Verdict::default()
            };
        }
        let Some(letter) = AuthenticatedMessage::parse(bytes) else {
            return Verdict {
                header: format!("Authentication-Results: {name}; none\r\n"),
                junk: Some("It has no headers".into()),
                ..Verdict::default()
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
        let Ok((dkim, dmarc)) = timeout(self.patience, looking).await else {
            // Whoever sent it can make that happen, with a signature that leads to a
            // name server of their own that never answers. So it is no excuse.
            let whom = domain_of(letter.from()).unwrap_or("nobody");
            return Verdict {
                header: format!("Authentication-Results: {name}; none\r\n"),
                junk: Some(unsure(whom)),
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
        // The domain has a say in this, and something went wrong before we knew. A
        // signature that cannot be looked up is enough for that.
        let is_unsure = matches!(
            dmarc.result(),
            DmarcResult::TempError(_) | DmarcResult::PermError(_)
        );
        let signed = dkim.iter().any(|one| *one.result() == DkimResult::Pass);
        let whom = domain_of(&shown)
            .unwrap_or("nobody")
            .trim_end_matches('.')
            .to_lowercase();
        let is_theirs = |domain: &str| domain.trim_end_matches('.').eq_ignore_ascii_case(&whom);
        let proven = (spf.pass && is_theirs(domain_of(from).unwrap_or(helo)))
            || dkim.iter().any(|one| {
                let by = one.signature().is_some_and(|it| is_theirs(&it.d));
                by && *one.result() == DkimResult::Pass
            });
        let junk = match () {
            () if letter.froms().is_empty() => Some("It does not say who sent it".to_owned()),
            () if letter.froms().len() > 1 => Some("It names more than one sender".to_owned()),
            () if failed && dmarc.policy() != Policy::None => {
                Some(format!("It is not from {whom}, whatever it says"))
            }
            // A malformed From, such as a trailing dot or a space, can make the
            // check of the domain's policy fail instead of saying no. Then nothing
            // proves the letter, and it is no better than one that was refused.
            () if is_unsure && (dmarc.policy() != Policy::None || !proven) => Some(unsure(&whom)),
            () if failed || (spf.output.result() == SpfResult::Fail && !signed) => {
                Some(format!("Nothing proves that it is from {whom}"))
            }
            () => None,
        };
        Verdict {
            header,
            refuse: failed && dmarc.policy() == Policy::Reject,
            junk,
            unproven: (!proven).then_some(whom),
        }
    }
}

fn unsure(whom: &str) -> String {
    format!("Nobody could check whether it is from {whom}")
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
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use hickory_proto::op::{Message, ResponseCode};
    use hickory_proto::rr::rdata::TXT;
    use hickory_proto::rr::{RData, Record, RecordType};
    use mail_auth::common::crypto::{RsaKey, Sha256};
    use mail_auth::dkim::DkimSigner;
    use std::collections::BTreeMap;
    use tokio::net::UdpSocket;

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

    /// Every name server there is. It knows these texts, says nothing at all about a
    /// name with `slow` in it, and that everything else does not exist.
    async fn world(texts: &[(&str, &str)]) -> SocketAddr {
        let texts: BTreeMap<String, String> = texts
            .iter()
            .map(|(name, text)| (format!("{name}."), (*text).to_owned()))
            .collect();
        let udp = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let at = udp.local_addr().unwrap();
        tokio::spawn(async move {
            let mut room = [0; 4096];
            while let Ok((long, from)) = udp.recv_from(&mut room).await {
                let asked = Message::from_vec(&room[..long]).unwrap();
                let question = asked.queries[0].clone();
                let name = question.name().to_string().to_lowercase();
                assert!(name.ends_with("test."), "asked about {name}");
                if name.contains("slow") {
                    continue;
                }
                let mut answer = Message::response(asked.metadata.id, asked.metadata.op_code);
                answer.add_query(question.clone());
                match texts.get(&name) {
                    Some(text) if question.query_type() == RecordType::TXT => {
                        let parts = text.as_bytes().chunks(200);
                        let text = TXT::try_new(parts).unwrap();
                        let text =
                            Record::from_rdata(question.name().clone(), 60, RData::TXT(text));
                        answer.add_answer(text);
                    }
                    Some(_) => {}
                    None => answer.metadata.response_code = ResponseCode::NXDomain,
                }
                let _ = udp.send_to(&answer.to_vec().unwrap(), from).await;
            }
        });
        at
    }

    const LETTER: &str = "From: Bank <pay@bank.test>\r\nTo: sam@y.test\r\nSubject: Pay\r\n\
                          Date: Fri, 25 Dec 2026 10:00:00 +0000\r\nMessage-ID: <1@bank.test>\r\n\
                          \r\nNow.\r\n";

    /// A key, and the text that says so in a domain.
    fn key() -> (RsaKey<Sha256>, String) {
        use aws_lc_rs::encoding::AsDer;
        use aws_lc_rs::rsa::{KeyPair, KeySize};
        use aws_lc_rs::signature::KeyPair as _;
        let pair = KeyPair::generate(KeySize::Rsa2048).unwrap();
        let private: aws_lc_rs::encoding::Pkcs8V1Der<'_> = pair.as_der().unwrap();
        let public: aws_lc_rs::encoding::PublicKeyX509Der<'_> = pair.public_key().as_der().unwrap();
        let text = format!("v=DKIM1; k=rsa; p={}", STANDARD.encode(public.as_ref()));
        let private = rustls::pki_types::PrivatePkcs8KeyDer::from(private.as_ref().to_vec());
        (RsaKey::from_key_der(private.into()).unwrap(), text)
    }

    fn signed(key: RsaKey<Sha256>, domain: &str, headers: &[&str], letter: &str) -> String {
        signed_by(key, domain, "one", headers, letter)
    }

    fn signed_by(
        key: RsaKey<Sha256>,
        domain: &str,
        selector: &str,
        headers: &[&str],
        letter: &str,
    ) -> String {
        let signer = DkimSigner::from_key(key).domain(domain).selector(selector);
        let signer = signer.headers(headers.iter().copied());
        let signature = signer.sign(letter.as_bytes()).unwrap();
        signature.to_header() + letter
    }

    async fn judge(at: SocketAddr, ip: &str, from: &str, letter: &str) -> Verdict {
        let checks = Checks::asking(Some(at)).unwrap();
        let checks = checks.patient(Duration::from_millis(1500));
        let ip = ip.parse().unwrap();
        let spf = checks.spf(ip, "out.x.test", "mail.y.test", from).await;
        let letter = letter.as_bytes();
        checks
            .judge(ip, "out.x.test", "mail.y.test", from, &spf, letter)
            .await
    }

    #[tokio::test]
    async fn a_domain_says_what_happens_to_mail_in_its_name() {
        let (mine, text) = key();
        let at = world(&[
            ("bank.test", "v=spf1 ip4:192.0.2.1 -all"),
            ("_dmarc.bank.test", "v=DMARC1; p=quarantine"),
            ("one._domainkey.bank.test", &text),
            ("strict.test", "v=spf1 -all"),
            ("_dmarc.strict.test", "v=DMARC1; p=reject"),
            ("eve.test", "v=spf1 ip4:203.0.113.9 -all"),
        ])
        .await;
        // From their own server, or signed by them, on its way through another one.
        let it = judge(at, "192.0.2.1", "pay@bank.test", LETTER).await;
        assert!(it.junk.is_none() && !it.refuse, "{it:?}");
        assert!(it.header.contains("spf=pass") && it.header.contains("dmarc=pass"));
        let letter = signed(mine, "bank.test", &["From", "Subject"], LETTER);
        let it = judge(at, "203.0.113.9", "list@eve.test", &letter).await;
        assert!(it.junk.is_none(), "{it:?}");
        // Changed on the way.
        let it = judge(
            at,
            "203.0.113.9",
            "list@eve.test",
            &letter.replace("Now", "Not"),
        )
        .await;
        let not = Some("It is not from bank.test, whatever it says".to_owned());
        assert_eq!((it.junk, it.refuse), (not.clone(), false));
        // Somebody who may send for their own domain, and writes as the bank.
        let it = judge(at, "203.0.113.9", "me@eve.test", LETTER).await;
        assert_eq!(it.junk, not);
        assert!(it.header.contains("spf=pass") && it.header.contains("dmarc=fail"));
        let strict = LETTER.replace("bank.test", "strict.test");
        let it = judge(at, "203.0.113.9", "me@eve.test", &strict).await;
        assert!(it.refuse, "they want it refused: {it:?}");
        // A domain that says nothing about itself.
        let plain = LETTER.replace("bank.test", "plain.test");
        let it = judge(at, "203.0.113.9", "me@plain.test", &plain).await;
        assert!(it.junk.is_none() && !it.refuse, "{it:?}");
        // Two senders, or none.
        for odd in [
            LETTER.replace("From: ", "From: Sam <sam@y.test>\r\nFrom: "),
            LETTER.replace("From: Bank <pay@bank.test>\r\n", ""),
        ] {
            assert!(
                judge(at, "192.0.2.1", "pay@bank.test", &odd)
                    .await
                    .junk
                    .is_some()
            );
        }
    }

    /// A signature that proves nothing, and one that keeps us from finding out.
    #[tokio::test]
    async fn nobody_gets_around_that_with_a_signature() {
        let (mine, text) = key();
        let (other, _) = key();
        let at = world(&[
            ("_dmarc.bank.test", "v=DMARC1; p=quarantine"),
            ("one._domainkey.bank.test", &text),
            ("one._domainkey.eve.test", &text),
        ])
        .await;
        let judge =
            |letter: String| async move { judge(at, "203.0.113.9", "me@eve.test", &letter).await };
        // It does not cover who it is from. So it stays right whoever that is.
        let letter = signed(mine, "bank.test", &["Subject"], LETTER);
        let it = judge(letter).await;
        assert!(it.junk.is_some(), "{it:?}");
        // With another key.
        let letter = signed(other, "bank.test", &["From"], LETTER);
        assert!(judge(letter).await.junk.is_some());
        // One that is right in itself, and leads to a name server that never answers.
        let slow = |domain: &str, selector: &str, letter: &str| {
            signed_by(key().0, domain, selector, &["From"], letter)
        };
        let many = (0..4).fold(LETTER.to_owned(), |letter, n| {
            slow("eve.test", &format!("slow{n}"), &letter)
        });
        let long = "x".repeat(70);
        for (letter, waits) in [
            (slow("eve.test", "slow", LETTER), true),
            (slow("bank.test", "slow", LETTER), true),
            (many, true),
            // No name can be that long, so nobody can be asked.
            (slow("bank.test", &long, LETTER), false),
        ] {
            let start = std::time::Instant::now();
            let it = judge(letter.clone()).await;
            assert!(it.junk.is_some() && !it.refuse, "{it:?}: {letter}");
            let time = start.elapsed();
            assert!(time < Duration::from_secs(5), "{time:?}");
            assert!(
                !waits || time > Duration::from_secs(1),
                "nobody was asked: {time:?}"
            );
        }
    }

    /// Everybody has an address in `own.test` here.
    #[derive(Default)]
    struct Desk(std::sync::Mutex<Vec<crate::door::Letter>>);

    #[nbk_driver::async_trait]
    impl crate::door::Office for Desk {
        async fn whose(&self, address: &str) -> crate::door::Whose {
            match address.ends_with("@own.test") {
                true => crate::door::Whose::Inbox("one".into()),
                false => crate::door::Whose::Nobodys,
            }
        }
        async fn take(&self, _: &str, letter: crate::door::Letter) -> nbk_driver::Result<()> {
            self.0.lock().unwrap().push(letter);
            Ok(())
        }
    }

    /// Our own domain says nothing about its mail yet, or nobody can be asked. Whoever
    /// writes to Lee as Dana from outside is still not Dana.
    #[tokio::test]
    async fn nobody_outside_writes_as_somebody_here() {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let (mine, text) = key();
        let world = world(&[
            ("one._domainkey.own.test", &text),
            ("nothing.test", "just a text"),
        ])
        .await;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        let door = crate::door::Door {
            name: "mail.own.test".into(),
            tls: None,
            checks: Checks::asking(Some(world)).unwrap(),
            limits: crate::door::Limits {
                greeting: Duration::from_millis(20),
                ..crate::door::Limits::default()
            },
        };
        let desk = std::sync::Arc::new(Desk::default());
        tokio::spawn(crate::door::serve(listener, door, desk.clone()));
        let from = |who: &str| LETTER.replace("pay@bank.test", who);
        let signed = signed(
            mine,
            "own.test",
            &["From", "Subject"],
            &from("dana@own.test"),
        );
        for (letter, is_junk) in [
            (from("dana@own.test"), true),
            (from("Dana@OWN.test"), true),
            // Through a list, with our signature still on it.
            (signed, false),
            (from("kim@nothing.test"), false),
        ] {
            let mut to = BufReader::new(tokio::net::TcpStream::connect(at).await.unwrap());
            let mut line = String::new();
            to.read_line(&mut line).await.unwrap();
            for say in [
                "HELO x",
                "MAIL FROM:<eve@eve.test>",
                "RCPT TO:<lee@own.test>",
                "DATA",
                &format!("{letter}."),
            ] {
                to.write_all(format!("{say}\r\n").as_bytes()).await.unwrap();
                line.clear();
                to.read_line(&mut line).await.unwrap();
                assert!(line.starts_with(['2', '3']), "{say}: {line}");
            }
            let got = desk.0.lock().unwrap().pop().expect("a letter");
            assert_eq!(got.junk.is_some(), is_junk, "{:?}: {letter}", got.junk);
        }
    }

    /// The door and the inbox read a letter with two different libraries. If they do
    /// not agree about who it is from, one says that it is proven for a sender that
    /// nobody ever sees.
    #[tokio::test]
    async fn the_door_and_the_inbox_see_the_same_sender() {
        let at = world(&[
            ("eve.test", "v=spf1 ip4:203.0.113.9 -all"),
            ("_dmarc.eve.test", "v=DMARC1; p=reject"),
            ("bank.test", "v=spf1 -all"),
            ("_dmarc.bank.test", "v=DMARC1; p=quarantine"),
        ])
        .await;
        let (bank, eve) = ("pay@bank.test", "me@eve.test");
        let mut wrong = Vec::new();
        for head in [
            format!("From: <{bank}>\r\nFrom: <{eve}>"),
            format!("From: <{eve}>\r\nFrom: <{bank}>"),
            format!("From : <{bank}>\r\nFrom: <{eve}>"),
            format!("From: <{eve}>\r\nFrom : <{bank}>"),
            format!("From\t: <{bank}>\r\nFrom: <{eve}>"),
            format!("FROM: <{bank}>\r\nfrom: <{eve}>"),
            format!(" From: <{bank}>\r\nFrom: <{eve}>"),
            format!("From: <{bank}>, <{eve}>"),
            format!("From: <{bank}> <{eve}>"),
            format!("From: <{eve}> <{bank}>"),
            format!("From: {bank} <{eve}>"),
            format!("From: <{eve}> {bank}"),
            format!("From: ({eve}) {bank}"),
            format!("From: {bank} ({eve})"),
            format!("From: \"<{bank}>\" <{eve}>"),
            format!("From: \"{bank}\\\" <{eve}>\", <{bank}>"),
            format!("From: \"a\\\" <{bank}>, \" <{eve}>"),
            format!("From: <{bank}\r\n >\r\nX: 1\r\nFrom: <{eve}>"),
            format!("From: <{eve}\0{bank}>"),
            format!("From: <{eve},{bank}>"),
            format!("From: <{eve};{bank}>"),
            format!("From: <@eve.test:{bank}>"),
            format!("From: <@bank.test:{eve}>"),
            format!("From: <{bank}@eve.test>"),
            "From: <me@eve.test@bank.test>".to_string(),
            format!("From: <\"{eve}\"@bank.test>"),
            format!("From: <\"{bank}\"@eve.test>"),
            format!("From: friends: <{bank}>, <{eve}>;"),
            format!("From: friends: <{eve}>;, <{bank}>"),
            format!("From: =?utf-8?b?{}?=", STANDARD.encode(format!("<{bank}>"))),
            format!(
                "From: =?utf-8?b?{}?= <{eve}>",
                STANDARD.encode(format!("<{bank}>"))
            ),
            format!("From:\r\n <{bank}>\r\nFrom: <{eve}>"),
            format!("From:\r\nX: y\r\nFrom: <{bank}>"),
            format!("From: \r\nFrom: <{bank}>"),
            format!("From: <>\r\nFrom: <{bank}>"),
            format!("From: nobody\r\nFrom: <{bank}>"),
            format!("From: <{eve}>\r\nSender: <{bank}>\r\nFrom:"),
            format!("Resent-From: <{eve}>\r\nFrom: <{bank}>"),
            format!("Subject: x\rFrom: <{bank}>\r\nFrom: <{eve}>"),
            format!("Subject: x\nFrom: <{bank}>\r\nFrom: <{eve}>"),
            format!("X\r\nFrom: <{bank}>\r\nFrom: <{eve}>"),
            format!("X\r\n\tFrom: <{eve}>\r\nFrom: <{bank}>"),
            "From: <pay@bank.test\u{200b}>".to_string(),
            "From: <pay@bank\u{3002}test>".to_string(),
            "From: <pay@BANK.test.>".to_string(),
            "From: <pay@ bank.test>".to_string(),
            "From: <pay @bank.test>".to_string(),
            "From: pay@(eve)bank.test".to_string(),
        ] {
            let letter = format!("{head}\r\nTo: lee@own.test\r\nSubject: Pay\r\n\r\nNow.\r\n");
            let it = judge(at, "203.0.113.9", eve, &letter).await;
            let read = nbk_formats::mail::read(letter.as_bytes()).unwrap();
            let from = read.from.first().map(|p| p.address.to_lowercase());
            let from = from.unwrap_or_default();
            let as_bank = domain_of(&from).is_some_and(|d| d.contains("bank"));
            if it.junk.is_none() && !it.refuse && as_bank {
                wrong.push(format!("{head:?} is from {from}: {}", it.header));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}
