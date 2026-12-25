//! Messages between two name servers that prove to each other that they know the
//! same key, without ever saying it (TSIG, RFC 8945). Only with HMAC and SHA-256,
//! which every name server knows.

use hickory_proto::op::{Header, Message, MessageType};
use hickory_proto::rr::rdata::tsig::{TSIG, TsigAlgorithm, TsigError, make_tsig_record};
use hickory_proto::rr::{DNSClass, Name, RData, Record as Wire, RecordType};
use hickory_proto::serialize::binary::{BinDecodable, BinDecoder, BinEncodable, BinEncoder};
use nbk_driver::{Error, Result, async_trait};

/// How far two clocks may be apart, in seconds.
const FUDGE: u16 = 300;

/// Something that can sign with the key and does not give it away.
#[async_trait]
pub trait Signs: Send + Sync {
    /// The name both sides know the key by.
    fn name(&self) -> &Name;
    /// HMAC with SHA-256.
    async fn mac(&self, bytes: &[u8]) -> Result<Vec<u8>>;
}

/// The signature at the end of a message, and where it begins.
pub(crate) struct Signature {
    pub key: Name,
    pub tsig: TSIG,
    begins: usize,
}

fn broken(e: impl ToString) -> Error {
    Error::Unavailable {
        what: format!("the other name server ({})", e.to_string()),
    }
}

/// Finds the signature of a message, which has to be the very last thing in it.
pub(crate) fn signature(bytes: &[u8]) -> Result<Option<Signature>> {
    let mut decoder = BinDecoder::new(bytes);
    let header = Header::read(&mut decoder).map_err(broken)?;
    let counts = header.counts;
    for _ in 0..counts.queries {
        hickory_proto::op::Query::read(&mut decoder).map_err(broken)?;
    }
    let all = [counts.answers, counts.authorities, counts.additionals];
    let all: usize = all.into_iter().map(usize::from).sum();
    for left in (0..all).rev() {
        let begins = decoder.index();
        let one = Wire::read(&mut decoder).map_err(broken)?;
        if left == 0
            && counts.additionals > 0
            && one.dns_class == DNSClass::ANY
            // The only part that is not signed, so nothing may be hidden there.
            && one.ttl == 0
            && let RData::TSIG(tsig) = one.data
        {
            return Ok(Some(Signature {
                key: one.name.to_lowercase(),
                tsig,
                begins,
            }));
        }
    }
    Ok(None)
}

/// What is signed: what came before, the message without its signature, and
/// something about the signature itself.
fn signed(before: &[u8], message: &[u8], sig: &TSIG, key: &Name, first: bool) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(before.len() + message.len() + 128);
    out.extend_from_slice(before);
    out.extend_from_slice(message);
    if first {
        let mut about = Vec::new();
        let mut encoder = BinEncoder::new(&mut about);
        sig.emit_tsig_for_mac(&mut encoder, key).map_err(broken)?;
        out.extend(about);
    } else {
        out.extend_from_slice(&sig.time.to_be_bytes()[2..]);
        out.extend_from_slice(&sig.fudge.to_be_bytes());
    }
    Ok(out)
}

/// A signature from before, as it goes into the next one.
fn chained(mac: &[u8]) -> Vec<u8> {
    let long = u16::try_from(mac.len()).unwrap_or_default();
    [&long.to_be_bytes()[..], mac].concat()
}

/// One talk between two servers, in which each signature covers the one before.
pub(crate) struct Talk<'a> {
    key: &'a dyn Signs,
    /// What the next signature begins with.
    before: Vec<u8>,
    /// The next one is the first answer, or a question.
    first: bool,
}

impl<'a> Talk<'a> {
    pub fn new(key: &'a dyn Signs) -> Self {
        Self {
            key,
            before: Vec::new(),
            first: true,
        }
    }

