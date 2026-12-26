//! `nbk job`: running something on a computer that belongs to the organization, and
//! reading what it prints as if it ran here.

use crate::show::{self, plain};
use crate::there::{There, ask, words};
use clap::{Args, Subcommand};
use nbk_core::{Error, FileForJob, Hidden, Job, JobState, JobTurn, Target, op};
use nbk_remote::Remote;
use std::collections::BTreeMap;
use std::io::{self, IsTerminal as _, Write as _};
use std::time::Duration;

type Result<T> = std::result::Result<T, String>;

/// How long the server waits for something new before it answers.
const WAIT: u32 = 20;
/// How long to wait after the connection was lost, before asking again.
const AGAIN: Duration = Duration::from_secs(2);

#[derive(Args)]
pub struct Jobs {
    #[command(flatten)]
    there: There,
    /// Print the answer as JSON, for a program
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    what: What,
}

#[derive(Subcommand)]
enum What {
    /// Runs something, and shows what it prints. It ends the way the job does:
    /// nbk job run /work --image alpine:3 -- uname -a
    Run(Box<Run>),
    /// Lists jobs, the newest first
    List {
        /// Only what belongs to this node
        at: Option<String>,
        /// Only what ran on this computer
        #[arg(long)]
        computer: Option<String>,
        /// Only what is waiting, running, done, failed or stopped
        #[arg(long)]
        state: Option<String>,
        /// How many
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// Says everything about a job
    Show {
        /// Its ID
        id: String,
    },
    /// Shows what a job printed, and goes on until it is over
    Log {
        /// Its ID
        id: String,
        /// Which try. Left out, the last one
        #[arg(long)]
        turn: Option<u32>,
        /// Only what is there now
        #[arg(long)]
        now: bool,
    },
    /// Stops a job
    Stop {
        /// Its ID
        id: String,
    },
    /// Runs a job that is over once more
    Again {
        /// Its ID
        id: String,
    },
}

#[derive(Args)]
struct Run {
    /// What it belongs to, such as a folder. At a computer, it runs on that one
    at: String,
    /// The program and what it gets, after --
    #[arg(last = true)]
    args: Vec<String>,
    /// A script for the shell, in place of a program
    #[arg(long, value_name = "SCRIPT")]
    run: Option<String>,
    /// The image of a container. Without one it runs on the computer itself
    #[arg(long)]
    image: Option<String>,
    /// What to call it
    #[arg(long)]
    title: Option<String>,
    /// Only on a computer with this tag. Can be there several times
    #[arg(long = "tag", value_name = "TAG")]
    tags: Vec<String>,
    /// Only on this computer
    #[arg(long, value_name = "COMPUTER")]
    on: Option<String>,
    /// Something for its environment, as NAME=value
    #[arg(long = "env", value_name = "NAME=VALUE")]
    env: Vec<String>,
    /// A secret for its environment. The value is that of the variable with this name
    /// here, so that nobody reads it in the list of programs
    #[arg(long = "secret", value_name = "NAME")]
    secrets: Vec<String>,
    /// A file of the tree for it, as where/to/put/it=/path/in/the/tree
    #[arg(long = "file", value_name = "TO=FILE")]
    files: Vec<String>,
    /// A file or folder it leaves, to keep
    #[arg(long, value_name = "PATH")]
    keep: Vec<String>,
    /// The folder to keep it in. Left out, what it belongs to
    #[arg(long, value_name = "FOLDER")]
    into: Option<String>,
    /// How many cores it needs
    #[arg(long)]
    cores: Option<u32>,
    /// How much memory it needs, such as 2GB
    #[arg(long, value_parser = memory)]
    memory: Option<u64>,
    /// After how many seconds it is ended. Left out, an hour
    #[arg(long, value_name = "SECONDS")]
    limit: Option<u32>,
    /// How often it is tried, all in all
    #[arg(long, value_name = "TIMES")]
    tries: Option<u32>,
    /// How many seconds to wait before the second try
    #[arg(long, value_name = "SECONDS")]
    wait: Option<u32>,
    /// Only start it, and print its ID
    #[arg(long)]
    detach: bool,
}

fn memory(text: &str) -> Result<u64> {
    let end = text.find(|c: char| !c.is_ascii_digit() && c != '.');
    let (number, unit) = text.split_at(end.unwrap_or(text.len()));
    let wrong = || format!("{text} is no amount of memory, such as 2GB");
    let number: f64 = number.parse().map_err(|_| wrong())?;
    let times = match unit.trim().to_ascii_uppercase().as_str() {
        "" | "B" => 0,
        "K" | "KB" => 10,
        "M" | "MB" => 20,
        "G" | "GB" => 30,
        _ => return Err(wrong()),
    };
    Ok((number * f64::from(1_u32 << times)) as u64)
}

fn target(text: &str) -> Result<Target> {
    text.parse().map_err(|e: Error| e.to_string())
}

fn pair<'a>(text: &'a str, what: &str) -> Result<(&'a str, &'a str)> {
    let pair = text.split_once('=');
    pair.ok_or_else(|| format!("{text} needs a = in it, as in {what}"))
}

