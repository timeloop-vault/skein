//! `StructuredPermissions` (#937): the dialogs of a structured harness and
//! what they do to the phase machine, over a real `PhaseService` and a fake
//! session backend. The phase entry points alone are
//! `harness_phase/tests/structured_permission.rs`.

mod answers;
mod client_event;
mod inferred_clear;
mod open_and_release;
mod races;
mod stream;
mod subagent_disk;
mod support;
