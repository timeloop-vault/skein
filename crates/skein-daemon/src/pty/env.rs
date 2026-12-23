//! The environment a harness PTY is spawned with: `PATH` merging,
//! host-terminal identity stripping and the reserved keys.

use std::ffi::{OsStr, OsString};
use std::path::Path;

use portable_pty::CommandBuilder;

use crate::agent_endpoint::HarnessIdentity;
use crate::harness_config::Injection;
use crate::spawn_env;
use crate::spawn_env::login_env::{login_env_overlay, merge_no_proxy};
use crate::spawn_settings::{EnvProfile, SpawnSettings};

use super::probe::ProbeOutcome;
#[cfg(not(target_os = "windows"))]
use super::probe::probe_shell;

/// #900: hand the status line wrapper the user's own status line command,
/// or remove the variable so an outer Skein's value (or one the user
/// exported) cannot leak into a harness that has none. Called after
/// `apply_env` and the Windows rebuild, so neither drops it.
pub(super) fn apply_statusline_env(builder: &mut CommandBuilder, user_command: Option<&str>) {
    let key = crate::harness_config::statusline::USER_STATUSLINE_VAR;
    match user_command {
        Some(command) => builder.env(key, command),
        None => builder.env_remove(key),
    }
}

/// #1080: does a Claude child spawned with `builder` keep its transcripts
/// where the daemon looks for them (its own `~/.claude`)? Ask after every env
/// layer is applied.
pub(super) fn uses_daemon_claude_store(builder: &CommandBuilder) -> bool {
    let home_key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    is_daemon_claude_store(
        builder.get_env("CLAUDE_CONFIG_DIR"),
        builder.get_env(home_key),
        std::env::var_os(home_key).as_deref(),
    )
}

/// The decision behind [`uses_daemon_claude_store`].
pub(super) fn is_daemon_claude_store(
    config_dir: Option<&OsStr>,
    spawn_home: Option<&OsStr>,
    daemon_home: Option<&OsStr>,
) -> bool {
    config_dir.is_none() && spawn_home == daemon_home
}

/// What `apply_env` did, for logging and for the Settings preview.
pub struct AppliedEnv {
    pub path: OsString,
    pub stripped: Vec<String>,
    pub probe: ProbeOutcome,
    pub shell: String,
    /// The expanded additions that actually made it in, in order.
    pub added: Vec<String>,
    /// The additions that didn't, and why.
    pub dropped: Vec<(String, spawn_env::DropReason)>,
    /// Extra-env keys Skein refused because it owns them itself.
    pub ignored_env_keys: Vec<String>,
    /// Name of the env profile (#615) that was applied, if any.
    pub env_profile: Option<String>,
    /// Keys the profile set that took effect (names only, never values).
    pub profile_set_keys: Vec<String>,
    /// Keys the profile unset that took effect (names only).
    pub profile_unset_keys: Vec<String>,
    /// Names (never values) of the login-shell variables that reached the
    /// child: overlaid, not stripped afterwards, not Skein-reserved.
    pub login_env_keys: Vec<String>,
    /// Whether `CLAUDE_CODE_DISABLE_MOUSE_CLICKS` is truthy in the final
    /// environment (inherited, login shell or the user's extra env). The
    /// frontend's link-click deferral (#269) must not stand aside when
    /// Claude ignores clicks (#401), and only the builder knows.
    pub mouse_clicks_disabled: bool,
}

/// The variable Claude Code reads to ignore mouse clicks (#401).
const DISABLE_MOUSE_CLICKS_VAR: &str = "CLAUDE_CODE_DISABLE_MOUSE_CLICKS";

