//! `nbk serve`: the store, the tree, every driver and the doors, in one process.

use crate::backup::Keeping;
use crate::names::{self, Names};
use crate::post;
use crate::programs::Between;
use crate::reach::Others;
use crate::said::Said;
use crate::{drivers, keep, limits, reach, ssh};
use bytes::Bytes;
use clap::Args;
use nbk_core::{Accounts, Error};
use nbk_dial::Dials;
use nbk_formats::Apart;
use nbk_hands::Hands;
use nbk_import::Importing;
use nbk_jobs::Jobs;
use nbk_near::Nears;
use nbk_safe::Keeper;
use nbk_search::Index;
use nbk_server::{Door, HostKey, Relay, Settings, Web};
use nbk_store::{Key, Store};
use nbk_tree::{Setup, Tree};
use std::collections::BTreeSet;
use std::io::{IsTerminal as _, Write as _};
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

/// Where SSH is, unless somebody chooses.
pub(crate) const SSH: u16 = 4722;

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
    /// Passes calls on for people in different networks, who cannot reach each
    /// other directly. The address where they reach this computer, with a port for
    /// UDP, such as calls.example.org:3478. Left out, it passes nothing on
    #[arg(long, env = "NBK_RELAY")]
    relay: Option<String>,
    /// The first time: what to call the organization, until you name it in the
    /// browser
    #[arg(long, default_value = "Home")]
    name: String,
    /// The first time: your name, until you change it there. Left out, the one you
    /// have on this computer
    #[arg(long)]
    person: Option<String>,
    /// Print a link that lets this person in, by the name of their folder. For
    /// somebody who lost every way in, and has nobody to invite them again
    #[arg(long, value_name = "NAME")]
    let_in: Option<String>,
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
        match runtime.block_on(self.serve())? {
            Over::End => Ok(()),
            Over::Again => {
                // Whatever still waits for the old disk is left behind.
                runtime.shutdown_background();
                Err(again())
            }
        }
    }

    async fn serve(self) -> Result<Over> {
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
            ssh: match self.no_ssh {
                true => ssh::Way::Not,
                // There may be another one beside this, such as the demo.
                false => match self.listen_ssh {
                    Some(at) => ssh::Way::At(at),
                    None => ssh::Way::Maybe(SocketAddr::new(listen.ip(), SSH)),
                },
            },
            mail: post::Way {
                at: self.mail,
                name: self.mail_name.clone(),
                cert: self.mail_cert.clone().zip(self.mail_key.clone()),
                out: self.mail_out,
            },
        };
        let place = Place::take(&folder, listen, address, web, ways, Arc::new(now)).await?;
        let place = place.passing_on(self.relay.as_deref())?;
        let house = place.open()?;
        let first = match &self.let_in {
            Some(who) => {
                let made = house.tree.let_in(who).await.map_err(|e| e.to_string())?;
                let about = format!(
                    "This link lets {} in, once and until tomorrow:",
                    made.user.name
                );
                Some((about, made.code))
            }
            None => self.first(&house.tree).await?,
        };
        let (address, folder) = (house.address(), house.folder().to_owned());
        let ssh = house.ssh_address();
        let mut others = house.others().await;
        others.text += &house.names();
        house
            .serve(|| greet(&address, ssh.as_ref(), &folder, first.as_ref(), &others))
            .await
    }

    /// The code for the first person, as long as nobody can sign in who is Admin of
    /// everything, and what it is for. The tree knows whether that is so, and says
    /// no if it is not.
    async fn first(&self, tree: &Tree) -> Result<Option<(String, String)>> {
        let before = !tree.is_new() && !Accounts::is_new(tree).await;
        let on_this_computer = || {
            let names = ["USER", "USERNAME"].iter();
            names.filter_map(|name| std::env::var(name).ok()).next()
        };
        let person = self.person.clone().or_else(on_this_computer);
        let person = person.unwrap_or_else(|| "Admin".into());
        match tree.found(&self.name, &person).await {
            // Such as one from when there were passwords.
            Ok(made) if before => {
                let about = format!(
                    "Nobody who is Admin of everything can sign in. This link lets {} in, once:",
                    made.user.name
                );
                Ok(Some((about, made.code)))
            }
            Ok(made) => {
                let about = "Nobody has signed in yet. Whoever opens this link makes the \
                             organization, so keep it to yourself:";
                Ok(Some((about.into(), made.code)))
            }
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

/// A link as a picture that a phone reads. Nothing if this goes to a file.
pub(crate) fn for_a_phone(link: &str) -> String {
    if !std::io::stdout().is_terminal() {
        return String::new();
    }
    let picture = nbk_server::picture_for_a_terminal(link).unwrap_or_default();
    format!("\nOn a phone, point the camera at this:\n\n{picture}")
}

fn greet(
    address: &str,
    ssh: Option<&(String, String)>,
    folder: &Path,
    first: Option<&(String, String)>,
    others: &Others,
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
        if !Keeper::new(folder).wishes().is_ok_and(|it| it.key_is_saved) {
            writeln!(
                out,
                "Its files are encrypted, and the key is only on this computer. Without it nobody \
                 can read them again. This shows it, to keep a copy somewhere else:\n  \
                 nbk key --folder '{}'",
                folder.display()
            )?;
        }
        if let Some((about, code)) = first {
            writeln!(out, "\n{about}\n{address}/invite/{code}")?;
            writeln!(out, "Or type this code on the first page: {code}")?;
            if let Some(best) = &others.best {
                write!(out, "{}", for_a_phone(&format!("{best}/invite/{code}")))?;
            }
        }
        write!(out, "{}", others.text)?;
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
    /// Where to listen for SSH.
    pub ssh: ssh::Way,
    /// Mail, in and out.
    pub mail: post::Way,
}

type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

/// A port, and a folder for an organization. It is not open yet.
pub(crate) struct Place {
    folder: PathBuf,
    listener: TcpListener,
    at: SocketAddr,
    /// Where SSH listens, and the key that shows which server this is.
    ssh: Option<(TcpListener, HostKey)>,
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
        let ssh = ways.ssh.open(folder).await?;
        let told = ssh.as_ref().and_then(|(listener, key)| {
            let at = listener.local_addr().ok()?;
            Some(key.told(at.port()))
        });
        let formats = Apart::this_program().map_err(|e| format!("reading files: {e}"))?;
        Ok(Self {
            folder: folder.to_owned(),
            listener,
            at,
            ssh,
            dns,
            mail,
            mail_out: ways.mail.out,
            resolver: ways.resolver,
            settings: Settings {
                address,
                uploads: folder.join("uploads"),
                uploads_key: None,
                texts: folder.join("texts"),
                web,
                relay: None,
                ssh: told,
                connections: limits::connections(),
                demo: false,
            },
            formats,
            clock,
        })
    }

    /// Passes calls on, if there is an address for that.
    pub fn passing_on(mut self, relay: Option<&str>) -> Result<Self> {
        self.settings.relay = relay.map(Relay::new).transpose()?;
        Ok(self)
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
            trouble: trouble(),
        })
    }

    /// Opens the store and the tree in the folder.
    pub fn open(mut self) -> Result<House> {
        let folder = &self.folder.clone();
        let store = Store::open(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let store = Arc::new(store);
        // An older organization whose key is lost still opens. Its uploads begin again
        // after a start.
        let key = Key::of(folder).ok();
        self.settings.uploads_key = key.map(|key| *key.derive("node.black uploads", b""));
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
        let clock = self.clock.clone();
        let core = Importing::new(
            Arc::new(tree.clone()),
            &self.formats,
            imports,
            clock.clone(),
        );
        let core = core.map_err(|e| format!("{}: {e}", folder.display()))?;
        let core = Nears::new(Arc::new(core), tree.clone()).map_err(|e| e.to_string())?;
        let dials = nbk_dial::Setup {
            core: Arc::new(core),
            tree: tree.clone(),
            clock: clock.clone(),
            trouble: trouble(),
        };
        let dials = Dials::open(dials, &folder.join("programs.db")).map_err(|e| e.to_string())?;
        let jobs = nbk_jobs::Setup {
            core: Arc::new(dials.clone()),
            dials: dials.clone(),
            clock: clock.clone(),
            trouble: trouble(),
            grace: None,
        };
        let jobs = Jobs::open(jobs, &folder.join("jobs")).map_err(|e| e.to_string())?;
        let core = Hands::new(nbk_hands::Setup {
            core: Arc::new(jobs.clone()),
            dials: dials.clone(),
            clock,
            folder: folder.join("hands"),
        });
        let core = core.map_err(|e| format!("{}: {e}", folder.display()))?;
        Ok(House {
            tree,
            store,
            core,
            jobs,
            dials,
            folder: self.folder,
            listener: self.listener,
            at: self.at,
            ssh: self.ssh,
            dns: self.dns,
            mail: self.mail,
            settings: self.settings,
        })
    }
}

