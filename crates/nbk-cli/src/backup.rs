//! `nbk backup`, `nbk key` and `nbk restore`: copies of an organization, and
//! getting it back. They work beside a server that runs and without one.

use crate::away::{self, SignIn, how_to_restore, is_address};
use crate::seal::Sealing;
use crate::serve;
use clap::{Args, Subcommand};
use nbk_core::op::AddBackup;
use nbk_core::{BackupPlace, BackupWay, Error as CoreError, Failing};
use nbk_safe::{
    Backup, Doors, Folder, Keeper, Missing, News, NoFolders, Places, StillFolders, Target, Way,
    restore,
};
use nbk_store::{Key, SealedSoFar, Secret, Store};
use nbk_tree::{Safekeeping, Tree};
use std::collections::BTreeSet;
use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

type Result<T> = std::result::Result<T, String>;

/// Which organization.
#[derive(Args)]
pub struct Here {
    /// Where the organization is kept, if it is not in the usual place
    #[arg(long, env = "NBK_FOLDER")]
    folder: Option<PathBuf>,
}

impl Here {
    pub fn folder(&self) -> Result<PathBuf> {
        let folder = match &self.folder {
            Some(folder) => folder.clone(),
            None => serve::home()?,
        };
        if !folder.join("org.db").exists() {
            return Err(format!("there is no organization in {}", folder.display()));
        }
        Ok(folder)
    }

    fn keeper(&self) -> Result<(PathBuf, Keeper)> {
        let folder = self.folder()?;
        let keeper = Keeper::new(&folder).with(away::doors(Arc::default()));
        Ok((folder, keeper))
    }
}

#[derive(Args)]
pub struct Backups {
    #[command(subcommand)]
    what: What,
}

#[derive(Subcommand)]
enum What {
    /// Makes backups at a place from now on, and the first one right away. Best is one in
    /// another house.
    ///
    /// The place is a folder, such as one on another disk, or an address:
    ///
    ///   s3://s3.eu-central-1.amazonaws.com/harbor/backup   a bucket, and a folder in it
    ///   sftp://sam@nas.home/srv/backup                     another server, over SSH
    ///
    /// It asks for the password. The same place again changes the password.
    #[command(verbatim_doc_comment)]
    Add {
        /// The folder, or the address
        place: PathBuf,
        /// How many minutes there are between two backups
        #[arg(long, default_value_t = 60)]
        every: u32,
        #[command(flatten)]
        sign_in: SignIn,
        #[command(flatten)]
        here: Here,
    },
    /// Says where backups go, and how old the last good one is
    List {
        #[command(flatten)]
        here: Here,
    },
    /// Makes a backup now
    Now {
        #[command(flatten)]
        here: Here,
    },
    /// Looks whether a backup could be restored. Also on a computer without the
    /// organization, with the key and the address
    Check {
        /// The folder or the address. Left out, every one there is
        place: Option<PathBuf>,
        /// A file with the key in it, on a computer without the organization. Left out,
        /// it asks for the key
        #[arg(long)]
        key_file: Option<PathBuf>,
        #[command(flatten)]
        sign_in: SignIn,
        /// Reads every byte. This finds what a disk has damaged, and takes a while
        #[arg(long)]
        all: bool,
        #[command(flatten)]
        here: Here,
    },
    /// Makes no more backups at a place. What is there stays
    Remove {
        /// The folder or the address
        place: PathBuf,
        #[command(flatten)]
        here: Here,
    },
}

/// The key of the organization. Its files and its backups are encrypted with it.
#[derive(Args)]
pub struct ShowKey {
    /// Moves it to this file, such as one on another disk, and remembers where. The
    /// organization does not open while that disk is not there
    #[arg(long, value_name = "FILE", conflicts_with_all = ["saved", "put_back"])]
    move_to: Option<PathBuf>,
    /// Puts it back if its file is gone. It asks for what `nbk key` once showed
    #[arg(long, conflicts_with = "saved")]
    put_back: bool,
    /// Says that it is written down somewhere else, so nobody has to be reminded
    #[arg(long)]
    saved: bool,
    #[command(flatten)]
    here: Here,
}