/// Claude Code's own truthiness rule: trimmed, lowercased, one of
/// `1`/`true`/`yes`/`on`. Unset or anything else is false.
pub(super) fn env_truthy(value: Option<&OsStr>) -> bool {
    value.is_some_and(|v| {
        matches!(
            v.to_string_lossy().trim().to_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

/// Environment variables the user cannot set through "extra environment
/// variables", because Skein writes them after that layer and would
/// silently win.
///
/// `PATH` is the one that matters: allowing it would mean the resolved
/// PATH the preview shows, the program-resolution check, and the spawn
/// log all describe a value the child never receives. The other three
/// are ours by design — `TERM`/`COLORTERM` describe how xterm.js
/// renders, and `SHELL` has to agree with the shell we actually probed.
pub const RESERVED_ENV_KEYS: &[&str] = &[
    "PATH",
    "TERM",
    "COLORTERM",
    "SHELL",
    // #213: the room's review endpoint and its bearer token. Letting a
    // user pin these by hand would point one harness at another room's
    // review — the one thing the token model exists to prevent.
    "SKEIN_REVIEW_URL",
    "SKEIN_REVIEW_TOKEN",
    "SKEIN_ROOM_ID",
    "SKEIN_HARNESS_ID",
    // #900: the user's own status line, set or removed by every spawn.
    "SKEIN_USER_STATUSLINE",
    // #535: the build this harness runs under; always set by Skein.
    "SKEIN_VERSION",
];

/// The four variables `pty_spawn` sets from a `HarnessIdentity` — and
/// removes when it has none (#243), so a nested Skein never hands its
/// harnesses the outer room's review.
pub(super) const AGENT_IDENTITY_ENV_KEYS: &[&str] = &[
    "SKEIN_REVIEW_URL",
    "SKEIN_REVIEW_TOKEN",
    "SKEIN_ROOM_ID",
    "SKEIN_HARNESS_ID",
];

/// The builder's full environment as owned pairs, for a non-PTY child
/// (the opencode sidecar) that must see exactly what a PTY harness would.
/// Entries that are not valid UTF-8 are skipped.
pub fn env_pairs(builder: &CommandBuilder) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
    builder
        .iter_full_env_as_str()
        .map(|(k, v)| (k.into(), v.into()))
        .collect()
}

/// Apply Skein's environment policy to a `CommandBuilder`.
///
/// Shared verbatim by `spawn` and by the Settings preview, so "what the
/// preview shows is what the child gets" is a property of the code
/// rather than a claim in a doc comment.
pub(super) fn apply_env(
    builder: &mut CommandBuilder,
    settings: &SpawnSettings,
    probe: ProbeOutcome,
    agent: Option<&HarnessIdentity>,
    injection: &Injection,
    env_profile: Option<&str>,
) -> AppliedEnv {
    // `CommandBuilder::new` already seeds the child env from this
    // process's environment — and on Windows it additionally merges the
    // *live* `HKLM` + `HKCU` registry PATH, i.e. the user's current
    // PATH rather than whatever stale block Skein happened to inherit at
    // launch. We used to copy `std::env::vars()` over the top of that,
    // which on Windows overwrote the registry merge with the stale value
    // (portable-pty lowercases env keys there, so our `PATH` collided
    // with its `Path`) — the one platform where nothing else
    // compensated. There is nothing to re-copy: let the base env stand
    // and override only what we own.

    // The login shell's full environment (rc-file exports such as API
    // keys, proxy settings, JAVA_HOME): a GUI-launched Skein inherits
    // only launchd's. Overlaid before the strip below so a TERM_PROGRAM an
    // rc file exports is stripped too, and before PATH/extra env so those
    // keep winning. `PATH` itself is never in the overlay (merged below).
    let profile = settings.resolve_env_profile(env_profile);
    let overlay = login_env_overlay(probe.login_env().unwrap_or_default());
    for (key, value) in &overlay {
        builder.env(key, value);
    }

    // #192: strip host-terminal identity. Skein inherits markers like
    // TERM_PROGRAM / TMUX / VSCODE_* when it is itself launched from a
    // terminal, and the agent CLIs sniff them — adopting the *host*
    // terminal's key and clipboard quirks instead of xterm.js's.
    // `iter_full_env_as_str` borrows the builder, so collect the keys
    // before removing any.
    // #925: the AppImage runtime's launcher variables go always, whatever
    // `strip_host_env` says. Extra env and the profile are applied after
    // this, so an explicit value of the same name still wins.
    let mut stripped: Vec<String> = builder
        .iter_full_env_as_str()
        .map(|(k, _)| k.to_owned())
        .filter(|k| {
            spawn_env::is_appimage_var(k)
                || (settings.strip_host_env && spawn_env::is_host_terminal_var(k))
        })
        .collect();
    stripped.sort_unstable();
    for key in &stripped {
        builder.env_remove(key);
    }
    // Skein overwrites the reserved keys itself, so they are not "from the
    // login shell" as far as the child is concerned; nor are names the
    // user's additions or this spawn's injection override.
    let mut login_env_keys: Vec<String> = overlay
        .iter()
        .map(|(k, _)| k.as_str())
        .filter(|k| !stripped.iter().any(|s| s == k))
        .filter(|k| !RESERVED_ENV_KEYS.iter().any(|r| r.eq_ignore_ascii_case(k)))
        .filter(|k| {
            !settings
                .extra_env
                .iter()
                .any(|v| v.key.trim().eq_ignore_ascii_case(k))
        })
        .filter(|k| !injection.env.iter().any(|(n, _)| n.eq_ignore_ascii_case(k)))
        .filter(|k| {
            !profile.is_some_and(|p| p.vars.iter().any(|v| v.key.trim().eq_ignore_ascii_case(k)))
        })
        .map(str::to_owned)
        .collect();
    login_env_keys.sort_unstable();

    // PATH: the login-shell probe when we have one, otherwise the
    // inherited (on Windows, registry-merged) PATH — and the user's
    // additions on top either way. Applying additions only on the
    // probe's success path, which is what the code did before, meant a
    // probe failure silently took `~/.local/bin` with it, and that is
    // where `claude` itself is installed.
    let probed = probe
        .path()
        .map_or_else(|| base_path(builder), OsString::from);
    let home = crate::spawn_env::state::home_dir();
    let lookup = |k: &str| std::env::var(k).ok();
    let dir_exists = |p: &Path| p.is_dir();
    let merged = spawn_env::merge_path(
        &probed,
        &settings.path_prepend,
        home.as_deref(),
        &lookup,
        &dir_exists,
    );
    builder.env("PATH", &merged.path);

    // The user's own KEY=VALUE additions, last of the inherited layers
    // so they win over anything the base env carried, but before the
    // TERM/COLORTERM force below, which is ours to own.
    //
    // #215 adds to the reserved set *dynamically*: a key this spawn is
    // about to inject (`OPENCODE_CONFIG`) is ours for this spawn only.
    // Reserving it unconditionally would mean that turning the
    // injection off in Settings — the documented way to reclaim the
    // variable for your own config file — still left the user unable to
    // set it.
    let mut ignored_env_keys = Vec::new();
    for var in &settings.extra_env {
        let key = var.key.trim();
        if key.is_empty() {
            continue;
        }
        // `CLAUDE_CODE_PLUGIN_DIRS` is the exception (#318): the user's
        // own list is merged with ours below, never ignored.
        let reserved = RESERVED_ENV_KEYS
            .iter()
            .any(|r| r.eq_ignore_ascii_case(key))
            || injection.env.iter().any(|(k, _)| {
                k.eq_ignore_ascii_case(key) && k != crate::harness_config::CLAUDE_PLUGIN_DIRS_VAR
            });
        if reserved {
            ignored_env_keys.push(key.to_owned());
            continue;
        }
        builder.env(key, &var.value);
    }

    // After every layer that can set a locale, before the profile, so a
    // profile that unsets `LANG` on purpose still gets its way.
    #[cfg(target_os = "macos")]
    apply_default_lang(builder);

    // #615: the resolved env profile, over extra_env.
    let mut profile_set_keys = Vec::new();
    let mut profile_unset_keys = Vec::new();
    let applied_profile = profile.map(|p| {
        let outcome = apply_profile(builder, p, injection);
        ignored_env_keys.extend(outcome.ignored);
        profile_set_keys = outcome.set;
        profile_unset_keys = outcome.unset;
        p.name.trim().to_owned()
    });

    // Unix only: portable-pty otherwise fills SHELL from the passwd
    // database, which can disagree with the shell we actually probed and
    // with the one a shell harness runs. Windows has no meaningful
    // $SHELL, and setting one confuses Git-Bash-aware tools that read it.
    #[cfg(not(target_os = "windows"))]
    let shell = probe_shell(settings);
    #[cfg(target_os = "windows")]
    let shell = settings.valid_shell().unwrap_or_default().to_owned();
    #[cfg(not(target_os = "windows"))]
    builder.env("SHELL", &shell);

    // TERM / COLORTERM are about how *we* render, not about what the
    // user configured, so they are forced last and unconditionally.
    builder.env("TERM", "xterm-256color");
    builder.env("COLORTERM", "truecolor");

    // #535: which Skein build spawned this harness. Not secret and not
    // tied to the agent API, so it is set even with no identity — a hook
    // can read it when the server never bound. Overwrites an inherited
    // value, so a nested Skein reports its own version, not the outer's.
    builder.env("SKEIN_VERSION", crate::build_info::version());

    // #213: how this harness reaches its room's review. After the
    // host-terminal strip and after the user's extra env, because these
    // are Skein's to own — they are also in `RESERVED_ENV_KEYS`, so a
    // user who sets one by hand is told it was ignored rather than
    // having it silently overwritten here.
    //
    // Both harnesses expand `${VAR}` inside their MCP config, so the
    // URL never has to be a number anyone agreed on in advance.
    //
    // #243: and when there is no identity, *remove* them rather than
    // leave the base env alone. Skein (dev) is dogfooded from a harness
    // inside the release Skein, so the base env carries the OUTER
    // room's URL and token; an inner harness that inherited them would
    // read and answer another room's review — the one thing the token
    // model exists to prevent.
    if let Some(agent) = agent {
        builder.env("SKEIN_REVIEW_URL", &agent.url);
        builder.env("SKEIN_REVIEW_TOKEN", &agent.token);
        builder.env("SKEIN_ROOM_ID", &agent.room_id);
        builder.env("SKEIN_HARNESS_ID", &agent.harness_id);
    } else {
        for key in AGENT_IDENTITY_ENV_KEYS {
            builder.env_remove(key);
        }
    }

    // #215: the environment half of the config injection — today only
    // opencode's `OPENCODE_CONFIG`. After the variables above, because
    // the file it points at interpolates them.
    for (key, value) in &injection.env {
        if key == crate::harness_config::CLAUDE_PLUGIN_DIRS_VAR {
            // #318: additive — keep the user's own plugin dirs (from the
            // inherited env or their extra env) and append ours.
            let existing = builder
                .get_env(key)
                .map(|v| v.to_string_lossy().into_owned());
            let merged = crate::harness_config::merge_plugin_dirs(existing.as_deref(), value);
            builder.env(key, merged);
        } else {
            builder.env(key, value);
        }
    }

    apply_no_proxy(builder);

    let mouse_clicks_disabled = env_truthy(builder.get_env(DISABLE_MOUSE_CLICKS_VAR));

    AppliedEnv {
        mouse_clicks_disabled,
        path: merged.path,
        stripped,
        probe,
        shell,
        added: merged.added,
        dropped: merged.dropped,
        ignored_env_keys,
        env_profile: applied_profile,
        profile_set_keys,
        profile_unset_keys,
        login_env_keys,
    }
}

/// What `apply_profile` did, by key name only.
#[derive(Default)]
struct ProfileOutcome {
    ignored: Vec<String>,
    set: Vec<String>,
    unset: Vec<String>,
}

/// Apply a profile's set/unset vars; reports the reserved keys refused and
/// the keys that took effect. Same reserved rule as `extra_env`, including
/// the plugin-dirs exception.
fn apply_profile(
    builder: &mut CommandBuilder,
    profile: &EnvProfile,
    injection: &Injection,
) -> ProfileOutcome {
    let mut out = ProfileOutcome::default();
    for var in &profile.vars {
        let key = var.key.trim();
        if key.is_empty() {
            continue;
        }
        let reserved = RESERVED_ENV_KEYS
            .iter()
            .any(|r| r.eq_ignore_ascii_case(key))
            || injection.env.iter().any(|(k, _)| {
                k.eq_ignore_ascii_case(key) && k != crate::harness_config::CLAUDE_PLUGIN_DIRS_VAR
            });
        if reserved {
            if !out.ignored.iter().any(|k| same_env_key(k, key)) {
                out.ignored.push(key.to_owned());
            }
        } else {
            // The builder is last-write-wins, so the report is too: the last
            // occurrence of a key decides which list it is in.
            out.set.retain(|k| !same_env_key(k, key));
            out.unset.retain(|k| !same_env_key(k, key));
            if var.unset {
                builder.env_remove(key);
                out.unset.push(key.to_owned());
            } else {
                builder.env(key, &var.value);
                out.set.push(key.to_owned());
            }
        }
    }
    out
}

/// Whether two names are one entry in the child's environment: keys are
/// case-sensitive on Unix, and portable-pty lowercases them on Windows.
fn same_env_key(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

/// Give the child a UTF-8 locale when it inherited none.
///
/// A Dock-launched Skein inherits launchd's environment, which has no
/// `LANG`, and rc files rarely set one, so harnesses ran in the `C`
/// locale. That garbles text: macOS `pbcopy` decodes stdin as Mac Roman
/// outside a UTF-8 locale, so copying "Malmö" out of Claude Code gave
/// "Malm√∂".
///
/// Only when `LC_ALL`, `LC_CTYPE` and `LANG` are all unset or empty, so a
/// locale chosen anywhere (inherited, login shell, extra env) is never
/// overridden. `LANG`, not `LC_CTYPE=UTF-8`: ssh forwards `LANG`/`LC_*`
/// by default, and bare `UTF-8` is not a locale on Linux, where every
/// remote shell would warn about it.
///
/// macOS only. A Linux desktop session sets `LANG`, and minimal installs
/// often lack `en_US.UTF-8`, so a default there would cause `setlocale`
/// warnings; Git Bash on Windows derives `LANG` from the Windows locale.
///
/// The `remote` kind (ssh) gets it too, on purpose: `apply_env` does not
/// know the kind, and a remote tmux without a UTF-8 locale garbles the
/// same way. A remote lacking the locale warns; an env profile can set
/// or unset `LANG`.
#[cfg(target_os = "macos")]
fn apply_default_lang(builder: &mut CommandBuilder) {
    let has_locale = ["LC_ALL", "LC_CTYPE", "LANG"]
        .iter()
        .any(|k| builder.get_env(k).is_some_and(|v| !v.is_empty()));
    if !has_locale {
        builder.env("LANG", "en_US.UTF-8");
    }
}

/// Make sure loopback is never proxied, whatever the user's proxy setup.
///
/// A harness talks to Skein's agent API on `127.0.0.1:<port>`, and an
/// rc-exported `HTTP_PROXY` would send that through the proxy. The user's
/// own `NO_PROXY` entries are merged, never refused, which is why neither
/// name is in `RESERVED_ENV_KEYS`. Last of all, so it sees the final
/// user/rc values. Applied on every platform: a proxied Windows machine
/// has the same loopback problem.
fn apply_no_proxy(builder: &mut CommandBuilder) {
    let get = |b: &CommandBuilder, k: &str| b.get_env(k).map(|v| v.to_string_lossy().into_owned());
    let merged = merge_no_proxy(
        get(builder, "NO_PROXY").as_deref(),
        get(builder, "no_proxy").as_deref(),
    );
    builder.env("NO_PROXY", &merged);
    // Unix env keys are case-sensitive and tools disagree on which they
    // read (curl wants lowercase). On Windows portable-pty lowercases keys,
    // so the two names are one entry and setting both would be redundant.
    if !cfg!(windows) {
        builder.env("no_proxy", &merged);
    }
}

/// The `PATH` to build on, before the probe and the user's additions.
///
/// On Unix this is simply the inherited `PATH`, which is what
/// `CommandBuilder::new` seeded from `vars_os()`.
///
/// Windows needs a union. `portable-pty` *replaces* the inherited
/// `PATH` with a live `HKLM` + `HKCU` registry read — a real win,
/// because the registry is the user's current `PATH` while the inherited
/// block can be an arbitrarily stale snapshot of Explorer's. But it is a
/// replacement, not a merge, so taking it alone loses everything a
/// launching shell added *in-process*: a Developer Command Prompt's MSVC
/// toolchain, an activated venv or conda env, `npm run`'s
/// `node_modules\.bin`. Those used to survive via the env-forward loop.
/// Registry first (it is the more current answer), inherited appended;
/// `merge_path` dedupes.
fn base_path(builder: &CommandBuilder) -> OsString {
    let from_builder = builder.get_env("PATH").map(OsString::from);
    // `cfg!` rather than `#[cfg]` so both arms type-check on every
    // platform: the Windows arm is the one that cannot be compiled on
    // the machine this is usually developed on.
    if cfg!(windows) {
        spawn_env::concat_paths(from_builder, std::env::var_os("PATH"))
    } else {
        from_builder.unwrap_or_default()
    }
}
