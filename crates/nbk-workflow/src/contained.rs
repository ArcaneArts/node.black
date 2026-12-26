//! What a workflow may ask for a container, and what would give it the computer.

use crate::read::Container;

/// Options that only concern the container itself, and whether each takes a value.
const FINE: &[(&str, bool)] = &[
    ("--add-host", true),
    ("--cpus", true),
    ("--dns", true),
    ("--entrypoint", true),
    ("--env", true),
    ("-e", true),
    ("--expose", true),
    ("--health-cmd", true),
    ("--health-interval", true),
    ("--health-retries", true),
    ("--health-start-period", true),
    ("--health-start-interval", true),
    ("--health-timeout", true),
    ("--hostname", true),
    ("-h", true),
    ("--init", false),
    ("--label", true),
    ("-l", true),
    ("--memory", true),
    ("-m", true),
    ("--name", true),
    ("--network-alias", true),
    ("--no-healthcheck", false),
    ("--platform", true),
    ("--pull", true),
    ("--read-only", false),
    ("--shm-size", true),
    ("--stop-timeout", true),
    ("--tmpfs", true),
    ("--tty", false),
    ("-t", false),
    ("--ulimit", true),
    ("--user", true),
    ("-u", true),
    ("--workdir", true),
    ("-w", true),
];
/// Those of them that we decide ourselves, so they are left out.
const OURS: &[&str] = &[
    "--name",
    "--cpus",
    "--memory",
    "-m",
    "--label",
    "-l",
    "--add-host",
    "--pull",
];

/// Cuts options the way a shell does.
fn words(text: &str) -> Option<Vec<String>> {
    let (mut out, mut word, mut quote) = (Vec::new(), None::<String>, None);
    let mut signs = text.chars();
    while let Some(sign) = signs.next() {
        match (quote, sign) {
            (Some('\''), '\'') | (Some('"'), '"') => quote = None,
            (None, '\'' | '"') => {
                quote = Some(sign);
                word.get_or_insert_default();
            }
            (None | Some('"'), '\\') => word.get_or_insert_default().push(signs.next()?),
            (None, sign) if sign.is_whitespace() => out.extend(word.take()),
            (_, sign) => word.get_or_insert_default().push(sign),
        }
    }
    out.extend(word);
    quote.is_none().then_some(out)
}

/// Whether something can be the name of a variable of a container. With a line of its own
/// in it, or without a value, Docker takes what the computer has under that name.
pub fn variable(name: &str) -> Result<(), String> {
    let odd = |c: char| c.is_control() || c.is_whitespace() || c == '=';
    match name.is_empty() || name.contains(odd) {
        true => Err(format!("{name:?} is no name for a variable of a container")),
        false => Ok(()),
    }
}

/// The options that go to the program that runs containers. An error names one that
/// is not given to anybody.
pub fn options(text: &str) -> Result<Vec<String>, String> {
    let words = words(text).ok_or("the options of a container have a quote without an end")?;
    let (mut out, mut words) = (Vec::new(), words.into_iter());
    while let Some(word) = words.next() {
        let (name, given) = match word.split_once('=') {
            Some((name, value)) => (name.to_owned(), Some(value.to_owned())),
            None => (word, None),
        };
        let known = FINE.iter().find(|(known, _)| *known == name);
        let Some((name, takes)) = known else {
            return Err(format!(
                "a container cannot have {name} here. It could reach the computer with it"
            ));
        };
        let value = match (takes, given) {
            (true, None) => Some(
                words
                    .next()
                    .ok_or_else(|| format!("{name} needs a value"))?,
            ),
            (_, given) => given,
        };
        if OURS.contains(name) {
            continue;
        }
        if matches!(*name, "--env" | "-e") {
            // Without a value it would be the one that the owner of the computer has.
            let pair = value.as_deref().and_then(|value| value.split_once('='));
            let (variable_name, _) =
                pair.ok_or_else(|| format!("{name} needs a value, such as {name} NAME=value"))?;
            variable(variable_name)?;
        }
        out.push(match value {
            Some(value) => format!("{name}={value}"),
            None => (*name).to_owned(),
        });
    }
    // Short names do not take a value after a `=`.
    let long = |one: String| match one.split_once('=') {
        Some(("-e", value)) => format!("--env={value}"),
        Some(("-u", value)) => format!("--user={value}"),
        Some(("-w", value)) => format!("--workdir={value}"),
        Some(("-h", value)) => format!("--hostname={value}"),
        _ => one,
    };
    Ok(out.into_iter().map(long).collect())
}

/// A folder of a container that is kept apart: what it is called, and where it is in
/// there. An error for one of the computer.
pub fn volume(text: &str) -> Result<(String, String), String> {
    let mut parts = text.split(':');
    let (first, second) = (parts.next().unwrap_or(""), parts.next());
    let (name, place) = match second {
        Some(place) => (first, place),
        None => ("", first),
    };
    let is_name = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    if !is_name || name.starts_with('.') || !place.starts_with('/') {
        let what = match name.ends_with("docker.sock") {
            true => "the way to Docker. Whoever has that has the computer",
            false => "a folder of the computer",
        };
        return Err(format!("a container cannot have {what} here ({text})"));
    }
    Ok((name.to_owned(), place.to_owned()))
}

/// Everything about a container that does not go here, as far as it can be known
/// before its expressions are worked out.
pub fn refused(of: &Container) -> Vec<String> {
    let known = |text: &&String| !text.contains("${{");
    let options = Some(&of.options).filter(known);
    let options = options.and_then(|text| options_wrong(text));
    let volumes = of.volumes.iter().filter(known);
    let volumes = volumes.filter_map(|text| volume(text).err());
    let names = of.env.iter().filter_map(|(name, _)| variable(name).err());
    options.into_iter().chain(volumes).chain(names).collect()
}

fn options_wrong(text: &str) -> Option<String> {
    options(text).err()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_would_open_the_computer_is_refused() {
        for no in [
            "--privileged",
            "--privileged=true",
            "-v /:/host",
            "--volume=/:/host",
            "--mount type=bind,src=/,dst=/host",
            "--pid=host",
            "--network host",
            "--net=host",
            "--cap-add SYS_ADMIN",
            "--device /dev/sda",
            "--security-opt seccomp=unconfined",
            "--userns=host",
            "--init --ipc host",
            "--volumes-from other",
            "--user 'root",
            "alpine sh",
            "--env SECRET_OF_THE_OWNER",
            "-e HOME",
            "-e 'A B=x'",
        ] {
            assert!(options(no).is_err(), "{no}");
        }
        for no in [
            "/:/host",
            "/var/run/docker.sock:/var/run/docker.sock",
            "./x:/x",
            "~/x:/x",
            "a:b",
        ] {
            assert!(volume(no).is_err(), "{no}");
        }
    }

    #[test]
    fn everything_else_goes_on() {
        let text = "--health-cmd \"pg_isready -U me\" --health-interval 10s --init --name x -u 1001 --shm-size=1gb";
        let all = options(text).unwrap();
        let expected = [
            "--health-cmd=pg_isready -U me",
            "--health-interval=10s",
            "--init",
            "--user=1001",
            "--shm-size=1gb",
        ];
        assert_eq!(all, expected);
        assert_eq!(options("").unwrap(), [""; 0]);
        assert_eq!(
            volume("data:/var/lib").unwrap(),
            ("data".into(), "/var/lib".into())
        );
        assert_eq!(volume("/cache").unwrap(), (String::new(), "/cache".into()));
        assert_eq!(volume("data:/x:ro").unwrap().1, "/x");
    }
}
