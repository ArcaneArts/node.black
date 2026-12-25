//! `nbk serve`: the store, the tree, every driver and the doors, in one process.

use crate::backup::Keeping;
use crate::names::{self, Names};
use crate::post;
use crate::{drivers, keep, limits, reach};
use bytes::Bytes;
use clap::Args;
use nbk_core::Error;
use nbk_formats::Apart;
use nbk_import::Importing;
use nbk_search::Index;
use nbk_server::{Door, Settings, Web};
use nbk_store::Store;
use nbk_tree::{Setup, Tree};
use std::collections::BTreeSet;
use std::io::Write as _;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::net::TcpListener;
use url::Url;

/// The web app, if there was one when this was built.
const WEB: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/web.rs"));

/// How many devices are said to have come, so that nobody can fill the terminal.
const MANY: usize = 50;

/// How long a driver may think about one question.
const PATIENCE: Duration = Duration::from_secs(30);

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
    /// Let phones and other computers in the same network in, and say at which
    /// addresses they find it
    #[arg(long)]
    lan: bool,
    /// The address people use, such as `https://files.example.org`, if there is a
    /// proxy in front
    #[arg(long, env = "NBK_ADDRESS")]
    address: Option<Url>,
    /// Answer the world about the domains that are kept here, as a name server.
    /// 0.0.0.0:53 is for everybody, and no other port works for real domains
    #[arg(long, env = "NBK_DNS", value_name = "ADDRESS")]
    dns: Option<SocketAddr>,
    /// Ask this name server about names, in place of the one this computer uses
    #[arg(long, env = "NBK_RESOLVER", value_name = "ADDRESS")]
    resolver: Option<SocketAddr>,
    /// Take mail for the addresses that are kept here. 0.0.0.0:25 is for everybody,
    /// and no other port works for the world
    #[arg(long, env = "NBK_MAIL", value_name = "ADDRESS")]
    mail: Option<SocketAddr>,
    /// What this server is called where mail is concerned, such as
    /// mail.example.org. That name has to lead here
    #[arg(long, env = "NBK_MAIL_NAME", value_name = "NAME")]
    mail_name: Option<String>,
    /// A certificate for that name, as a file in PEM. Without one it makes its own,
    /// which is enough for most
    #[arg(
        long,
        env = "NBK_MAIL_CERT",
        value_name = "FILE",
        requires = "mail_key"
    )]
    mail_cert: Option<PathBuf>,
    /// The key of that certificate
    #[arg(
        long,
        env = "NBK_MAIL_KEY",
        value_name = "FILE",
        requires = "mail_cert"
    )]
    mail_key: Option<PathBuf>,
    /// The port of other mail servers, for trying things on one computer
    #[arg(long, env = "NBK_MAIL_OUT", value_name = "PORT", hide = true)]
    mail_out: Option<u16>,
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
        let listen = for_whom(self.listen, self.lan);
        let ways = Ways {
            dns: self.dns,
            dns_elsewhere: false,
            resolver: self.resolver,
            mail: post::Way {
                at: self.mail,
                name: self.mail_name.clone(),
                cert: self.mail_cert.clone().zip(self.mail_key.clone()),
                out: self.mail_out,
            },
        };
        let place = Place::take(&folder, listen, address, web, ways, Arc::new(now)).await?;
        let house = place.open()?;
        let first = self.first(&house.tree).await?;
        let (address, folder) = (house.address(), house.folder().to_owned());
        let others = house.others().await + &house.names();
        house
            .serve(|| greet(&address, &folder, first.as_deref(), &others))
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

/// Where to listen, for this computer alone or for everybody in its network.
pub(crate) fn for_whom(listen: SocketAddr, lan: bool) -> SocketAddr {
    match lan && listen.ip().is_loopback() {
        true => SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), listen.port()),
        false => listen,
    }
}

