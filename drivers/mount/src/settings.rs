//! What somebody typed to connect a folder, and what that means.

use nbk_driver::{Error, Fields, Result, Tls, Value};

/// How we talk to the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// S3, and everything that speaks it.
    S3,
    /// Files over SSH.
    Sftp,
    /// Files on a web server.
    Dav,
    /// The old one, with encryption.
    Ftps,
    /// The old one, in the open. Only in a private network.
    Ftp,
}

pub const WAYS: [&str; 5] = ["s3", "sftp", "webdav", "ftps", "ftp"];

/// Where a connected folder is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub way: Way,
    pub host: String,
    pub port: u16,
    /// For S3 and WebDAV: whether it starts with `https`.
    pub secure: bool,
    /// The folder on that server, without a `/` at the end. For S3 the bucket, and
    /// perhaps the start of the keys in it.
    pub folder: String,
    pub user: String,
    /// Whether there is a key to sign in with, and a password for that key.
    pub key: bool,
    pub phrase: bool,
    pub region: String,
    /// The key that an SSH server showed.
    pub server_key: String,
    /// Whether a bucket keeps every version.
    pub versions: bool,
}

fn text(all: &Value, name: &str) -> String {
    let found = all.get(name).and_then(Value::as_str);
    found.unwrap_or_default().trim().to_owned()
}

fn yes(all: &Value, name: &str) -> bool {
    all.get(name).and_then(Value::as_bool) == Some(true)
}

impl Place {
    pub fn read(settings: &Value) -> Result<Self> {
        let way = match &*text(settings, "way") {
            "s3" => Way::S3,
            "sftp" => Way::Sftp,
            "webdav" => Way::Dav,
            "ftps" => Way::Ftps,
            "ftp" => Way::Ftp,
            _ => return Err(Error::bad_input("way", "say how to connect")),
        };
        let mut address = text(settings, "server");
        let mut region = text(settings, "region");
        if way == Way::S3 && address.is_empty() {
            // Amazon has one address for each region.
            if region.is_empty() {
                region = "us-east-1".into();
            }
            address = format!("https://s3.{region}.amazonaws.com");
        }
        let Address {
            secure,
            host,
            port,
            path,
        } = Address::read(way, &address)?;
        let folder = text(settings, "folder");
        let folder = match way {
            // The address can have a part of the way in it, and the folder the rest.
            Way::Dav => [&*path, &*folder]
                .map(|part| part.trim_matches('/'))
                .join("/"),
            // From the top, or from wherever that server lets somebody in.
            _ if folder.is_empty() => path,
            _ => folder,
        };
        let folder = match way {
            Way::S3 | Way::Dav => folder.trim_matches('/').to_owned(),
            _ if folder.starts_with('/') && folder.trim_matches('/').is_empty() => "/".into(),
            _ => folder.trim_end_matches('/').to_owned(),
        };
        if way == Way::S3 && folder.is_empty() {
            return Err(Error::bad_input("folder", "needs the name of a bucket"));
        }
        if folder.split('/').any(|part| part == "..") {
            return Err(Error::bad_input("folder", "cannot have .. in it"));
        }
        if folder.chars().any(char::is_control) {
            return Err(Error::bad_input("folder", "has invisible characters in it"));
        }
        let user = text(settings, "user");
        if user.chars().any(char::is_control) {
            return Err(Error::bad_input("user", "has invisible characters in it"));
        }
        Ok(Self {
            way,
            host,
            port,
            secure,
            folder,
            user,
            key: yes(settings, "has_key"),
            phrase: yes(settings, "has_phrase"),
            region,
            server_key: text(settings, "server_key"),
            versions: yes(settings, "versions"),
        })
    }

    /// The same text for the same folder, whoever connects to it.
    pub fn is(&self) -> String {
        let Self {
            way, host, port, ..
        } = self;
        let way = WAYS[*way as usize];
        // From the folder of a person, it is theirs.
        let relative = matches!(way, "sftp" | "ftp" | "ftps") && !self.folder.starts_with('/');
        let whose = if relative { &*self.user } else { "" };
        format!("{way}://{whose}@{host}:{port}/{}", self.folder)
    }