/// Where everything goes that whoever runs the server should know.
fn trouble() -> Arc<dyn Fn(&str) + Send + Sync> {
    let said = Said::default();
    Arc::new(move |text| said.say(text))
}

/// Why a server stopped answering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Over {
    /// Somebody wanted it to.
    End,
    /// Its disk was gone and is back, and it has to start again to use it.
    Again,
}

/// Starts this program again, as it was started before and in its place. Only comes
/// back if that did not work.
fn again() -> String {
    let start = || {
        let mut program = std::process::Command::new(std::env::current_exe()?);
        program.args(std::env::args_os().skip(1));
        #[cfg(unix)]
        return Err::<(), _>(std::os::unix::process::CommandExt::exec(&mut program));
        #[cfg(not(unix))]
        program.status().map(|_| ())
    };
    match start() {
        Ok(()) => "it was started again and has ended".into(),
        Err(e) => format!("the disk is back, and it could not start again: {e}"),
    }
}

/// An organization that is open and has a port, and does not answer yet.
pub(crate) struct House {
    /// Everything in it.
    pub tree: Tree,
    store: Arc<Store>,
    core: Hands,
    jobs: Jobs,
    dials: Dials,
    folder: PathBuf,
    listener: TcpListener,
    at: SocketAddr,
    ssh: Option<(TcpListener, HostKey)>,
    dns: Option<names::Sockets>,
    mail: Option<post::Socket>,
    settings: Settings,
}

