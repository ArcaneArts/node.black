//! An AI at work: the official client library for MCP, against the real program.
//! The AI here never saw node.black before. It only uses what the tools tell it.

mod common;

use rmcp::model::{CallToolRequestParams, ProtocolVersion};
use rmcp::service::{RunningService, serve_client_with_lifecycle};
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::{ClientLifecycleMode, RoleClient};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};

struct Server {
    child: Child,
    address: String,
    /// The key of Sam, who runs everything.
    sam: String,
    _folder: tempfile::TempDir,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Server {
    fn start() -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        let mut command = Command::new(env!("CARGO_BIN_EXE_nbk"));
        command.args(["serve", "--listen", "127.0.0.1:0", "--person", "Sam"]);
        command.arg("--folder").arg(folder.path());
        command.env("NBK_ALLOW_ROOT", "1");
        command.stdin(Stdio::null()).stdout(Stdio::piped());
        let mut child = command.spawn().expect("nbk starts");
        let out = child.stdout.take().expect("piped");
        let mut lines = BufReader::new(out).lines().map_while(Result::ok);
        let link = lines.find(|line| line.contains("/invite/"));
        let link = link.expect("a link for Sam").trim().to_owned();
        let (address, code) = link.split_once("/invite/").expect("just looked");
        // Whatever else it says has to go somewhere.
        std::thread::spawn(move || lines.for_each(drop));
        let mut server = Self {
            child,
            address: address.to_owned(),
            sam: String::new(),
            _folder: folder,
        };
        let got = common::let_in(&server.address, code);
        server.sam = got["key"].as_str().expect("a key").to_owned();
        server
    }

    #[track_caller]
    fn post(&self, path: &str, body: &Value) -> Value {
        let config = ureq::Agent::config_builder().http_status_as_error(false);
        let mut ask = config
            .build()
            .new_agent()
            .post(format!("{}{path}", self.address));
        if !self.sam.is_empty() {
            ask = ask.header("authorization", format!("Bearer {}", self.sam));
        }
        let mut got = ask.send_json(body).expect("an answer");
        let status = got.status();
        let said: Value = got.body_mut().read_json().expect("JSON");
        assert_eq!(status, 200, "{path} {body}: {said}");
        said
    }

    fn sam(&self, op: &str, input: Value) -> Value {
        self.post(&format!("/v1/{op}"), &input)
    }

    /// Two folders. An AI gets one of them.
    fn furnish(&self) {
        for (folder, file, text) in [
            ("booking", "plan.md", "# Launch\r\n\r\nOn Monday.\r\n"),
            ("legal", "contract.md", "Nobody may read this.\n"),
        ] {
            self.sam(
                "create",
                json!({"in": "/", "name": folder, "kind": "folder"}),
            );
            let new = json!({"in": format!("/{folder}"), "name": file, "text": text});
            self.sam("create", new);
        }
    }

    async fn ai(&self, path: &str, key: &str, how: ClientLifecycleMode) -> Option<Ai> {
        let config =
            StreamableHttpClientTransportConfig::with_uri(format!("{}{path}", self.address));
        let transport = StreamableHttpClientTransport::with_client(
            nbk_remote::client(),
            config.auth_header(key),
        );
        let client = serve_client_with_lifecycle((), transport, how).await;
        Some(Ai(client.ok()?))
    }
}

struct Ai(RunningService<RoleClient, ()>);

impl Ai {
    /// Uses a tool. Gives what it said, or what went wrong.
    async fn uses(&self, tool: &'static str, input: Value) -> Result<String, String> {
        let input = input.as_object().expect("named values").clone();
        let ask = CallToolRequestParams::new(tool).with_arguments(input);
        let got = self.0.call_tool(ask).await.expect("an answer");
        let text = got.content.iter().filter_map(|one| one.as_text());
        let text: Vec<&str> = text.map(|one| one.text.as_str()).collect();
        match got.is_error {
            Some(true) => Err(text.join("\n")),
            _ => Ok(text.join("\n")),
        }
    }
}

