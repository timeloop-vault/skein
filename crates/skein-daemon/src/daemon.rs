//! The Tauri-free server, built from `Paths` and an in-process transport.
//! (#579, #582)
//!
//! [`spawn_env`] is the first step (the client runs its updater-proxy init
//! between it and the second, as it always has); [`Daemon::build`] is the
//! second: harness config, database, managers, then the two localhost
//! listeners. It spawns nothing itself, since the daemon has no runtime of
//! its own: each server comes back as a future for the embedder to spawn.
//! Imports nothing from `tauri`.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Weak};

use crate::accept::{AcceptDeps, AcceptService};
use crate::agent_api::AgentApiState;
use crate::agent_api::daemon_handles::{PeerMail, PeerRooms};
use crate::agent_api::phase_tap::PhaseTap;
use crate::agent_api::state::{AgentApiEndpoint, AgentApiStateArgs};
use crate::client_router::ClientRouter;
use crate::db::Database;
use crate::design::PreviewState;
use crate::design::entries::PreviewEndpoint;
use crate::event_seq::SeqEventSink;
use crate::event_sink::SharedEventSink;
use crate::harness_actions_hermes::HermesActionsManager;
use crate::harness_config::HarnessConfig;
use crate::harness_events_claude::ClaudeEventsManager;
use crate::harness_events_opencode::OpencodeEventsManager;
use crate::harness_phase::{
    HarnessFacts, PhaseService, SupervisorFacts, TranscriptProbe, TranscriptSampler, now_ms,
};
use crate::harness_runner::{HarnessRunner, RunnerDeps};
use crate::harness_work_hermes::{HermesWorkAttacher, HermesWorkManager};
use crate::lifecycle::Lifecycle;
use crate::opencode_sidecar::OpencodeSidecarManager;
use crate::paths::Paths;
use crate::peer_link::{PeerLinks, PeerRoute, Timings};
use crate::peer_mail::MailRouter;
use crate::peer_rooms::refresh::Refresher;
use crate::prompt_delivery::daemon_env::unread_for;
use crate::prompt_delivery::supervisor_facts::mail_state_for;
use crate::prompt_delivery::{DaemonEnv, DeliveryHandle, DeliveryService, RunnerPty};
use crate::pty::PtyManager;
use crate::resume::claude_transcript_anywhere;
use crate::room_store::RoomStore;
use crate::rooms_load::RoomsLoader;
use crate::spawn_env::state::SpawnEnvState;
use crate::structured::dialog_phase::DialogPhase;
use crate::structured::permission_seams::{DiskSubagents, WeakRunner};
use crate::structured::permissions::{PermissionsDeps, StructuredPermissions};
use crate::structured::questions::{QuestionsDeps, StructuredQuestions};
use crate::transport::InProcessTransport;
use crate::usage_rebuild::UsageRebuild;
use crate::watcher::WatcherManager;

/// Whether to start the login-shell probe. It runs a real shell on
/// macOS/Linux, so a test must pass [`Probe::Skip`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Probe {
    Start,
    /// Only tests (and a daemon, later) skip it.
    #[cfg_attr(not(test), allow(dead_code))]
    Skip,
}

/// A listener's serve loop, ready to be spawned by the embedder.
pub type ServerFuture = Pin<Box<dyn Future<Output = ()> + Send>>;

/// Everything that depends only on `Paths` and an event sink.
pub struct SharedState {
    pub harness_config: HarnessConfig,
    pub db: Arc<Database>,
    pub pty: PtyManager,
    pub sidecars: OpencodeSidecarManager,
    pub watcher: WatcherManager,
    pub claude: ClaudeEventsManager,
    pub opencode: OpencodeEventsManager,
    pub hermes_actions: HermesActionsManager,
    pub hermes_work: HermesWorkManager,
    pub events: SharedEventSink,
}