    /// Signs a message, and gives what goes over the wire. `now` is in seconds.
    pub async fn sign(&mut self, message: &Message, now: u64) -> Result<Vec<u8>> {
        let mut bytes = message.to_vec().map_err(broken)?;
        let sig = TSIG::new(
            TsigAlgorithm::HmacSha256,
            now,
            FUDGE,
            Vec::new(),
            message.metadata.id,
            None,
            Vec::new(),
        );
        let name = self.key.name().to_lowercase();
        let what = signed(&self.before, &bytes, &sig, &name, self.first)?;
        let mac = self.key.mac(&what).await?;
        self.before = chained(&mac);
        // Whatever goes back after a question is the first answer.
        self.first = message.metadata.message_type == MessageType::Query;
        append(&mut bytes, &name, sig.set_mac(mac))?;
        Ok(bytes)
    }

    /// Checks a message with a signature. The error is what to tell the other
    /// side.
    pub async fn check(
        &mut self,
        bytes: &[u8],
        sig: &Signature,
        now: u64,
    ) -> std::result::Result<(), TsigError> {
        // Some write the name of a key with a dot at the end, and some do not.
        if !sig.key.eq_ignore_root(self.key.name())
            || sig.tsig.algorithm != TsigAlgorithm::HmacSha256
        {
            return Err(TsigError::BadKey);
        }
        let mut message = bytes[..sig.begins].to_vec();
        // As it was before the signature came to it.
        message[..2].copy_from_slice(&sig.tsig.oid.to_be_bytes());
        let more = u16::from_be_bytes([message[10], message[11]]);
        message[10..12].copy_from_slice(&more.saturating_sub(1).to_be_bytes());
        let what = signed(&self.before, &message, &sig.tsig, &sig.key, self.first);
        let what = what.map_err(|_| TsigError::BadSig)?;
        let mac = self.key.mac(&what).await;
        let mac = mac.map_err(|_| TsigError::BadKey)?;
        if !is_same(&mac, &sig.tsig.mac) {
            return Err(TsigError::BadSig);
        }
        // Only now, because the time could be made up as well.
        if now.abs_diff(sig.tsig.time) > u64::from(sig.tsig.fudge.min(FUDGE)) {
            return Err(TsigError::BadTime);
        }
        self.before = chained(&mac);
        let is_answer = bytes[2] & 0x80 != 0;
        self.first = !is_answer;
        Ok(())
    }

    /// Takes a message without a signature into the next one, as some servers sign
    /// only now and then in a long answer.
    pub fn pass(&mut self, bytes: &[u8]) {
        self.before.extend_from_slice(bytes);
    }
}

/// Compares without telling by the time it takes how much was right.
fn is_same(one: &[u8], other: &[u8]) -> bool {
    let differ = one.iter().zip(other).fold(0, |sum, (a, b)| sum | (a ^ b));
    one.len() == other.len() && differ == 0
}

fn append(bytes: &mut Vec<u8>, key: &Name, sig: TSIG) -> Result<()> {
    let record = make_tsig_record(key.clone(), sig);
    let mut last = Vec::new();
    let mut encoder = BinEncoder::new(&mut last);
    record.emit(&mut encoder).map_err(broken)?;
    bytes.extend(last);
    let more = u16::from_be_bytes([bytes[10], bytes[11]]).saturating_add(1);
    bytes[10..12].copy_from_slice(&more.to_be_bytes());
    Ok(())
}

/// Says no to a signature: which one, and why. Without a signature of its own,
/// because there is no key both sides know.
pub(crate) fn refuse(message: &Message, sig: &Signature, why: TsigError) -> Result<Vec<u8>> {
    let mut bytes = message.to_vec().map_err(broken)?;
    let answer = TSIG::new(
        sig.tsig.algorithm.clone(),
        sig.tsig.time,
        FUDGE,
        Vec::new(),
        message.metadata.id,
        Some(why),
        Vec::new(),
    );
    append(&mut bytes, &sig.key, answer)?;
    Ok(bytes)
}

