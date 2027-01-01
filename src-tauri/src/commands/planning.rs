use serde_json::Value;
use tauri::State;
use tokio::sync::Mutex;

use crate::{
    database::DatabaseState,
    planning::tools,
};

/// The app uses the same tools as the agent, see `planning::tools`.
#[tauri::command]
pub async fn run_tool(name: String, arguments: Value, state: State<'_, Mutex<DatabaseState>>) -> Result<Value, String> {
    let mut connection = state.lock().await.connection();
    tools::run(&mut connection, &name, arguments)
}