/// Step one: creates the data dir, loads the spawn settings and (unless
/// skipped) starts the login-shell probe. Split from [`SharedState::build`]
/// so the client can run its updater-proxy init between the two, as it
/// always has.
///
/// # Errors
/// The data dir cannot be created.
pub fn spawn_env(paths: &Paths, probe: Probe) -> Result<SpawnEnvState, Box<dyn std::error::Error>> {
    // Create the directory eagerly so first-launch users don't see a
    // misleading "DB open failed" before they've created anything.
    let data_dir = paths.data_dir.clone();
    std::fs::create_dir_all(&data_dir)?;

    // Environment settings must be readable before the first
    // spawn, and the probe needs the configured shell, so both
    // happen here rather than being pushed in from the frontend.
    let (spawn_settings, spawn_degraded) = crate::spawn_settings::load(&data_dir);
    if let Some(ref problem) = spawn_degraded {
        tracing::warn!(problem, "spawn settings degraded");
    }

    // Ask the user's login shell for its PATH now, on a helper
    // thread, so the answer is already waiting when the first
    // harness spawns. This used to happen lazily inside the
    // first `pty_spawn` — a sync command, therefore the main
    // thread — with no timeout, so an rc file that blocked took
    // the whole app's event loop with it (#177).
    if probe == Probe::Start {
        crate::pty::prewarm_probe(data_dir.clone(), spawn_settings.clone());
    }

    Ok(SpawnEnvState {
        data_dir,
        settings: parking_lot::RwLock::new(spawn_settings),
        degraded: parking_lot::RwLock::new(spawn_degraded),
    })
}

impl SharedState {
    /// Step two: the harness config, the database and the managers.
    ///
    /// # Errors
    /// The database cannot be opened.
    pub fn build(
        paths: &Paths,
        events: SharedEventSink,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let harness_config = HarnessConfig::from_paths(paths);

        let db_path = paths.db_path();
        let db = Database::open(&db_path).map_err(|e| {
            Box::<dyn std::error::Error>::from(format!("opening {}: {e}", db_path.display()))
        })?;
        let db = Arc::new(db);

        // #213: a review token lives no longer than the process
        // that handed it out. Every PTY died with the last Skein,
        // so nothing legitimate still holds one — and a token that
        // ended up in a transcript or a log stops working here.
        match db.revoke_agent_tokens(None, crate::review::now_ms()) {
            Ok(n) if n > 0 => tracing::info!(count = n, "agent api: revoked stale room tokens"),
            Ok(_) => {}
            Err(e) => tracing::error!(error = %e, "agent api: revoking stale tokens failed"),
        }
        // `new` sweeps orphaned sidecars of a crashed Skein before returning,
        // so no new record can be written ahead of it.
        let sidecars = OpencodeSidecarManager::new(Some(paths.data_dir.clone()));
        Ok(Self {
            harness_config,
            pty: PtyManager::new(),
            sidecars,
            watcher: WatcherManager::new(),
            claude: ClaudeEventsManager::new(Arc::clone(&db), events.clone()),
            opencode: OpencodeEventsManager::new(Arc::clone(&db), events.clone()),
            hermes_actions: HermesActionsManager::new(Arc::clone(&db), events.clone()),
            hermes_work: HermesWorkManager::default(),
            db,
            events,
        })
    }
}

