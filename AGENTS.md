# YouFinance – guide for coding agents

## Principle: agent first

YouFinance is built for an agent first and for the eye second. The goal is that you ask your agent in a normal chat ("How
much do I spend on housing?", "How many cents of Apple do I own?") and get the answer, or a rendered chart, over MCP. The
desktop app is the visual way to look at the same figures.

This means, in this order:

1. **A feature starts as a tool.** Everything the app can show or change is a tool in
   [`src-tauri/src/planning/tools.rs`](src-tauri/src/planning/tools.rs). The MCP server
   ([`youfinance-mcp`](src-tauri/src/bin/youfinance-mcp.rs)) offers these tools to agents.
2. **The app uses the same tools.** The user interface calls them through the one Tauri command `run_tool` (see
   [`src/lib/tools.ts`](src/lib/tools.ts)). It formats and draws, but it does not calculate. A figure that exists only in the
   user interface is a bug, because the agent cannot answer with it.
3. **Results explain themselves.** Field names are plain English, amounts are euros, and doc comments on inputs become the
   tool's JSON schema. A result says what is missing or assumed instead of guessing.
4. **Charts can be rendered as images** (tool `chart`), so that the chat can show them without the app.

Bank connections, sync and provider settings are older than this principle and still have commands of their own. They hold
credentials, so they are not offered over MCP.

## Where things are

| Path | What |
| --- | --- |
| `src-tauri/src/planning/` | Budget, pots, wealth, goals, breakdown: `store` loads a `Plan`, the other modules are pure functions on it, `tools` is the table of tools |
| `src-tauri/src/planning/{model,inputs,views}.rs` | What users enter, tool arguments, tool results |
| `src-tauri/src/banking/` | Bank connections, parsers, deduplication |
| `src-tauri/src/commands/` | Tauri commands |
| `src-tauri/migrations/` | Diesel migrations; they run when the app or the MCP server starts |
| `src/app/`, `src/components/` | Next.js user interface (static export) |
| `src/models/typeshare_definitions.ts` | Generated from Rust, never edited by hand |
| `doc/features/` | One document per feature, linked in `doc/README.md` |

## Working on it

Everything runs inside the dev shell (`nix develop`).

```bash
bun install
bun run tauri dev                                                                       # the app
cargo nextest run --manifest-path src-tauri/Cargo.toml                                  # tests
typeshare . --lang=typescript --output-file=src/models/typeshare_definitions.ts         # after changing shared types
bunx ultracite check                                                                    # lint
```

To try something without touching your own data, start the app under another identifier. It then uses its own database:

```bash
bun run tauri dev --config '{"identifier":"de.youfinance.demo"}'
```

Rules:

- **Money** is `types::Money`, whole cents. Calculate shares as `f64` cents and round once, at the end.
- **Never guess.** If a figure needs something that was not entered, return what is known and name what is missing.
- **Adding a tool**: input in `inputs.rs`, result in `views.rs`, a pure function with tests, an entry in `tools.rs`, then run
  `typeshare`, add the tool to `src/lib/tools.ts` and to the table in `doc/features/agent-access-over-mcp.md` (a test
  checks that it is there).
- **Credentials** in `providers.config_json` must never appear in a tool, a log or an error message.
- **This repository is public.** No real names, balances, account numbers or exports in code, tests, documents, screenshots or
  commits. Use the made-up data in `doc/examples/`.
- Language: English for code, documents and the user interface.