#[derive(Args)]
pub struct Restore {
    /// The folder with the backup, or its address: s3://… or sftp://…
    place: PathBuf,
    #[command(flatten)]
    sign_in: SignIn,
    /// Where to put the organization. The folder must be new or empty
    #[arg(long, env = "NBK_FOLDER")]
    folder: Option<PathBuf>,
    /// Which state, as `nbk restore --list` shows it. Left out, the newest
    #[arg(long)]
    state: Option<String>,
    /// Only shows the states there are
    #[arg(long)]
    list: bool,
    /// A file with the key in it. Left out, it asks for the key
    #[arg(long)]
    key_file: Option<PathBuf>,
}

fn now() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_millis() as i64)
}

fn say(text: impl std::fmt::Display) {
    // Whoever does not want to hear it closed the other end.
    let _ = writeln!(std::io::stdout(), "{text}");
}

/// Something wrong, in words of this program.
fn wrong(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// How long ago something was.
fn ago(at: i64) -> String {
    let minutes = (now() - at) / 60_000;
    match minutes {
        ..1 => "less than a minute ago".into(),
        1 => "a minute ago".into(),
        2..120 => format!("{minutes} minutes ago"),
        120..2880 => format!("{} hours ago", minutes / 60),
        _ => format!("{} days ago", minutes / 1440),
    }
}

fn size(bytes: u64) -> String {
    match bytes {
        0..1_000_000 => format!("{} KB", bytes.div_ceil(1000)),
        1_000_000..1_000_000_000 => format!("{:.1} MB", bytes as f64 / 1e6),
        _ => format!("{:.1} GB", bytes as f64 / 1e9),
    }
}

/// When a state is from, in UTC, for people.
fn date(at: i64) -> String {
    // https://howardhinnant.github.io/date_algorithms.html#civil_from_days
    let (days, rest) = (
        at.div_euclid(86_400_000),
        at.rem_euclid(86_400_000) / 60_000,
    );
    let days = days + 719_468;
    let (era, day) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let from_march = (5 * day + 2) / 153;
    let day = day - (153 * from_march + 2) / 5 + 1;
    let month = if from_march < 10 {
        from_march + 3
    } else {
        from_march - 9
    };
    let year = era * 400 + year + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        rest / 60,
        rest % 60
    )
}

/// What everybody has to hear until they did it.
fn remind(keeper: &Keeper) -> Result<()> {
    if !keeper.wishes().map_err(wrong)?.key_is_saved {
        say(
            "\nThe key of this organization is only on this computer. Without it nobody can open \
             the backup or read the files, not even you.\n  nbk key          shows it, to write it down or to keep \
             in a password manager\n  nbk key --saved  once you have done that",
        );
    }
    Ok(())
}

