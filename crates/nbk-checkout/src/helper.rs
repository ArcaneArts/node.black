//! Giving the key of this device to the Git of whoever works in a checkout, so that they can push
//! without typing anything. The key stays where the app keeps it, and is in no file of Git's.

use std::path::Path;
use url::Url;

/// What Git runs to get the key, for its settings: a program of ours with some words for it.
pub fn command(program: &Path, words: &[&str]) -> String {
    // Git gives this to a shell, also on Windows.
    let quoted = |text: &str| format!("'{}'", text.replace('\'', r"'\''"));
    let mut out = format!("!{}", quoted(&program.display().to_string()));
    for word in words {
        out += " ";
        out += &quoted(word);
    }
    out
}

/// The answer to Git, which asks for a name and a password with lines such as
/// `host=files.example.org`. Nothing if it is about another server, or does not ask.
pub fn answer(what: &str, asked: &str, address: &Url, user: &str, key: &str) -> Option<String> {
    if what != "get" {
        // It wants us to keep one or to forget it. We have our own ways for that.
        return None;
    }
    let of = |name: &str| {
        let mut lines = asked.lines().filter_map(|line| line.split_once('='));
        lines.find(|(one, _)| *one == name).map(|(_, value)| value)
    };
    let host = address.host_str()?;
    let host = match address.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    };
    let ours = of("protocol") == Some(address.scheme()) && of("host") == Some(&host);
    ours.then(|| format!("username={user}\npassword={key}\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_is_for_one_server_only() {
        let at = Url::parse("https://files.example.org:8443/").unwrap();
        let ask = |what, text| answer(what, text, &at, "n1", "secret");
        let ours = "protocol=https\nhost=files.example.org:8443\n\n";
        assert_eq!(ask("get", ours).unwrap(), "username=n1\npassword=secret\n");
        for other in [
            "protocol=http\nhost=files.example.org:8443\n",
            "protocol=https\nhost=files.example.org\n",
            "protocol=https\nhost=evil.example\n",
            "",
        ] {
            assert_eq!(ask("get", other), None, "{other}");
        }
        assert_eq!(ask("store", ours), None);
        assert_eq!(ask("erase", ours), None);
    }

    #[test]
    fn a_program_can_be_anywhere() {
        let at = Path::new("/Users/sam/Sam's apps/node.black");
        assert_eq!(
            command(at, &["git-credential", "/a b"]),
            r"!'/Users/sam/Sam'\''s apps/node.black' 'git-credential' '/a b'"
        );
    }
}
