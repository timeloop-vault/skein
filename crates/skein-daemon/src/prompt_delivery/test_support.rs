//! The shared fake `DeliveryEnv` for the prompt-delivery tests.

use std::collections::BTreeMap;
use std::sync::Arc;

use skein_proto::harness_kind::HarnessKind;
use skein_proto::request::PromptImage;

use super::context_nudge::Mark;
use super::env::{ContextSettings, DeliveryEnv, DraftState, MailFacts, UnreadMail};
use super::facts::{GateFacts, PhaseFacts};
use super::shared::Shared;
use crate::context_limits::ContextLimitRule;
use crate::harness_phase::ActivityPhase;

pub const T0: i64 = 1_000_000;

pub struct Fake {
    pub facts: GateFacts,
    pub token: Option<String>,
    pub seq: u64,
    pub draft: DraftState,
    pub writes: Vec<Vec<u8>>,
    pub write_ok: bool,
    /// Every `send_structured` text, in order (#937).
    pub structured: Vec<String>,
    /// The images of each of those calls (#1170).
    pub structured_images: Vec<Vec<PromptImage>>,
    pub structured_ok: bool,
    pub submitted: u32,
    pub recovered: u32,
    pub unread: Option<UnreadMail>,
    /// Every `publish_held` call, in order.
    pub held_log: Vec<bool>,
    /// What `publish_mail_facts` wrote, as the real env does.
    pub shared: Arc<Shared>,
    /// The context-limit settings (#689).
    /// The GLOBAL settings (`limit` is the default threshold, `body` the
    /// global body); `context_settings` resolves them per harness.
    pub context: ContextSettings,
    /// Per-agent limit rules (#843).
    pub rules: Vec<ContextLimitRule>,
    /// Harness id -> agent.
    pub agents: BTreeMap<String, String>,
    pub context_row: Option<(i64, u64)>,
    /// The persisted mark; survives a new `DeliveryCore`.
    pub mark: Option<Mark>,
}

pub fn sendable_phase() -> PhaseFacts {
    PhaseFacts {
        phase: ActivityPhase::Waiting,
        question_open: false,
        permission_is_question: false,
        delegation_deferred_at: None,
        authoritative: true,
        adapter_heard: true,
        sidecar_spawned_at: None,
        adapter_silent: false,
        launch_signal_at: None,
        injected: true,
    }
}

pub fn fake(kind: HarnessKind) -> Fake {
    Fake {
        facts: GateFacts {
            kind,
            pty_live: true,
            structured: false,
            structured_live: false,
            runs_its_tool: true,
            phase: Some(sendable_phase()),
            last_output_at: None,
            bracketed_paste: false,
            now_ms: T0,
        },
        token: Some("pty-1".into()),
        seq: 0,
        draft: DraftState::Clean,
        writes: Vec::new(),
        write_ok: true,
        structured: Vec::new(),
        structured_images: Vec::new(),
        structured_ok: true,
        submitted: 0,
        recovered: 0,
        unread: None,
        held_log: Vec::new(),
        shared: Arc::default(),
        context: ContextSettings {
            limit: None,
            enabled: true,
            body: None,
            agent: None,
        },
        rules: Vec::new(),
        agents: BTreeMap::new(),
        context_row: None,
        mark: None,
    }
}

impl Fake {
    pub fn set_phase(&mut self, f: impl FnOnce(&mut PhaseFacts)) {
        f(self.facts.phase.as_mut().unwrap());
    }
    /// A live structured session on a claude harness (#937): no PTY.
    pub fn structured_fake() -> Self {
        let mut f = fake(HarnessKind::Claude);
        f.facts.pty_live = false;
        f.facts.structured = true;
        f.facts.structured_live = true;
        f
    }
    pub fn enters(&self) -> usize {
        self.writes.iter().filter(|w| w.as_slice() == b"\r").count()
    }
}

impl DeliveryEnv for Fake {
    fn gate_facts(&self, _: &str, now_ms: i64) -> GateFacts {
        GateFacts {
            now_ms,
            ..self.facts
        }
    }
    fn spawn_token(&self, _: &str) -> Option<String> {
        self.token.clone()
    }
    fn user_input_seq(&self, _: &str) -> u64 {
        self.seq
    }
    fn draft(&self, _: &str) -> DraftState {
        self.draft.clone()
    }
    fn write_pty(&mut self, _: &str, bytes: &[u8]) -> bool {
        if self.write_ok {
            self.writes.push(bytes.to_vec());
        }
        self.write_ok
    }
    fn send_structured(&mut self, _: &str, text: &str, images: Vec<PromptImage>) -> bool {
        if self.structured_ok {
            self.structured.push(text.to_owned());
            self.structured_images.push(images);
        }
        self.structured_ok
    }
    fn note_prompt_submitted(&mut self, _: &str) {
        self.submitted += 1;
    }
    fn recover_unheard_silence(&mut self, _: &str) {
        self.recovered += 1;
        self.facts.phase = Some(sendable_phase());
    }
    fn unread(&self, _: &str) -> Option<UnreadMail> {
        self.unread.clone()
    }
    fn publish_held(&mut self, _: &str, held: bool) {
        self.held_log.push(held);
    }
    fn publish_mail_facts(&mut self, id: &str, facts: MailFacts) {
        self.shared.set_mail_facts(id, facts);
    }
    fn context_settings(&self, id: &str) -> ContextSettings {
        ContextSettings::resolved(
            self.agents.get(id).map(String::as_str),
            &self.rules,
            self.context.limit,
            self.context.enabled,
            self.context.body.as_deref(),
        )
    }
    fn newest_context(&self, _: &str) -> Result<Option<(i64, u64)>, String> {
        Ok(self.context_row)
    }
    fn context_mark(&self, _: &str) -> Result<Option<Mark>, String> {
        Ok(self.mark)
    }
    fn set_context_mark(&mut self, _: &str, mark: Mark) -> Result<(), String> {
        self.mark = Some(mark);
        Ok(())
    }
}
