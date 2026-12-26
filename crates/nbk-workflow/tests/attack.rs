//! Files and texts that somebody wrote to harm the server that reads them, or to have a
//! shell do what they like. Written by somebody who wrote none of the code.

use nbk_workflow::expr::Scope;
use nbk_workflow::read::workflow;
use nbk_workflow::script::foreign;
use nbk_workflow::{fill, matrix};
use serde_json::{Value, json};
use std::process::Command;
use std::time::{Duration, Instant};

/// What an expression finds: a title that somebody else wrote.
struct Said(String);

impl Scope for Said {
    fn context(&self, name: &str) -> Option<Value> {
        match name {
            "github" => {
                Some(json!({ "event": { "pull_request": { "title": self.0 } }, "sha": "abc" }))
            }
            "env" => Some(json!({ "A": "b" })),
            _ => None,
        }
    }
    fn status(&self, _: &str) -> Option<bool> {
        Some(true)
    }
    fn foreign(&self, path: &[String]) -> bool {
        foreign(path)
    }
}

const TITLE: &str = "${{ github.event.pull_request.title }}";
/// How large a file can be that the server reads.
const FILE: usize = 512 * 1024;

/// Fails if something takes longer than anybody should wait for one file.
fn soon<T>(what: &str, work: impl FnOnce() -> T) -> T {
    let since = Instant::now();
    let out = work();
    let most = Duration::from_secs(if cfg!(debug_assertions) { 6 } else { 1 });
    assert!(since.elapsed() < most, "{what} took {:?}", since.elapsed());
    out
}

/// One small expression must not become more than the memory of the server.
#[test]
fn an_expression_cannot_become_enormous() {
    let scope = Said("x".into());
    let ten = "{0}".repeat(10);
    let mut grows = "'xxxxxxxxxx'".to_owned();
    for _ in 0..12 {
        grows = format!("format('{ten}', {grows})");
    }
    let mut quoted = "github".to_owned();
    for _ in 0..40 {
        quoted = format!("toJSON({quoted})");
    }
    let mut joined = "'xxxxxxxxxx'".to_owned();
    let list = format!("fromJSON('[{}]')", vec!["1"; 100].join(","));
    for _ in 0..8 {
        joined = format!("join({list}, {joined})");
    }
    for (what, text) in [("format", &grows), ("toJSON", &quoted), ("join", &joined)] {
        let done = soon(what, || fill::text(&format!("${{{{ {text} }}}}"), &scope));
        assert!(
            done.is_err(),
            "{what} came to {} bytes",
            done.unwrap().len()
        );
    }
    // Neither one by one, nor all together.
    let long = Said("x".repeat(1 << 20));
    let many = TITLE.repeat(2000);
    let all = soon("many", || fill::text(&many, &long));
    assert!(all.is_err(), "it came to {} bytes", all.unwrap().len());
    let all = soon("a script", || fill::script(&many, &long, false));
    assert!(all.is_err());
}

#[test]
fn a_matrix_cannot_fill_the_memory() {
    let large = "x".repeat(400 * 1024);
    let many: Vec<_> = (0..64).collect();
    let of = json!({ "a": [large], "b": many, "c": many });
    let done = soon("a matrix", || matrix::combinations(&of, &[]));
    let bytes: usize = done
        .iter()
        .flatten()
        .map(|one| json!(one).to_string().len())
        .sum();
    assert!(bytes < 64 << 20, "{bytes} bytes");
    // The most there can be, of something large.
    let of = json!({ "a": [large], "b": (0..256).collect::<Vec<_>>() });
    let bytes: usize = matrix::combinations(&of, &[])
        .iter()
        .flatten()
        .map(|one| json!(one).to_string().len())
        .sum();
    assert!(bytes < 64 << 20, "{bytes} bytes");
}