impl Run {
    fn ask(self) -> Result<op::StartJob> {
        let mut env = BTreeMap::new();
        for one in &self.env {
            let (name, value) = pair(one, "NAME=value")?;
            env.insert(name.to_owned(), value.to_owned());
        }
        let mut secrets = BTreeMap::new();
        for name in self.secrets {
            let value = std::env::var(&name);
            let value = value.map_err(|_| format!("there is no variable {name} here"))?;
            secrets.insert(name, Hidden::new(value));
        }
        let mut files = Vec::new();
        for one in &self.files {
            let (to, from) = pair(one, "src/main.rs=/work/main.rs")?;
            files.push(FileForJob {
                to: to.to_owned(),
                from: target(from)?,
            });
        }
        Ok(op::StartJob {
            r#ref: target(&self.at)?,
            title: self.title,
            image: self.image,
            run: self.run,
            args: self.args,
            env,
            secrets,
            files,
            keep: self.keep,
            into: self.into.as_deref().map(target).transpose()?,
            tags: self.tags,
            computer: self.on.as_deref().map(target).transpose()?,
            cores: self.cores,
            memory: self.memory,
            limit: self.limit,
            tries: self.tries,
            wait: self.wait,
        })
    }
}

fn state(state: JobState) -> &'static str {
    match state {
        JobState::Waiting => "waiting",
        JobState::Running => "running",
        JobState::Done => "done",
        JobState::Failed => "failed",
        JobState::Stopped => "stopped",
    }
}

/// Says something about the job, next to what it prints itself.
fn aside(text: &str) {
    let _ = writeln!(io::stderr(), "nbk: {}", plain(text));
}

/// Where a job is, for somebody who follows it.
fn news(job: &Job) -> String {
    let last = job.turns.last();
    let on = last.and_then(|turn| turn.computer.as_ref());
    let on = on.map_or("a computer".to_owned(), |on| on.name.clone());
    let why = job.why.as_deref().unwrap_or_default();
    match job.state {
        JobState::Waiting if why.is_empty() => "waiting for a computer".to_owned(),
        JobState::Waiting => format!("waiting: {why}"),
        JobState::Running => {
            let tried = job.turns.iter().filter(|turn| !turn.refused).count();
            match job.tries {
                1 => format!("running on {on}"),
                tries => format!("running on {on}, try {tried} of {tries}"),
            }
        }
        JobState::Done => "done".to_owned(),
        JobState::Failed => format!("failed: {why}"),
        JobState::Stopped => format!("stopped: {why}"),
    }
}

/// Which try this is, and where.
fn trying(job: &Job, turn: &JobTurn) -> String {
    let on = turn.computer.as_ref();
    let on = on.map_or("a computer", |on| on.name.as_str());
    let tried = job.turns.iter().filter(|one| !one.refused);
    let tried = tried.take_while(|one| one.turn <= turn.turn).count();
    match job.tries {
        1 => format!("running on {on}"),
        tries => format!("running on {on}, try {tried} of {tries}"),
    }
}

/// Says something new about the job, and nothing twice in a row.
fn tell(new: String, told: &mut String) {
    if new != *told {
        aside(&new);
        *told = new;
    }
}

