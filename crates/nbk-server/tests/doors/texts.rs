//! Several people in one text.

use crate::client::{Client, Server};
use crate::live::{Line, open_at};
use nbk_core::ConnectionKind;
use serde_json::{Value, json};

const README: &str = "/v1/text?ref=/projects/README.md";

/// Somebody with an editor.
struct Editor {
    line: Line,
    version: u64,
    can_write: bool,
}

/// Somebody with an app of ours, who types by hand.
fn person<'a>(server: &'a Server, handle: &str) -> Client<'a> {
    let key = server.core.key(handle, ConnectionKind::Device);
    let client = server.stranger();
    client.with("authorization", &format!("Bearer {key}"))
}

/// Opens the readme, which says `# Launch` and a new line.
async fn join(server: &Server, client: &Client<'_>, name: &str) -> Editor {
    let mut line = open_at(server, client, README).await.expect("let in");
    line.say(json!({"client": name})).await;
    let hello = line.next().await;
    assert_eq!(hello["type"], "welcome", "{hello}");
    Editor {
        line,
        version: hello["version"].as_u64().expect("a version"),
        can_write: hello["can_write"].as_bool().expect("yes or no"),
    }
}

impl Editor {
    /// Types something at a place in a text of this length.
    async fn types(&mut self, at: usize, of: usize, text: &str) {
        let change = match of - at {
            0 => json!([at, [0, text]]),
            rest => json!([at, [0, text], rest]),
        };
        let push = json!({"type": "push", "version": self.version, "changes": [change]});
        self.line.say(push).await;
    }

    /// The next thing of this kind that it hears.
    async fn hears(&mut self, what: &str) -> Value {
        loop {
            let next = self.line.next().await;
            if next["type"] == what {
                if what == "updates" {
                    let new = next["updates"].as_array().expect("a list").len() as u64;
                    self.version = next["version"].as_u64().expect("a version") + new;
                }
                return next;
            }
        }
    }
}