impl Backups {
    pub fn run(self) -> Result<()> {
        match self.what {
            What::Add {
                place,
                every,
                sign_in,
                here,
            } => {
                let (folder, keeper) = here.keeper()?;
                let place = match is_address(&place) {
                    Some(address) => add_away(&keeper, address, every, &sign_in)?,
                    None => {
                        keeper.add(&place, every).map_err(wrong)?;
                        place
                    }
                };
                say(format!("Backups go to {} from now on.", place.display()));
                if keeper.is_on_the_same_disk(&place) {
                    say(
                        "That is on the same disk as the organization. If the disk breaks, both \
                         are gone. Add a second one somewhere else.",
                    );
                }
                make_now(&folder, &keeper)?;
                remind(&keeper)
            }
            What::List { here } => {
                let (_, keeper) = here.keeper()?;
                list(&keeper)?;
                remind(&keeper)
            }
            What::Now { here } => {
                let (folder, keeper) = here.keeper()?;
                make_now(&folder, &keeper)?;
                remind(&keeper)
            }
            What::Check {
                place,
                key_file,
                sign_in,
                all,
                here,
            } => {
                let Some(place) = place else {
                    let (_, keeper) = here.keeper()?;
                    let places = keeper.wishes().map_err(wrong)?.places.into_iter();
                    return check(
                        places.map(|place| (keeper.open(&place.path), place.path)),
                        all,
                    );
                };
                // The organization knows the way, if it is here.
                if let (Ok((_, keeper)), None) = (here.keeper(), &key_file)
                    && let Some(place) = on_the_list(&keeper, &place)?
                {
                    return check([(keeper.open(&place), place)], all);
                }
                let key = given_key(key_file.as_deref())?;
                let target = there(&place, &sign_in)?;
                check([(Backup::open(target, &key, None), place)], all)
            }
            What::Remove { place, here } => {
                let (_, keeper) = here.keeper()?;
                let none = || format!("no backups go to {}", place.display());
                let place = on_the_list(&keeper, &place)?.ok_or_else(none)?;
                if !keeper.forget(&place).map_err(wrong)? {
                    return Err(none());
                }
                say(format!(
                    "No more backups go to {}. What is there stays.",
                    place.display()
                ));
                Ok(())
            }
        }
    }
}

/// Adds a place on another server. Gives what it is called.
fn add_away(keeper: &Keeper, address: &str, every: u32, sign_in: &SignIn) -> Result<PathBuf> {
    let known = on_the_list(keeper, Path::new(address))?.is_some();
    let way = sign_in.way(address, known)?;
    let shown = way.settings.contains_key("server_key");
    let path = keeper.add_away(way, every).map_err(wrong)?;
    let places = keeper.wishes().map_err(wrong)?.places;
    let place = places.into_iter().find(|place| place.path == path);
    let settings = place.and_then(|place| place.away).map(|away| away.settings);
    if let (false, Some(key)) = (shown, settings.and_then(|it| it.get("server_key").cloned())) {
        say_key(&key);
    }
    Ok(path)
}

fn say_key(key: &str) {
    say(format!(
        "The server shows this key: {key}\nWith another one, nothing is sent there. To be sure \
         that it is the right server, compare it with\n  ssh-keygen -lf \
         /etc/ssh/ssh_host_ed25519_key.pub\non that server."
    ));
}

/// The place on the list that somebody means, by the folder or the address.
fn on_the_list(keeper: &Keeper, place: &Path) -> Result<Option<PathBuf>> {
    let path = match is_address(place) {
        Some(address) => {
            let way = nbk_offsite::Address::read(address).map_err(wrong)?.way();
            let name = away::doors(Arc::default()).name(&way);
            PathBuf::from(name.map_err(wrong)?)
        }
        None => std::path::absolute(place).map_err(wrong)?,
    };
    let places = keeper.wishes().map_err(wrong)?.places;
    Ok(places.into_iter().map(|it| it.path).find(|it| *it == path))
}

/// The place with a backup, for whoever has no organization here.
fn there(place: &Path, sign_in: &SignIn) -> Result<Box<dyn Target>> {
    let Some(address) = is_address(place) else {
        return Ok(Box::new(Folder::new(place)));
    };
    let way = sign_in.way(address, false)?;
    let shown = way.settings.contains_key("server_key");
    let looked = away::doors(Arc::default()).look(&way);
    let (settings, target) = looked.map_err(wrong)?;
    if let (false, Some(key)) = (shown, settings.get("server_key")) {
        say_key(key);
    }
    Ok(target)
}