/// The built daemon: the shared state, the two servers' state and endpoints,
/// and their serve loops. The embedder manages each piece and spawns the
/// futures; the database is best managed last.
pub struct Daemon {
    pub harness_config: HarnessConfig,
    /// The settings state the embedder passed to `build` (the same `Arc`).
    pub spawn_env: Arc<SpawnEnvState>,
    pub db: Arc<Database>,
    /// The authoritative in-memory rooms (#729), filled by `rooms::load_rooms`.
    pub rooms: Arc<RoomStore>,
    /// The rooms load (#731, #785); load through it.
    pub rooms_loader: Arc<RoomsLoader>,
    /// The one-off `api_usage` rebuild (#343); only skeind starts it.
    pub usage_rebuild: Arc<UsageRebuild>,
    /// Starts and stops harnesses from their records (#731).
    pub harness_runner: Arc<HarnessRunner>,
    /// The open permission dialogs of structured harnesses (#937); the same
    /// `Arc` the runner reports them to.
    pub structured: Arc<StructuredPermissions>,
    /// The open questions of structured harnesses (#1169).
    pub questions: Arc<StructuredQuestions>,
    /// The update stream of structured harnesses (#938); the same `Arc` the
    /// runner and the permissions publish to.
    pub structured_stream: Arc<crate::structured::stream::StructuredStream>,
    /// Prompt delivery (#733): mail reaches a waiting harness from the
    /// daemon's own worker thread, with no client attached. The client's
    /// calls (manual send, deliver now, draft reports) go through this.
    pub delivery: DeliveryHandle,
    /// The harness phase machine, the phase authority (#732). The
    /// same `Arc` the runner and the hook routes feed; manage it so commands
    /// can reach it.
    pub phase: Arc<PhaseService>,
    /// The plan-usage model (#900): the same `Arc` the agent API's status
    /// line route reports into.
    pub plan_usage: Arc<crate::plan_usage::PlanUsageState>,
    pub pty: PtyManager,
    pub sidecars: OpencodeSidecarManager,
    pub watcher: WatcherManager,
    pub claude: ClaudeEventsManager,
    pub opencode: OpencodeEventsManager,
    pub hermes_actions: HermesActionsManager,
    /// The seq-stamping wrapper around the transport's sink (#757); the
    /// same object as `event_seq`.
    pub events: SharedEventSink,
    /// The stamping sink itself: seq, instance id and replay (#757).
    pub event_seq: Arc<SeqEventSink>,
    /// `None` when the agent API listener failed to bind.
    pub agent_api: Option<Arc<AgentApiState>>,
    /// Where the agent API's client requests go; the socket server adds its
    /// connections as peers (#797).
    pub clients: Arc<ClientRouter>,
    pub agent_endpoint: AgentApiEndpoint,
    pub preview: Arc<PreviewState>,
    pub preview_endpoint: PreviewEndpoint,
    /// The agent API's serve loop; `None` when the bind failed.
    pub agent_api_server: Option<ServerFuture>,
    /// The design preview's serve loop; `None` when the bind failed.
    pub preview_server: Option<ServerFuture>,
    /// The stop signal and stopping state (#798); shared with the dispatcher.
    pub lifecycle: Arc<Lifecycle>,
    /// The persistent daemon id and host name (#976).
    pub identity: crate::daemon_id::DaemonIdentity,
    /// The optional workspace root (#981); none until `with_workspaces`.
    pub workspaces: crate::workspaces::Workspaces,
    /// The paired devices and the open pairing (#977).
    pub devices: crate::devices::Devices,
    /// The links this daemon dials (#1109). Nothing dials until the embedder
    /// calls `PeerLinks::start`; `shutdown` ends them.
    pub peer_links: Arc<PeerLinks>,
    /// Queues and delivers mail for linked daemons (#1111); `shutdown`
    /// stops it.
    pub mail_router: Arc<MailRouter>,
    /// Keeps the room lists of linked daemons (#1113).
    pub(crate) peer_refresher: Arc<Refresher>,
    /// Where the daemon keeps its files; the TLS identity is under it.
    pub data_dir: std::path::PathBuf,
    /// The network listener and the accept setting (#1208). Nothing listens
    /// until the embedder calls `AcceptService::start`, and it, not
    /// [`shutdown`](Self::shutdown), ends it.
    pub accept: Arc<AcceptService>,
}

impl Daemon {
    /// Sets the workspace root (#981). Call before `Dispatcher::from_daemon`.
    #[must_use]
    pub fn with_workspaces(mut self, workspaces: crate::workspaces::Workspaces) -> Self {
        self.accept.use_workspaces(workspaces.clone());
        self.workspaces = workspaces;
        self
    }

    /// Start with no client (#759): load the stored rooms
    /// (what a client's `db_load_rooms` does), after which the runner's worker
    /// starts every PTY harness of every open room. Blocking (sqlite): run it
    /// off the executor, inside the tokio runtime. Safe to
    /// call more than once and beside a client's load; see
    /// [`RoomsLoader::start_rooms`].
    ///
    /// # Errors
    /// The load failed; a client's own load retries.
    pub fn start_rooms(&self) -> Result<(), String> {
        self.rooms_loader.start_rooms(&self.db, &self.rooms)
    }

    /// [`start_rooms`](Self::start_rooms) as an owned closure, for an embedder
    /// that moves the daemon's pieces out before it starts.
    pub fn rooms_starter(&self) -> impl FnOnce() -> Result<(), String> + Send + 'static {
        let (boot, db, rooms) = (
            Arc::clone(&self.rooms_loader),
            Arc::clone(&self.db),
            Arc::clone(&self.rooms),
        );
        move || boot.start_rooms(&db, &rooms)
    }
}

