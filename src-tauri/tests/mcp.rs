//! Talks to the real MCP server over its stdin and stdout, as an agent does.

use std::{
    fs,
    io::{
        BufRead,
        BufReader,
        Write,
    },
    path::{
        Path,
        PathBuf,
    },
    process::{
        Child,
        ChildStdin,
        ChildStdout,
        Command,
        Stdio,
    },
};

use serde_json::{
    json,
    Value,
};

const DEMO_PLAN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../doc/examples/demo-plan.json");
const DEMO_TRANSACTIONS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../doc/examples/transactions/main-account.csv"
);
const CHARTS: [&str; 9] = [
    "expenses",
    "budget",
    "net_worth",
    "forecast",
    "breakdown",
    "emergency_fund",
    "goals",
    "yearly_costs",
    "spending",
];

/// An empty directory that disappears with the test.
struct Directory(PathBuf);

impl Directory {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("youfinance-{name}-{}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Directory(path)
    }

    fn database(&self) -> PathBuf {
        self.0.join("test.sqlite")
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).ok();
    }
}

/// The server, without anything from the environment that could lead it to real data.
fn command(home: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_youfinance-mcp"));
    command
        .env("HOME", home)
        .env("APPDATA", home)
        .env_remove("XDG_DATA_HOME")
        .env_remove("YOUFINANCE_DB");
    command
}

struct Client {
    server: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
    id: i32,
}

