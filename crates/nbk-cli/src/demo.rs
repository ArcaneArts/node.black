//! `nbk demo`: the same server, on a made-up organization.

use crate::reach::Others;
use crate::serve::{House, Over, Place, SSH, Ways, for_a_phone, for_whom, home};
use crate::{keep, limits, ssh};
use clap::Args;
use nbk_demo::{Filled, Large, PEOPLE, Size};
use std::io::Write as _;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Instant;

type Result<T> = std::result::Result<T, String>;

#[derive(Args)]
pub struct Demo {
    /// Remove everything that was done in the demo, and make it again
    #[arg(long)]
    reset: bool,
    /// Where it is kept. Left out, a folder beside the one of `nbk serve`
    #[arg(long, env = "NBK_DEMO_FOLDER")]
    folder: Option<PathBuf>,
    /// Where to listen. The default is only for this computer
    #[arg(long, default_value = "127.0.0.1:4748", env = "NBK_DEMO_LISTEN")]
    listen: SocketAddr,
    /// Let phones and other computers in the same network in, and say at which
    /// addresses they find it
    #[arg(long)]
    lan: bool,
    /// Where it answers as a name server, for the domain in it. No other computer
    /// can ask
    #[arg(long, default_value = "127.0.0.1:4753", env = "NBK_DEMO_DNS")]
    dns: SocketAddr,
    /// Use the web app in this folder, and not the one in the program
    #[arg(long)]
    web: Option<PathBuf>,
    /// Passes calls on for people in different networks, as in nbk serve
    #[arg(long, env = "NBK_DEMO_RELAY")]
    relay: Option<String>,
    /// Also makes far more than anybody has, to measure with: nodes, files, rows,
    /// messages, events, mail, commits and people, or some of them. A number can
    /// follow, as in files=1000. It takes a while, and is kept apart from the
    /// usual demo
    #[arg(long, value_delimiter = ',', value_name = "WHAT")]
    large: Vec<Large>,
    /// Only the people and a few files, for tests
    #[arg(long, hide = true)]
    tiny: bool,
}

impl Demo {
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
            None if self.large.is_empty() => home()?.with_file_name("node.black demo"),
            None => home()?.with_file_name("node.black demo large"),
        };
        if self.reset {
            nbk_demo::Demo::reset(&folder).map_err(|e| e.to_string())?;
        }
        keep::make(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let size = if self.tiny { Size::Tiny } else { Size::Normal };
        let demo = nbk_demo::Demo::open(&folder, size, &self.large);
        let mut demo = demo.map_err(|e| e.to_string())?;
        let clock = demo.clock().tells();
        let web = self.web.as_deref();
        let ways = Ways {
            dns: Some(self.dns),
            // Another demo may have that port.
            dns_elsewhere: true,
            ssh: ssh::Way::Near(SocketAddr::new(for_whom(self.listen, self.lan).ip(), SSH)),
            ..Ways::default()
        };
        let listen = for_whom(self.listen, self.lan);
        let place = Place::take(demo.folder(), listen, None, web, ways, clock).await?;
        let place = place.passing_on(self.relay.as_deref())?;
        if !self.tiny
            && let Err(why) = demo.open_mail().await
        {
            // Everything else works without it.
            eprintln!("nbk: there is no mail this time: {why}");
        }
        if !self.tiny
            && let Err(why) = demo.open_disk().await
        {
            eprintln!("nbk: the disk in the boathouse is not there this time: {why}");
        }
        if demo.filled().is_none() {
            say("Making Tidewater. This takes a few seconds, and only the first time.")?;
        }
        let (new, began) = (demo.filled().is_none(), Instant::now());
        let hash = nbk_server::code_hash;
        let filled = demo.fill(|store| place.grow(store), hash).await;
        let filled = filled.map_err(|e| e.to_string())?.clone();
        let made = began.elapsed().as_secs_f32();
        let house = place.open()?.made_up();
        let kept = demo.keep_codes(&house.tree, hash).await;
        kept.map_err(|e| e.to_string())?;
        nbk_demo::read_for_search(&house.tree).await;
        if new && !self.large.is_empty() {
            let read = began.elapsed().as_secs_f32() - made;
            say(&format!(
                "Made in {made:.0} s, and read for the search in another {read:.0} s."
            ))?;
        }
        let others = house.others().await;
        let mut told = tell(&house, &filled, &others);
        if let Some((imap, smtp)) = demo.mail_ports() {
            told += &format!(
                "\nMail works between these people and whoever is in their inboxes. It never leaves \
                 this computer.\nIts server is 127.0.0.1, with port {imap} for incoming mail and \
                 {smtp} for outgoing.\n"
            );
        }
        if let Some(disk) = demo.disk() {
            told += &format!(
                "\nThe boathouse disk is on a server of its own. Its files are in {}.\n",
                disk.display()
            );
        }
        if let Some((address, key)) = house.ssh_address() {
            told += &format!("\nGit over SSH is at {address}\nIts key is {key}\n");
        }
        if let Some(at) = house.answers_at() {
            told += &format!(
                "\nIt answers for plover.example, on this computer only:\n  \
                 dig @{} -p {} www.plover.example\n",
                at.ip(),
                at.port()
            );
        }
        told += &others.text;
        match house.serve(|| say(&told)).await? {
            Over::End => Ok(()),
            // Not by itself. `--reset` would remove everything once more.
            Over::Again => Err("the disk of the demo was gone. Start it again".into()),
        }
    }
}

/// Everything somebody needs to start trying.
fn tell(house: &House, filled: &Filled, others: &Others) -> String {
    let address = house.address();
    let mut out = format!(
        "Tidewater is at {address}\n\
         Everything is kept in {}. With --reset it starts over.\n\n\
         Open one of these to be that person. They work as often as you like:\n\n",
        house.folder().display()
    );
    let code = |handle: &str| filled.codes.get(handle).map_or("", String::as_str);
    let widest = PEOPLE.iter().map(|p| code(p.handle).len()).max();
    let widest = widest.unwrap_or(0) + address.len() + 4;
    for person in PEOPLE {
        let link = format!("{address}/in/{}", code(person.handle));
        out += &format!("  {link:widest$}  {}\n", person.about);
    }
    out += &format!(
        "\nIn an app or on another device, type only the end of it as the code, such as {}.\n",
        code("dana")
    );
    if let Some(best) = &others.best {
        out += &for_a_phone(&format!("{best}/in/{}", code("dana")));
    }
    out + &format!(
        "\nClaude is an avatar that nobody signs in to. An AI works as it with this key, at \
         {address}/mcp:\n  {}\n",
        filled.claude
    )
}

/// Started without a terminal, there is nobody to tell.
fn say(text: &str) -> Result<()> {
    let mut out = std::io::stdout().lock();
    match writeln!(out, "{text}").and_then(|()| out.flush()) {
        Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => Err(e.to_string()),
        _ => Ok(()),
    }
}
