//! MCP server over stdio: gives an agent the tools of the app. See doc/features/agent-access-over-mcp.md.
//!
//! stdout carries nothing but protocol messages.

use std::{
    env,
    ffi::OsString,
    io::{
        self,
        BufRead,
        Write,
    },
    panic,
    path::PathBuf,
    process::ExitCode,
};

use youfinance_lib::{
    database::DatabaseState,
    mcp::Server,
};

const HELP: &str = "\
MCP server that gives an agent the tools of YouFinance, over stdin and stdout.

Usage: youfinance-mcp [--db <path>] [--read-only]

  --db <path>   Database to use; created if it does not exist. Also: YOUFINANCE_DB.
                Default: the database of the app.
  --read-only   Offer only tools that change nothing.
  --help        Show this text.
";

struct Arguments {
    database: Option<PathBuf>,
    read_only: bool,
    help: bool,
}

fn main() -> ExitCode {
    let started = parse(env::args_os().skip(1)).and_then(|arguments| {
        if arguments.help {
            return Ok(None);
        }
        let path = database_path(arguments.database)?;
        Ok(Some((open(path)?, arguments.read_only)))
    });
    match started {
        Ok(Some((database, read_only))) => serve(&database, read_only),
        Ok(None) => print!("{HELP}"),
        Err(problem) => {
            eprintln!("youfinance-mcp: {problem}");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

fn parse(mut given: impl Iterator<Item = OsString>) -> Result<Arguments, String> {
    let mut arguments = Arguments { database: None, read_only: false, help: false };
    while let Some(argument) = given.next() {
        match argument.to_str() {
            Some("--db") => arguments.database = Some(given.next().ok_or("--db needs a path")?.into()),
            Some("--read-only") => arguments.read_only = true,
            Some("--help" | "-h") => arguments.help = true,
            _ => return Err(format!("unknown argument {argument:?}, see --help")),
        }
    }
    Ok(arguments)
}

/// A path that was asked for may be new. The app's own database has to exist: an empty one in its place would look as if
/// everything were lost.
fn database_path(given: Option<PathBuf>) -> Result<PathBuf, String> {
    if let Some(path) = given.or_else(|| variable("YOUFINANCE_DB")) {
        return Ok(path);
    }
    let path = app_database().ok_or("cannot tell where the app keeps its database; give a path with --db <path>")?;
    if !path.exists() {
        return Err(format!(
            "the app has no database yet at {}. Start YouFinance once, or give a path with --db <path>",
            path.display()
        ));
    }
    Ok(path)
}

fn variable(name: &str) -> Option<PathBuf> {
    env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from)
}

/// Where Tauri puts the data of the app, see `app_data_dir` in lib.rs.
fn app_database() -> Option<PathBuf> {
    let data = if cfg!(target_os = "macos") {
        variable("HOME")?.join("Library/Application Support")
    } else if cfg!(windows) {
        variable("APPDATA")?
    } else {
        variable("XDG_DATA_HOME")
            .filter(|path| path.is_absolute())
            .or_else(|| Some(variable("HOME")?.join(".local/share")))?
    };
    Some(data.join("de.youfinance").join("database.sqlite"))
}

fn open(path: PathBuf) -> Result<DatabaseState, String> {
    let problem = format!("cannot open the database {}", path.display());
    panic::catch_unwind(|| {
        let database = DatabaseState::new(path);
        database.run_migrations();
        database
    })
    .map_err(|_| problem)
}

fn serve(database: &DatabaseState, read_only: bool) {
    // the message of a panic could contain figures, its place cannot
    panic::set_hook(Box::new(|panic| {
        let place = panic.location().map(ToString::to_string).unwrap_or_default();
        eprintln!("youfinance-mcp: error in the program at {place}");
    }));
    let mut server = Server::new(|| database.connection(), read_only);
    let (mut input, mut output) = (io::stdin().lock(), io::stdout().lock());
    let mut line = Vec::new();
    while input.read_until(b'\n', &mut line).is_ok_and(|length| length > 0) {
        if !line.trim_ascii().is_empty() {
            if let Some(answer) = server.handle(&line) {
                if writeln!(output, "{answer}").and_then(|()| output.flush()).is_err() {
                    return;
                }
            }
        }
        line.clear();
    }
}