fn greet(address: &str, folder: &Path, first: Option<&str>, others: &str) -> Result<()> {
    let mut out = std::io::stdout().lock();
    let mut say = || {
        writeln!(out, "node.black is at {address}")?;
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
        write!(out, "{others}")?;
        out.flush()
    };
    // Started without a terminal, there is nobody to tell.
    match say() {
        Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => Err(e.to_string()),
        _ => Ok(()),
    }
}

/// How it gets to names and to mail, in both directions.
#[derive(Debug, Default, Clone)]
pub(crate) struct Ways {
    /// Where to answer as a name server.
    pub dns: Option<SocketAddr>,
    /// Whether any other port is as good, if that one is taken.
    pub dns_elsewhere: bool,
    /// Whom to ask about names.
    pub resolver: Option<SocketAddr>,
    /// Mail, in and out.
    pub mail: post::Way,
}

type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

/// A port, and a folder for an organization. It is not open yet.
pub(crate) struct Place {
    folder: PathBuf,
    listener: TcpListener,
    at: SocketAddr,
    dns: Option<names::Sockets>,
    mail: Option<post::Socket>,
    mail_out: Option<u16>,
    resolver: Option<SocketAddr>,
    settings: Settings,
    formats: Apart,
    clock: Clock,
}

impl Place {
    /// `address` is what people use, if there is a proxy in front, and `web` a web
    /// app to use in place of our own.
    pub async fn take(
        folder: &Path,
        listen: SocketAddr,
        address: Option<Url>,
        web: Option<&Path>,
        ways: Ways,
        clock: Clock,
    ) -> Result<Self> {
        let web = self::web(web)?;
        // First of all, so that nothing is made if somebody else has the port.
        let listener = TcpListener::bind(listen).await;
        let listener = listener.map_err(|e| format!("it cannot listen on {listen}: {e}"))?;
        let at = listener.local_addr().map_err(|e| e.to_string())?;
        let dns = match ways.dns {
            Some(dns) => Some(match names::Sockets::open(dns).await {
                Err(_) if ways.dns_elsewhere => {
                    names::Sockets::open(SocketAddr::new(dns.ip(), 0)).await?
                }
                opened => opened?,
            }),
            None => None,
        };
        let mail = post::Socket::open(&ways.mail, ways.resolver).await?;
        keep::make(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let formats = Apart::this_program().map_err(|e| format!("reading files: {e}"))?;
        Ok(Self {
            folder: folder.to_owned(),
            listener,
            at,
            dns,
            mail,
            mail_out: ways.mail.out,
            resolver: ways.resolver,
            settings: Settings {
                address,
                uploads: folder.join("uploads"),
                texts: folder.join("texts"),
                web,
                connections: limits::connections(),
            },
            formats,
            clock,
        })
    }

    /// The tree over a store, with every driver there is.
    pub fn grow(&self, store: Arc<Store>) -> nbk_core::Result<Tree> {
        Tree::open(Setup {
            storage: store,
            drivers: drivers::all(
                &self.formats,
                self.dns.as_ref().map(|dns| dns.at),
                self.mail.as_ref(),
                self.mail_out,
            ),
            kinds: drivers::kinds(),
            clock: self.clock.clone(),
            patience: PATIENCE,
            trouble: Arc::new(|text| eprintln!("nbk: {text}")),
        })
    }

    /// Opens the store and the tree in the folder.
    pub fn open(self) -> Result<House> {
        let folder = &self.folder;
        let store = Store::open(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let store = Arc::new(store);
        let tree = self.grow(store.clone()).map_err(|e| e.to_string())?;
        let mut names: Arc<dyn nbk_reach::Names> = match self.resolver {
            None => Arc::new(nbk_reach::System::default()),
            Some(resolver) => {
                let through = nbk_reach::Through::new(resolver);
                Arc::new(through.map_err(|e| format!("the name server {resolver}: {e}"))?)
            }
        };
        if let Some(mail) = &self.mail
            && let Some(name) = &mail.name
        {
            names = Arc::new(post::AtHome::new(names, name, mail.at));
        }
        let reach = nbk_reach::Reach::new().names(names);
        tree.reach_through(reach).map_err(|e| e.to_string())?;
        // Can be removed at any time. It is made again from everything else.
        let index = Index::open(&folder.join("search.db"));
        let index = index.map_err(|e| format!("the search index: {e}"))?;
        tree.search_with(index).map_err(|e| e.to_string())?;
        let imports = folder.join("imports");
        let core = Importing::new(Arc::new(tree.clone()), &self.formats, imports, self.clock);
        let core = core.map_err(|e| format!("{}: {e}", folder.display()))?;
        Ok(House {
            tree,
            store,
            core,
            folder: self.folder,
            listener: self.listener,
            at: self.at,
            dns: self.dns,
            mail: self.mail,
            settings: self.settings,
        })
    }
}

/// An organization that is open and has a port, and does not answer yet.
pub(crate) struct House {
    /// Everything in it.
    pub tree: Tree,
    store: Arc<Store>,
    core: Importing,
    folder: PathBuf,
    listener: TcpListener,
    at: SocketAddr,
    dns: Option<names::Sockets>,
    mail: Option<post::Socket>,
    settings: Settings,
}

impl House {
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

    /// How phones and other computers get here, as something to read. Nothing if there
    /// is a proxy in front, because then only that matters.
    pub async fn others(&self) -> String {
        match self.settings.address {
            Some(_) => String::new(),
            None => reach::tell(self.at).await,
        }
    }

    /// Where it answers as a name server, if it does.
    pub fn answers_at(&self) -> Option<SocketAddr> {
        self.dns.as_ref().map(|dns| dns.at)
    }

    /// The same as something to read.
    pub fn names(&self) -> String {
        let mut out = String::new();
        if let Some(dns) = &self.dns {
            out += &format!("\nIt answers for the domains kept here, at {}.\n", dns.at);
        }
        if let Some(mail) = &self.mail {
            out += &format!(
                "\nIt takes mail for the addresses kept here, at {}.\n",
                mail.at
            );
        }
        out
    }

    /// Opens the doors, says so, and answers until the program has to end.
    pub async fn serve(self, say: impl FnOnce() -> Result<()>) -> Result<()> {
        let tended = self.tree.clone();
        // Everything goes through what stands around the tree, and signing in
        // straight to it.
        let (core, tree) = (Arc::new(self.core), Arc::new(self.tree));
        let door = Door::new(core, tree, self.settings);
        let door = door.map_err(|e| format!("{}: {e}", self.folder.display()))?;
        say()?;
        // What has to happen with nobody asking, for as long as the doors are
        // open.
        let keeping = Keeping::begin(&self.folder, self.store, tended.clone());
        let naming = self.dns.map(|dns| {
            let names = Names::over(tended.clone());
            tokio::spawn(names.serve(dns))
        });
        let posting = self
            .mail
            .map(|mail| tokio::spawn(mail.serve(tended.clone())));
        let tending = tokio::spawn(async move { tended.tend().await });
        // Only a device that gets through proves that others can.
        let (alone, mut came) = (self.at.ip().is_loopback(), BTreeSet::new());
        let served = nbk_server::serve_and_tell(self.listener, door, end(), |ip| {
            if !alone && came.len() < MANY && came.insert(ip) && !reach::is_ours(ip) {
                got_through(ip);
            }
        });
        let served = served.await;
        tending.abort();
        naming.inspect(|naming| naming.abort());
        posting.inspect(|posting| posting.abort());
        // Off this thread, because it waits for the end of a piece.
        let _ = tokio::task::spawn_blocking(move || drop(keeping)).await;
        // Whatever was still running is cut off by then.
        let _ = tending.await;
        served.map_err(|e| e.to_string())
    }
}

/// Says that another device is here.
fn got_through(ip: IpAddr) {
    // Started without a terminal, there is nobody to tell.
    let _ = writeln!(std::io::stdout(), "A device at {ip} got through.");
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
