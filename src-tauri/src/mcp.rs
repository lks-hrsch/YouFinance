//! The Model Context Protocol without its transport: one message in, at most one out.
//!
//! Two generations of clients exist. Up to revision 2025-11-25 a client opens with `initialize` and agrees on a revision for
//! the whole connection. Since 2026-07-28 there is no such handshake: every request names its revision in `_meta`, and
//! `server/discover` describes the server. Both are served side by side.
//!
//! Specification: <https://modelcontextprotocol.io/specification/2026-07-28>

use std::panic::{
    catch_unwind,
    AssertUnwindSafe,
};

use diesel::sqlite::SqliteConnection;
use serde_json::{
    json,
    Value,
};

use crate::planning::tools::{
    self,
    Access,
    Tool,
    TOOLS,
};

/// The revision without a handshake
const STATELESS: &str = "2026-07-28";
/// Revisions agreed on with `initialize`, newest first
const WITH_HANDSHAKE: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// The only revision in which a client may send several messages in one array
const WITH_BATCHES: &str = "2025-03-26";

const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const META_CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
const META_SERVER: &str = "io.modelcontextprotocol/serverInfo";

const PARSE_ERROR: i32 = -32700;
const INVALID_REQUEST: i32 = -32600;
const METHOD_NOT_FOUND: i32 = -32601;
const INVALID_PARAMS: i32 = -32602;
const UNSUPPORTED_VERSION: i32 = -32022;

/// The tools only change with a new build, and a new build is a new process.
const LIST_FRESH_MS: u32 = 3_600_000;

const INSTRUCTIONS: &str = "\
YouFinance holds the personal finances of one person, on their own computer: budget, pots, accounts, loans, portfolio, goals. \
All amounts are euros; shares are fractions, 0.05 = 5 %.

Start with `overview`; it also says what needs attention. Then use the tool that fits the question. The tools do all \
calculations, so take figures from their results instead of working them out yourself.

Never guess a figure. If a result says that something is missing, unknown, outdated or unresolved, say so and ask for it.

When a picture helps, or when asked for one, call `chart` and show the image with its summary.

Before a tool that deletes or replaces entries (`delete_entry`, `delete_evaluation`, `import_plan`), say what will change and \
ask. Before other changes, repeat the figures you are about to write.";

pub struct Server<C> {
    connect: C,
    read_only: bool,
    /// Revision agreed on with `initialize`
    agreed: Option<&'static str>,
}

struct Failure {
    code: i32,
    message: String,
    data: Option<Value>,
}

type Answer = Result<Value, Failure>;

fn failure(code: i32, message: impl Into<String>) -> Failure {
    Failure { code, message: message.into(), data: None }
}

fn error(id: Value, failure: Failure) -> Value {
    let mut error = json!({ "code": failure.code, "message": failure.message });
    if let Some(data) = failure.data {
        error["data"] = data;
    }
    json!({ "jsonrpc": "2.0", "id": id, "error": error })
}

fn server_info() -> Value {
    json!({ "name": "youfinance", "title": "YouFinance", "version": env!("CARGO_PKG_VERSION") })
}

impl<C: Fn() -> SqliteConnection> Server<C> {
    /// Every call gets a connection of its own from `connect`, so that a failed one leaves nothing behind.
    pub fn new(connect: C, read_only: bool) -> Self {
        Server { connect, read_only, agreed: None }
    }

    /// Answer one line from the client. Notifications have no answer.
    pub fn handle(&mut self, line: &[u8]) -> Option<Value> {
        match serde_json::from_slice(line) {
            Ok(Value::Array(messages)) => self.batch(messages),
            Ok(message) => self.message(&message),
            Err(_) => Some(error(Value::Null, failure(PARSE_ERROR, "the message is not valid JSON"))),
        }
    }

    fn batch(&mut self, messages: Vec<Value>) -> Option<Value> {
        if self.agreed != Some(WITH_BATCHES) || messages.is_empty() {
            let problem = failure(INVALID_REQUEST, "send one message per line, not an array");
            return Some(error(Value::Null, problem));
        }
        let answers: Vec<_> = messages.iter().filter_map(|message| self.message(message)).collect();
        (!answers.is_empty()).then_some(Value::Array(answers))
    }