/// Whether a question is for all of a domain.
pub(crate) fn wants_all(kind: RecordType) -> bool {
    matches!(kind, RecordType::AXFR | RecordType::IXFR)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use hickory_proto::op::Query;
    use hmac::{Hmac, KeyInit, Mac};

    pub(crate) struct Key(pub Name, pub &'static [u8]);

    impl Key {
        pub(crate) fn new(name: &str, secret: &'static [u8]) -> Self {
            Self(Name::from_ascii(name).unwrap(), secret)
        }
    }

    #[async_trait]
    impl Signs for Key {
        fn name(&self) -> &Name {
            &self.0
        }
        async fn mac(&self, bytes: &[u8]) -> Result<Vec<u8>> {
            let mut mac = Hmac::<sha2::Sha256>::new_from_slice(self.1).unwrap();
            mac.update(bytes);
            Ok(mac.finalize().into_bytes().to_vec())
        }
    }

    fn question() -> Message {
        let mut message = Message::query();
        let name = Name::from_ascii("example.test.").unwrap();
        message.add_query(Query::query(name, RecordType::AXFR));
        message
    }

    async fn check(key: &Key, bytes: &[u8], now: u64) -> std::result::Result<(), TsigError> {
        let sig = signature(bytes).unwrap().expect("a signature");
        Talk::new(key).check(bytes, &sig, now).await
    }

    #[tokio::test]
    async fn only_the_same_key_the_same_bytes_and_the_same_time_fit() {
        let key = Key::new("home.", b"a secret");
        let bytes = Talk::new(&key).sign(&question(), 1000).await.unwrap();
        // It is a message like any other to whoever reads it.
        let read = Message::from_vec(&bytes).unwrap();
        assert_eq!(read.queries, question().queries);
        assert_eq!(check(&key, &bytes, 1000 + 299).await, Ok(()));
        assert_eq!(check(&key, &bytes, 1301).await, Err(TsigError::BadTime));
        assert_eq!(check(&key, &bytes, 1).await, Err(TsigError::BadTime));
        let other = Key::new("home.", b"another");
        assert_eq!(check(&other, &bytes, 1000).await, Err(TsigError::BadSig));
        let other = Key::new("away.", b"a secret");
        assert_eq!(check(&other, &bytes, 1000).await, Err(TsigError::BadKey));
        for at in 12..bytes.len() - 32 {
            let mut changed = bytes.clone();
            changed[at] ^= 1;
            // Some changes make it unreadable, and none may pass.
            if let Ok(Some(sig)) = signature(&changed) {
                let checked = Talk::new(&key).check(&changed, &sig, 1000).await;
                // The letters of the key's name may be large or small.
                assert!(checked.is_err() || sig.key == *key.name(), "byte {at}");
                assert!(checked.is_err(), "byte {at}");
            }
        }
        assert!(signature(&question().to_vec().unwrap()).unwrap().is_none());
        for cut in 0..bytes.len() {
            let _ = signature(&bytes[..cut]);
        }
    }

    #[tokio::test]
    async fn each_answer_covers_the_ones_before() {
        let key = Key::new("home.", b"a secret");
        let (mut asks, mut answers) = (Talk::new(&key), Talk::new(&key));
        let bytes = asks.sign(&question(), 5000).await.unwrap();
        let sig = signature(&bytes).unwrap().unwrap();
        answers.check(&bytes, &sig, 5000).await.unwrap();
        let mut sent = Vec::new();
        for _ in 0..3 {
            let answer = question().into_response();
            sent.push(answers.sign(&answer, 5001).await.unwrap());
        }
        for bytes in &sent {
            let sig = signature(bytes).unwrap().unwrap();
            asks.check(bytes, &sig, 5002).await.unwrap();
        }
        // Leaving one out is noticed.
        let mut asks = Talk::new(&key);
        asks.sign(&question(), 5000).await.unwrap();
        let sig = signature(&sent[1]).unwrap().unwrap();
        assert!(asks.check(&sent[1], &sig, 5002).await.is_err());
    }
}
