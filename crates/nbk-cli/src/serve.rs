//! `nbk serve`: the store, the tree, every driver and the doors, in one process.

use crate::{drivers, keep, limits};
use bytes::Bytes;
use clap::Args;
use nbk_core::Error;
use nbk_formats::Apart;
use nbk_search::Index;
use nbk_server::{Door, HostKey, Settings, Web};
use nbk_store::Store;
use nbk_tree::{Setup, Tree};
use std::io::Write as _;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::net::TcpListener;
use url::Url;

/// The web app, if there was one when this was built.
const WEB: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/web.rs"));

/// How long a driver may think about one question.
const PATIENCE: Duration = Duration::from_secs(30);

/// Where SSH is, unless somebody chooses.
const SSH: u16 = 4722;

type Result<T> = std::result::Result<T, String>;

#[derive(Args)]
pub struct Serve {
    /// Where everything is kept. Left out, a folder for programs in your home
    #[arg(long, env = "NBK_FOLDER")]
    folder: Option<PathBuf>,
    /// Where to listen. The default is only for this computer. 0.0.0.0:4747 is
    /// for everybody who can reach it
    #[arg(long, default_value = "127.0.0.1:4747", env = "NBK_LISTEN")]
    listen: SocketAddr,
    /// Where to listen for SSH, for `git`. Left out, the same as above with port
    /// 4722, if nobody else has that
    #[arg(long, env = "NBK_LISTEN_SSH")]
    listen_ssh: Option<SocketAddr>,
    /// Do not listen for SSH
    #[arg(long, conflicts_with = "listen_ssh")]
    no_ssh: bool,
    /// The address people use, such as `https://files.example.org`, if there is a
    /// proxy in front
    #[arg(long, env = "NBK_ADDRESS")]
    address: Option<Url>,
    /// Use the web app in this folder, and not the one in the program
    #[arg(long)]
    web: Option<PathBuf>,
    /// The first time: what to call the organization
    #[arg(long, default_value = "Home")]
    name: String,
    /// The first time: your name. Left out, the one you have on this computer
    #[arg(long)]
    person: Option<String>,
}

fn now() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_millis() as i64)
}

/// Where programs keep things for one person.
pub(crate) fn home() -> Result<PathBuf> {
    let var = |name| std::env::var_os(name).filter(|it| !it.is_empty());
    let home = || var("HOME").map(PathBuf::from);
    let found = if cfg!(target_os = "macos") {
        home().map(|home| home.join("Library/Application Support"))
    } else if cfg!(windows) {
        var("LOCALAPPDATA").map(PathBuf::from)
    } else {
        let data = var("XDG_DATA_HOME").map(PathBuf::from);
        data.or_else(|| home().map(|home| home.join(".local/share")))
    };
    let found = found.ok_or("there is no home folder. Say where to keep things with --folder")?;
    Ok(found.join("node.black"))
}

fn web(folder: Option<&Path>) -> Result<Web> {
    match folder {
        Some(folder) => Web::from_folder(folder)
            .map_err(|e| format!("the web app in {}: {e}", folder.display())),
        None => Ok(Web::new(WEB.iter().map(|(name, bytes)| {
            ((*name).to_owned(), Bytes::from_static(bytes))
        }))),
    }
}

impl Serve {
    pub fn run(self) -> Result<()> {
        limits::refuse_root()?;
        limits::raise_open_files();
        let runtime = tokio::runtime::Runtime::new();
        let runtime = runtime.map_err(|e| format!("it cannot start: {e}"))?;
        runtime.block_on(self.serve())
    }

    async fn serve(self) -> Result<()> {
        let folder = match &self.folder {
            Some(folder) => folder.clone(),
            None => home()?,
        };
        let (address, web) = (self.address.clone(), self.web.as_deref());
        let mut house = House::open(&folder, self.listen, address, web, Arc::new(now)).await?;
        let usual = SocketAddr::new(self.listen.ip(), SSH);
        match self.listen_ssh {
            _ if self.no_ssh => {}
            Some(at) => house.open_ssh(at).await?,
            // There may be another one beside this, such as the demo.
            None => {
                if let Err(e) = house.open_ssh(usual).await {
                    eprintln!("nbk: {e}. It goes on without SSH");
                }
            }
        }
        let first = self.first(&house.tree).await?;
        let (address, folder) = (house.address(), house.folder().to_owned());
        let ssh = house.ssh_address();
        house
            .serve(|| greet(&address, ssh.as_ref(), &folder, first.as_deref()))
            .await
    }

    /// The code for the first person, as long as nobody has signed in yet. The
    /// tree knows whether that is so, and says no if it is not.
    async fn first(&self, tree: &Tree) -> Result<Option<String>> {
        let on_this_computer = || {
            let names = ["USER", "USERNAME"].iter();
            names.filter_map(|name| std::env::var(name).ok()).next()
        };
        let person = self.person.clone().or_else(on_this_computer);
        let person = person.unwrap_or_else(|| "Admin".into());
        match tree.found(&self.name, &person).await {
            Ok(invitation) => Ok(Some(invitation.code)),
            Err(Error::Refused { .. }) => Ok(None),
            Err(e) => Err(format!("making the organization: {e}")),
        }
    }
}