/// Makes every backup now, here or in the server that runs.
fn make_now(folder: &Path, keeper: &Keeper) -> Result<()> {
    let places = keeper.wishes().map_err(wrong)?.places;
    if places.is_empty() {
        return Err("there is no place for backups yet. Add one with `nbk backup add`".into());
    }
    let began = now();
    keeper.ask().map_err(wrong)?;
    match Store::open(folder) {
        Ok(store) => {
            let go = AtomicBool::new(false);
            keeper.run(&store, &NoFolders, &now, &go).map_err(wrong)?;
        }
        Err(nbk_store::Error::InUse { .. }) => {
            say("The server is making it.");
            wait_for(keeper, began)?;
        }
        Err(e) => return Err(e.to_string()),
    }
    let status = keeper.status().map_err(wrong)?;
    let mut failed = Vec::new();
    for place in places {
        let status = status.get(&place.path).cloned().unwrap_or_default();
        let path = place.path.display();
        if status.began < Some(began) {
            let how = "`nbk backup list` says when it is done";
            say(format!("{path}: goes on in the server. {how}."));
            continue;
        }
        match status.failing {
            Some((_, why)) => failed.push(format!("{path}: {why}")),
            None => say(format!("{path}: done, {} written.", size(status.written))),
        }
        for trouble in status.troubles {
            say(format!("  Something is wrong here: {trouble}"));
        }
    }
    match failed.is_empty() {
        true => Ok(()),
        false => Err(failed.join("\n")),
    }
}

/// Waits until the server has tried every place, and began after that moment. One
/// that was going on already may lack what changed just before. A first backup can take
/// hours, and nobody has to wait here for that.
fn wait_for(keeper: &Keeper, since: i64) -> Result<()> {
    let began = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(200));
        let status = keeper.status().map_err(wrong)?;
        let places = keeper.wishes().map_err(wrong)?.places;
        let last = |path: &PathBuf| status.get(path).and_then(|status| status.began);
        if places.iter().all(|place| last(&place.path) >= Some(since)) {
            return Ok(());
        }
        if began.elapsed() > Duration::from_secs(60) {
            return Ok(());
        }
    }
}

fn list(keeper: &Keeper) -> Result<()> {
    let places = keeper.wishes().map_err(wrong)?.places;
    if places.is_empty() {
        say(
            "Nothing makes backups of this organization yet. Begin with\n  nbk backup add <folder or address>",
        );
        return Ok(());
    }
    let status = keeper.status().map_err(wrong)?;
    for place in places {
        let status = status.get(&place.path).cloned().unwrap_or_default();
        let good = status.good.map_or("never".into(), ago);
        say(format!(
            "{}\n  every {} minutes, last good one {good}",
            place.path.display(),
            place.every
        ));
        if let Some((since, why)) = status.failing {
            say(format!("  It does not work since {}: {why}", date(since)));
        }
        if status.keeps_all {
            say("  Nothing can be removed there, so old states stay and it only grows");
        }
        if place.away.is_some() {
            say(format!("  From any computer: {}", how_to_restore(&place)));
        }
        match keeper.states(&place.path) {
            Ok(states) => {
                for state in states {
                    say(format!("  {}", date(state.at)));
                }
            }
            Err(e) => say(format!("  {e}")),
        }
    }
    Ok(())
}

fn check(
    places: impl IntoIterator<Item = (nbk_safe::Result<Backup>, PathBuf)>,
    all: bool,
) -> Result<()> {
    let go = AtomicBool::new(false);
    let (mut bad, mut newest) = (false, true);
    for (backup, place) in places {
        let mut backup = backup.map_err(wrong)?;
        let checked = backup.check(all, &go).map_err(wrong)?;
        let (states, whole) = (checked.states, checked.whole);
        say(format!(
            "{}: {whole} of {states} states are whole",
            place.display()
        ));
        if all {
            say(format!("  {} read", size(checked.bytes)));
        }
        for trouble in &checked.troubles {
            say(format!("  {trouble}"));
        }
        for (what, many) in &checked.before {
            let when = match many {
                1 => "When 1 state was made".into(),
                _ => format!("When {many} states were made"),
            };
            say(format!("  {when}: {what}"));
        }
        bad |= !checked.troubles.is_empty() || states == 0;
        newest &= checked.newest;
    }
    match (bad, newest) {
        (false, _) => Ok(()),
        // What an older one lacks may be nowhere any more, such as a database that has
        // changed since.
        (true, true) => Err(
            "the newest state is whole. An older one lacks something, and only gets it back \
             if it is still here the way it was then"
                .into(),
        ),
        (true, false) => {
            Err("a backup is damaged. `nbk backup now` copies again what is missing".into())
        }
    }
}

