//! When a domain runs out, as its registry says (RDAP). The registry of an ending
//! is on a list that IANA keeps. Nobody else is asked, and only when somebody
//! wanted to know.

use nbk_driver::{Ask, Body, Cx, Error, Result, Value};
use tokio::io::AsyncReadExt;

/// Which registry knows which ending.
const LIST: &str = "https://data.iana.org/rdap/dns.json";
/// The most that either of them may say, in bytes.
const MOST: u64 = 2 << 20;

/// What a registry says about a domain.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Known {
    /// The last day, as `2027-06-30`.
    pub runs_out: Option<String>,
    /// Where it was bought.
    pub registrar: Option<String>,
}

async fn get(cx: &Cx, path: String, what: &str) -> Result<Option<Value>> {
    let gone = || Error::Unavailable { what: what.into() };
    let ask = Ask {
        method: "GET".into(),
        path,
        query: String::new(),
        headers: vec![(
            "accept".into(),
            "application/rdap+json, application/json".into(),
        )],
        body: Body::empty(),
    };
    let mut answer = cx.fetch_public(ask, MOST).await?;
    match answer.status {
        200 => {}
        404 => return Ok(None),
        _ => return Err(gone()),
    }
    let mut bytes = Vec::new();
    let read = answer.body.from.read_to_end(&mut bytes).await;
    read.map_err(|_| gone())?;
    serde_json::from_slice(&bytes).map(Some).map_err(|_| gone())
}

/// The registry of a domain, from the list. The longest ending counts.
fn registry(list: &Value, domain: &str) -> Option<String> {
    let mut found: Option<(usize, &str)> = None;
    for service in list.get("services")?.as_array()? {
        let endings = service.get(0)?.as_array()?.iter();
        for ending in endings.filter_map(Value::as_str) {
            let fits = domain.ends_with(&format!(".{}", ending.to_lowercase()));
            let urls = service.get(1)?.as_array()?.iter();
            let url = urls
                .filter_map(Value::as_str)
                .find(|url| url.starts_with("https://"));
            if let (true, Some(url)) = (fits, url)
                && found.is_none_or(|(long, _)| ending.len() > long)
            {
                found = Some((ending.len(), url));
            }
        }
    }
    found.map(|(_, url)| format!("{}/", url.trim_end_matches('/')))
}

fn read(said: &Value) -> Known {
    let list = |value: &Value, field: &str| {
        let list = value.get(field).and_then(Value::as_array);
        list.cloned().unwrap_or_default()
    };
    let is = |value: &Value, field: &str, what: &str| {
        value.get(field).and_then(Value::as_str) == Some(what)
    };
    let ends = list(said, "events");
    let ends = ends.iter().find(|one| is(one, "eventAction", "expiration"));
    let day = ends.and_then(|one| one.get("eventDate")?.as_str()?.get(..10));
    let day = day.filter(|day| day.parse::<jiff::civil::Date>().is_ok());
    let sold = list(said, "entities").into_iter().find(|one| {
        let roles = list(one, "roles");
        roles.iter().any(|role| role.as_str() == Some("registrar"))
    });
    // A card is a list of lines, each with a name, two things for programs and
    // the value.
    let name = sold.and_then(|one| {
        let card = one.get("vcardArray")?.get(1)?.as_array()?.clone();
        let line = card.iter().find(|line| line.get(0) == Some(&"fn".into()))?;
        let name: String = line.get(3)?.as_str()?.chars().take(100).collect();
        let name = name.replace(char::is_control, " ");
        Some(name.trim().to_owned()).filter(|name| !name.is_empty())
    });
    Known {
        runs_out: day.map(str::to_owned),
        registrar: name,
    }
}

/// Asks. `domain` is in small letters, without a dot at the end.
pub(crate) async fn ask(cx: &Cx, domain: &str) -> Result<Known> {
    let by_hand = |why: String| {
        let why = format!("{why}. Enter it by hand");
        Err(Error::bad_input("runs_out", why))
    };
    let ending = domain.rsplit('.').next().unwrap_or_default().to_owned();
    let list = get(cx, LIST.into(), "the list of registries").await?;
    let Some(registry) = list.and_then(|list| registry(&list, domain)) else {
        return by_hand(format!(
            "The registry of .{ending} does not say this to programs"
        ));
    };
    let what = format!("the registry of .{ending}");
    let Some(said) = get(cx, format!("{registry}domain/{domain}"), &what).await? else {
        return by_hand(format!("The registry of .{ending} does not know {domain}"));
    };
    let known = read(&said);
    match known.runs_out {
        Some(_) => Ok(known),
        None => by_hand(format!(
            "The registry of .{ending} does not say when it runs out"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nbk_driver::json;

    #[test]
    fn finds_the_registry_of_the_longest_ending() {
        let list = json!({ "services": [
            [["org", "ngo"], ["http://plain.test/", "https://org.test/rdap"]],
            [["co.uk"], ["https://couk.test/"]],
            [["uk"], ["https://uk.test/"]],
            [["bad"], ["http://plain.test/"]],
        ] });
        let of = |domain| registry(&list, domain);
        assert_eq!(of("example.org").unwrap(), "https://org.test/rdap/");
        assert_eq!(of("example.co.uk").unwrap(), "https://couk.test/");
        assert_eq!(of("example.uk").unwrap(), "https://uk.test/");
        assert_eq!((of("example.bad"), of("example.xorg")), (None, None));
        assert_eq!(
            registry(&json!({ "services": [1, [2]] }), "example.org"),
            None
        );
    }

    #[test]
    fn reads_what_a_registry_says() {
        let said = json!({
            "events": [
                { "eventAction": "registration", "eventDate": "2001-02-03T00:00:00Z" },
                { "eventAction": "expiration", "eventDate": "2027-06-30T04:00:00Z" },
            ],
            "entities": [
                { "roles": ["technical"] },
                { "roles": ["registrar"], "vcardArray": ["vcard", [
                    ["version", {}, "text", "4.0"],
                    ["fn", {}, "text", "Names and Sons\nLtd"],
                ]] },
            ],
        });
        let known = read(&said);
        assert_eq!(known.runs_out.as_deref(), Some("2027-06-30"));
        assert_eq!(known.registrar.as_deref(), Some("Names and Sons Ltd"));
        for odd in [
            json!(null),
            json!([]),
            json!({ "events": 1, "entities": [{ "roles": ["registrar"] }] }),
            json!({ "events": [{ "eventAction": "expiration", "eventDate": "someday, soon" }] }),
            json!({ "events": [{ "eventAction": "expiration", "eventDate": "ü" }] }),
        ] {
            assert_eq!(read(&odd), Known::default(), "{odd}");
        }
    }
}