    fn message(&mut self, message: &Value) -> Option<Value> {
        let id = message.get("id").filter(|id| id.is_string() || id.is_number()).cloned();
        let method = message["method"].as_str().filter(|_| message["jsonrpc"] == "2.0");
        match (method, id) {
            (Some(method), Some(id)) => Some(match self.answer(method, &message["params"]) {
                Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
                Err(problem) => error(id, problem),
            }),
            (Some(_), None) if message.get("id").is_none() => None,
            // an answer, although this server never asks anything
            (None, _) if message.get("result").is_some() || message.get("error").is_some() => None,
            (_, id) => {
                let problem = failure(INVALID_REQUEST, "this is not a JSON-RPC 2.0 request");
                Some(error(id.unwrap_or_default(), problem))
            }
        }
    }

    fn answer(&mut self, method: &str, params: &Value) -> Answer {
        if !params.is_object() && !params.is_null() {
            return Err(failure(INVALID_PARAMS, "params must be an object"));
        }
        let stateless = is_stateless(method, params)?;
        let mut result = match method {
            "initialize" if !stateless => self.initialize(params)?,
            "ping" if !stateless => json!({}),
            "server/discover" => json!({
                "supportedVersions": versions(),
                "capabilities": { "tools": {} },
                "instructions": INSTRUCTIONS,
                "ttlMs": LIST_FRESH_MS,
                "cacheScope": "public",
            }),
            "tools/list" => {
                let tools = TOOLS.iter().filter(|tool| self.offers(tool)).map(describe);
                let mut result = json!({ "tools": tools.collect::<Vec<_>>() });
                if stateless {
                    result["ttlMs"] = json!(LIST_FRESH_MS);
                    result["cacheScope"] = json!("public");
                }
                result
            }
            "tools/call" => self.call(params)?,
            _ => return Err(failure(METHOD_NOT_FOUND, format!("there is no method '{method}'"))),
        };
        if stateless {
            result["resultType"] = json!("complete");
            result["_meta"] = json!({ META_SERVER: server_info() });
        }
        Ok(result)
    }

    fn initialize(&mut self, params: &Value) -> Answer {
        let asked = params["protocolVersion"]
            .as_str()
            .ok_or_else(|| failure(INVALID_PARAMS, "protocolVersion is missing"))?;
        let agreed = WITH_HANDSHAKE.into_iter().find(|version| *version == asked).unwrap_or(WITH_HANDSHAKE[0]);
        self.agreed = Some(agreed);
        Ok(json!({
            "protocolVersion": agreed,
            "capabilities": { "tools": {} },
            "serverInfo": server_info(),
            "instructions": INSTRUCTIONS,
        }))
    }

    fn offers(&self, tool: &Tool) -> bool {
        !self.read_only || tool.access == Access::Read
    }

    fn call(&self, params: &Value) -> Answer {
        let name = params["name"].as_str().ok_or_else(|| failure(INVALID_PARAMS, "the name of the tool is missing"))?;
        let arguments = params["arguments"].clone();
        if !arguments.is_object() && !arguments.is_null() {
            return Err(failure(INVALID_PARAMS, "arguments must be an object"));
        }
        let tool = tools::find(name).ok_or_else(|| failure(INVALID_PARAMS, format!("unknown tool: {name}")))?;
        if !self.offers(tool) {
            let message = format!("{name} changes data, and this server was started with --read-only");
            return Err(failure(INVALID_PARAMS, message));
        }
        let result = catch_unwind(AssertUnwindSafe(|| tool.run(&mut (self.connect)(), arguments)))
            .unwrap_or_else(|_| Err(format!("{name} failed because of an error in YouFinance")));
        Ok(match result {
            Ok(result) => content(result),
            Err(message) => json!({ "content": [{ "type": "text", "text": message }], "isError": true }),
        })
    }
}

fn versions() -> Vec<&'static str> {
    [STATELESS].into_iter().chain(WITH_HANDSHAKE).collect()
}

