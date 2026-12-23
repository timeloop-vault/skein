//! Tests for the phase machine and its driver. Each file is named for the
//! concern it covers. `background_tasks.rs` and `subagents.rs` are declared
//! from their owning module (`#[path]`) because they need its private items.
mod background;
mod client_input;
mod core;
mod core_helpers;
mod deadline;
mod deadline_equiv;
mod deferral;
mod delegation;
mod driver;
mod driver_threads;
mod emit;
mod invariants;
mod invariants_runtime;
mod invariants_state;
mod launch_watch;
mod lifecycle;
mod machine;
mod mute_clients;
mod output_panic;
mod patterns;
mod screen;
mod seq;
mod service;
mod service_fix;
mod stream;
mod structured_permission;
mod supervisor;
mod typed_silence;
mod watchdog;
mod watchdog_recover;
