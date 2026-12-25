//! How S3 knows who is asking: every question is signed, and the secret itself is
//! never sent. The core does the one step that needs the secret, so this never has
//! it. See <https://docs.aws.amazon.com/AmazonS3/latest/API/sig-v4-header-based-auth.html>.

use crate::words::in_an_address;
use hmac::{Hmac, KeyInit, Mac};
use nbk_driver::{Error, Result};
use sha2::{Digest, Sha256};

/// Says that the body is not part of the signature. Only where nobody on the way
/// can change it.
pub const UNSIGNED: &str = "UNSIGNED-PAYLOAD";

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn hash(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn mac(key: &[u8], message: &str) -> Result<Vec<u8>> {
    let mac = Hmac::<Sha256>::new_from_slice(key);
    let mut mac = mac.map_err(|e| Error::broken(e.to_string()))?;
    mac.update(message.as_bytes());
    Ok(mac.finalize().into_bytes().to_vec())
}

/// A question that is about to be signed.
pub struct Unsigned<'a> {
    pub method: &'a str,
    pub host: &'a str,
    /// Written for an address already.
    pub path: &'a str,
    /// Not written for an address yet.
    pub query: &'a [(&'a str, String)],
    /// In lowercase, with those that begin with `x-amz-`.
    pub headers: &'a [(String, String)],
    /// The hash of the body, or [`UNSIGNED`].
    pub body: &'a str,
}

/// The query as it is sent and signed: written for an address, and sorted.
pub fn query(all: &[(&str, String)]) -> String {
    let one = |(name, value): &(&str, String)| {
        format!(
            "{}={}",
            in_an_address(name, false),
            in_an_address(value, false)
        )
    };
    let mut all: Vec<_> = all.iter().map(one).collect();
    all.sort_unstable();
    all.join("&")
}

/// The header that says who asks. `day_key` is what the core made of the secret for
/// this one day.
pub fn authorization(
    it: &Unsigned<'_>,
    stamp: &str,
    region: &str,
    user: &str,
    day_key: &[u8],
) -> Result<String> {
    let mut headers: Vec<(String, String)> = it.headers.to_vec();
    headers.push(("host".into(), it.host.into()));
    headers.sort_unstable();
    let names: Vec<_> = headers.iter().map(|(name, _)| name.as_str()).collect();
    let names = names.join(";");
    let headers: String = headers
        .iter()
        .map(|(name, value)| format!("{name}:{}\n", value.trim()))
        .collect();
    let canonical = format!(
        "{}\n{}\n{}\n{headers}\n{names}\n{}",
        it.method,
        it.path,
        query(it.query),
        it.body
    );
    let day = &stamp[..8];
    let scope = format!("{day}/{region}/s3/aws4_request");
    let to_sign = format!(
        "AWS4-HMAC-SHA256\n{stamp}\n{scope}\n{}",
        hash(canonical.as_bytes())
    );
    let key = mac(day_key, region)?;
    let key = mac(&mac(&key, "s3")?, "aws4_request")?;
    let signature = hex(&mac(&key, &to_sign)?);
    Ok(format!(
        "AWS4-HMAC-SHA256 Credential={user}/{scope},SignedHeaders={names},Signature={signature}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The example that Amazon gives in its own documentation.
    #[test]
    fn signs_like_amazon_says() {
        let secret = "AWS4wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY";
        let day_key = mac(secret.as_bytes(), "20130524").unwrap();
        let headers = [
            ("range".to_owned(), "bytes=0-9".to_owned()),
            ("x-amz-content-sha256".into(), hash(b"")),
            ("x-amz-date".into(), "20130524T000000Z".into()),
        ];
        let get = Unsigned {
            method: "GET",
            host: "examplebucket.s3.amazonaws.com",
            path: "/test.txt",
            query: &[],
            headers: &headers,
            body: &hash(b""),
        };
        let user = "AKIAIOSFODNN7EXAMPLE";
        let signed = authorization(&get, "20130524T000000Z", "us-east-1", user, &day_key);
        let signature = "f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41";
        assert_eq!(
            signed.unwrap(),
            format!(
                "AWS4-HMAC-SHA256 Credential={user}/20130524/us-east-1/s3/aws4_request,\
                 SignedHeaders=host;range;x-amz-content-sha256;x-amz-date,Signature={signature}"
            )
        );
        // And one with a query.
        let list = Unsigned {
            path: "/",
            query: &[("prefix", "J".into()), ("max-keys", "2".into())],
            headers: &headers[1..],
            ..get
        };
        let signed = authorization(&list, "20130524T000000Z", "us-east-1", user, &day_key);
        let signature = "34b48302e7b5fa45bde8084f4b7868a86f0a534bc59db6670ed5711ef69dc6f7";
        assert!(signed.unwrap().ends_with(signature));
    }
}