fn greet(
    address: &str,
    ssh: Option<&(String, String)>,
    folder: &Path,
    first: Option<&str>,
) -> Result<()> {
    let mut out = std::io::stdout().lock();
    let mut say = || {
        writeln!(out, "node.black is at {address}")?;
        if let Some((address, key)) = ssh {
            writeln!(out, "Git over SSH is at {address}")?;
            writeln!(out, "Its key is {key}")?;
        }
        writeln!(out, "Everything is kept in {}", folder.display())?;
        if keep::is_open(folder) {
            writeln!(
                out,
                "Others with an account on this computer can read all of it. This keeps them out:\n  \
                 chmod 700 '{}'",
                folder.display()
            )?;
        }
        if let Some(code) = first {
            writeln!(
                out,
                "\nNobody has signed in yet. This link lets you in, once:"
            )?;
            writeln!(out, "{address}/invite/{code}")?;
        }
        out.flush()
    };
    // Started without a terminal, there is nobody to tell.
    match say() {
        Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => Err(e.to_string()),
        _ => Ok(()),
    }
}

/// An organization that is open and has a port, and does not answer yet.
pub(crate) struct House {
    /// Everything in it.
    pub tree: Tree,
    folder: PathBuf,
    listener: TcpListener,
    at: SocketAddr,
    /// Where SSH listens, and the key that shows which server this is.
    ssh: Option<(TcpListener, HostKey)>,
    settings: Settings,
}

impl House {
    /// Opens the store and the tree in a folder. `address` is what people use,
    /// if there is a proxy in front, and `web` a web app to use in place of our
    /// own.
    pub async fn open(
        folder: &Path,
        listen: SocketAddr,
        address: Option<Url>,
        web: Option<&Path>,
        clock: Arc<dyn Fn() -> i64 + Send + Sync>,
    ) -> Result<Self> {
        let web = self::web(web)?;
        // First of all, so that nothing is made if somebody else has the port.
        let listener = TcpListener::bind(listen).await;
        let listener = listener.map_err(|e| format!("it cannot listen on {listen}: {e}"))?;
        let at = listener.local_addr().map_err(|e| e.to_string())?;

        keep::make(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let store = Store::open(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let formats = Apart::this_program().map_err(|e| format!("reading files: {e}"))?;
        let tree = Tree::open(Setup {
            storage: Arc::new(store),
            drivers: drivers::all(&formats),
            kinds: drivers::kinds(),
            clock,
            patience: PATIENCE,
            trouble: Arc::new(|text| eprintln!("nbk: {text}")),
        });
        let tree = tree.map_err(|e| e.to_string())?;
        // Can be removed at any time. It is made again from everything else.
        let index = Index::open(&folder.join("search.db"));
        let index = index.map_err(|e| format!("the search index: {e}"))?;
        tree.search_with(index).map_err(|e| e.to_string())?;
        Ok(Self {
            tree,
            folder: folder.to_owned(),
            listener,
            at,
            ssh: None,
            settings: Settings {
                address,
                uploads: folder.join("uploads"),
                texts: folder.join("texts"),
                web,
                connections: limits::connections(),
            },
        })
    }

    /// Also listens for SSH. The key of the server is made the first time.
    async fn open_ssh(&mut self, at: SocketAddr) -> Result<()> {
        let listener = TcpListener::bind(at).await;
        let listener = listener.map_err(|e| format!("it cannot listen on {at} for SSH: {e}"))?;
        let key = HostKey::open(&self.folder.join("ssh"));
        let key = key.map_err(|e| format!("the key for SSH: {e}"))?;
        self.ssh = Some((listener, key));
        Ok(())
    }

    /// Where `git` finds it over SSH, and the fingerprint of its key.
    fn ssh_address(&self) -> Option<(String, String)> {
        let (listener, key) = self.ssh.as_ref()?;
        let port = listener.local_addr().ok()?.port();
        let address = Url::parse(&self.address()).ok()?;
        let host = address.host_str()?;
        Some((format!("ssh://git@{host}:{port}"), key.fingerprint()))
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Where people find it.
    pub fn address(&self) -> String {
        let mut address = match &self.settings.address {
            Some(address) => address.to_string(),
            // By name, because passkeys need one.
            None if self.at.ip().is_loopback() || self.at.ip().is_unspecified() => {
                format!("http://localhost:{}", self.at.port())
            }
            None => format!("http://{}", self.at),
        };
        address.truncate(address.trim_end_matches('/').len());
        address
    }

    /// Opens the doors, says so, and answers until the program has to end.
    pub async fn serve(self, say: impl FnOnce() -> Result<()>) -> Result<()> {
        let tended = self.tree.clone();
        let tree = Arc::new(self.tree);
        let door = Door::new(tree.clone(), tree, self.settings);
        let door = door.map_err(|e| format!("{}: {e}", self.folder.display()))?;
        say()?;
        // What has to happen with nobody asking, for as long as the doors are
        // open.
        let tending = tokio::spawn(async move { tended.tend().await });
        let web = nbk_server::serve(self.listener, door.clone(), end());
        let ssh = async {
            if let Some((listener, key)) = self.ssh {
                nbk_server::ssh(listener, door.clone(), key, end()).await;
            }
            Ok(())
        };
        let served = tokio::try_join!(web, ssh).map(|_| ());
        tending.abort();
        // Whatever was still running is cut off by then.
        let _ = tending.await;
        served.map_err(|e| e.to_string())
    }
}

/// Waits until somebody wants the program to end.
async fn end() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut end) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = end.recv() => {}
                _ = tokio::signal::ctrl_c() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}
