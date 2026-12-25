//! Folders on another server: S3 and everything that speaks it, SFTP, WebDAV, FTP.
//!
//! This speaks the protocols. What becomes a node, who may open it, what happens when
//! both sides change something and what can be taken back is the core's, see
//! `docs/ELSEWHERE.md`.
//!
//! No tool has to be installed, and no other program is started. Every connection is
//! opened by the core, which checks where it goes and fills in the password. So there
//! is a small client for each protocol here, on top of that connection, and none that
//! opens connections of its own.

mod dav;
mod ftp;
mod http;
mod pool;
mod s3;
mod settings;
mod sftp;
#[cfg(feature = "stand-in")]
pub mod stand_in;
mod words;

use nbk_driver::*;
use settings::{Place, WAYS, Way};
use std::time::Duration;

/// What each protocol does. The same as [`Elsewhere`], with the settings read.
#[async_trait]
trait Speaks: Send + Sync {
    async fn list(&self, at: &str, next: Option<&str>) -> Result<Listed>;
    async fn look(&self, at: &str) -> Result<Option<There>>;
    async fn read(&self, at: &str, version: &str, from: u64) -> Result<Body>;
    async fn write(&self, put: Put) -> Result<There>;
    async fn make_folder(&self, at: &str) -> Result<()>;
    async fn rename(&self, from: &str, to: &str, what: Seen<'_>) -> Result<()>;
    async fn remove(&self, at: &str, what: Seen<'_>) -> Result<()>;
}

/// Adds the kind `elsewhere`.
pub struct Folders {
    sftp: sftp::Pool,
    ftp: ftp::Pool,
    silence: Duration,
}

impl Default for Folders {
    fn default() -> Self {
        Self {
            sftp: Default::default(),
            ftp: Default::default(),
            silence: Duration::from_secs(30),
        }
    }
}

impl Folders {
    /// Waits for longer or shorter until a server says something. For tests.
    #[must_use]
    pub fn hurried(self, silence: Duration) -> Self {
        Self { silence, ..self }
    }

    async fn place(&self, cx: &Cx) -> Result<Place> {
        Place::read(&cx.settings().await?)
    }

    fn speak<'a>(&'a self, cx: &'a Cx, place: &'a Place) -> Box<dyn Speaks + 'a> {
        match place.way {
            Way::S3 => Box::new(s3::S3 { cx, place }),
            Way::Dav => Box::new(dav::Dav { cx, place }),
            Way::Sftp => Box::new(sftp::Sftp {
                cx,
                place,
                pool: &self.sftp,
                silence: self.silence,
            }),
            Way::Ftp | Way::Ftps => Box::new(ftp::Ftp {
                cx,
                place,
                pool: &self.ftp,
                silence: self.silence,
            }),
        }
    }
}

#[async_trait]
impl Driver for Folders {
    fn manifest(&self) -> Manifest {
        let text = |id: &str, name: &str| FieldDef::new(id, name, Holds::Text);
        let secret = |id: &str, name: &str| FieldDef::new(id, name, Holds::Secret);
        let ways = WAYS.iter().map(ToString::to_string).collect();
        let settings = vec![
            FieldDef::new("way", "How to connect", Holds::OneOf(ways)).required(),
            text("server", "Server"),
            text("folder", "Folder, or bucket"),
            text("user", "Name, or access key"),
            secret("password", "Password, or secret key"),
            secret("key", "Private key"),
            secret("phrase", "Password of the private key"),
            text("region", "Region"),
            text("server_key", "Key of the server"),
            FieldDef::new("keep", "Megabytes kept to take things back", Holds::Number),
            FieldDef::new("inside", "Find words inside files", Holds::Bool),
        ];
        Manifest {
            id: "elsewhere".into(),
            version: "0.1.0".into(),
            contract: CONTRACT,
            kinds: vec![Kind {
                holds_nodes: true,
                elsewhere: true,
                backing: Backing::Reference,
                settings,
                ..Kind::file("elsewhere", "Connected folder")
            }],
        }
    }