impl ShowKey {
    pub fn run(self) -> Result<()> {
        let (folder, keeper) = self.here.keeper()?;
        if let Some(to) = &self.move_to {
            nbk_store::move_key(&folder, to).map_err(wrong)?;
            say(format!(
                "The key is in {} from now on. The organization only opens while that file is \
                 there. This is no copy: keep one as well, `nbk key` shows it.",
                to.display()
            ));
            if !keeper.key_is_apart().map_err(wrong)? {
                say(
                    "That is on the same disk as the organization, so whoever has the disk has \
                     both.",
                );
            }
            return Ok(());
        }
        if self.put_back {
            nbk_store::put_key_back(&folder, &typed_key()?).map_err(wrong)?;
            keeper.key_is_saved().map_err(wrong)?;
            say(format!(
                "The key is back, in {}",
                folder.join("key").display()
            ));
            return Ok(());
        }
        if self.saved {
            keeper.key_is_saved().map_err(wrong)?;
            say("Good. Keep it apart from the backup: whoever has both can read everything.");
            return Ok(());
        }
        let key = keeper.key().map_err(wrong)?;
        say(&*key.text());
        if std::io::stdout().is_terminal() {
            say(
                "\nThe files of the organization and its backups are encrypted with this. Write it \
                 down, or keep it in a password manager, and not beside a backup. Without it \
                 nobody can read any of them again, not even you.\n\
                 Once it is saved:  nbk key --saved",
            );
            let places = keeper.wishes().map_err(wrong)?.places;
            let away: Vec<_> = places.iter().filter(|it| it.away.is_some()).collect();
            if !away.is_empty() {
                say(
                    "\nIf this computer is lost, you also need the way to a backup, and the \
                     password for it or a new one from whoever runs that server. Write this down \
                     as well:",
                );
                for place in away {
                    say(format!("  {}", how_to_restore(place)));
                }
            }
            say(format!(
                "\nIt is in {}",
                keeper.key_file().map_err(wrong)?.display()
            ));
            if !keeper.key_is_apart().map_err(wrong)? {
                say(
                    "That is on the same disk as the organization, so whoever has the disk has \
                     both. To keep it on another one, such as a USB stick that is only there when \
                     the server starts:  nbk key --move-to <file>",
                );
            }
            let open = nbk_store::not_sealed(&folder).map_err(wrong)?;
            if open > 0 {
                say(format!(
                    "\n{open} files from before are not encrypted yet. The server does that \
                     while it runs, and `nbk seal` without it."
                ));
            }
        }
        Ok(())
    }
}