impl House {
    /// Everybody in it is made up. See [`Settings::demo`].
    pub fn made_up(mut self) -> Self {
        self.settings.demo = true;
        self
    }

    /// Where `git` finds it over SSH, and the fingerprint of its key.
    pub fn ssh_address(&self) -> Option<(String, String)> {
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

    /// How phones and other computers get here, as something to read. Nothing if there
    /// is a proxy in front, because then only that matters.
    pub async fn others(&self) -> Others {
        match self.settings.address {
            Some(_) => Others::default(),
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

    /// Opens the doors, says so, and answers until the program has to end. Says
    /// whether it only ends to start again.
    pub async fn serve(self, say: impl FnOnce() -> Result<()>) -> Result<Over> {
        let (tended, tended_disk) = (self.tree.clone(), self.tree.clone());
        // Everything goes through what stands around the tree, and signing in
        // straight to it.
        let (jobs, dials, tree) = (self.jobs, self.dials, Arc::new(self.tree));
        let door = Door::new(Arc::new(self.core.clone()), tree, self.settings);
        let door = door.map_err(|e| format!("{}: {e}", self.folder.display()))?;
        door.with_programs(Arc::new(Between(dials.clone(), self.core)));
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
        let tending =
            tokio::spawn(async move { tokio::join!(tended.tend(), dials.tend(), jobs.tend()) });
        // Only a device that gets through proves that others can.
        let (alone, mut came) = (self.at.ip().is_loopback(), BTreeSet::new());
        // While the disk is gone, whoever asks is told so. Once it is back, what was
        // open there has to be opened again.
        let (disk, mut over) = (tended_disk, Over::End);
        let (ending, ended) = tokio::sync::oneshot::channel::<()>();
        let end = async {
            tokio::select! {
                () = end() => {}
                () = disk.until_the_disk_is_back() => over = Over::Again,
            }
            drop(ending);
        };
        let served = nbk_server::serve_and_tell(self.listener, door.clone(), end, |ip| {
            if !alone && came.len() < MANY && came.insert(ip) && !reach::is_ours(ip) {
                got_through(ip);
            }
        });
        // In the same crowd as everybody else, and on threads of its own.
        let (door, ssh) = (door, self.ssh);
        let ssh = async {
            if let Some((listener, key)) = ssh {
                let end = async { drop(ended.await) };
                nbk_server::ssh(listener, door, key, end).await;
            }
        };
        let (served, ()) = tokio::join!(served, ssh);
        tending.abort();
        naming.inspect(|naming| naming.abort());
        posting.inspect(|posting| posting.abort());
        // Off this thread, because it waits for the end of a piece.
        let _ = tokio::task::spawn_blocking(move || drop(keeping)).await;
        // Whatever was still running is cut off by then.
        let _ = tending.await;
        served.map_err(|e| e.to_string())?;
        Ok(over)
    }
}

/// Says that another device is here.
fn got_through(ip: IpAddr) {
    // Started without a terminal, there is nobody to tell.
    let _ = writeln!(std::io::stdout(), "A device at {ip} got through.");
}

/// Waits until somebody wants the program to end.
pub(crate) async fn end() {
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
