//! Files on a web server, over WebDAV: Nextcloud, ownCloud, many boxes at home, and
//! Apache or nginx. See <https://www.rfc-editor.org/rfc/rfc4918>.

use crate::Speaks;
use crate::http::{self, Question, no, silent};
use crate::settings::Place;
use crate::words::{from_an_address, in_an_address, join, split, web};
use nbk_driver::{
    Answer, Body, Cx, Error, FileThere, Listed, Over, Put, Result, Seen, There, async_trait,
};
use roxmltree::{Document, Node};

const ASK: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<propfind xmlns="DAV:"><prop><resourcetype/><getcontentlength/><getlastmodified/><getetag/></prop></propfind>"#;

pub struct Dav<'a> {
    pub cx: &'a Cx,
    pub place: &'a Place,
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let all = three
            .iter()
            .fold(0_u32, |all, byte| all << 8 | u32::from(*byte));
        let all = all << (8 * (3 - three.len()));
        for n in 0..4 {
            out.push(match n <= three.len() {
                true => char::from(LETTERS[(all >> (18 - 6 * n) & 63) as usize]),
                false => '=',
            });
        }
    }
    out
}

fn child<'a, 'i>(node: Node<'a, 'i>, tag: &str) -> Option<Node<'a, 'i>> {
    let is = |n: &Node<'_, '_>| n.has_tag_name(("DAV:", tag));
    node.children().find(is)
}

/// One thing in an answer, with the whole way to it.
struct Found {
    way: String,
    /// `None` if the server only says that it cannot tell, such as about something
    /// that nobody may look at.
    there: Option<There>,
    /// It has a mark for its contents, so a server can compare it.
    marked: bool,
}

/// Reads the answer to a question about a folder.
fn read(text: &str) -> Result<Vec<Found>> {
    let doc = Document::parse(text).map_err(|_| no("server", "this is no WebDAV server"))?;
    let root = doc.root_element();
    if !root.has_tag_name(("DAV:", "multistatus")) {
        return Err(no("server", "this is no WebDAV server"));
    }
    let mut out = Vec::new();
    for one in root
        .children()
        .filter(|n| n.has_tag_name(("DAV:", "response")))
    {
        let Some(href) = child(one, "href").and_then(|n| n.text()) else {
            continue;
        };
        // Some give the whole address, and some only the way.
        let href = href.trim();
        let way = match href.split_once("://") {
            Some((_, rest)) => rest.find('/').map_or("/", |at| &rest[at..]),
            None => href,
        };
        let way = from_an_address(way).trim_matches('/').to_owned();
        // What a server does not know stands in a part of its own.
        let fine = |n: &Node<'_, '_>| {
            let status = child(*n, "status").and_then(|n| n.text()).unwrap_or("200");
            status.contains("200")
        };
        let stats = one
            .children()
            .filter(|n| n.has_tag_name(("DAV:", "propstat")));
        let Some(props) = stats.filter(fine).find_map(|n| child(n, "prop")) else {
            let said = one
                .descendants()
                .filter(|n| n.has_tag_name(("DAV:", "status")));
            let said: Vec<_> = said.filter_map(|n| n.text()).collect();
            // It went while the list was made, or the answer says nothing at all.
            let is_gone = said.iter().all(|s| s.contains("404") || s.contains("410"));
            if !is_gone {
                out.push(Found {
                    way,
                    there: None,
                    marked: false,
                });
            }
            continue;
        };
        let said = |name: &str| child(props, name).and_then(|n| n.text()).map(str::trim);
        let is_folder =
            child(props, "resourcetype").is_some_and(|kind| child(kind, "collection").is_some());
        let name = split(&way).1.to_owned();
        let mark = said("getetag").filter(|mark| !mark.is_empty() && !mark.starts_with("W/"));
        let bytes = said("getcontentlength")
            .and_then(|n| n.parse().ok())
            .unwrap_or_default();
        let version = match mark {
            Some(mark) => mark.to_owned(),
            None => format!("{bytes} {}", said("getlastmodified").unwrap_or_default()),
        };
        out.push(Found {
            there: Some(There {
                name,
                file: (!is_folder).then(|| FileThere {
                    bytes,
                    changed: said("getlastmodified").and_then(web),
                    version,
                }),
            }),
            way,
            marked: mark.is_some(),
        });
    }
    Ok(out)
}