impl Client {
    fn start(command: &mut Command) -> Self {
        let mut server = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let input = server.stdin.take();
        let output = BufReader::new(server.stdout.take().unwrap());
        let mut client = Client {
            server,
            input,
            output,
            id: 0,
        };
        let hello = json!({
            "protocolVersion": "2025-11-25",
            "capabilities": {},
            "clientInfo": { "name": "test", "version": "1" }
        });
        assert_eq!(
            client.request("initialize", hello)["result"]["protocolVersion"],
            "2025-11-25"
        );
        client.send(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
        client
    }

    fn send(&mut self, line: &str) {
        writeln!(self.input.as_mut().unwrap(), "{line}").unwrap();
    }

    fn receive(&mut self) -> Value {
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        self.send(&json!({ "jsonrpc": "2.0", "id": self.id, "method": method, "params": params }).to_string());
        let answer = self.receive();
        assert_eq!(answer["id"], self.id);
        answer
    }

    fn call(&mut self, tool: &str, arguments: Value) -> Value {
        self.request("tools/call", json!({ "name": tool, "arguments": arguments }))["result"].take()
    }

    fn tools(&mut self) -> Vec<Value> {
        self.request("tools/list", json!({}))["result"]["tools"]
            .as_array()
            .unwrap()
            .clone()
    }

    /// Close the connection. The server has to end by itself and must not have anything left to say.
    fn finish(mut self) {
        self.input.take();
        let mut rest = String::new();
        self.output.read_line(&mut rest).unwrap();
        assert_eq!(rest, "");
        assert!(self.server.wait().unwrap().success());
    }
}

#[test]
fn an_agent_can_import_a_plan_and_ask_everything() {
    let directory = Directory::new("ask");
    let mut client = Client::start(command(&directory.0).arg("--db").arg(directory.database()));

    let imported = client.call("import_plan", json!({ "path": DEMO_PLAN }));
    assert!(imported.get("isError").is_none(), "{imported}");
    let imported = client.call(
        "import_transactions",
        json!({ "account": "Main account", "path": DEMO_TRANSACTIONS }),
    );
    assert_eq!(imported["structuredContent"]["warnings"], json!([]), "{imported}");

    for tool in client.tools() {
        let name = tool["name"].as_str().unwrap();
        if tool["annotations"]["readOnlyHint"] == true && name != "chart" {
            let result = client.call(name, json!({}));
            assert!(result.get("isError").is_none(), "{name}: {result}");
            assert!(result["structuredContent"].is_object(), "{name}");
        }
    }
    let budget = client.call("budget", json!({ "month": "2027-01" }));
    assert_eq!(budget["structuredContent"]["totals"]["income"], 3280.0);

    for kind in CHARTS {
        // the month fits the demo transactions, whatever day it is today
        let result = client.call("chart", json!({ "kind": kind, "month": "2027-01" }));
        assert_eq!(result["content"][0]["mimeType"], "image/png", "{kind}: {result}");
        // the first bytes of every PNG
        assert!(
            result["content"][0]["data"]
                .as_str()
                .unwrap()
                .starts_with("iVBORw0KGgo"),
            "{kind}"
        );
        assert!(result["content"][1]["text"].as_str().unwrap().ends_with('.'), "{kind}");
    }
    client.finish();
}

#[test]
fn what_an_agent_writes_is_still_there_next_time() {
    let directory = Directory::new("write");
    let goal = json!({ "kind": "step", "text": "Write a will" });
    let mut client = Client::start(command(&directory.0).arg("--db").arg(directory.database()));
    let saved = client.call("set_goal", goal);
    assert_eq!(saved["structuredContent"]["id"], 1, "{saved}");
    client.finish();

    let mut client = Client::start(command(&directory.0).env("YOUFINANCE_DB", directory.database()));
    let goals = client.call("goals", json!({}));
    assert_eq!(goals["structuredContent"]["steps"][0]["goal"]["text"], "Write a will");
    client.finish();
}

#[test]
fn several_agents_can_write_at_the_same_time() {
    const AGENTS: usize = 3;
    const ITEMS: usize = 25;
    let directory = Directory::new("together");
    let agents: Vec<_> = (0..AGENTS)
        .map(|_| {
            let mut command = command(&directory.0);
            command.arg("--db").arg(directory.database());
            std::thread::spawn(move || {
                let mut client = Client::start(&mut command);
                for index in 0..ITEMS {
                    let item =
                        json!({ "name": format!("Item {index}"), "kind": "expense", "cost_type": "fixed", "amount": 1 });
                    let saved = client.call("set_budget_item", item);
                    assert_ne!(saved["isError"], true, "{saved}");
                }
                client.finish();
            })
        })
        .collect();
    agents.into_iter().for_each(|agent| agent.join().unwrap());

    let mut client = Client::start(command(&directory.0).arg("--db").arg(directory.database()));
    let plan = client.call("export_plan", json!({}));
    let items = plan["structuredContent"]["budget_items"].as_array().unwrap().len();
    assert_eq!(items, AGENTS * ITEMS);
    client.finish();
}

#[test]
fn an_empty_database_gives_answers_and_no_empty_pictures() {
    let directory = Directory::new("empty");
    let mut client = Client::start(command(&directory.0).arg("--db").arg(directory.database()));
    assert_eq!(
        client.call("overview", json!({}))["structuredContent"]["has_plan"],
        false
    );
    for kind in CHARTS {
        let result = client.call("chart", json!({ "kind": kind }));
        assert_eq!(result["isError"], true, "{kind}");
        let text = result["content"][0]["text"].as_str().unwrap();
        assert!(!text.contains("error in YouFinance"), "{kind}: {text}");
    }
    client.finish();
}

#[test]
fn read_only_offers_nothing_that_writes() {
    let directory = Directory::new("read-only");
    let mut client = Client::start(
        command(&directory.0)
            .arg("--read-only")
            .arg("--db")
            .arg(directory.database()),
    );
    let tools = client.tools();
    assert!(tools.iter().any(|tool| tool["name"] == "overview"));
    assert!(tools.iter().all(|tool| tool["annotations"]["readOnlyHint"] == true));
    let refused = client.request(
        "tools/call",
        json!({ "name": "import_plan", "arguments": { "path": DEMO_PLAN } }),
    );
    assert_eq!(refused["error"]["code"], -32602);
    client.finish();
}

#[test]
fn a_broken_line_does_not_end_the_conversation() {
    let directory = Directory::new("broken");
    let mut client = Client::start(command(&directory.0).arg("--db").arg(directory.database()));
    client.send("{ this is not JSON");
    assert_eq!(client.receive()["error"]["code"], -32700);
    client.input.as_mut().unwrap().write_all(b"\xff\xfe\n\n").unwrap();
    assert_eq!(client.receive()["error"]["code"], -32700);
    assert_eq!(client.request("no/such/method", json!({}))["error"]["code"], -32601);
    assert!(client.request("ping", json!({}))["result"].is_object());
    client.finish();
}

#[test]
fn a_missing_app_database_is_explained_and_not_created() {
    let directory = Directory::new("missing");
    for arguments in [&[][..], &["--read-only"]] {
        let output = command(&directory.0)
            .args(arguments)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        let problem = String::from_utf8(output.stderr).unwrap();
        assert!(
            problem.contains("no database yet") && problem.contains("--db"),
            "{problem}"
        );
    }
    assert_eq!(fs::read_dir(&directory.0).unwrap().count(), 0);
}

#[test]
fn unknown_arguments_are_refused() {
    let directory = Directory::new("arguments");
    for arguments in [&["--readonly"][..], &["--db"], &["database.sqlite"]] {
        let output = command(&directory.0)
            .args(arguments)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(!output.status.success(), "{arguments:?}");
        assert!(output.stdout.is_empty());
    }
    let help = command(&directory.0).arg("--help").output().unwrap();
    assert!(help.status.success() && String::from_utf8(help.stdout).unwrap().contains("--read-only"));
}
