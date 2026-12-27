//! The directory tools' specs (`find_rooms_for_path`, `list_rooms`,
//! `get_room`, `list_harnesses`), split out of `specs.rs` to keep it under the
//! size cap. `tool_specs()` splices these in, in order.

use serde_json::{Value, json};

pub(super) fn room_tool_specs() -> Vec<Value> {
    vec![
        json!({
            "name": "find_rooms_for_path",
            "title": "Find Skein rooms touching a path",
            "description":
                "Every Skein room — open or archived — whose working folder is this \
                 path, sits under it, or contains it. Each result's match is \
                 \"cwd\" for an exact folder match, \"inside_room\" when the given \
                 path is inside the room's folder, or \"contains_room\" when the \
                 room's folder is inside the given path. Use this before touching \
                 a folder you did not create, to check whether Skein already has \
                 a room there. An open room (safe_to_remove: false) means \
                 someone — the user or another agent — may be actively working \
                 in that folder right now: do not delete, move, or otherwise \
                 touch it. This verb only reads; it cannot archive or remove \
                 anything, and the answer covers every room on this machine, \
                 not only this one's. If unreadable_rooms is non-zero, the list \
                 may be incomplete — do not treat a path's absence from rooms \
                 as permission to remove that folder. A linked daemon's folders \
                 are only looked at when you give daemon; if it does not answer \
                 you get a refusal, and has_more means rows were left out. No \
                 answer from a daemon is ever permission to remove a folder.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Absolute path to check. Required.",
                    },
                    "daemon": {
                        "type": "string",
                        "description": "Optional — default: this machine. A linked \
                            daemon's id (from daemons in list_rooms): the path is \
                            checked there instead.",
                    },
                },
                "required": ["path"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        }),
        json!({
            "name": "list_rooms",
            "title": "List Skein rooms",
            "description":
                "Skein rooms across every project, newest first, paged. ARCHIVED \
                 ROOMS ARE HIDDEN BY DEFAULT: pass include_archived: true to see \
                 them, and include_retired: true as well for retired ones (archived \
                 rooms marked as history) — the default is not the full set. Pass \
                 created_by: \"me\" to see only the rooms this room opened with \
                 create_room, so you can rebuild your own \
                 table of what you started without replaying any mail. Filter by \
                 lifecycle, trim with fields: \"summary\", and page with limit \
                 (default 50, max 500) and since; has_more says another page \
                 exists. Each room \
                 reports its lifecycle (\"archived\", a live phase, or \"unknown\" \
                 when Skein cannot currently vouch for it), the harness send_message \
                 would actually reach, and — when it sent you one — the first line \
                 and timestamp of the last message it sent you. Each room has a url, \
                 a clickable link that focuses it: print it verbatim, never build one. \
                 If unreadable_rooms \
                 is non-zero, the list may be incomplete. With linked daemons, \
                 their rooms follow yours with ids <daemon_id>/<id>, and daemons \
                 says of each: live (it answered), stale (its rooms are from an \
                 earlier answer, marked stale: true, as of as_of_ms) or offline \
                 (nothing of it is shown). Filters, limit and has_more are per \
                 daemon: the top-level has_more is this machine's. None of this \
                 is permission to remove a folder.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "created_by": {
                        "type": "string",
                        "enum": ["me"],
                        "description": "Optional — default: every room. \"me\" \
                            restricts to rooms whose create_room call came from this \
                            room. Archived rooms are hidden by default either way \
                            (include_archived: true shows them, include_retired: true \
                            shows retired ones too).",
                    },
                    "include_archived": {
                        "type": "boolean",
                        "description": "Optional — default: false. Archived rooms are \
                            hidden by default; true includes them (but not retired \
                            ones — see include_retired).",
                    },
                    "include_retired": {
                        "type": "boolean",
                        "description": "Optional — default: false. Retired rooms \
                            (archived rooms marked as history) are hidden by default, \
                            as are all archived rooms; true includes retired rooms \
                            and the other archived rooms.",
                    },
                    "lifecycle": {
                        "type": "array",
                        "items": {
                            "type": "string",
                            "enum": ["spawning", "running", "idle", "waiting",
                                "permission", "exited", "archived", "unknown"],
                        },
                        "description": "Optional — default: every lifecycle. Keep only \
                            rooms with these lifecycles; an unknown value is refused. \
                            Applied after the archived/retired visibility: archived \
                            rooms are hidden by default, so \"archived\" matches \
                            nothing unless include_archived (or include_retired) is \
                            true.",
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 0,
                        "description": "Optional — default: 50, max 500 (0 means the \
                            default). Page size. Archived rooms are hidden by default \
                            (include_archived: true shows them, include_retired: true \
                            shows retired ones too); check has_more.",
                    },
                    "since": {
                        "type": "string",
                        "description": "Optional — default: first page. A room_id from \
                            a previous page; returns the rooms after it (exclusive), \
                            in the same filtered list — archived rooms stay hidden \
                            unless include_archived/include_retired is true again. \
                            Refused if it names no room in that list. A <daemon_id>/<id> \
                            pages that daemon's rooms alone.",
                    },
                    "fields": {
                        "type": "string",
                        "enum": ["full", "summary"],
                        "description": "Optional — default: \"full\". \"summary\" omits \
                            cwd, repo_root, created_by, lead_harness_id, base_sha and \
                            prompt_first_line. Does not change visibility: archived \
                            rooms are still hidden unless include_archived: true \
                            (include_retired: true for retired ones).",
                    },
                },
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        }),
        json!({
            "name": "get_room",
            "title": "Read one room in detail",
            "description":
                "One room by id, open or created by anyone — not only rooms you \
                 opened. Refuses loudly, naming the id, if it does not exist or is \
                 archived; never answers with nothing. Reports every harness in the \
                 room with its live phase (\"unknown\" when Skein cannot currently \
                 vouch for it) plus outstanding_subagents and \
                 outstanding_background_tasks (the work a running harness is \
                 waiting on; null when unknown), and the same sign-off block review_status returns, \
                 for that room's own review. The room and each harness carry a url: \
                 a clickable link that focuses it — print it verbatim, never build one. \
                 A <daemon_id>/<id> reads a linked daemon's room, only while it \
                 answers, without a sign-off.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "room": { "type": "string", "description": "A room id, or <daemon_id>/<id>." },
                },
                "required": ["room"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        }),
    ]
}

pub(super) fn list_harnesses_spec() -> Value {
    json!({
        "name": "list_harnesses",
        "title": "List harnesses across rooms",
        "description":
            "Every harness in every open room, or — with room given — every \
             harness in one room, refusing loudly (naming the id) if that room \
             does not exist or is archived. Archived rooms are otherwise skipped \
             entirely: none of their harnesses have a live process to ask a \
             phase of. Each entry names its room and reports a live phase \
             (\"unknown\" when Skein cannot currently vouch for it), plus \
             outstanding_subagents and outstanding_background_tasks (the work \
             a running harness is waiting on; null when unknown). Each entry \
             carries a url: a clickable link that focuses that harness — print it \
             verbatim, never build one. Linked daemons' harnesses follow, \
             asked live; a daemon marked offline in daemons has none listed, \
             which does not mean it has none.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "room": {
                    "type": "string",
                    "description": "Optional — default: every open room. \
                        <daemon_id>/<id> is a linked daemon's room.",
                },
            },
            "additionalProperties": false,
        },
        "annotations": { "readOnlyHint": true },
    })
}