impl Restore {
    pub fn run(self) -> Result<()> {
        let into = match &self.folder {
            Some(folder) => folder.clone(),
            None => serve::home()?,
        };
        if !self.list && into.join("org.db").exists() {
            return Err(format!(
                "there is an organization in {} already. Choose another folder with --folder",
                into.display()
            ));
        }
        let key = given_key(self.key_file.as_deref())?;
        let target = there(&self.place, &self.sign_in)?;
        let backup = Backup::open(target, &key, None).map_err(wrong)?;
        let states = backup.states().map_err(wrong)?;
        if self.list {
            for state in states {
                let name = state.name.trim_start_matches("states/");
                say(format!("{name}  {}", date(state.at)));
            }
            return Ok(());
        }
        say(format!("Restoring into {}", into.display()));
        crate::keep::make(&into).map_err(|e| format!("{}: {e}", into.display()))?;
        let state = self.state.as_deref();
        let restored = restore(&backup, &key, state, &into, now()).map_err(wrong)?;
        // Opening it settles what was on its way when the backup was made.
        let store = Store::open(&into).map_err(wrong)?;
        // Not only what we know of. Nobody should find out later that something is
        // not there.
        let missing = nbk_safe::missing(&store).map_err(wrong)?;
        let whole = restored.troubles.is_empty() && missing == Missing::default();
        say(format!(
            "{} is as it was at {}: {} files, {}.",
            if whole {
                "Everything"
            } else {
                "Not everything"
            },
            date(restored.state.at),
            restored.files,
            size(restored.bytes)
        ));
        for trouble in &restored.troubles {
            say(format!("  Except: {trouble}"));
        }
        let nodes = [&restored.nodes[..], &missing.nodes].concat();
        let names = nodes.iter().map(|node| store.whereabouts(node));
        let names: std::result::Result<BTreeSet<_>, _> = names.collect();
        for name in names.map_err(wrong)? {
            say(format!("  Not all of it is as it was: {name}"));
        }
        let lost: BTreeSet<_> = restored.lost.iter().chain(&missing.files).collect();
        for lost in lost.iter().take(100) {
            let of = store.who_has(lost).map_err(wrong)?;
            say(format!("  Lost: {}", of.join(", ")));
        }
        if lost.len() > 100 {
            say(format!("  And {} more files are lost.", lost.len() - 100));
        }
        drop(store);
        let keeper = Keeper::new(&into);
        // Whoever restores it has the key somewhere else, or could not.
        keeper.key_is_saved().map_err(wrong)?;
        say(format!(
            "\nWhat happened after that is not in it. Somebody whose access was taken away since \
             has it again, and what was sent since may be sent once more. Look at both.\n\
             Computers and phones that sync bring back what only they have, once they are \
             online.\n\n\
             Start it with\n  nbk serve --folder '{0}'\n\
             It makes no backups yet:\n  nbk backup add <folder or address> --folder '{0}'",
            into.display()
        ));
        Ok(())
    }
}

/// The key from a file, or as somebody types it.
fn given_key(file: Option<&Path>) -> Result<Key> {
    let Some(file) = file else {
        return typed_key();
    };
    let bytes = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    if bytes.len() == 32 {
        // The file as the organization keeps it.
        return Key::read(file).map_err(wrong);
    }
    let text = String::from_utf8(bytes).map_err(|_| "there is no key in that file".to_owned())?;
    Key::from_text(&text).map_err(wrong)
}

/// The key as somebody types it, from paper.
fn typed_key() -> Result<Key> {
    if std::io::stdin().is_terminal() {
        say("The key of the organization, as `nbk key` showed it:");
    }
    let mut line = String::new();
    let read = std::io::stdin().lock().read_line(&mut line);
    read.map_err(wrong)?;
    Key::from_text(&line).map_err(wrong)
}

/// Folders of a tree that is in use.
struct InUse<'a>(&'a Tree);

impl StillFolders for InUse<'_> {
    fn while_still(&self, node: &str, read: &mut dyn FnMut()) -> std::result::Result<(), String> {
        self.0.while_still(node, read).map_err(|e| e.to_string())
    }

    fn copy_last(&self, node: &str) -> Vec<String> {
        self.0.copied_last(node)
    }
}

/// What the tree tells Admins about the backups.
struct Told(Keeper, Arc<Store>);