/// Start the phase service's two threads (#732, #761): the deadline driver,
/// which ticks the machine only when it has a deadline, and the supervisor
/// pass every `SUPERVISE_INTERVAL_MS`. The facts closure (the supervisor's)
/// answers
/// `live_attach` from the three adapter registries, which the client's own
/// attach replaces in place (same key), so one answer covers both.
///
/// The Claude transcript samples come from a `TranscriptSampler` (one stat per
/// Claude harness every 15 s, on the supervisor thread, with neither the phase lock
/// nor the room-store lock held). The `mail` facts (#733 part B) come from
/// the delivery worker's published nudge time and refusal
/// (`DeliveryHandle::supervisor_mail`, a shared read) plus the unread count,
/// read fresh from the database only for a harness that is `Waiting` (the
/// only phase `mail_held` fires in); any other harness has `mail: None`.
///
/// The closure holds a `Weak` of the service: the threads must not keep it
/// alive. (The delivery handle it also holds is the same one the service's
/// own listener keeps.)
fn start_phase_driver(
    phase: &Arc<PhaseService>,
    state: &SharedState,
    rooms: &Arc<RoomStore>,
    delivery: &DeliveryHandle,
    runner: &Arc<HarnessRunner>,
) {
    let weak = Arc::downgrade(phase);
    let delivery = delivery.clone();
    let db = Arc::clone(&state.db);
    let (claude, opencode, hermes) = (
        state.claude.clone(),
        state.opencode.clone(),
        state.hermes_actions.clone(),
    );
    let rooms = Arc::clone(rooms);
    phase.set_transcript_probe(transcript_probe(
        state.claude.clone(),
        Arc::clone(&rooms),
        Arc::downgrade(runner),
    ));
    let sampler = TranscriptSampler::system();
    let facts = Arc::new(move || {
        let mut facts = SupervisorFacts::default();
        let Some(phase) = weak.upgrade() else {
            return facts;
        };
        let spawned = phase.spawned_at_snapshot();
        let phases = phase.phase_snapshot();
        let ids: HashSet<String> = spawned.keys().cloned().collect();
        sampler.prune(&ids);
        let claude_ids: HashSet<String> = ids
            .iter()
            .filter(|id| claude.is_attached(id))
            .cloned()
            .collect();
        let sources = if claude_ids.is_empty() {
            HashMap::new()
        } else {
            rooms.session_sources(&claude_ids)
        };
        let now = now_ms();
        for id in ids {
            let spawned_at = spawned.get(&id).copied().unwrap_or_default();
            let is_claude = claude_ids.contains(&id);
            let live = is_claude || opencode.is_attached(&id) || hermes.is_attached(&id);
            let source = sources
                .get(&id)
                .filter(|_| is_claude)
                .map(|(sid, cwd)| (sid.as_str(), cwd.as_str()));
            let transcript = sampler.sample(&id, spawned_at, source, now);
            let mail = phases.get(&id).and_then(|p| {
                mail_state_for(
                    &id,
                    *p,
                    || delivery.supervisor_mail(&id),
                    || unread_for(&rooms, &db, &id).map(|m| m.count),
                )
            });
            facts.harnesses.insert(
                id,
                HarnessFacts {
                    live_attach: Some(live),
                    transcript,
                    mail,
                },
            );
        }
        facts
    });
    // The handles are dropped: the threads end on their own when the service does.
    drop(phase.start_deadline_driver());
    drop(phase.start_supervisor(facts));
}

/// #1080: does this harness's Claude session have a transcript anywhere?
/// `None` when it is not an attached Claude harness with a session id and cwd,
/// or its process may write transcripts somewhere else (a `CLAUDE_CONFIG_DIR`
/// or another home in its spawn environment).
fn transcript_probe(
    claude: ClaudeEventsManager,
    rooms: Arc<RoomStore>,
    runner: Weak<HarnessRunner>,
) -> TranscriptProbe {
    Arc::new(move |id| {
        if !claude.is_attached(id) || runner.upgrade()?.uses_daemon_claude_store(id) != Some(true) {
            return None;
        }
        let sources = rooms.session_sources(&HashSet::from([id.to_owned()]));
        let (session_id, _cwd) = sources.get(id)?;
        claude_transcript_anywhere(session_id)
    })
}

