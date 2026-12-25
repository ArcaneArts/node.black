//! Who knows which address a name has, and what else there is to know about it.

use crate::Names;
use async_trait::async_trait;
use hickory_resolver::config::{ConnectionConfig, NameServerConfig, ResolverConfig, ResolverOpts};
use hickory_resolver::net::runtime::TokioRuntimeProvider;
use hickory_resolver::proto::rr::{Name, RecordType};
use hickory_resolver::{Resolver, TokioResolver};
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::OnceLock;
use std::time::Duration;

fn wrong(e: impl ToString) -> io::Error {
    io::Error::other(e.to_string())
}

/// Asks one resolver. No answer is kept: people look again right after they
/// changed something, and whoever is asked keeps answers anyway.
fn plain(mut options: ResolverOpts) -> ResolverOpts {
    options.cache_size = 0;
    options.attempts = 2;
    options.timeout = Duration::from_secs(4);
    options
}

async fn ask(resolver: &TokioResolver, name: &str, kind: &str) -> io::Result<Vec<String>> {
    let unfit = |what: &str| io::Error::new(io::ErrorKind::InvalidInput, what.to_owned());
    let kind: RecordType = kind.parse().map_err(|_| unfit("is not a type of record"))?;
    // With the dot at the end nothing is added to it, such as the name of a
    // company this computer belongs to.
    let name = name.trim_end_matches('.').to_owned() + ".";
    let name = Name::from_utf8(&name).map_err(|_| unfit("is not a name"))?;
    match resolver.lookup(name, kind).await {
        Ok(found) => {
            let answers = found.answers().iter();
            let answers = answers.filter(|one| one.record_type() == kind);
            Ok(answers.map(|one| one.data.to_string()).collect())
        }
        Err(e) if e.is_no_records_found() => Ok(vec![]),
        Err(e) => Err(wrong(e)),
    }
}

/// What this computer uses for names.
#[derive(Default)]
pub struct System {
    resolver: OnceLock<TokioResolver>,
}

#[async_trait]
impl Names for System {
    /// The way every other program on this computer does it, which also knows the
    /// names of computers at home.
    async fn find(&self, host: &str, port: u16) -> io::Result<Vec<IpAddr>> {
        let found = tokio::net::lookup_host((host, port)).await?;
        Ok(found.map(|at| at.ip()).collect())
    }

    async fn ask(&self, name: &str, kind: &str) -> io::Result<Vec<String>> {
        let resolver = match self.resolver.get() {
            Some(resolver) => resolver,
            None => {
                let new = Resolver::builder_tokio().map_err(wrong)?;
                let options = plain(ResolverOpts::default());
                let new = new.with_options(options).build().map_err(wrong)?;
                self.resolver.get_or_init(|| new)
            }
        };
        ask(resolver, name, kind).await
    }
}

/// Asks one name server and nobody else, not even the list of names on this
/// computer. For a network with a resolver of its own, and for tests, where
/// nothing may leave the computer.
pub struct Through {
    resolver: TokioResolver,
}

impl Through {
    /// With the address of that server.
    pub fn new(at: SocketAddr) -> io::Result<Self> {
        let mut ways = [ConnectionConfig::udp(), ConnectionConfig::tcp()];
        ways.iter_mut().for_each(|way| way.port = at.port());
        let server = NameServerConfig::new(at.ip(), true, ways.into());
        let config = ResolverConfig::from_name_servers(vec![server]);
        let mut options = plain(ResolverOpts::default());
        options.use_hosts_file = hickory_resolver::config::ResolveHosts::Never;
        let new = Resolver::builder_with_config(config, TokioRuntimeProvider::default());
        let resolver = new.with_options(options).build().map_err(wrong)?;
        Ok(Self { resolver })
    }
}

#[async_trait]
impl Names for Through {
    async fn find(&self, host: &str, _port: u16) -> io::Result<Vec<IpAddr>> {
        let mut all = Vec::new();
        for kind in ["A", "AAAA"] {
            let found = ask(&self.resolver, host, kind).await?;
            all.extend(found.iter().filter_map(|ip| ip.parse::<IpAddr>().ok()));
        }
        match all.is_empty() {
            true => Err(io::ErrorKind::NotFound.into()),
            false => Ok(all),
        }
    }

    async fn ask(&self, name: &str, kind: &str) -> io::Result<Vec<String>> {
        ask(&self.resolver, name, kind).await
    }
}