/// Files of the largest size, each made to be slow.
#[test]
fn a_file_cannot_keep_the_server_busy() {
    let job = "runs-on: x, steps: [{ run: a }]";
    let mut chain = String::from("on: push\njobs:\n");
    let mut at = 0;
    while chain.len() < FILE - 200 {
        chain += &format!("  a{at}: {{ needs: a{}, {job} }}\n", at + 1);
        at += 1;
    }
    chain += &format!("  a{at}: {{ {job} }}\n");
    let fill_up = |start: &str, line: &dyn Fn(usize) -> String| {
        let (mut text, mut at) = (start.to_owned(), 0);
        while text.len() < FILE - 200 {
            text += &line(at);
            at += 1;
        }
        text
    };
    let end = "jobs:\n  a:\n    runs-on: x\n    steps: [{ run: a }]\n";
    let names = fill_up(&format!("on: push\n{end}"), &|at| format!("k{at}: 1\n"));
    let times = fill_up(&format!("{end}on:\n  schedule:\n"), &|_| {
        "    - cron: '0 0 30 2 *'\n".into()
    });
    let steps = fill_up(
        "on: push\njobs:\n  a:\n    runs-on: x\n    steps:\n",
        &|at| format!("      - {{ id: s{at}, run: a }}\n"),
    );
    let asks = fill_up(
        "on: push\njobs:\n  a:\n    runs-on: x\n    steps:\n      - run: |\n",
        &|_| "          ${{ github }}\n".into(),
    );
    let start = "on: push\njobs:\n  a:\n    runs-on: x\n    steps: [{ run: a }]\n    strategy:\n      matrix:\n";
    let matrix_names = fill_up(start, &|at| format!("        k{at}: [1]\n"));
    let included = fill_up(&format!("{start}        include:\n"), &|at| {
        format!("          - {{ k{at}: 1 }}\n")
    });
    let deep = format!("on: push\na: {}", "[".repeat(FILE / 2));
    let brackets = format!(
        "on: push\na: \"${{{{ {} }}}}\"\n{end}",
        "!".repeat(FILE / 2)
    );
    for (what, text) in [
        ("a chain of jobs", &chain),
        ("many names", &names),
        ("many times", &times),
        ("many steps", &steps),
        ("many expressions", &asks),
        ("names of a matrix", &matrix_names),
        ("names that are included", &included),
        ("a deep file", &deep),
        ("many signs", &brackets),
    ] {
        let _ = soon(what, || {
            let read = workflow(text)?;
            for job in &read.jobs {
                for one in matrix::combinations(&job.matrix, &job.order)
                    .iter()
                    .flatten()
                {
                    matrix::called(one, &job.order);
                }
            }
            Ok::<_, nbk_workflow::yaml::Broken>(read)
        });
    }
}

/// Patterns are compared with every file of a change.
#[test]
fn many_patterns_do_not_keep_the_server_busy() {
    let all = vec!["'src/**/*.a?b+'"; 30_000].join(", ");
    let text = format!(
        "on: {{ push: {{ paths: [{all}] }} }}\njobs: {{ a: {{ runs-on: x, steps: [{{ run: a }}] }} }}"
    );
    let read = workflow(&text).unwrap();
    let paths: Vec<String> = (0..3000)
        .map(|at| format!("src/{at}/some/where/file.rs"))
        .collect();
    soon("patterns", || {
        for on in &read.on {
            let main = nbk_workflow::when::Happened::Branch("main");
            on.starts(&main, || Some(paths.clone()));
        }
    });
}

/// Nobody needs thousands of jobs, and each is a record and a job in the queue.
#[test]
fn a_file_cannot_have_any_number_of_jobs() {
    let mut text = String::from("on: push\njobs:\n");
    for at in 0..5000 {
        text += &format!("  a{at}: {{ runs-on: x, steps: [{{ run: a }}] }}\n");
    }
    let read = workflow(&text).unwrap();
    assert!(read.notes.iter().any(|note| note.stops), "all of them run");
    let text = format!(
        "on: {{ schedule: [{}] }}\njobs: {{ a: {{ runs-on: x, steps: [{{ run: a }}] }} }}",
        vec!["{ cron: '* * * * *' }"; 5000].join(", ")
    );
    let read = workflow(&text).unwrap();
    assert!(
        read.notes.iter().any(|note| note.stops),
        "all of them count"
    );
}

struct Random(u64);

impl Random {
    fn below(&mut self, most: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % most as u64) as usize
    }
}