/// Start prompt delivery (#733) and bind its three inputs: the phase
/// service's listener, the runner's PTY output tap and the agent API's
/// mailbox hook. The worker holds the real [`DaemonEnv`]; nothing here runs
/// on the worker's thread except the env's own reads.
///
/// The hooks keep the worker alive for the life of the process: the phase
/// service and the runner own a handle, and the env owns the service and
/// the runner. That cycle is intended (the daemon lives as long as the
/// process); a test that wants the worker to stop drops its own handles.
fn start_delivery(
    rooms: &Arc<RoomStore>,
    phase: &Arc<PhaseService>,
    state: &SharedState,
    runner: &Arc<HarnessRunner>,
    agent_api: Option<&AgentApiState>,
    spawn_env: Arc<SpawnEnvState>,
    structured: Arc<dyn crate::prompt_delivery::StructuredPort>,
) -> DeliveryHandle {
    let shared = Arc::new(crate::prompt_delivery::Shared::default());
    let env = DaemonEnv {
        store: Arc::clone(rooms),
        phase: Arc::clone(phase),
        db: Arc::clone(&state.db),
        events: state.events.clone(),
        pty: Arc::new(RunnerPty {
            runner: Arc::clone(runner),
            pty: state.pty.clone(),
        }),
        structured,
        shared: Arc::clone(&shared),
        spawn_env,
    };
    let handle = DeliveryService::start(Box::new(env), shared, phase.clock());
    phase.set_listener(handle.phase_listener());
    let tap = handle.clone();
    let clock = phase.clock();
    runner.set_output_tap(Arc::new(move |id, _chunk| {
        tap.note_output(id, clock());
    }));
    if let Some(api) = agent_api {
        let mail = handle.clone();
        api.set_mail_hook(Arc::new(move |_room_id, harness_id| {
            mail.notify(crate::prompt_delivery::DeliveryEvent::MailChanged {
                harness_id: harness_id.to_owned(),
            });
        }));
    }
    handle
}

/// Binds 127.0.0.1 on an ephemeral port, non-blocking, with the std
/// listener so a failure is known synchronously.
fn bind_local() -> std::io::Result<(std::net::TcpListener, u16)> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    listener.set_nonblocking(true)?;
    Ok((listener, port))
}

