//! Skein — Tauri shell entrypoint: builder, managed state, and the
//! command registry.
//!
//! PTY commands let the frontend spawn a real interactive terminal
//! inside the harness pane. Each spawn produces an id; subsequent
//! writes/resizes/kills are keyed by it. Output streams back over a
//! per-spawn `tauri::ipc::Channel<PtyEvent>` (tagged data/exit).
mod agent_api;
mod build_info;
mod cli_shim;
mod commands;
mod daemon_conn;
mod daemon_proc;
pub(crate) use skein_daemon::db;
mod design;
mod design_forward;
pub(crate) use skein_daemon::event_sink;
pub(crate) use skein_daemon::git;
mod harness_actions_hermes;
pub(crate) use skein_daemon::harness_kind;
mod hermes_profile;
mod hosts;
mod open_request;
mod os_notify;
mod perf_cmds;
mod perf_load;
mod perf_main_lag;
mod perf_spans;
pub(crate) use skein_daemon::pty;
mod resume;
mod review;
mod review_surface;
pub(crate) use skein_daemon::room_paths;
mod setup;
mod socket_calls;
mod socket_events;
mod socket_link;
#[cfg(test)]
mod socket_test_support;
pub(crate) use skein_daemon::stream_sink;
mod tauri_client;
mod tauri_event_sink;
mod tauri_stream_sink;
mod terminal_paths;
mod updater_proxy;

pub(crate) use commands::spawn_env::home_dir;
pub(crate) use setup::install_rustls_provider;