async fn on_disk(server: &Server) -> String {
    let sam = server.program("sam");
    let got = sam.get("/v1/read?ref=/projects/README.md").await.ok();
    String::from_utf8_lossy(&got.body).into_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn two_people_write_and_it_ends_up_in_the_file() {
    let server = Server::start().await;
    let mut sam = join(&server, &person(&server, "sam"), "a").await;
    let mut dana = join(&server, &person(&server, "dana"), "b").await;
    assert!(sam.can_write && dana.can_write);
    sam.types(9, 9, "On time").await;
    assert_eq!(dana.hears("updates").await["updates"][0]["by"], "u-sam");
    // Whoever reads the file in another way sees it at once, although it has not
    // been saved by itself yet.
    assert_eq!(on_disk(&server).await, "# Launch\nOn time");
    sam.hears("updates").await;
    dana.types(16, 16, ", and well").await;
    sam.hears("updates").await;
    sam.hears("saved").await;
    assert_eq!(on_disk(&server).await, "# Launch\nOn time, and well");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_ai_never_writes_in_the_name_of_its_person_alone() {
    let server = Server::start().await;
    let new = json!({"name": "Claude", "kind": "ai", "level": "write"});
    let sam = server.program("sam");
    let made = sam.post("/v1/connect", new).await.ok().json();
    let key = made["key"].as_str().expect("a key");
    let ai = server
        .stranger()
        .with("authorization", &format!("Bearer {key}"));

    let mut by_hand = join(&server, &person(&server, "sam"), "a").await;
    let mut claude = join(&server, &ai, "b").await;
    // Both are there, and each has a name of its own.
    let names = loop {
        let here = by_hand.hears("here").await;
        let here = here["here"].as_array().expect("a list").clone();
        if here.len() == 2 {
            break here
                .iter()
                .map(|one| one["who"]["name"].clone())
                .collect::<Vec<_>>();
        }
    };
    assert!(names.contains(&json!("Sam, through Claude")), "{names:?}");

    // One right after the other, before anything is saved.
    by_hand.types(9, 9, "On time.").await;
    claude.hears("updates").await;
    claude.types(17, 17, " Checked.").await;
    by_hand.hears("updates").await;
    by_hand.hears("updates").await;
    // Cut off before its words are in the file. They are still its own.
    let off = json!({"id": made["connection"]["id"], "on": false});
    sam.post("/v1/set_connection", off).await.ok();
    assert_eq!(claude.line.closed_at_last().await, 4403);
    by_hand.types(26, 26, " Thanks.").await;
    by_hand.hears("updates").await;
    assert_eq!(
        on_disk(&server).await,
        "# Launch\nOn time. Checked. Thanks."
    );
    let late: Vec<_> = server
        .core
        .late()
        .into_iter()
        .map(|c| c.connection)
        .collect();
    let id = made["connection"]["id"].as_str().map(str::to_owned);
    assert_eq!(late, [None, id, None]);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_somebody_else_saves_arrives_in_the_editor() {
    let server = Server::start().await;
    let mut dana = join(&server, &server.program("dana"), "a").await;
    let sam = server.program("sam");
    let path = "/v1/write?ref=/projects/README.md";
    sam.send("POST", path, "# Launch\nBy an AI\n").await.ok();
    let got = dana.hears("updates").await;
    assert!(got.to_string().contains("By an AI"), "{got}");
    // And what Dana types next goes on from there.
    dana.types(18, 18, "Read it").await;
    dana.hears("updates").await;
    assert_eq!(on_disk(&server).await, "# Launch\nBy an AI\nRead it");
}

#[tokio::test(flavor = "multi_thread")]
async fn what_somebody_may_counts_all_the_time() {
    let server = Server::start().await;
    // Claude may only read.
    let mut claude = join(&server, &server.program("claude"), "a").await;
    assert!(!claude.can_write);
    claude.types(9, 9, "mine").await;

    let mut dana = join(&server, &person(&server, "dana"), "b").await;
    let sam = server.program("sam");
    let less = json!({"ref": "/projects", "user": "dana", "level": "read"});
    sam.post("/v1/share", less).await.ok();
    assert_eq!(dana.hears("access").await["can_write"], false);
    dana.types(9, 9, "mine").await;
    // Something that is certainly later than both.
    let mut last = join(&server, &sam, "c").await;
    last.types(9, 9, "Sam's").await;
    last.hears("updates").await;
    assert_eq!(on_disk(&server).await, "# Launch\nSam's");

    // Cut off, in the middle of it.
    let device = person(&server, "dana");
    let mut open = join(&server, &device, "d").await;
    let me = device.get("/v1/me").await.ok().json();
    let off = json!({"id": me["through"]["id"], "on": false});
    server
        .program("dana")
        .post("/v1/set_connection", off)
        .await
        .ok();
    assert_eq!(open.line.closed_at_last().await, 4403);
}

#[tokio::test]
async fn only_texts_and_only_for_whoever_may() {
    let server = Server::start().await;
    let (sam, claude) = (server.program("sam"), server.program("claude"));
    for (client, path, status) in [
        (&sam, "/v1/text?ref=/projects", 422),
        (&sam, "/v1/text?ref=/projects/nothing.md", 404),
        (&sam, "/v1/text", 400),
        (&claude, "/v1/text?ref=/legal/contract.md", 403),
        (&server.stranger(), README, 401),
    ] {
        let got = open_at(&server, client, path).await;
        assert_eq!(got.err(), Some(status), "{path}");
    }
    let mut browser = server.browser();
    let accept = json!({"code": "invite-sam", "password": "a long sentence"});
    let got = browser.post("/auth/accept", accept).await.ok();
    browser.take_cookies(&got);
    join(&server, &browser, "a").await;
    let evil = browser.with("origin", "https://evil.example");
    assert_eq!(open_at(&server, &evil, README).await.err(), Some(403));
    // It has to say who it is before anything else.
    let mut line = open_at(&server, &sam, README).await.unwrap();
    line.say(json!({"type": "at", "version": 0, "ranges": []}))
        .await;
    assert_eq!(line.closed().await, 1008);
}