/// Whether the request belongs to the revision without a handshake. If so, it has to be complete in itself.
fn is_stateless(method: &str, params: &Value) -> Result<bool, Failure> {
    let meta = &params["_meta"];
    let version = match &meta[META_VERSION] {
        Value::Null if method == "server/discover" => {
            return Err(failure(INVALID_PARAMS, format!("_meta must contain {META_VERSION}")));
        }
        Value::Null => return Ok(false),
        version => version,
    };
    if !versions().iter().any(|supported| version == supported) {
        return Err(Failure {
            data: Some(json!({ "supported": versions(), "requested": version })),
            ..failure(UNSUPPORTED_VERSION, "Unsupported protocol version")
        });
    }
    let stateless = version == STATELESS;
    if stateless && !meta[META_CAPABILITIES].is_object() {
        return Err(failure(INVALID_PARAMS, format!("_meta must contain {META_CAPABILITIES}")));
    }
    Ok(stateless)
}

fn describe(tool: &Tool) -> Value {
    let schema = (tool.schema)();
    let read_only = tool.access == Access::Read;
    // without an id such a tool creates an entry, and calling it again creates another one
    let may_create = schema["properties"].get("id").is_some()
        && !schema["required"].as_array().is_some_and(|required| required.contains(&json!("id")));
    json!({
        "name": tool.name,
        "title": title(tool.name),
        "description": tool.description,
        "inputSchema": schema,
        "annotations": {
            "title": title(tool.name),
            "readOnlyHint": read_only,
            "destructiveHint": tool.access == Access::Destructive,
            "idempotentHint": !may_create,
            "openWorldHint": false,
        },
    })
}

/// set_budget_item -> Set budget item
fn title(name: &str) -> String {
    let words = name.replace('_', " ");
    words[..1].to_uppercase() + &words[1..]
}

fn content(mut result: Value) -> Value {
    let Some(png) = result.as_object_mut().and_then(|result| result.remove("png_base64")) else {
        return json!({ "content": [{ "type": "text", "text": result.to_string() }], "structuredContent": result });
    };
    // No structuredContent here: clients that prefer it over the content would not show the image.
    let words = ["title", "summary"].map(|field| result[field].as_str().unwrap_or_default());
    json!({
        "content": [
            { "type": "image", "data": png, "mimeType": "image/png" },
            { "type": "text", "text": words.join("\n") },
        ]
    })
}

#[cfg(test)]
mod tests {
    use diesel::{
        connection::SimpleConnection,
        prelude::*,
    };

    use super::*;
    use crate::database::test_connection;

    fn server() -> Server<fn() -> SqliteConnection> {
        Server::new(test_connection, false)
    }