/// Whatever is in a file, reading it is an answer and never a crash.
#[test]
fn nothing_makes_it_crash() {
    let good = "name: CI\non: { push: { branches: [main, 'fix/**'] }, schedule: [{ cron: '0 3 * * 1-5' }] }\nenv: { A: &a '${{ github.sha }}' }\n\
                jobs:\n  a:\n    if: ${{ always() && contains(github.ref, 'x') }}\n    runs-on: [x, '${{ matrix.os }}']\n    strategy: { matrix: { os: [1, 2], include: [{ os: 3 }] } }\n    \
                container: { image: 'a:1', options: \"--cpus 1 -e 'A=b'\", volumes: ['a:/b'] }\n    steps:\n      - { uses: a/b@v1, with: { x: *a } }\n      - run: |\n          echo ${{ format('{0}', toJSON(github)) }} <<'E'\n";
    let pieces = [
        "${{",
        "}}",
        "'",
        "\"",
        "{",
        "}",
        "[",
        "]",
        ":",
        "- ",
        "\n",
        "&a",
        "*a",
        "|",
        ">",
        "!",
        "0x",
        "1e999",
        "-9223372036854775808",
        "\u{0}",
        "\u{feff}",
        "é",
        "<<",
        "%",
        "@",
        "`",
        "format(",
        "{99999999999999999999}",
        "&&",
        "||",
        ".*",
        "[*]",
        "\t",
        "---",
        "...",
        "? ",
        "~",
    ];
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    let scope = Said("x".into());
    // Longer by hand: NBK_FUZZ=600 cargo test -p nbk-workflow --test attack crash
    let long = std::env::var("NBK_FUZZ").ok();
    let long = long.and_then(|text| text.parse().ok()).unwrap_or(2);
    let until = Instant::now() + Duration::from_secs(long);
    let mut tried = 0;
    while Instant::now() < until {
        tried += 1;
        let mut text: Vec<char> = good.chars().collect();
        for _ in 0..=random.below(6) {
            let at = random.below(text.len());
            match random.below(3) {
                0 => {
                    text.remove(at);
                }
                1 => {
                    let piece = pieces[random.below(pieces.len())];
                    text.splice(at..at, piece.chars());
                }
                _ => {
                    let end = (at + random.below(40)).min(text.len());
                    let some: Vec<char> = text[at..end].to_vec();
                    let to = random.below(text.len());
                    text.splice(to..to, some);
                }
            }
        }
        let text: String = text.into_iter().collect();
        if let Ok(read) = workflow(&text) {
            for job in &read.jobs {
                let _ = fill::value(&job.raw, &scope);
                let _ = matrix::combinations(&job.matrix, &job.order);
                if let Some(container) = &job.container {
                    let _ = nbk_workflow::contained::options(&container.options);
                }
                for step in &job.steps {
                    let run = step.run.as_deref().unwrap_or_default();
                    let _ = fill::script(run, &scope, true);
                }
            }
        }
        let _ = nbk_workflow::said::pairs(&text);
        let _ = nbk_workflow::read::action(&text);
    }
    assert!(tried > 50, "only {tried}");
}

/// Everything that a stranger could write to have it obeyed.
const EVIL: &[&str] = &[
    "$(touch owned)",
    "`touch owned`",
    "\"; touch owned; \"",
    "'; touch owned; '",
    "'\"; touch owned; \"'",
    "x\ntouch owned\nEOF\ntouch owned\n",
    "\ntouch owned\n",
    "x; touch owned",
    "x & touch owned &",
    "x | touch owned",
    "a[$(touch owned)]",
    "a[$(touch owned)]+1",
    "\\\"; touch owned; \\\"",
    "}; touch owned; {",
    ") ; touch owned; (",
    "${x:=$(touch owned)}",
    "\u{0}touch owned",
    "x\r\ntouch owned",
];

/// Scripts as people write them, with a title in every place that has one.
const SCRIPTS: &[&str] = &[
    "echo T",
    "echo \"T\"",
    "echo 'T'",
    "echo \"it's T\"",
    "echo 'a' \"b 'T' c\"",
    "echo a\\'T",
    "x=T; echo \"$x\"",
    "export X=T",
    "if [ T = main ]; then echo yes; fi",
    "if [ \"T\" = main ]; then echo yes; fi",
    "case \"T\" in main) echo yes;; esac",
    "echo \"$(echo \"T\")\"",
    "echo \"$(echo 'T')\"",
    "echo $(echo T)",
    "echo `echo T`",
    "echo \"`echo \"T\"`\"",
    "cat <<EOF\nT\nEOF",
    "cat <<-EOF\n\tT\n\tEOF",
    "cat <<\"E\" <<EOF\nx\nE\nT\nEOF",
    "cat <<EOF\n\"T'\nEOF\necho T",
    "# it's T don't\necho T 'x' T",
    "echo ${x:-T}",
    "echo \"${x:-T}\"",
    "echo $'a\\'T'",
    "echo \"a\\\"T\"",
    "git log --grep T || true",
    "for x in T; do echo \"$x\"; done",
    "echo a \\\n  T",
];

/// Whether something happened that only the title asks for.
fn owned(shell: &str, script: &str, title: &str) -> Option<bool> {
    let made = fill::script(script, &Said(title.into()), true).ok()?;
    let folder = tempfile::tempdir().unwrap();
    let mut run = Command::new(shell);
    run.args(["-c", &made.text]).current_dir(folder.path());
    let env = made.env.iter().map(|(n, v)| (n, v.replace('\0', "")));
    let _ = run.envs(env).stdin(std::process::Stdio::null()).output();
    Some(folder.path().join("owned").exists())
}