    fn elsewhere(&self) -> Option<&dyn Elsewhere> {
        Some(self)
    }
}

#[async_trait]
impl Elsewhere for Folders {
    async fn meet(&self, cx: &Cx, settings: Fields) -> Result<Fields> {
        let mut settings = settings::without_secrets(settings);
        let mut place = Place::read(&Value::Object(settings.clone()))?;
        // A secret counts as soon as somebody typed one, now or earlier.
        place.key = cx.secret("key").await?.is_some();
        place.phrase = cx.secret("phrase").await?.is_some();
        settings.insert("has_key".into(), place.key.into());
        settings.insert("has_phrase".into(), place.phrase.into());
        match place.way {
            Way::S3 => {
                if !place.secure {
                    in_the_open(cx, &place).await?;
                }
                let (region, versions) = s3::S3::meet(cx, &place).await?;
                settings.insert("region".into(), region.into());
                settings.insert("versions".into(), versions.into());
            }
            Way::Dav => {
                if !place.secure {
                    in_the_open(cx, &place).await?;
                }
                self.speak(cx, &place)
                    .list("", None)
                    .await
                    .map_err(no_folder)?;
            }
            Way::Sftp => {
                let key = sftp::Sftp::meet(cx, &place, self.silence).await?;
                settings.insert("server_key".into(), key.into());
            }
            Way::Ftp | Way::Ftps => {
                self.speak(cx, &place)
                    .list("", None)
                    .await
                    .map_err(no_folder)?;
            }
        }
        Ok(settings)
    }

    fn promises(&self, settings: &Value) -> Promises {
        let Ok(place) = Place::read(settings) else {
            return Promises::default();
        };
        Promises {
            versions: place.versions,
            guarded: matches!(place.way, Way::S3 | Way::Dav),
        }
    }

    fn place(&self, settings: &Value) -> String {
        Place::read(settings).map_or_else(|_| settings.to_string(), |place| place.is())
    }

    async fn list(&self, cx: &Cx, at: &str, next: Option<&str>) -> Result<Listed> {
        let place = self.place(cx).await?;
        let mut listed = self.speak(cx, &place).list(at, next).await?;
        listed.things.retain(|thing| !words::is_part(&thing.name));
        Ok(listed)
    }

    async fn look(&self, cx: &Cx, at: &str) -> Result<Option<There>> {
        let place = self.place(cx).await?;
        self.speak(cx, &place).look(at).await
    }

    async fn read(&self, cx: &Cx, at: &str, version: &str, from: u64) -> Result<Body> {
        let place = self.place(cx).await?;
        self.speak(cx, &place).read(at, version, from).await
    }

    async fn write(&self, cx: &Cx, put: Put) -> Result<There> {
        let place = self.place(cx).await?;
        self.speak(cx, &place).write(put).await
    }

    async fn make_folder(&self, cx: &Cx, at: &str) -> Result<()> {
        let place = self.place(cx).await?;
        self.speak(cx, &place).make_folder(at).await
    }

    async fn rename(&self, cx: &Cx, from: &str, to: &str, what: Seen<'_>) -> Result<()> {
        let place = self.place(cx).await?;
        self.speak(cx, &place).rename(from, to, what).await
    }

    async fn remove(&self, cx: &Cx, at: &str, what: Seen<'_>) -> Result<()> {
        let place = self.place(cx).await?;
        self.speak(cx, &place).remove(at, what).await
    }
}

/// A web address without encryption. The core decides whether that may be, by the
/// same rule as for every other connection in the open: only in a private network
/// that somebody allowed.
async fn in_the_open(cx: &Cx, place: &Place) -> Result<()> {
    let to = Server {
        host: place.host.clone(),
        port: place.port,
        tls: Tls::Never,
    };
    cx.connect(&to).await.map(|_| ())
}

fn no_folder(e: Error) -> Error {
    match e {
        Error::NotFound { .. } => Error::bad_input("folder", "is not there on this server"),
        e => e,
    }
}
