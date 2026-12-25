//! `nbk login`: signs in through the browser, so that no password is ever typed
//! into a terminal. The browser brings the answer back to a port on this computer
//! that is only open for as long as that takes.

use crate::there::{Kept, Login, address, runtime, shown};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use clap::Args;
use nbk_remote::Url;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, Read as _, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, String>;

/// How long somebody may take in the browser.
const WAIT: Duration = Duration::from_secs(10 * 60);

#[derive(Args)]
pub struct LogIn {
    /// The address of the server, such as files.example.org
    address: String,
    /// Read a key from the input, and do not open a browser. For a computer
    /// without one. Make the key on the page of your account
    #[arg(long)]
    key: bool,
    /// Only print the link, and open it yourself
    #[arg(long)]
    no_browser: bool,
}

#[derive(Args)]
pub struct LogOut {
    /// The address of the server. Left out, the one you signed in to last
    address: Option<String>,
}

fn random() -> Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|e| format!("the system gave no random numbers: {e}"))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// Reads one line that nobody else is to see. At a terminal it is not shown while
/// it is typed.
pub fn secret(ask: &str) -> Result<String> {
    let shown = Shown::off(ask);
    let mut line = String::new();
    let read = std::io::stdin().lock().take(4_000).read_line(&mut line);
    drop(shown);
    read.map_err(|e| format!("the input: {e}"))?;
    let line = line.trim_end_matches(['\r', '\n']).to_owned();
    match line.is_empty() {
        true => Err("nothing was typed".into()),
        false => Ok(line),
    }
}

/// Shows again what is typed, once it is dropped.
struct Shown {
    #[cfg(unix)]
    before: Option<rustix::termios::Termios>,
}

impl Shown {
    fn off(ask: &str) -> Self {
        if std::io::IsTerminal::is_terminal(&std::io::stdin()) {
            eprint!("{ask}");
        }
        #[cfg(unix)]
        {
            use rustix::termios::{LocalModes, OptionalActions, tcgetattr, tcsetattr};
            let stdin = std::io::stdin();
            let before = tcgetattr(&stdin).ok();
            if let Some(mut silent) = before.clone() {
                silent.local_modes.remove(LocalModes::ECHO);
                let _ = tcsetattr(&stdin, OptionalActions::Now, &silent);
            }
            Self { before }
        }
        #[cfg(not(unix))]
        Self {}
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Some(before) = &self.before {
            use rustix::termios::{OptionalActions, tcsetattr};
            let _ = tcsetattr(std::io::stdin(), OptionalActions::Now, before);
            eprintln!();
        }
    }
}

/// Asks the server something outside the list of operations.
pub fn post(address: &Url, path: &str, key: Option<&str>, body: Option<&Value>) -> Result<Value> {
    let url = address.join(path).map_err(|e| e.to_string())?;
    let client = nbk_remote::client();
    let mut ask = match body {
        Some(body) => client.post(url).body(body.to_string()),
        None => client.get(url),
    };
    if let Some(key) = key {
        ask = ask.bearer_auth(key);
    }
    let place = shown(address);
    let answer = runtime()?.block_on(async move {
        let got = ask
            .send()
            .await
            .map_err(|_| format!("{place} is not answering"))?;
        let fine = got.status().is_success();
        let body = got.bytes().await.map_err(|_| format!("{place} hung up"))?;
        let said: Value = serde_json::from_slice(&body)
            .map_err(|_| format!("{place} is no server of node.black"))?;
        Ok::<_, String>((fine, said))
    });
    match answer? {
        (true, said) => Ok(said),
        (false, said) => {
            let why = said["message"].as_str().unwrap_or("the server said no");
            Err(why.to_owned())
        }
    }
}

impl LogIn {
    pub fn run(self) -> Result<()> {
        let address = address(&self.address)?;
        let about = post(&address, "/auth/about", None, None)?;
        if about.get("node_black").is_none() {
            return Err(format!("{} is no server of node.black", shown(&address)));
        }
        let key = match self.key {
            true => secret("The key: ")?.trim().to_owned(),
            false => self.through_the_browser(&address)?,
        };
        let me = post(&address, "/v1/me", Some(&key), Some(&json!({})))?;
        let name = me["user"]["name"].as_str().unwrap_or("somebody").to_owned();
        let mut kept = Kept::read()?;
        let place = shown(&address);
        let login = Login {
            user: name.clone(),
            key,
        };
        kept.servers.insert(place.clone(), login);
        kept.last = Some(place.clone());
        kept.write()?;
        println!("You are signed in at {place} as {name}.");
        Ok(())
    }