#[test]
fn a_title_is_never_obeyed_wherever_it_stands() {
    let mut wrong = Vec::new();
    for shell in ["sh", "bash"] {
        for script in SCRIPTS {
            let script = script.replace('T', TITLE);
            for title in EVIL {
                if owned(shell, &script, title) == Some(true) {
                    wrong.push(format!("{shell}: {script:?} with {title:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Where a text goes to one more shell, a variable helps nobody: that one reads what is
/// in it. So it has to stop there, or hand it over in a way that holds.
#[test]
fn a_title_is_not_obeyed_by_a_shell_inside_of_the_script() {
    let scripts = [
        "bash -c 'echo T'",
        "bash -c \"echo T\"",
        "sh -ec \"echo T\"",
        "bash -lc 'echo \"T\"'",
        "/bin/bash -c \"echo T\"",
        "sudo -u me bash -c \"echo T\" || bash -c \"echo T\"",
        "env A=b sh -c 'echo T'",
        "eval \"echo T\"",
        "eval echo T",
        "echo x | xargs -I{} sh -c 'echo T'",
        "x=$(sh -c \"echo T\")",
        "timeout 5 bash -c \"echo T\"; bash -c \"echo T\"",
        "echo $((T))",
        "echo $(( T + 1 ))",
        "(( T )) || true",
        "[[ T -eq 1 ]] || true",
        "[[ \"T\" -gt 1 ]] || true",
        "let x=T || true",
        "python3 -c \"import os; os.system('echo T')\"",
        "python3 -u -c \"import os; os.system('echo T')\"",
        "bash --noprofile --norc -eo pipefail -c \"echo T\"",
        "bash -o pipefail -c 'echo T'",
        "a=(1 2); echo ${a[T]}",
        "for ((i=T; i<1; i++)); do break; done",
        "declare -i x=T || true",
        "cat <<EOF | bash\necho T\nEOF",
        "sh <<EOF\necho T\nEOF",
        "bash -s <<EOF\necho T\nEOF",
    ];
    let mut wrong = Vec::new();
    for script in scripts {
        let script = script.replace('T', TITLE);
        for title in EVIL {
            if owned("bash", &script, title) == Some(true) {
                wrong.push(format!("{script:?} with {title:?}"));
                break;
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// What people write every day goes on, whatever the title.
#[test]
fn a_title_can_be_handed_to_a_program() {
    for script in [
        "python script.py --title \"T\"",
        "python3 tools/x.py -c 'T'",
        "bash -e ./x.sh \"T\"",
        "node build.js -e \"T\"",
        "echo -e \"T\"",
        "gh pr comment -b \"T\" -e x",
        "if [ \"T\" -eq 1 ]; then echo; fi",
        "if [[ \"T\" == release/* ]]; then bash -c 'echo yes'; fi",
        "python script.py <<EOF\nT\nEOF",
        "cat <<EOF > notes.md\nT\nEOF\nbash -c 'echo done'",
        "echo $((1 + 2)) \"T\"",
        "echo \"we let T in\"",
    ] {
        let script = script.replace('T', TITLE);
        for title in ["Don't; `stop` $(me)", "Fix the parser"] {
            let made = fill::script(&script, &Said(title.into()), true);
            assert!(made.is_ok(), "{script}: {made:?}");
        }
    }
}

/// Without a sign that a shell knows, a text can still be a word that a program knows.
#[test]
fn a_title_is_no_option_for_a_program() {
    let title = "x --checkpoint=1 --checkpoint-action=exec=touch";
    for posix in [true, false] {
        let script = fill::script(&format!("tar -cf {TITLE}"), &Said(title.into()), posix);
        let taken = script.is_ok_and(|script| script.text.contains("--checkpoint"));
        assert!(!taken, "{posix}: it became several words of the script");
    }
    // One word that is harmless stays where it is, for every shell.
    let plain = fill::script(&format!("echo {TITLE}"), &Said("main".into()), false);
    assert_eq!(plain.unwrap().text, "echo main");
}

/// Everything in `github` that somebody chose is theirs, their name as well.
#[test]
fn a_name_that_somebody_gave_themselves_is_theirs() {
    let path = |text: &str| -> Vec<String> { text.split('.').map(str::to_owned).collect() };
    for theirs in [
        "github.actor",
        "github.triggering_actor",
        "github.event.inputs.version",
        "github.event.sender.login",
        "github.event.workflow_run.head_branch",
    ] {
        assert!(foreign(&path(theirs)), "{theirs}");
    }
}