impl Dav<'_> {
    fn url(&self, at: &str, folder: bool) -> String {
        let Place {
            secure,
            host,
            port,
            folder: base,
            ..
        } = self.place;
        let (scheme, usual) = if *secure {
            ("https", 443)
        } else {
            ("http", 80)
        };
        let host = if host.contains(':') {
            format!("[{host}]")
        } else {
            host.clone()
        };
        let port = if *port == usual {
            String::new()
        } else {
            format!(":{port}")
        };
        let way = in_an_address(join(base, at).trim_end_matches('/'), true);
        // Without the last one, some servers send us to where it has one.
        let end = if folder && !way.is_empty() { "/" } else { "" };
        format!("{scheme}://{host}{port}/{way}{end}")
    }

    async fn send(
        &self,
        method: &str,
        url: String,
        mut headers: Vec<(String, String)>,
        body: Body,
    ) -> Result<Answer> {
        if let Some(password) = self.cx.secret("password").await? {
            let both = base64(format!("{}:{password}", self.place.user).as_bytes());
            headers.push(("authorization".into(), format!("Basic {both}")));
        }
        let question = Question {
            method,
            url,
            headers,
            body,
        };
        http::ask(self.cx, question).await
    }

    /// Asks about one thing, or with `inside` also about all that is in it.
    async fn find(&self, at: &str, folder: bool, inside: bool) -> Result<Option<Vec<Found>>> {
        let headers = vec![
            ("depth".into(), if inside { "1" } else { "0" }.into()),
            (
                "content-type".into(),
                "application/xml; charset=utf-8".into(),
            ),
        ];
        let url = self.url(at, folder);
        let answer = self.send("PROPFIND", url, headers, Body::of(ASK)).await?;
        match answer.status {
            207 => Ok(Some(read(&http::text(answer).await?)?)),
            404 | 410 => Ok(None),
            200 | 405 | 501 => Err(no("server", "this is no WebDAV server")),
            status => Err(http::refused(status)),
        }
    }

    /// What is known about one thing, and whether the server can compare its mark.
    async fn one(&self, at: &str) -> Result<Option<(There, bool)>> {
        let found = self.find(at, false, false).await?;
        match found.and_then(|all| all.into_iter().next()) {
            None => Ok(None),
            Some(found) => match found.there {
                Some(there) => Ok(Some((there, found.marked))),
                None => Err(http::refused(403)),
            },
        }
    }

    /// Whether a file still is what somebody has seen.
    async fn still(&self, at: &str, version: &str) -> Result<Option<(There, bool)>> {
        let found = self.one(at).await?;
        let is = |(there, _): &(There, bool)| {
            let file = there.file.as_ref();
            file.is_some_and(|file| file.version == version)
        };
        Ok(found.filter(is))
    }
}