    /// Send a request and return the whole answer.
    fn ask<C: Fn() -> SqliteConnection>(server: &mut Server<C>, method: &str, params: Value) -> Value {
        let request = json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params });
        let answer = server.handle(request.to_string().as_bytes()).unwrap();
        assert_eq!(answer["id"], 7);
        answer
    }

    fn meta(version: &str) -> Value {
        json!({ META_VERSION: version, META_CAPABILITIES: {} })
    }

    #[test]
    fn the_handshake_keeps_the_revision_of_the_client_if_it_is_known() {
        for (asked, agreed) in [
            ("2025-06-18", "2025-06-18"),
            ("2024-11-05", "2024-11-05"),
            ("1999-01-01", "2025-11-25"),
            // has no handshake, so the newest one that has it
            (STATELESS, "2025-11-25"),
        ] {
            let answer = ask(&mut server(), "initialize", json!({ "protocolVersion": asked }));
            assert_eq!(answer["result"]["protocolVersion"], agreed);
            assert!(answer["result"]["capabilities"]["tools"].is_object());
            assert!(answer["result"]["instructions"].as_str().unwrap().contains("overview"));
            assert!(answer["result"].get("resultType").is_none());
        }
    }

    #[test]
    fn a_request_without_a_handshake_is_answered_on_its_own() {
        let mut server = server();
        let discovered = ask(&mut server, "server/discover", json!({ "_meta": meta(STATELESS) }));
        assert_eq!(discovered["result"]["supportedVersions"][0], STATELESS);
        assert_eq!(discovered["result"]["resultType"], "complete");

        let listed = ask(&mut server, "tools/list", json!({ "_meta": meta(STATELESS) }));
        assert_eq!(listed["result"]["_meta"][META_SERVER]["name"], "youfinance");
        assert_eq!(listed["result"]["cacheScope"], "public");

        let settings = ask(&mut server, "tools/call", json!({ "_meta": meta(STATELESS), "name": "settings" }));
        assert_eq!(settings["result"]["resultType"], "complete");

        // methods of the older revisions are gone
        assert_eq!(ask(&mut server, "ping", json!({ "_meta": meta(STATELESS) }))["error"]["code"], METHOD_NOT_FOUND);
    }

    #[test]
    fn a_request_has_to_name_a_known_revision_and_its_capabilities() {
        let mut server = server();
        let unknown = ask(&mut server, "tools/list", json!({ "_meta": meta("1900-01-01") }));
        assert_eq!(unknown["error"]["code"], UNSUPPORTED_VERSION);
        assert_eq!(unknown["error"]["data"]["requested"], "1900-01-01");
        assert_eq!(unknown["error"]["data"]["supported"][0], STATELESS);

        let incomplete = json!({ "_meta": { META_VERSION: STATELESS } });
        assert_eq!(ask(&mut server, "tools/list", incomplete)["error"]["code"], INVALID_PARAMS);
        assert_eq!(ask(&mut server, "server/discover", json!({}))["error"]["code"], INVALID_PARAMS);
    }

    #[test]
    fn tools_say_what_they_do_to_the_data() {
        let tools = ask(&mut server(), "tools/list", json!({}))["result"]["tools"].clone();
        let hints = |name: &str| {
            let tool = tools.as_array().unwrap().iter().find(|tool| tool["name"] == name).unwrap();
            let hint = |hint: &str| tool["annotations"][hint].as_bool().unwrap();
            assert!(!hint("openWorldHint"));
            (hint("readOnlyHint"), hint("destructiveHint"), hint("idempotentHint"))
        };
        assert_eq!(tools.as_array().unwrap().len(), TOOLS.len());
        assert_eq!(hints("budget"), (true, false, true));
        assert_eq!(hints("set_balance"), (false, false, true));
        assert_eq!(hints("set_budget_item"), (false, false, false));
        assert_eq!(hints("delete_entry"), (false, true, true));
        let first = &tools[0];
        assert_eq!(first["title"], "Overview");
        assert_eq!(first["inputSchema"]["type"], "object");
    }

    #[test]
    fn a_result_comes_as_text_and_as_structure() {
        let result = ask(&mut server(), "tools/call", json!({ "name": "settings", "arguments": {} }))["result"].clone();
        let text: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(text, result["structuredContent"]);
        assert!(text["withdrawal_rate"].is_number());
    }

    #[test]
    fn a_picture_comes_as_an_image_and_never_as_text() {
        let result = content(json!({ "title": "Expenses", "summary": "Too much.", "png_base64": "AAAA" }));
        assert_eq!(result["content"][0], json!({ "type": "image", "data": "AAAA", "mimeType": "image/png" }));
        assert_eq!(result["content"][1]["text"], "Expenses\nToo much.");
        assert!(result.get("structuredContent").is_none());
    }

    #[test]
    fn a_tool_that_refuses_is_no_protocol_error() {
        let mut server = server();
        for (name, arguments) in
            [("budget", json!({ "month": "January" })), ("settings", json!({ "x": 1 })), ("import_plan", json!({}))]
        {
            let answer = ask(&mut server, "tools/call", json!({ "name": name, "arguments": arguments }));
            assert_eq!(answer["result"]["isError"], true, "{name}");
            assert!(!answer["result"]["content"][0]["text"].as_str().unwrap().is_empty());
        }
    }

    #[test]
    fn a_malformed_call_is_a_protocol_error() {
        let mut server = server();
        for params in [
            json!({ "name": "no_such_tool" }),
            json!({ "arguments": {} }),
            json!({ "name": "settings", "arguments": [1] }),
            json!([1]),
        ] {
            assert_eq!(ask(&mut server, "tools/call", params)["error"]["code"], INVALID_PARAMS);
        }
        assert_eq!(ask(&mut server, "resources/list", json!({}))["error"]["code"], METHOD_NOT_FOUND);
    }

    #[test]
    fn only_requests_are_answered() {
        let mut server = server();
        let mut code = |line: &str| server.handle(line.as_bytes()).map(|answer| answer["error"]["code"].clone());
        assert_eq!(code("{ not json"), Some(json!(PARSE_ERROR)));
        assert_eq!(code("\u{0}"), Some(json!(PARSE_ERROR)));
        assert_eq!(code("17"), Some(json!(INVALID_REQUEST)));
        assert_eq!(code(r#"{"id":1,"method":"ping"}"#), Some(json!(INVALID_REQUEST)));
        assert_eq!(code(r#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#), Some(json!(INVALID_REQUEST)));
        assert_eq!(code(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#), None);
        assert_eq!(code(r#"{"jsonrpc":"2.0","method":"tools/call","params":{"name":"x"}}"#), None);
        assert_eq!(code(r#"{"jsonrpc":"2.0","id":1,"result":{}}"#), None);
    }

    #[test]
    fn only_the_revision_with_batches_accepts_them() {
        let batch = json!([
            { "jsonrpc": "2.0", "id": 1, "method": "ping" },
            { "jsonrpc": "2.0", "method": "notifications/initialized" },
            { "jsonrpc": "2.0", "id": 2, "method": "tools/list" },
        ])
        .to_string();
        let mut server = server();
        assert_eq!(server.handle(batch.as_bytes()).unwrap()["error"]["code"], INVALID_REQUEST);

        ask(&mut server, "initialize", json!({ "protocolVersion": WITH_BATCHES }));
        let answers = server.handle(batch.as_bytes()).unwrap();
        let ids: Vec<_> = answers.as_array().unwrap().iter().map(|answer| answer["id"].clone()).collect();
        assert_eq!(ids, [1, 2]);
        assert_eq!(server.handle(b"[]").unwrap()["error"]["code"], INVALID_REQUEST);
        assert!(server.handle(br#"[{"jsonrpc":"2.0","method":"notifications/initialized"}]"#).is_none());
    }

    #[test]
    fn read_only_hides_and_refuses_everything_else() {
        let mut server = Server::new(test_connection, true);
        let tools = ask(&mut server, "tools/list", json!({}))["result"]["tools"].clone();
        assert!(tools.as_array().unwrap().iter().all(|tool| tool["annotations"]["readOnlyHint"] == true));
        for tool in TOOLS.iter().filter(|tool| tool.access != Access::Read) {
            let answer = ask(&mut server, "tools/call", json!({ "name": tool.name }));
            assert!(answer["error"]["message"].as_str().unwrap().contains("--read-only"), "{}", tool.name);
        }
        assert!(ask(&mut server, "tools/call", json!({ "name": "settings" }))["result"].is_object());
    }

    #[test]
    fn a_panic_ends_the_call_and_not_the_server() {
        let mut server = Server::new(|| panic!("no database"), false);
        let answer = ask(&mut server, "tools/call", json!({ "name": "settings" }));
        assert_eq!(answer["result"]["isError"], true);
        assert!(ask(&mut server, "ping", json!({}))["result"].is_object());
    }

    /// A database with the demo plan and a bank connection.
    fn demo() -> SqliteConnection {
        let mut connection = test_connection();
        let plan = concat!(env!("CARGO_MANIFEST_DIR"), "/../doc/examples/demo-plan.json");
        tools::run(&mut connection, "import_plan", json!({ "path": plan })).unwrap();
        connection
            .batch_execute(
                r#"INSERT INTO providers (name, config_json) VALUES ('GoCardless', '{"secret_id":"s3cret","secret_key":"s3cret"}')"#,
            )
            .unwrap();
        connection
    }

    #[test]
    fn the_document_lists_every_tool() {
        let document = include_str!("../../doc/features/agent-access-over-mcp.md");
        for tool in TOOLS {
            assert!(document.contains(&format!("| `{}` |", tool.name)), "{}", tool.name);
        }
    }

    #[test]
    fn credentials_never_leave_the_database() {
        let mut server = Server::new(demo, false);
        for tool in TOOLS {
            let arguments = if tool.name == "chart" { json!({ "kind": "expenses" }) } else { json!({}) };
            let answer = ask(&mut server, "tools/call", json!({ "name": tool.name, "arguments": arguments }));
            assert!(!answer.to_string().contains("s3cret"), "{}", tool.name);
            if tool.access == Access::Read {
                assert!(answer["result"].get("isError").is_none(), "{}: {answer}", tool.name);
            }
        }
    }
}