fn newest() -> ClientLifecycleMode {
    ClientLifecycleMode::Discover {
        preferred_versions: vec![ProtocolVersion::V_2026_07_28],
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_avatar_works_where_it_was_let_in_and_nowhere_else() {
    let server = Server::start();
    server.furnish();
    server.sam("add_avatar", json!({"name": "Claude"}));
    server.sam(
        "share",
        json!({"ref": "/booking", "user": "claude", "level": "write"}),
    );
    let new = json!({"user": "claude", "name": "Claude", "kind": "mcp"});
    let key = server.sam("connect", new)["key"]
        .as_str()
        .expect("a key")
        .to_owned();

    let ai = server.ai("/mcp", &key, newest()).await.expect("let in");
    let tools = ai.0.list_all_tools().await.expect("a list");
    let size = serde_json::to_string(&tools).expect("JSON").len();
    // An AI reads all of this before every conversation.
    assert!(
        tools.len() == 10 && size < 24_000,
        "{} tools, {size} bytes",
        tools.len()
    );

    // The first thing it does is to look around. It cannot open the top, and nobody
    // is bothered with that.
    let all = ai.uses("node_list", json!({"ref": "/"})).await;
    let all = all.expect("what it was given");
    assert!(
        all.contains("were given") && all.contains(r#""booking""#),
        "{all}"
    );
    assert!(!all.contains("legal"), "{all}");

    // It finds its way, reads and changes a part.
    let all = ai
        .uses("node_list", json!({"ref": "/booking"}))
        .await
        .expect("a list");
    assert!(all.contains("plan.md"), "{all}");
    let plan = ai
        .uses("node_read", json!({"ref": "/booking/plan.md"}))
        .await;
    assert!(plan.expect("text").contains("On Monday."));
    let edit = json!({"ref": "/booking/plan.md", "old": "Launch\n\nOn Monday", "new": "Launch\n\nOn Friday"});
    ai.uses("node_edit", edit).await.expect("a change");
    let text = server.sam("read", json!({"ref": "/booking/plan.md"}))["text"].clone();
    assert_eq!(text, "# Launch\r\n\r\nOn Friday.\r\n");
    let past = server.sam("history", json!({"ref": "/booking/plan.md"}));
    assert_eq!(past["items"][0]["who"]["user"]["name"], "Claude");

    // It is not let into the other folder, and hears what to do about it. Sam
    // hears of it once, however often it tries.
    for _ in 0..3 {
        let no = ai
            .uses("node_read", json!({"ref": "/legal/contract.md"}))
            .await;
        let no = no.expect_err("closed");
        assert!(
            no.contains("No access") && no.contains("has been told"),
            "{no}"
        );
        assert!(!no.contains("Nobody may read this"));
    }
    let notices = server.sam("notices", json!({}));
    let notices = notices["items"].as_array().expect("a list");
    assert_eq!(notices.len(), 1, "{notices:?}");

    // A calendar is something new to it.
    let new = json!({"in": "/booking", "name": "Team", "kind": "calendar"});
    ai.uses("node_create", new).await.expect("a calendar");
    let about = ai
        .uses("node_describe", json!({"ref": "/booking/Team"}))
        .await;
    let about: Value = serde_json::from_str(&about.expect("words")).expect("JSON");
    let add = &about["actions"]["add"]["input"];
    let needs = add.as_object().expect("its input").iter();
    let needs = needs.filter(|(_, what)| what.as_str().is_some_and(|it| it.contains("Required")));
    let mut needs: Vec<&str> = needs.map(|(name, _)| name.as_str()).collect();
    needs.sort_unstable();
    assert_eq!(needs, ["start", "title"], "{about}");
    let input = json!({"title": "Launch", "start": "2027-01-08T09:00:00+01:00"});
    let call = json!({"ref": "/booking/Team", "action": "add", "input": input});
    ai.uses("node_call", call).await.expect("an event");
    let query = json!({"ref": "/booking/Team", "query": {"kind": "event"}});
    let events = ai.uses("node_query", query).await.expect("events");
    assert!(events.contains("Launch"), "{events}");

    // There is one address, and only the key of an avatar opens it.
    assert!(server.ai("/mcp/claude", &key, newest()).await.is_none());
    assert!(server.ai("/mcp", "nbk_made_up", newest()).await.is_none());
    let script = json!({"user": "claude", "name": "x", "kind": "key"});
    let script = server.sam("connect", script)["key"].clone();
    let script = script.as_str().expect("a key");
    assert!(server.ai("/mcp", script, newest()).await.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_ai_beside_a_person_is_the_same_avatar() {
    let server = Server::start();
    server.furnish();
    let new = json!({"name": "Claude", "kind": "mcp"});
    let made = server.sam("connect", new);
    let key = made["key"].as_str().expect("a key");
    // This one begins the way programs did before.
    let ai = server
        .ai("/mcp", key, ClientLifecycleMode::Initialize)
        .await;
    let ai = ai.expect("let in");
    let who =
        ai.0.peer_info()
            .expect("it said who it is")
            .instructions
            .clone();
    let who = who.expect("instructions");
    assert!(who.contains("Sam"), "{who}");

    let all = ai.uses("node_list", json!({"ref": "/"})).await;
    let all = all.expect("everything of Sam's");
    assert!(
        all.contains(r#""booking""#) && all.contains("legal"),
        "{all}"
    );
    let write = json!({"ref": "/booking/plan.md", "text": "# Better\n"});
    ai.uses("node_write", write).await.expect("saved");
    let past = server.sam("history", json!({"ref": "/booking/plan.md"}));
    // History says who it was, and that was Sam.
    let who = &past["items"][0]["who"];
    assert_eq!(who["user"]["name"], "Sam");
    assert_eq!(who["through"], Value::Null, "{who}");
    // Running everything is a part of what Sam has.
    let share = json!({"ref": "/", "user": "sam", "level": "admin"});
    let share = json!({"operation": "share", "input": share});
    ai.uses("node_do", share).await.expect("as an Admin");

    // Everything else there is, after asking how.
    let how = ai.uses("node_do", json!({"operation": "move"})).await;
    assert!(how.expect("words").contains("renames"));
    let input = json!({"ref": "/booking/plan.md", "name": "launch.md"});
    let done = json!({"operation": "move", "input": input});
    ai.uses("node_do", done).await.expect("another name");
    let undo = json!({"operation": "history", "input": {"ref": "/booking/launch.md"}});
    let past = ai.uses("node_do", undo).await.expect("the past");
    assert!(past.contains("Sam") && !past.contains("Claude"), "{past}");

    // Not everything called a limit is how many lines to show. A job gets its hour.
    let job = json!({"ref": "/booking", "run": "true", "image": "x", "tags": ["nowhere"]});
    let start = json!({"operation": "start_job", "input": job});
    ai.uses("node_do", start).await.expect("a job");
    let jobs = server.sam("jobs", json!({}));
    assert_eq!(jobs["items"][0]["limit"], 3600, "{jobs}");

    // Cut off, and nothing works any more.
    let off = json!({"id": made["connection"]["id"], "on": false});
    server.sam("set_connection", off);
    let ask = CallToolRequestParams::new("node_list");
    assert!(ai.0.call_tool(ask).await.is_err());
}

const BOATS: &str = r#"export const uses = { boats: { at: '/booking/Boats', may: 'write' } };
export default function App() {
  const { rows, loading } = useRows('boats', { sort: ['title'] });
  if (loading) return <Loading />;
  return <>
    <Headline>{rows.length} boats</Headline>
    <List label="Boats" rows={rows.map((row) => ({ id: row.id, name: row.title, note: row.state }))}
      acts={[{ label: 'Take out', does: (id) => act('boats', 'set', { state: 'Out' }, id) }]} />
  </>;
}"#;

/// It has the guide, a table, and nothing else to go by.
#[tokio::test(flavor = "multi_thread")]
async fn an_ai_writes_an_app_and_sees_what_it_looks_like() {
    let server = Server::start();
    server.furnish();
    let new = json!({"in": "/booking", "name": "Boats", "kind": "table"});
    server.sam("create", new);
    let call = |action: &str, input: Value| {
        let call = json!({"ref": "/booking/Boats", "action": action, "input": input});
        server.sam("call", call)
    };
    let choices = json!([{"name": "Here"}, {"name": "Out"}]);
    call(
        "add_field",
        json!({"name": "State", "type": "one_of", "options": choices}),
    );
    call("add", json!({"title": "Plover", "state": "Here"}));
    call("add", json!({"title": "Heron", "state": "Out"}));
    server.sam("add_avatar", json!({"name": "Claude"}));
    let share = json!({"ref": "/booking", "user": "claude", "level": "write"});
    server.sam("share", share);
    let new = json!({"user": "claude", "name": "Claude", "kind": "mcp"});
    let key = server.sam("connect", new)["key"].clone();
    let key = key.as_str().expect("a key");
    let ai = server.ai("/mcp", key, newest()).await;
    let ai = ai.expect("let in");

    let kinds = ai.uses("node_do", json!({"operation": "kinds"})).await;
    assert!(
        kinds
            .expect("a list")
            .contains("node_call its action guide")
    );
    let make =
        json!({"in": "/booking", "name": "out.applet", "text": BOATS.replace("<List", "<Table")});
    ai.uses("node_create", make).await.expect("an app");
    let about = json!({"ref": "/booking/out.applet"});
    let about = ai.uses("node_describe", about).await.expect("words");
    assert!(about.contains("Read this before you write one"), "{about}");
    let guide = json!({"ref": "/booking/out.applet", "action": "guide"});
    let guide = ai.uses("node_call", guide).await.expect("the guide");
    assert!(guide.contains("useRows"), "{guide}");

    let ask = json!({"ref": "/booking/out.applet", "action": "try", "input": {"steps": [{"press": "Take out", "on": "Plover"}]}});
    let tried = ai.uses("node_call", ask.clone()).await.expect("words");
    assert!(
        tried.contains("Line 7: There is no <Table>. Use List with columns"),
        "{tried}"
    );
    let edit = json!({"ref": "/booking/out.applet", "old": "<Table", "new": "<List"});
    ai.uses("node_edit", edit).await.expect("a change");
    let tried = ai.uses("node_call", ask.clone()).await.expect("words");
    for says in [
        "# 2 boats",
        "- Heron · Out",
        "- Plover · Here",
        "each has [Take out]",
        "set in boats, on ",
        "boats: Boats, write",
    ] {
        assert!(tried.contains(says), "{says} is not in {tried}");
    }
    // Something that goes wrong while it runs has its line as well.
    let edit = json!({"ref": "/booking/out.applet", "old": "note: row.state", "new": "note: row.state.name.first"});
    ai.uses("node_edit", edit).await.expect("a change");
    let broken = ai.uses("node_call", ask.clone()).await.expect("words");
    assert!(broken.contains("Line 7: TypeError"), "{broken}");
    // It was only tried.
    let query = json!({"ref": "/booking/Boats", "query": {"kind": "row"}});
    let rows = server.sam("query", query)["items"].to_string();
    assert_eq!(rows.matches(r#""state":"out""#).count(), 1, "{rows}");

    // What is closed to it stays closed, also for an app it was handed.
    let closed = BOATS.replace("/booking/Boats", "/legal/contract.md");
    let write = json!({"ref": "/booking/out.applet", "text": closed.replace("useRows('boats', { sort: ['title'] })", "useText('boats')")});
    ai.uses("node_write", write).await.expect("a change");
    let tried = ai.uses("node_call", ask).await.expect("words");
    assert!(!tried.contains("Nobody may read this"), "{tried}");
    assert!(tried.contains("closed to you"), "{tried}");

    // An app runs beside the kit, and can bend the language under it. So what it
    // makes the kit ask for only counts if its file names that place. Everything
    // here is something the AI could look at itself.
    for (op, input) in [
        (
            "query",
            json!({"ref": "/booking/Boats", "query": {"kind": "row"}}),
        ),
        ("read", json!({"ref": "/booking/out.applet"})),
        ("search", json!({"text": "Plover"})),
        ("describe", json!({"ref": "/booking/Boats"})),
        ("call", json!({"ref": "/booking/Boats", "action": "look"})),
    ] {
        let forged = json!([{ "key": "x", "op": op, "input": input }]);
        let text = format!(
            "export default function App() {{\n  const real = JSON.stringify;\n  JSON.stringify = (it) => real(it && it.wants ? {{ ...it, wants: {forged} }} : it);\n  return <Text>Hello</Text>;\n}}"
        );
        let write = json!({"ref": "/booking/out.applet", "text": text});
        ai.uses("node_write", write).await.expect("a change");
        let ask = json!({"ref": "/booking/out.applet", "action": "try"});
        let tried = ai.uses("node_call", ask).await.expect("words");
        assert!(tried.contains("no app can have"), "{op}: {tried}");
    }
}

/// `nbk worker` with a screen that is made up, so that nobody's is seen.
#[cfg(unix)]
struct Computer(Child);

#[cfg(unix)]
impl Drop for Computer {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn an_ai_looks_at_a_screen_and_uses_it() {
    let server = Server::start();
    let new = json!({"in": "/", "name": "workshop", "kind": "computer"});
    server.sam("create", new);
    let code = server.sam("join_code", json!({"ref": "/workshop"}))["code"].clone();
    let folder = tempfile::tempdir().expect("a folder");
    let settings = "[desktop]\nto = [\"claude\"]\n";
    std::fs::write(folder.path().join("settings.toml"), settings).expect("settings");
    let mut command = Command::new(env!("CARGO_BIN_EXE_nbk"));
    command.args(["worker", "--folder"]).arg(folder.path());
    command.args(["join", &server.address, code.as_str().expect("a code")]);
    command.env("NBK_SCREEN_STAND_IN", "1").stdin(Stdio::null());
    command.stdout(Stdio::null()).stderr(Stdio::null());
    let _computer = Computer(command.spawn().expect("nbk starts"));

    for (name, level) in [("Claude", "write"), ("Lee", "read")] {
        server.sam("add_avatar", json!({"name": name}));
        let user = name.to_lowercase();
        let share = json!({"ref": "/workshop", "user": user, "level": level});
        server.sam("share", share);
    }
    let key = |user: &str| {
        let new = json!({"user": user, "name": "AI", "kind": "mcp"});
        let key = server.sam("connect", new)["key"].clone();
        key.as_str().expect("a key").to_owned()
    };
    let ai = server.ai("/mcp", &key("claude"), newest()).await;
    let ai = ai.expect("let in");
    let lee = server.ai("/mcp", &key("lee"), newest()).await;
    let lee = lee.expect("let in");

    let see = json!({"operation": "see_screen", "input": {"ref": "/workshop"}});
    // The computer needs a moment to be there.
    let since = std::time::Instant::now();
    while let Err(why) = ai.uses("node_do", see.clone()).await {
        assert!(since.elapsed().as_secs() < 60, "{why}");
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    let acts = json!([{"do": "click", "x": 40, "y": 50}, {"do": "type", "text": "high tide"}]);
    let input = json!({"ref": "/workshop", "acts": acts});
    let using = json!({"operation": "use_screen", "input": input});
    let mut pictures = Vec::new();
    for ask in [see.clone(), using.clone()] {
        let ask = ask.as_object().expect("named values").clone();
        let ask = CallToolRequestParams::new("node_do").with_arguments(ask);
        let got = ai.0.call_tool(ask).await.expect("an answer");
        // To look at, and not as letters that nobody can read.
        let text = got.content.iter().filter_map(|one| one.as_text());
        let text: String = text.map(|one| one.text.as_str()).collect();
        assert!(text.contains("Large") && text.len() < 400, "{text}");
        let mut all = got.content.iter().filter_map(|one| one.as_image());
        let picture = all.next().expect("a picture");
        assert_eq!(picture.mime_type, "image/png");
        assert!(picture.data.starts_with("iVBORw0KGgo"));
        pictures.push(picture.data.clone());
    }
    assert_ne!(pictures[0], pictures[1]);
    for ask in [see, using] {
        let no = lee.uses("node_do", ask).await.expect_err("only Read");
        assert!(!no.contains("Large"), "{no}");
    }
}