impl Safekeeping for Told {
    fn backups(&self) -> Result<nbk_core::Backups> {
        let wishes = self.0.wishes().map_err(wrong)?;
        let mut status = self.0.status().map_err(wrong)?;
        let mut troubles = Vec::new();
        let mut places = Vec::new();
        for place in wishes.places {
            let status = status.remove(&place.path).unwrap_or_default();
            // The same is wrong at every place.
            troubles.extend(status.troubles.into_iter());
            let failing = status.failing.map(|(since, why)| Failing { since, why });
            let path = place.path.display().to_string();
            let set = |name: &str| {
                let away = place.away.as_ref()?;
                away.settings.get(name).filter(|it| !it.is_empty()).cloned()
            };
            places.push(BackupPlace {
                way: match set("way").as_deref() {
                    Some("s3") => BackupWay::S3,
                    Some("sftp") => BackupWay::Sftp,
                    _ => BackupWay::Folder,
                },
                server: set("server"),
                folder: match place.away {
                    Some(_) => set("folder").unwrap_or_default(),
                    None => path.clone(),
                },
                user: set("user"),
                region: set("region"),
                server_key: set("server_key"),
                same_disk: place.away.is_none() && self.0.is_on_the_same_disk(&place.path),
                keeps_all: status.keeps_all,
                path,
                every: place.every,
                good: status.good,
                states: status.states,
                failing,
            });
        }
        troubles.sort();
        troubles.dedup();
        let sealed = self.1.sealed_so_far().map_err(wrong)?;
        Ok(nbk_core::Backups {
            key_saved: wishes.key_is_saved,
            key_at: self.0.key_file().map_err(wrong)?.display().to_string(),
            key_apart: self.0.key_is_apart().map_err(wrong)?,
            encrypting: sealed != SealedSoFar::Everything,
            places,
            troubles,
        })
    }

    fn make_one(&self) -> Result<()> {
        self.0.ask().map_err(wrong)
    }

    fn add(&self, place: AddBackup) -> nbk_core::Result<()> {
        let every = place.every.unwrap_or(60);
        if place.way == BackupWay::Folder {
            let path = PathBuf::from(place.folder.trim());
            if !path.is_absolute() {
                let why = "has to be the whole path on the server, such as /mnt/copies";
                return Err(CoreError::bad_input("folder", why));
            }
            return self.0.add(&path, every).map_err(for_the_app);
        }
        let way = way_of(place);
        // It waits for another server, and brings its own threads for that. They do not
        // work on one that belongs to this server.
        let added = std::thread::scope(|scope| {
            let add = scope.spawn(|| self.0.add_away(way, every));
            add.join()
        });
        let broken = |_| CoreError::broken("adding a place for backups stopped halfway");
        added.map_err(broken)?.map(|_| ()).map_err(for_the_app)
    }

    fn remove(&self, path: &str) -> nbk_core::Result<()> {
        match self.0.forget(Path::new(path)).map_err(for_the_app)? {
            true => Ok(()),
            false => Err(CoreError::not_found("this place for backups")),
        }
    }
}

/// How to get to a place that somebody typed in the app.
fn way_of(place: AddBackup) -> Way {
    let mut way = Way::default();
    let settings = [
        ("server", place.server),
        ("folder", Some(place.folder)),
        ("user", place.user),
        ("region", place.region),
        ("server_key", place.server_key),
    ];
    for (name, value) in settings {
        if let Some(value) = value {
            way.settings.insert(name.into(), value.trim().to_owned());
        }
    }
    let is = if place.way == BackupWay::S3 {
        "s3"
    } else {
        "sftp"
    };
    way.settings.insert("way".into(), is.into());
    let secrets = [
        ("password", place.password),
        ("key", place.key),
        ("phrase", place.phrase),
    ];
    for (name, secret) in secrets {
        if let Some(secret) = secret.filter(|secret| !secret.reveal().is_empty()) {
            way.secrets
                .insert(name.into(), Secret::new(secret.reveal()));
        }
    }
    way
}

/// What went wrong, beside the field it is about.
fn for_the_app(e: nbk_safe::Error) -> CoreError {
    match e {
        nbk_safe::Error::Input { field, why } => CoreError::bad_input(field, why),
        nbk_safe::Error::WrongKey => CoreError::bad_input(
            "folder",
            "has the backup of another organization in it. Choose another one",
        ),
        e => CoreError::refused(e.to_string()),
    }
}