/// Shows what a job prints until it is over, one try after the other. Gives how it
/// ended.
fn follow(remote: &Remote, id: &str, turn: Option<u32>) -> Result<Job> {
    let colors = io::stdout().is_terminal();
    let (mut at, mut after, mut told) = (turn.unwrap_or(0), 0, String::new());
    let look = || ask(remote, op::GetJob { id: id.to_owned() });
    loop {
        if at == 0 || turn.is_some() {
            match look() {
                Ok(job) => tell(news(&job), &mut told),
                // The job does not care whether somebody reads along.
                Err(Error::Unavailable { .. }) => {
                    std::thread::sleep(AGAIN);
                    continue;
                }
                Err(e) => return Err(words(e)),
            }
        }
        let printed = ask(
            remote,
            op::JobOutput {
                id: id.to_owned(),
                turn: turn.or((at > 0).then_some(at)),
                after: Some(after),
                last: None,
                wait: Some(WAIT),
                plain: !colors,
            },
        );
        let printed = match printed {
            Ok(printed) => printed,
            Err(Error::Unavailable { .. }) => {
                std::thread::sleep(AGAIN);
                continue;
            }
            Err(e) => return Err(words(e)),
        };
        if at == 0 && printed.turn > 0 {
            let job = look().map_err(words)?;
            if let Some(first) = job.turns.iter().find(|one| one.turn == printed.turn) {
                tell(trying(&job, first), &mut told);
            }
        }
        let mut out = io::stdout().lock();
        let shown = out
            .write_all(printed.text.as_bytes())
            .and_then(|()| out.flush());
        drop(out);
        if shown.is_err() {
            // Whoever read this has had enough.
            return look().map_err(words);
        }
        (at, after) = (printed.turn, printed.next);
        if !printed.over {
            continue;
        }
        let job = match look() {
            Err(Error::Unavailable { .. }) => continue,
            job => job.map_err(words)?,
        };
        // There can be more tries by now, and all of them over already.
        let next = job.turns.iter().find(|one| one.turn > at && !one.refused);
        if let (None, Some(next)) = (turn, next) {
            (at, after) = (next.turn, 0);
            tell(trying(&job, next), &mut told);
            continue;
        }
        tell(news(&job), &mut told);
        if turn.is_some() || !matches!(job.state, JobState::Waiting | JobState::Running) {
            return Ok(job);
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Ends this program the way the job ended.
fn end_like(job: &Job) -> Result<()> {
    if job.state == JobState::Done {
        return Ok(());
    }
    let code = job.turns.last().and_then(|turn| turn.code);
    // What does not fit in a byte is still no success.
    let code = code.and_then(|code| u8::try_from(code).ok());
    std::process::exit(code.filter(|code| *code != 0).unwrap_or(1).into())
}

fn json(it: &impl serde::Serialize) -> Result<()> {
    let text = serde_json::to_string_pretty(it).map_err(|e| e.to_string())?;
    println!("{text}");
    Ok(())
}

impl Jobs {
    pub fn run(self) -> Result<()> {
        let remote = self.there.remote()?;
        match self.what {
            What::Run(run) => {
                let detach = run.detach;
                let job = ask(&remote, run.ask()?).map_err(words)?;
                if detach {
                    match self.json {
                        true => json(&job)?,
                        false => println!("{}", job.id),
                    }
                    return Ok(());
                }
                aside(&format!("job {}", job.id));
                end_like(&follow(&remote, &job.id, None)?)
            }
            What::List {
                at,
                computer,
                state,
                limit,
            } => {
                let state = state.map(|state| {
                    let read = serde_json::from_value(state.clone().into());
                    read.map_err(|_| {
                        format!("{state} is none of waiting, running, done, failed, stopped")
                    })
                });
                let ask_for = op::Jobs {
                    r#ref: at.as_deref().map(target).transpose()?,
                    computer: computer.as_deref().map(target).transpose()?,
                    state: state.transpose()?,
                    after: None,
                    limit: Some(limit),
                };
                let page = ask(&remote, ask_for).map_err(words)?;
                match self.json {
                    true => json(&page),
                    false => {
                        println!("{}", show::jobs(&page.items));
                        Ok(())
                    }
                }
            }
            What::Show { id } => {
                let job = ask(&remote, op::GetJob { id }).map_err(words)?;
                match self.json {
                    true => json(&job),
                    false => {
                        println!("{}", show::job(&job));
                        Ok(())
                    }
                }
            }
            What::Log { id, turn, now } => {
                if !now {
                    return end_like(&follow(&remote, &id, turn)?);
                }
                let mut after = 0;
                loop {
                    let printed = op::JobOutput {
                        id: id.clone(),
                        turn,
                        after: Some(after),
                        last: None,
                        wait: None,
                        plain: !io::stdout().is_terminal(),
                    };
                    let printed = ask(&remote, printed).map_err(words)?;
                    if io::stdout().write_all(printed.text.as_bytes()).is_err()
                        || printed.next == after
                    {
                        return Ok(());
                    }
                    after = printed.next;
                }
            }
            What::Stop { id } => {
                let job = ask(&remote, op::StopJob { id }).map_err(words)?;
                aside(&news(&job));
                Ok(())
            }
            What::Again { id } => {
                let job = ask(&remote, op::RunJobAgain { id }).map_err(words)?;
                aside(&format!("job {}", job.id));
                end_like(&follow(&remote, &job.id, None)?)
            }
        }
    }
}

/// Where a job is, in one word.
pub fn word(job: &Job) -> &'static str {
    state(job.state)
}