/// Boots the Tauri runtime and blocks until the main window closes.
///
/// # Panics
///
/// Panics if the embedded Tauri context fails to build (missing config,
/// invalid capabilities, missing icon assets) — i.e. only on packaging
/// errors that would prevent the app from ever starting.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    skein_daemon::build_info::set_version(build_info::VERSION);
    skein_daemon::build_info::set_commit(build_info::commit());
    install_rustls_provider();
    // The notifications plugin on macOS uses a native Swift bridge
    // (`default-features = false`) which requires the binary to live
    // inside a real `.app` bundle — its init step calls
    // `require_bundle()` and panics otherwise. `npm run tauri:dev`
    // runs the binary directly, so we skip registering it in
    // macOS-debug builds. Linux / Windows builds use the notify-rust
    // backend, which has no such requirement, so they always register
    // (both dev and release). Epic #50 L5b. Windows clicks don't come
    // through this plugin at all (#155) — see `os_notify.rs`, wired up
    // separately below via `generate_handler!`, not `.plugin(...)`.
    // `mut` is unused only in the macOS-debug case where no plugin is
    // added below; quiet the warning for that one path.
    #[allow(unused_mut)]
    let mut builder = tauri::Builder::default()
        // Epic #255. First, as the plugin requires: a second launch must
        // be turned away before anything else starts — two Skeins on
        // one skein.db erase each other's rooms (see `open_request`).
        // It hands the second launch's argv + cwd to the running one.
        .plugin(tauri_plugin_single_instance::init(|app, argv, cwd| {
            crate::open_request::from_second_instance(app, &argv, &cwd);
        }))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_opener::init())
        // #559: registered from the main webview; no shortcuts of its own.
        .plugin(tauri_plugin_global_shortcut::Builder::new().build());
    #[cfg(any(not(target_os = "macos"), not(debug_assertions)))]
    {
        builder = builder.plugin(tauri_plugin_notifications::init());
    }
    builder
        .on_menu_event(setup::on_menu_event)
        .on_window_event(setup::on_window_event)
        .setup(setup::setup)
        .invoke_handler(perf_cmds::timed(tauri::generate_handler![
            commands::app::ping,
            commands::app::window_raise_main,
            commands::app::window_is_focused,
            commands::app::app_restart,
            commands::daemon::daemon_state,
            commands::daemon::daemon_status,
            commands::daemon::daemon_stop,
            commands::daemon::daemon_start,
            commands::daemon::daemon_restart,
            commands::daemon::page_streams_reset,
            commands::hosts::hosts_list,
            commands::hosts::hosts_pair,
            commands::hosts::hosts_set_enabled,
            commands::hosts::hosts_set_linked,
            commands::hosts::hosts_remove,
            commands::hosts::hosts_retry,
            commands::fs::list_dir,
            commands::fs::read_file_text,
            commands::fs::write_file_text,
            commands::fs::read_image_bytes,
            terminal_paths::resolve_terminal_paths,
            terminal_paths::open_terminal_path,
            commands::fs::files_path_in_room,
            commands::harness_runner::harness_ensure_running,
            commands::harness_runner::harness_stop,
            commands::harness_runner::harness_detach,
            commands::harness_runner::harness_session_report,
            commands::pty::pty_write,
            commands::pty::pty_resize,
            commands::pty::pty_request_redraw,
            commands::pty::pty_scan_opencode,
            commands::spawn_env::default_shell,
            commands::spawn_env::spawn_settings_load,
            commands::spawn_env::spawn_settings_save,
            commands::spawn_env::default_agents_import,
            commands::spawn_env::default_agent_set,
            commands::spawn_env::spawn_env_preview,
            commands::spawn_env::spawn_env_reprobe,
            commands::spawn_env::harness_config_status,
            commands::spawn_env::list_harness_agents,
            commands::spawn_env::claude_cli_version,
            commands::spawn_env::opencode_cli_version,
            commands::spawn_env::default_cwd,
            commands::rooms::db_load_rooms,
            commands::rooms::rooms_execute,
            commands::rooms::rooms_flush,
            commands::rooms::rooms_list,
            commands::rooms::rooms_recheck_gate,
            commands::rooms::rooms_confirm_same_repo,
            commands::todos::db_load_global_todos,
            commands::todos::db_save_global_todos,
            commands::workspaces::workspaces_list,
            commands::workspaces::workspaces_browse,
            commands::git::git_is_repo,
            commands::git::git_inspect_folder,
            commands::git::git_repo_identity,
            commands::git::git_head_branch,
            commands::git::git_propose_worktree_path,
            commands::git::git_add_worktree,
            commands::git::git_restore_worktree,
            commands::git::git_status,
            commands::git::git_watch_start,
            commands::git::git_watch_stop,
            commands::git::git_head_watch_start,
            design::commands::design_preview_base,
            design::commands::design_list_entries,
            design::commands::design_watch_start,
            commands::git::git_diff,
            resume::opencode_list_sessions,
            resume::opencode_session_exists,
            resume::claude_session_exists,
            resume::claude_transcript_stat,
            resume::hermes_session_exists,
            resume::hermes_claim_session,
            hermes_profile::commands::hermes_list_profiles,
            hermes_profile::commands::hermes_profile_entry_preview,
            hermes_profile::commands::hermes_profile_inject,
            commands::harness_events::claude_events_attach,
            commands::harness_events::claude_events_detach,
            commands::harness_events::claude_events_reattach,
            commands::app::frontend_log,
            commands::app::perf_summary_log,
            commands::harness_events::opencode_events_attach,
            commands::harness_events::opencode_events_detach,
            commands::structured::structured_attach,
            commands::structured::structured_detach,
            commands::structured::structured_permissions,
            commands::structured::structured_permission_answer,
            commands::structured::structured_questions,
            commands::structured::structured_question_answer,
            commands::structured::structured_cancel_turn,
            commands::structured::structured_set_config_option,
            commands::structured::structured_folder_trust,
            commands::structured::structured_folder_trust_accept,
            commands::structured::structured_trusted_folders,
            commands::structured::structured_trusted_folder_remove,
            harness_actions_hermes::hermes_actions_attach,
            harness_actions_hermes::hermes_actions_detach,
            harness_actions_hermes::hermes_actions_turn_end,
            commands::harness_phase::harness_phase_input,
            commands::harness_phase::harness_phase_snapshot,
            commands::plan_usage::plan_usage_snapshot,
            commands::telemetry::telemetry_rollup,
            commands::accept::accept_status,
            commands::accept::accept_set,
            commands::accept::accept_local_info,
            commands::devices::devices_open_pairing,
            commands::devices::devices_list,
            commands::devices::devices_revoke,
            commands::peers::peers_list,
            commands::peers::peers_set_rooms,
            // Prompt and mail delivery (#733)
            commands::delivery::harness_send_prompt,
            commands::delivery::harness_gate_check,
            commands::delivery::mail_deliver_now,
            commands::delivery::harness_client_facts,
            commands::delivery::mail_held_snapshot,
            commands::harness_argv::harness_fresh_cmd,
            commands::harness_log::db_recent_harness_events_by_harness,
            commands::harness_log::db_recent_harness_events_by_room,
            commands::harness_log::db_recent_harness_actions_by_harness,
            commands::harness_log::db_recent_harness_actions_by_room,
            commands::harness_log::db_recent_harness_actions_by_room_and_kind,
            commands::harness_log::db_harness_context_sizes,
            review::commands::review_pending,
            review::commands::review_accept,
            review::commands::review_reject,
            review::commands::review_discovery_start,
            review_surface::commands::review_scope,
            review_surface::commands::review_file,
            review_surface::commands::review_image_bytes,
            review_surface::commands::review_add_thread,
            review_surface::commands::review_element_seen,
            review_surface::commands::review_element_threads,
            review_surface::commands::review_reply,
            review_surface::commands::review_edit_comment,
            review_surface::commands::review_delete_comment,
            review_surface::commands::review_delete_thread,
            review_surface::commands::review_resolve_thread,
            review_surface::commands::review_mark_viewed,
            review_surface::commands::review_set_base,
            review_surface::commands::review_signoff_status,
            review_surface::commands::review_set_signoff,
            agent_api::commands::agent_api_status,
            agent_api::commands::mail_unread,
            agent_api::commands::mail_last_status_by_room,
            agent_api::commands::agent_request_complete,
            os_notify::os_notify_show,
            os_notify::os_notify_take_pending,
            open_request::open_request_take,
            open_request::open_request_link_schemes,
            open_request::open_request_resolve_link,
            cli_shim::cli_shim_status,
            cli_shim::cli_shim_install,
            cli_shim::cli_shim_uninstall,
            updater_proxy::commands::updater_proxy_get,
            updater_proxy::commands::updater_proxy_set,
            updater_proxy::commands::updater_diagnose,
            updater_proxy::commands::updater_check_proxy,
        ]))
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        .run(|_, _| {});
}

#[cfg(test)]
mod tests {
    /// #196 regression pin: with an onCloseRequested handler
    /// registered, Tauri's JS wrapper closes the window via
    /// `destroy()` — if the capability file stops granting it, every
    /// close path (close button, Cmd+Q) silently dies. 0.2.6 shipped
    /// that way; never again.
    #[test]
    fn close_paths_keep_their_window_capabilities() {
        let caps = include_str!("../capabilities/default.json");
        assert!(caps.contains("core:window:allow-close"));
        assert!(caps.contains("core:window:allow-destroy"));
    }
}