/// Makes backups for as long as the server runs, on threads of their own: one for folders
/// here, and one for places on other servers, which can take a long time.
pub struct Keeping {
    stop: Arc<AtomicBool>,
    threads: Vec<std::thread::JoinHandle<()>>,
}

/// What both threads need.
struct Shared {
    keeper: Keeper,
    store: Arc<Store>,
    tree: Tree,
    stop: Arc<AtomicBool>,
    /// Held while something goes to another server.
    away: Mutex<()>,
}

impl Shared {
    /// Looks every few seconds whether something is due, until the server ends.
    fn keep(&self, which: Places) {
        let mut sealing = Sealing::default();
        let mut said = None;
        while !self.stop.load(Ordering::Relaxed) {
            // Files from before are encrypted only while nobody reads all of them.
            if which == Places::Here
                && let Ok(_nobody) = self.away.try_lock()
                && let Some(text) = sealing.go_on(&self.store, &self.stop)
            {
                tell(&self.tree, &text);
            }
            let still = InUse(&self.tree);
            let busy = (which == Places::Away).then(|| self.away.lock());
            let news = self
                .keeper
                .run_only(which, &self.store, &still, &now, &self.stop);
            drop(busy);
            match news {
                Ok(news) => {
                    said = None;
                    news.iter()
                        .for_each(|news| tell(&self.tree, &in_words(news)));
                }
                Err(e) if said.as_ref() == Some(&e) => {}
                Err(e) => {
                    eprintln!("nbk: backups: {e}");
                    said = Some(e);
                }
            }
            std::thread::park_timeout(Duration::from_secs(5));
        }
    }
}

impl Keeping {
    /// Begins. Has to be called from within the runtime.
    pub fn begin(folder: &Path, store: Arc<Store>, tree: Tree) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let doors = away::doors(stop.clone());
        let keeper = Keeper::new(folder).with(doors.clone());
        let stopped = stop.clone();
        let told = Told(Keeper::new(folder).with(doors), store.clone());
        if let Err(e) = tree.is_kept_by(Arc::new(told)) {
            eprintln!("nbk: backups: {e}");
        }
        let shared = Arc::new(Shared {
            keeper,
            store,
            tree,
            stop: stopped,
            away: Mutex::default(),
        });
        let mut threads = Vec::new();
        for (name, which) in [("backups", Places::Here), ("backups-away", Places::Away)] {
            let (shared, runtime) = (shared.clone(), tokio::runtime::Handle::current());
            let keep = move || {
                // For the tree, which waits for its turn at a folder.
                let _in = runtime.enter();
                shared.keep(which);
            };
            // Without the thread there are no backups, and the server is still worth more
            // than none.
            let thread = std::thread::Builder::new().name(name.into()).spawn(keep);
            let thread = thread.inspect_err(|e| eprintln!("nbk: no backups: {e}"));
            threads.extend(thread);
        }
        Self { stop, threads }
    }
}

impl Drop for Keeping {
    /// A backup that is being made stops at the next piece, and goes on from there
    /// the next time.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.threads.iter().for_each(|it| it.thread().unpark());
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

fn in_words(news: &News) -> String {
    match news {
        News::Stopped { place, why } => {
            format!(
                "The backup to {} does not work any more: {why}",
                place.display()
            )
        }
        News::Damaged { place, what } => format!(
            "Something in the organization is damaged, as the backup in {} noticed: {what}",
            place.display()
        ),
    }
}

/// Tells everybody who runs the organization, and whoever reads what the server says.
fn tell(tree: &Tree, text: &str) {
    eprintln!("nbk: {text}");
    if let Err(e) = tree.tell_admins(text) {
        eprintln!("nbk: nobody could be told: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::date;

    #[test]
    fn dates_are_right() {
        assert_eq!(date(0), "1970-01-01 00:00 UTC");
        assert_eq!(date(1_798_189_260_000), "2026-12-25 09:01 UTC");
        assert_eq!(date(1_709_164_800_000), "2024-02-29 00:00 UTC");
    }
}