#[async_trait]
impl Speaks for Dav<'_> {
    async fn list(&self, at: &str, _next: Option<&str>) -> Result<Listed> {
        let found = self.find(at, true, true).await?;
        let found = found.ok_or_else(|| Error::not_found("the folder"))?;
        let own = join(&self.place.folder, at);
        // The folder itself is in the list as well. It is the one with the shortest
        // way, since a server may write the start of it in another way than we do. An
        // answer about nothing, not even the folder, does not say that it is empty.
        let shortest = found.iter().map(|one| one.way.len()).min();
        let shortest = shortest.ok_or_else(silent)?;
        let is_own = |one: &Found| one.way == own || one.way.len() == shortest;
        if let Some(own) = found.iter().find(|one| is_own(one)) {
            match &own.there {
                None => return Err(http::refused(403)),
                Some(there) if there.file.is_some() => {
                    return Err(Error::not_found("the folder"));
                }
                Some(_) => {}
            }
        }
        let mut listed = Listed::default();
        for one in found.into_iter().filter(|one| !is_own(one)) {
            match one.there {
                Some(there) => listed.things.push(there),
                None => listed.unsure.push(split(&one.way).1.to_owned()),
            }
        }
        Ok(listed)
    }

    async fn look(&self, at: &str) -> Result<Option<There>> {
        let name = split(at).1;
        Ok(self.one(at).await?.map(|(there, _)| There {
            name: name.to_owned(),
            ..there
        }))
    }

    async fn read(&self, at: &str, version: &str, from: u64) -> Result<Body> {
        let mut headers = vec![];
        if from > 0 {
            headers.push(("range".into(), format!("bytes={from}-")));
        }
        if version.starts_with('"') {
            headers.push(("if-match".into(), version.to_owned()));
        } else if self.still(at, version).await?.is_none() {
            return Err(Error::conflict("the file"));
        }
        let answer = self
            .send("GET", self.url(at, false), headers, Body::empty())
            .await?;
        match answer.status {
            200 | 206 | 416 => {
                let is = answer.header("etag").filter(|is| is.starts_with('"'));
                if version.starts_with('"') && is.is_some_and(|is| is != version) {
                    return Err(Error::conflict("the file"));
                }
                http::from_there(answer, from).await
            }
            status => Err(http::refused(status)),
        }
    }

    async fn write(&self, put: Put) -> Result<There> {
        let mut headers = vec![("content-type".into(), "application/octet-stream".into())];
        match &put.over {
            Over::Nothing => {
                if self.one(&put.at).await?.is_some() {
                    return Err(Error::conflict("the file"));
                }
                headers.push(("if-none-match".into(), "*".into()));
            }
            Over::Version(version) => {
                let Some((_, marked)) = self.still(&put.at, version).await? else {
                    return Err(Error::conflict("the file"));
                };
                if marked {
                    headers.push(("if-match".into(), version.clone()));
                }
            }
        }
        let mut body = put.from.open(0).await?;
        body.bytes = Some(put.bytes);
        let url = self.url(&put.at, false);
        let answer = self.send("PUT", url, headers, body).await?;
        match answer.status {
            200..=299 => {}
            // The folder is not there.
            409 => return Err(Error::not_found("the folder")),
            status => return Err(http::refused(status)),
        }
        let there = self.look(&put.at).await?.ok_or_else(silent)?;
        match &there.file {
            Some(file) if file.bytes == put.bytes => Ok(there),
            _ => Err(silent()),
        }
    }

    async fn make_folder(&self, at: &str) -> Result<()> {
        let url = self.url(at, true);
        let answer = self.send("MKCOL", url, vec![], Body::empty()).await?;
        match answer.status {
            200..=299 => Ok(()),
            405 => match self.one(at).await? {
                Some((there, _)) if there.file.is_none() => Ok(()),
                Some(_) => Err(Error::conflict("the folder")),
                None => Err(http::refused(405)),
            },
            409 => Err(Error::not_found("the folder")),
            status => Err(http::refused(status)),
        }
    }

    async fn rename(&self, from: &str, to: &str, what: Seen<'_>) -> Result<()> {
        let there = match what {
            Seen::File(version) => self.still(from, version).await?,
            Seen::Folder => {
                let found = self.one(from).await?;
                found.filter(|(there, _)| there.file.is_none())
            }
        };
        let (found, _) = there.ok_or_else(|| Error::not_found("it"))?;
        let is_folder = found.file.is_none();
        let headers = vec![
            ("destination".into(), self.url(to, is_folder)),
            ("overwrite".into(), "F".into()),
        ];
        let url = self.url(from, is_folder);
        let answer = self.send("MOVE", url, headers, Body::empty()).await?;
        match answer.status {
            200..=299 if answer.status != 207 => Ok(()),
            // Something in it did not move.
            207 => Err(no("file", "the server moved only a part of it")),
            409 => Err(Error::not_found("the folder")),
            status => Err(http::refused(status)),
        }
    }

    async fn remove(&self, at: &str, what: Seen<'_>) -> Result<()> {
        let mut headers = vec![];
        match what {
            Seen::File(version) => {
                let Some((there, marked)) = self.one(at).await? else {
                    return Ok(());
                };
                if there.file.is_none_or(|file| file.version != version) {
                    return Err(Error::conflict("the file"));
                }
                if marked {
                    headers.push(("if-match".into(), version.to_owned()));
                }
            }
            // Removing a folder takes everything in it along, so this looks first.
            Seen::Folder => match self.list(at, None).await {
                // Nothing, or a file by now.
                Err(Error::NotFound { .. }) => {
                    return match self.one(at).await? {
                        None => Ok(()),
                        Some(_) => Err(Error::conflict("the folder")),
                    };
                }
                listed => {
                    let listed = listed?;
                    if !listed.things.is_empty() || !listed.unsure.is_empty() {
                        return Err(Error::conflict("the folder"));
                    }
                }
            },
        }
        let url = self.url(at, what == Seen::Folder);
        let answer = self.send("DELETE", url, headers, Body::empty()).await?;
        match answer.status {
            200..=299 if answer.status != 207 => Ok(()),
            404 | 410 => Ok(()),
            status => Err(http::refused(status)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_base64() {
        for (plain, coded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("sam:ü", "c2FtOsO8"),
        ] {
            assert_eq!(base64(plain.as_bytes()), coded);
        }
    }

    #[test]
    fn reads_what_servers_say() {
        let all = read(
            r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:oc="http://owncloud.org/ns">
 <d:response><d:href>/dav/files/sam/</d:href><d:propstat><d:prop>
   <d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
   <d:propstat><d:prop><d:getcontentlength/></d:prop><d:status>HTTP/1.1 404 Not Found</d:status></d:propstat></d:response>
 <d:response><d:href>https://cloud.example.org/dav/files/sam/a%20b.txt</d:href><d:propstat><d:prop>
   <d:resourcetype/><d:getcontentlength>5</d:getcontentlength><d:getetag>"x1"</d:getetag>
   <d:getlastmodified>Thu, 24 Dec 2026 12:30:00 GMT</d:getlastmodified></d:prop>
   <d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
</d:multistatus>"#,
        );
        let all = all.unwrap();
        let there = |at: usize| all[at].there.as_ref().unwrap();
        assert_eq!((&*all[0].way, &there(0).file), ("dav/files/sam", &None));
        let file = there(1).file.as_ref().unwrap();
        assert_eq!(
            (&*there(1).name, file.bytes, &*file.version),
            ("a b.txt", 5, "\"x1\"")
        );
        assert!(read("<html/>").is_err());
        assert!(read("Welcome").is_err());
    }
}