    fn through_the_browser(&self, address: &Url) -> Result<String> {
        let listener = TcpListener::bind("127.0.0.1:0");
        let listener =
            listener.map_err(|e| format!("no port for the browser to come back to: {e}"))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let (verifier, state) = (random()?, random()?);
        let mut link = address.join("/auth/app").map_err(|e| e.to_string())?;
        link.query_pairs_mut()
            .append_pair("app", &format!("nbk on {}", computer()))
            .append_pair("back", &format!("http://127.0.0.1:{port}/"))
            .append_pair(
                "challenge",
                &URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier)),
            )
            .append_pair("state", &state);
        println!("Open this to sign in:\n{link}");
        let _ = std::io::stdout().flush();
        if !self.no_browser {
            open(link.as_str());
        }
        let code = wait_for(&listener, &state)?;
        let trade = json!({ "code": code, "verifier": verifier });
        let got = post(address, "/auth/app_key", None, Some(&trade))?;
        let key = got["key"].as_str();
        key.map(str::to_owned)
            .ok_or_else(|| "the server gave no key".into())
    }
}

/// What to call this computer on the list of the account.
fn computer() -> String {
    let named = ["HOSTNAME", "COMPUTERNAME"].iter();
    let named = named.filter_map(|name| std::env::var(name).ok());
    let mut named = named.filter(|name| !name.is_empty());
    named.next().unwrap_or_else(|| match std::env::consts::OS {
        "macos" => "a Mac".into(),
        "windows" => "a Windows computer".into(),
        _ => "this computer".into(),
    })
}

/// Opens the browser of whoever is at the computer. If that does not work, they
/// have the link.
fn open(link: &str) {
    use std::process::{Command, Stdio};
    let mut command = if cfg!(target_os = "macos") {
        Command::new("open")
    } else if cfg!(windows) {
        let mut command = Command::new("rundll32");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else {
        Command::new("xdg-open")
    };
    command.arg(link).stdin(Stdio::null());
    let _ = command.stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}

/// Waits until the browser comes back with the code. Anything else on this
/// computer can knock at the port as well, and does not know the state.
fn wait_for(listener: &TcpListener, state: &str) -> Result<String> {
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let end = Instant::now() + WAIT;
    while Instant::now() < end {
        let Ok((stream, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        if let Some(answer) = hear(stream, state) {
            return answer;
        }
    }
    Err("nobody came back from the browser".into())
}

fn hear(stream: TcpStream, state: &str) -> Option<Result<String>> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut line = String::new();
    let mut reader = BufReader::new(&stream).take(8 << 10);
    reader.read_line(&mut line).ok()?;
    let path = line.strip_prefix("GET ")?.split(' ').next()?;
    let url = Url::parse("http://127.0.0.1").ok()?.join(path).ok()?;
    let value = |name: &str| {
        let mut all = url.query_pairs();
        all.find(|(known, _)| known == name)
            .map(|(_, value)| value.into_owned())
    };
    if value("state").as_deref() != Some(state) {
        return None;
    }
    let (answer, words) = match value("code") {
        Some(code) => (Ok(code), "You are signed in. You can close this page."),
        None => (
            Err("you said no in the browser".into()),
            "Nothing was connected.",
        ),
    };
    let page = format!(
        "<!doctype html><meta charset=utf-8><title>node.black</title>\
         <body style=\"font:16px system-ui;margin:20vh auto;text-align:center\"><p>{words}"
    );
    let _ = write!(
        &stream,
        "HTTP/1.1 200 OK\r\ncontent-type: text/html\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{page}",
        page.len(),
    );
    Some(answer)
}

impl LogOut {
    pub fn run(self) -> Result<()> {
        let mut kept = Kept::read()?;
        let place = match (&self.address, &kept.last) {
            (Some(text), _) => shown(&address(text)?),
            (None, Some(last)) => last.clone(),
            (None, None) => return Err("you are signed in nowhere".into()),
        };
        let login = kept.servers.remove(&place);
        let login = login.ok_or_else(|| format!("you are not signed in at {place}"))?;
        let done = post(
            &address(&place)?,
            "/auth/sign_out",
            Some(&login.key),
            Some(&json!({})),
        );
        if kept.last.as_ref() == Some(&place) {
            kept.last = kept.servers.keys().next().cloned();
        }
        kept.write()?;
        match done {
            Ok(_) => println!("You are signed out at {place}."),
            Err(why) => println!(
                "The key is gone from this computer, but {place} did not hear of it: {why}. \
                 Cut it off on the page of your account."
            ),
        }
        Ok(())
    }
}
