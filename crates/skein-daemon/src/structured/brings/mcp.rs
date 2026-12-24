//! What a `.mcp.json` brings. Its servers' `env` and `headers` are never read
//! into an item.

use std::path::Path;

use serde_json::Value;
use skein_proto::folder_trust::BringsKind;

use super::read::Scan;
use super::settings::{UNKNOWN, command_line};
use super::{Found, read_object};

pub(super) fn inspect(scan: &mut Scan, found: &mut Found, dir: &Path) {
    let Some((value, source)) = read_object(scan, dir, &[".mcp.json"]) else {
        return;
    };
    let servers = match value.get("mcpServers") {
        None | Some(Value::Null) => return,
        Some(Value::Object(servers)) => servers,
        Some(_) => {
            let kind = BringsKind::McpServers;
            found.push(kind, "mcpServers", Some(UNKNOWN), &source);
            return;
        }
    };
    for (name, server) in servers {
        let text = |key| server.get(key).and_then(Value::as_str);
        let detail = match text("command") {
            Some(command) => Some(command_line(command, server)),
            None => text("url").map(str::to_owned),
        };
        found.push(BringsKind::McpServers, name, detail.as_deref(), &source);
        if let Some(helper) = server.get("headersHelper").filter(|v| !v.is_null()) {
            let label = format!("headersHelper ({name})");
            let command = helper.as_str().unwrap_or(UNKNOWN);
            found.push(BringsKind::Helpers, &label, Some(command), &source);
        }
    }
}