    /// The bucket, and what every key in this folder starts with: nothing, or
    /// something with a `/` at the end.
    pub fn bucket(&self) -> (&str, String) {
        match self.folder.split_once('/') {
            Some((bucket, rest)) => (bucket, format!("{}/", rest.trim_matches('/'))),
            None => (&self.folder, String::new()),
        }
    }

    /// The whole path of something on the server, for SFTP and FTP.
    pub fn path(&self, at: &str) -> String {
        match (&*self.folder, at) {
            ("", "") => ".".into(),
            ("", at) => at.into(),
            (folder, "") => folder.into(),
            ("/", at) => format!("/{at}"),
            (folder, at) => format!("{folder}/{at}"),
        }
    }

    /// How the first connection is protected.
    pub fn tls(&self) -> Tls {
        match (self.way, self.port) {
            (Way::Ftps, 990) => Tls::Always,
            (Way::Ftps, _) => Tls::Later,
            _ => Tls::Never,
        }
    }
}

struct Address {
    secure: bool,
    host: String,
    port: u16,
    path: String,
}

impl Address {
    /// Reads `nas.home`, `nas.home:2222`, `[fd12::1]:22` or a whole web address.
    fn read(way: Way, text: &str) -> Result<Self> {
        let wrong = |why: &str| Error::bad_input("server", why);
        if text.is_empty() {
            return Err(wrong("needs the name or the address of a server"));
        }
        let (scheme, rest) = match text.split_once("://") {
            Some((scheme, rest)) => (scheme.to_ascii_lowercase(), rest),
            None => (String::new(), text),
        };
        let is_web = matches!(way, Way::S3 | Way::Dav);
        let secure = match (&*scheme, way) {
            ("" | "https" | "davs", Way::S3 | Way::Dav) => true,
            ("http" | "dav", Way::S3 | Way::Dav) => false,
            ("" | "sftp" | "ssh", Way::Sftp) => true,
            ("" | "ftp" | "ftps" | "ftpes", Way::Ftps) => true,
            ("" | "ftp", Way::Ftp) => false,
            _ => return Err(wrong("starts with something else than was chosen")),
        };
        let (host, path) = match rest.find('/') {
            Some(at) => rest.split_at(at),
            None => (rest, ""),
        };
        if host.contains('@') {
            return Err(wrong("has a name in it, which goes in its own field"));
        }
        let usual = match way {
            _ if is_web && secure => 443,
            _ if is_web => 80,
            Way::Sftp => 22,
            _ => 21,
        };
        // An IPv6 address has colons of its own, so it stands in brackets.
        let (host, port) = match host.strip_prefix('[') {
            Some(inner) => {
                let end = inner
                    .find(']')
                    .ok_or_else(|| wrong("has a [ without its end"))?;
                (&inner[..end], inner[end + 1..].strip_prefix(':'))
            }
            None => match host.rsplit_once(':') {
                Some((host, port)) => (host, Some(port)),
                None => (host, None),
            },
        };
        let port = port.map(|port| port.parse().map_err(|_| wrong("has a port that is none")));
        let fits = |c: char| c.is_ascii_alphanumeric() || "-._:".contains(c);
        if host.is_empty() || !host.chars().all(fits) {
            return Err(wrong(
                "is not a server. Write a name or an address, and perhaps a port",
            ));
        }
        Ok(Self {
            secure,
            host: host.to_ascii_lowercase(),
            port: port.unwrap_or(Ok(usual))?,
            path: path.to_owned(),
        })
    }
}

/// Takes the secrets out of what somebody typed, and remembers which ones there
/// are. They are kept somewhere else.
pub fn without_secrets(mut settings: Fields) -> Fields {
    for (name, has) in [("key", "has_key"), ("phrase", "has_phrase")] {
        if settings.remove(name).is_some_and(|value| !value.is_null()) {
            settings.insert(has.into(), true.into());
        }
    }
    settings.remove("password");
    settings
}

