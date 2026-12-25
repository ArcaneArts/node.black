//! What is left behind when many readers go wrong, one after the other. In a
//! file of its own, because it counts everything this process has open.
#![cfg(unix)]

use nbk_formats::Error;
use nbk_formats::apart::{Apart, Limits};
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

/// Ways to go wrong, as programs.
const BAD: [&str; 5] = [
    "kill -9 $$",
    "exec sleep 60",
    "exit 3",
    "echo not an answer",
    "cat >/dev/null; printf '\\001\\377\\377\\377\\377\\377\\377\\377\\177'",
];

fn open_files() -> usize {
    std::fs::read_dir("/dev/fd").unwrap().count()
}

fn children() -> usize {
    let all = std::process::Command::new("ps")
        .args(["-A", "-o", "ppid="])
        .output();
    let all = String::from_utf8(all.unwrap().stdout).unwrap();
    let mine = std::process::id().to_string();
    // `ps` is one of them.
    all.lines().filter(|p| p.trim() == mine).count() - 1
}

/// `NBK_MANY=1000` looks longer.
#[tokio::test]
async fn bad_readers_leave_nothing_behind() {
    let many = std::env::var("NBK_MANY").ok().and_then(|n| n.parse().ok());
    let folder = tempfile::tempdir().unwrap();
    let limits = Limits {
        time: Duration::from_millis(100),
        ..Limits::default()
    };
    let program = |n: usize| {
        let file = folder.path().join(n.to_string());
        std::fs::write(&file, format!("#!/bin/sh\n{}\n", BAD[n])).unwrap();
        std::fs::set_permissions(&file, PermissionsExt::from_mode(0o700)).unwrap();
        Apart::program(file).with(limits)
    };
    let all: Vec<_> = (0..BAD.len()).map(program).collect();
    let before = open_files();
    let mut running = tokio::task::JoinSet::new();
    for n in 0..many.unwrap_or(150) {
        let apart = all[n % all.len()].clone();
        running.spawn(async move {
            let ask = apart.mail(vec![b'x'; 100_000]);
            match n % 7 {
                // Whoever asked goes away in the middle.
                0 => drop(tokio::time::timeout(Duration::from_millis(20), ask).await),
                _ => assert!(ask.await.is_err()),
            }
        });
        if running.len() >= 8 {
            running.join_next().await.unwrap().unwrap();
        }
    }
    while let Some(one) = running.join_next().await {
        one.unwrap();
    }
    // Those that were left alone are cleaned up a little later.
    for _ in 0..100 {
        if children() == 0 && open_files() <= before {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(children(), 0);
    assert!(
        open_files() <= before,
        "{} files, {before} before",
        open_files()
    );
    // And good files can still be read.
    let good = Apart::program(env!("CARGO_BIN_EXE_nbk-formats"));
    let mail = good.mail("Subject: Hi\r\n\r\nHello").await.unwrap();
    assert_eq!(mail.subject, "Hi");
    let missing = good.mail_part("Subject: Hi\r\n\r\nHello", 9).await.err();
    assert_eq!(missing, Some(Error::missing("part 9")));
}
