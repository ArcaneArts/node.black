//! A web server with files behind it.

use super::disk::{Disk, Inside, No, Thing, tidy};
use super::web::{Asked, Says, part, web};
use super::{PASSWORD, Running, USER};
use crate::words::{from_an_address, in_an_address, join};

/// Where the files begin on it, as with most such servers.
pub const BASE: &str = "remote/files";

/// Starts a server with this disk.
pub async fn dav(disk: Disk) -> std::io::Result<Running> {
    dav_at(disk, 0).await
}

/// The same on a port of one's own.
pub async fn dav_at(disk: Disk, port: u16) -> std::io::Result<Running> {
    web(port, move |asked| disk.now().answer(&asked)).await
}

fn why(no: No) -> Says {
    Says::only(match no {
        No::Missing => 409,
        No::There => 405,
        No::NotEmpty => 500,
    })
}

fn time(written: u32) -> String {
    let at = jiff::Timestamp::from_second(written.into()).unwrap_or_default();
    at.strftime("%a, %d %b %Y %H:%M:%S GMT").to_string()
}

impl Thing {
    /// The mark that stands for its contents.
    fn tag(&self) -> String {
        format!(
            "\"{:x}-{:x}\"",
            self.written,
            self.bytes.as_ref().map_or(0, Vec::len)
        )
    }
}

impl Inside {
    fn answer(&mut self, asked: &Asked) -> Says {
        // `sam:correct horse battery`
        let right = "Basic c2FtOmNvcnJlY3QgaG9yc2UgYmF0dGVyeQ==";
        debug_assert_eq!((USER, PASSWORD), ("sam", "correct horse battery"));
        if asked.header("authorization") != Some(right) {
            return Says::only(401).header("www-authenticate", "Basic realm=\"files\"");
        }
        let its = |path: &str| {
            let path = tidy(&from_an_address(path));
            let rest = path.strip_prefix(BASE)?;
            (rest.is_empty() || rest.starts_with('/')).then(|| tidy(rest))
        };
        let Some(at) = its(&asked.path) else {
            return Says::only(404);
        };
        let now = self.get(&at);
        if let Err(says) = self.may(asked, now.as_ref()) {
            return says;
        }
        match (&*asked.method, now) {
            // Not the top itself, which may be a real folder.
            ("DELETE" | "MOVE", _) if at.is_empty() => Says::only(403),
            ("PROPFIND", None) => Says::only(404),
            ("PROPFIND", Some(thing)) => {
                self.describe(&at, &thing, asked.header("depth") == Some("1"))
            }
            (
                "GET",
                Some(Thing {
                    bytes: Some(bytes),
                    written,
                    mode,
                }),
            ) => {
                let mut says = part(asked, &bytes);
                says.breaks = self.breaks(says.body.len());
                let thing = Thing {
                    bytes: Some(bytes),
                    written,
                    mode,
                };
                match self.is_old {
                    true => says,
                    false => says.header("etag", thing.tag()),
                }
            }
            ("PUT", _) => match self.write(&at, asked.body.clone()) {
                Ok(()) => Says::only(201),
                Err(no) => why(no),
            },
            ("MKCOL", _) => match self.make_folder(&at) {
                Ok(()) => Says::only(201),
                Err(no) => why(no),
            },
            // Unlike the others, this one takes everything along.
            ("DELETE", Some(_)) => {
                self.remove_all(&at);
                Says::only(204)
            }
            ("MOVE", Some(_)) => {
                let to = asked.header("destination").unwrap_or_default();
                let to = to
                    .split_once("://")
                    .map_or(to, |(_, rest)| rest.find('/').map_or("", |at| &rest[at..]));
                let Some(to) = its(to) else {
                    return Says::only(502);
                };
                let over = asked.header("overwrite") != Some("F");
                match self.rename(&at, &to, over) {
                    Ok(()) => Says::only(201),
                    Err(No::There) => Says::only(412),
                    Err(no) => why(no),
                }
            }
            ("GET" | "MOVE" | "DELETE", _) => Says::only(404),
            _ => Says::only(405),
        }
    }

    fn may(&self, asked: &Asked, now: Option<&Thing>) -> Result<(), Says> {
        let fits = match (asked.header("if-match"), asked.header("if-none-match")) {
            _ if self.is_old => true,
            (Some(tag), _) => now.is_some_and(|now| now.tag() == tag),
            (_, Some("*")) => now.is_none(),
            _ => true,
        };
        fits.then_some(()).ok_or_else(|| Says::only(412))
    }

    fn describe(&self, at: &str, thing: &Thing, inside: bool) -> Says {
        let one = |at: &str, thing: &Thing| {
            let way = in_an_address(&join(BASE, at), true);
            let way = way.trim_end_matches('/');
            let (end, mut props) = match &thing.bytes {
                None => (
                    "/",
                    "<d:resourcetype><d:collection/></d:resourcetype>".to_owned(),
                ),
                Some(bytes) => {
                    let bytes = bytes.len();
                    let kind = "<d:resourcetype/>";
                    (
                        "",
                        format!("{kind}<d:getcontentlength>{bytes}</d:getcontentlength>"),
                    )
                }
            };
            props += &format!(
                "<d:getlastmodified>{}</d:getlastmodified>",
                time(thing.written)
            );
            if !self.is_old {
                let tag = thing.tag().replace('"', "&quot;");
                props += &format!("<d:getetag>{tag}</d:getetag>");
            }
            format!(
                "<d:response><d:href>/{way}{end}</d:href><d:propstat><d:prop>{props}</d:prop>\
                 <d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>"
            )
        };
        let mut all = one(at, thing);
        if inside {
            for (name, thing) in self.list(at).unwrap_or_default() {
                all += &one(&join(at, &name), &thing);
            }
        }
        let head = "<?xml version=\"1.0\"?><d:multistatus xmlns:d=\"DAV:\">";
        Says::with(207, format!("{head}{all}</d:multistatus>"))
    }
}