#[cfg(test)]
mod tests {
    use super::*;
    use nbk_driver::json;

    fn place(settings: Value) -> Place {
        Place::read(&settings).unwrap_or_else(|e| panic!("{settings}: {e}"))
    }

    #[test]
    fn reads_what_people_type() {
        let s3 = place(json!({ "way": "s3", "folder": "/photos/2024/", "region": "eu-central-1" }));
        assert_eq!(
            (&*s3.host, s3.port, s3.secure, s3.bucket()),
            (
                "s3.eu-central-1.amazonaws.com",
                443,
                true,
                ("photos", "2024/".into())
            )
        );
        let home = json!({ "way": "s3", "server": "http://NAS.home:9000", "folder": "b" });
        let home = place(home);
        assert_eq!(
            (&*home.host, home.port, home.secure),
            ("nas.home", 9000, false)
        );
        assert_eq!(home.bucket(), ("b", String::new()));

        let sftp = place(json!({ "way": "sftp", "server": "nas.home:2222", "folder": "/srv/x/" }));
        assert_eq!(
            (sftp.port, sftp.path("a/b"), sftp.path("")),
            (2222, "/srv/x/a/b".into(), "/srv/x".into())
        );
        let mine = place(json!({ "way": "sftp", "server": "[fd12::1]" }));
        assert_eq!(
            (&*mine.host, mine.port, mine.path("a"), mine.path("")),
            ("fd12::1", 22, "a".into(), ".".into())
        );
        let top = place(json!({ "way": "sftp", "server": "nas", "folder": "/" }));
        assert_eq!((top.path("a"), top.path("")), ("/a".into(), "/".into()));

        let dav = json!({ "way": "webdav", "server": "https://cloud.example.org/remote.php/dav/files/sam/", "folder": "Work" });
        assert_eq!(place(dav).folder, "remote.php/dav/files/sam/Work");
        let ftp =
            |port: &str| place(json!({ "way": "ftps", "server": format!("nas{port}") })).tls();
        assert_eq!((ftp(""), ftp(":990")), (Tls::Later, Tls::Always));
    }

    #[test]
    fn says_what_is_wrong() {
        let wrong = |settings: Value, field: &str| {
            let e = Place::read(&settings).unwrap_err();
            assert!(
                matches!(&e, Error::BadInput { field: f, .. } if f == field),
                "{settings}: {e}"
            );
        };
        wrong(json!({}), "way");
        wrong(json!({ "way": "s3" }), "folder");
        wrong(json!({ "way": "sftp" }), "server");
        for server in [
            "a b",
            "ftp://nas",
            "sam@nas",
            "nas:port",
            "nas:99999",
            "[fd12::1",
        ] {
            wrong(json!({ "way": "sftp", "server": server }), "server");
        }
        wrong(
            json!({ "way": "sftp", "server": "nas", "folder": "/a/../b" }),
            "folder",
        );
        wrong(
            json!({ "way": "ftp", "server": "nas", "folder": "a\r\nDELE b" }),
            "folder",
        );
        wrong(
            json!({ "way": "ftp", "server": "nas", "user": "a\r\nDELE b" }),
            "user",
        );
    }

    /// Two people who connect to the same folder have the same one, unless it begins
    /// where a server puts each of them.
    #[test]
    fn knows_the_same_folder_again() {
        let is = |user: &str, folder: &str| {
            place(json!({ "way": "sftp", "server": "NAS", "user": user, "folder": folder })).is()
        };
        assert_eq!(is("sam", "/x"), is("lee", "/x/"));
        assert_ne!(is("sam", "x"), is("lee", "x"));
        assert_ne!(is("sam", "/x"), is("sam", "/y"));
    }

    #[test]
    fn keeps_no_secret() {
        let typed = json!({ "way": "sftp", "password": "p", "key": "k", "phrase": null });
        let kept = without_secrets(typed.as_object().cloned().unwrap_or_default());
        assert_eq!(
            Value::Object(kept),
            json!({ "way": "sftp", "has_key": true })
        );
    }
}