impl Daemon {
    /// Step two, in order: the shared state (harness config, database,
    /// stale-token revocation, managers), then the agent API listener and
    /// state, then the design preview listener and state.
    ///
    /// `runtime` is the Tokio runtime the daemon's own worker threads enter
    /// (#846): the caller of `build` is not on one (Tauri's setup thread).
    ///
    /// # Errors
    /// The database cannot be opened. A failed bind is not an error: it is
    /// recorded in the endpoint and logged.
    pub fn build(
        paths: &Paths,
        spawn_env: Arc<SpawnEnvState>,
        identifier: String,
        link_scheme: Option<String>,
        transport: InProcessTransport,
        runtime: tokio::runtime::Handle,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let InProcessTransport {
            events: raw_events,
            client,
            capture,
        } = transport;
        let clients = Arc::new(ClientRouter::new(client, capture));
        let identity = crate::daemon_id::DaemonIdentity::load(&paths.data_dir)?;
        // #757: every broadcast event is stamped by this one sink; nothing
        // below holds the raw transport sink.
        let event_seq = SeqEventSink::new(raw_events);
        let events: SharedEventSink = event_seq.clone();
        let state = SharedState::build(paths, events.clone())?;
        let boot_env = Arc::clone(&spawn_env);
        let delivery_env = Arc::clone(&spawn_env);
        let daemon_env = Arc::clone(&spawn_env);
        let rooms = RoomStore::new(Arc::clone(&state.db), state.events.clone());
        // #732: the phase machine, fed by the runner and the hooks.
        let phase = PhaseService::new(Arc::clone(&state.db), state.events.clone());
        // #900: the plan-usage model, fed by the status line hook route and
        // read by the dispatcher.
        let plan_usage = Arc::new(crate::plan_usage::PlanUsageState::default());
        // #732: the daemon polls a Hermes harness's delegated work itself.
        let hermes_work = Arc::new(HermesWorkAttacher::new(
            state.hermes_work.clone(),
            Arc::clone(&spawn_env),
            Arc::clone(&phase),
        ));

        // Bound with the std listener so a failure is known *here*,
        // synchronously, and can be recorded: an async bind inside the
        // spawned task would fail into a log line nobody reads and leave
        // the settings pane claiming a port that never existed.
        //
        // 127.0.0.1 only, and an ephemeral port: the URL reaches the
        // harnesses through SKEIN_REVIEW_URL at spawn time, so nothing has
        // to agree on a number in advance.
        let (agent_api, agent_api_server, agent_endpoint) = match bind_local() {
            Ok((listener, port)) => {
                let api = Arc::new(AgentApiState::new(AgentApiStateArgs {
                    db: Arc::clone(&state.db),
                    identifier,
                    link_scheme,
                    daemon_id: identity.daemon_id.clone(),
                    events,
                    spawn_env,
                    clients: Arc::clone(&clients),
                    plan_usage: Arc::clone(&plan_usage),
                    phase_tap: PhaseTap {
                        service: Arc::clone(&phase),
                        rooms: Arc::clone(&rooms),
                        hermes_work: Some(Arc::clone(&hermes_work)),
                    },
                }));
                let serving = Arc::clone(&api);
                let server: ServerFuture = Box::pin(async move {
                    match tokio::net::TcpListener::from_std(listener) {
                        Ok(listener) => crate::agent_api::http::serve(listener, serving).await,
                        Err(e) => {
                            tracing::error!(error = %e, "agent api: adopting listener failed");
                        }
                    }
                });
                tracing::info!(port, "agent api listening on 127.0.0.1");
                (Some(api), Some(server), AgentApiEndpoint::bound(port))
            }
            Err(e) => {
                // Not fatal: Skein is perfectly usable without the agent
                // API. But it must be *visible* (#176).
                tracing::error!(error = %e, "agent api: bind failed; agents cannot reach the review");
                (None, None, AgentApiEndpoint::failed(e.to_string()))
            }
        };

        // The design preview (#433): a separate listener from the agent
        // API, and not fatal when the bind fails.
        let preview = Arc::new(PreviewState::new(Arc::clone(&state.db)));
        let (preview_server, preview_endpoint) = match bind_local() {
            Ok((listener, port)) => {
                let serving = Arc::clone(&preview);
                let server: ServerFuture = Box::pin(async move {
                    match tokio::net::TcpListener::from_std(listener) {
                        Ok(listener) => crate::design::serve(listener, serving).await,
                        Err(e) => {
                            tracing::error!(error = %e, "design preview: adopting listener failed");
                        }
                    }
                });
                tracing::info!(port, "design preview listening on 127.0.0.1");
                (Some(server), PreviewEndpoint::bound(port))
            }
            Err(e) => {
                tracing::error!(error = %e, "design preview: bind failed");
                (None, PreviewEndpoint::failed(e.to_string()))
            }
        };

        // #731: the runner drives the same managers the app manages (clones
        // share their registries) and hears of every applied room batch.
        let harness_runner = Arc::new(HarnessRunner::new(RunnerDeps {
            store: Arc::clone(&rooms),
            db: Arc::clone(&state.db),
            pty: state.pty.clone(),
            sidecars: state.sidecars.clone(),
            claude: state.claude.clone(),
            opencode: state.opencode.clone(),
            hermes_actions: state.hermes_actions.clone(),
            hermes_work,
            spawn_env: boot_env,
            endpoint: agent_endpoint.clone(),
            harness_config: state.harness_config.clone(),
            phase: Arc::clone(&phase),
            events: state.events.clone(),
            session_probe: None,
            port_picker: None,
            structured_launcher: None,
        }));
        harness_runner.observe_store(runtime.clone());
        // #937: a structured session's permission dialogs feed the phase
        // machine, and clients answer them through the dispatcher.
        let structured_stream = Arc::new(crate::structured::stream::StructuredStream::new());
        harness_runner.set_structured_stream(Arc::clone(&structured_stream));
        let dialog_phase = DialogPhase::new(Arc::clone(&phase));
        let structured = Arc::new(StructuredPermissions::new(PermissionsDeps {
            phase: Arc::clone(&dialog_phase),
            backend: Arc::new(WeakRunner(Arc::downgrade(&harness_runner))),
            subagents: DiskSubagents::new(None),
            events: state.events.clone(),
            clock: phase.clock(),
            stream: Arc::clone(&structured_stream),
        }));
        harness_runner.set_structured_permission_sink(structured.clone());
        let questions = Arc::new(StructuredQuestions::new(QuestionsDeps {
            phase: dialog_phase,
            backend: Arc::new(WeakRunner(Arc::downgrade(&harness_runner))),
            events: state.events.clone(),
            clock: phase.clock(),
            stream: Arc::clone(&structured_stream),
        }));
        harness_runner.set_structured_question_sink(questions.clone());
        let delivery = start_delivery(
            &rooms,
            &phase,
            &state,
            &harness_runner,
            agent_api.as_deref(),
            delivery_env,
            Arc::clone(&harness_runner) as Arc<dyn crate::prompt_delivery::StructuredPort>,
        );
        // After the delivery worker: the supervisor's mail facts read it.
        start_phase_driver(&phase, &state, &rooms, &delivery, &harness_runner);
        // #977: paired devices and peer credentials.
        let devices = crate::devices::Devices::new(Arc::clone(&state.db));
        devices.set_event_sink(Arc::clone(&state.events));
        let peer_links = Arc::new(PeerLinks::new(
            &paths.data_dir,
            &identity.daemon_id,
            Arc::clone(&state.events),
            runtime.clone(),
            Timings::default(),
        ));
        // #1111: after the delivery worker, whose mailbox hook incoming mail
        // fires, and before the handles, which carry the mail pieces.
        let (peer_directory, mail_router, peer_refresher) = crate::peer_mail::wire(
            Arc::clone(&state.db),
            &peer_links,
            &clients,
            &devices,
            runtime,
            agent_api.as_ref(),
        );
        // #734: a room's agent token ends with the room being open.
        crate::agent_api::token_lifecycle::revoke_tokens_of_closed_rooms(&rooms, &state.db);
        if let Some(api) = &agent_api {
            let handles = crate::agent_api::daemon_handles::DaemonHandles {
                rooms: Arc::clone(&rooms),
                runner: Some(Arc::clone(&harness_runner)),
                harness_config: Some(state.harness_config.clone()),
                verb_lock: tokio::sync::Mutex::new(()),
                peer_mail: Some(PeerMail {
                    router: Arc::clone(&mail_router),
                    directory: peer_directory.clone(),
                }),
                peer_rooms: Some(PeerRooms {
                    route: PeerRoute::new(Arc::clone(&peer_links), Arc::clone(&clients)),
                    directory: peer_directory,
                    own_daemon_id: identity.daemon_id.clone(),
                    deadline: crate::agent_api::verbs::PEER_DEADLINE,
                    refresher: Arc::downgrade(&peer_refresher),
                }),
            };
            if api.set_daemon_handles(handles).is_err() {
                tracing::error!("agent api: daemon handles were already set");
            }
        }
        // #759: a finished load has the worker start the open rooms.
        let rooms_loader = Arc::new(RoomsLoader::new({
            let weak = Arc::downgrade(&harness_runner);
            Arc::new(move || {
                if let Some(runner) = weak.upgrade() {
                    runner.request_reconcile();
                }
            })
        }));
        let usage_rebuild = UsageRebuild::new(Arc::clone(&state.db), Arc::clone(&rooms));
        let workspaces = crate::workspaces::Workspaces::none();
        let accept = Arc::new(AcceptService::new(AcceptDeps {
            data_dir: paths.data_dir.clone(),
            workspaces: workspaces.clone(),
            devices: devices.clone(),
            events: Arc::clone(&event_seq),
            clients: Arc::clone(&clients),
            refusal: {
                let data_dir = paths.data_dir.clone();
                Arc::new(move || crate::accept::platform::listen_refusal(&data_dir))
            },
            retry_every: crate::accept::service::RETRY_EVERY,
        }));
        Ok(Self {
            peer_links,
            mail_router,
            peer_refresher,
            usage_rebuild: Arc::new(usage_rebuild),
            phase,
            plan_usage,
            harness_config: state.harness_config,
            spawn_env: daemon_env,
            rooms,
            harness_runner,
            structured,
            questions,
            structured_stream,
            delivery,
            rooms_loader,
            db: state.db,
            pty: state.pty,
            sidecars: state.sidecars,
            watcher: state.watcher,
            claude: state.claude,
            opencode: state.opencode,
            hermes_actions: state.hermes_actions,
            events: state.events,
            event_seq,
            agent_api,
            clients,
            agent_endpoint,
            preview,
            preview_endpoint,
            agent_api_server,
            preview_server,
            lifecycle: Arc::new(Lifecycle::new()),
            identity,
            workspaces,
            devices,
            data_dir: paths.data_dir.clone(),
            accept,
        })
    }
}

/// Test-only: a process-wide runtime to hand `Daemon::build`, as the app
/// hands Tauri's. The test thread itself is on none (#846).
#[cfg(test)]
pub(crate) fn test_runtime() -> tokio::runtime::Handle {
    static RT: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("test runtime")
    })
    .handle()
    .clone()
}

#[cfg(test)]
mod tests;
