//! The structured update stream (#938): replay, ordering, the bounded log,
//! held updates during a start and the subscribers' lifecycle. Pure: a
//! recording sink stands in for the client.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use parking_lot::Mutex;
use skein_proto::harness_update::{ContentBlock, HarnessUpdate, MessageChunk};
use skein_proto::structured::StructuredStreamItem;

use super::stream::StructuredStream;
use crate::stream_sink::StreamSink;

const H: &str = "h1";

#[derive(Default)]
struct Rec {
    items: Mutex<Vec<StructuredStreamItem>>,
    fail: AtomicBool,
    hook: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Rec {
    fn items(&self) -> Vec<StructuredStreamItem> {
        self.items.lock().clone()
    }

    fn labels(&self) -> Vec<String> {
        self.items().iter().map(label).collect()
    }

    fn seqs(&self) -> Vec<u64> {
        self.items().iter().filter_map(seq_of).collect()
    }

    fn clear(&self) {
        self.items.lock().clear();
    }

    /// The client closing its stream.
    fn fire_close(&self) {
        let hook = self.hook.lock().take();
        hook.expect("the stream installed a close hook")();
    }
}

struct RecSink(Arc<Rec>);

impl StreamSink<StructuredStreamItem> for RecSink {
    fn send(&self, item: StructuredStreamItem) -> Result<(), String> {
        if self.0.fail.load(Ordering::SeqCst) {
            return Err("closed".to_owned());
        }
        self.0.items.lock().push(item);
        Ok(())
    }

    fn on_close(&self, hook: Box<dyn FnOnce() + Send>) {
        *self.0.hook.lock() = Some(hook);
    }
}

fn label(item: &StructuredStreamItem) -> String {
    match item {
        StructuredStreamItem::Attached {
            session_id,
            running,
            truncated,
        } => format!(
            "attached {} {running} {truncated}",
            session_id.as_deref().unwrap_or("-")
        ),
        StructuredStreamItem::Started { session_id, .. } => format!("started {session_id}"),
        StructuredStreamItem::Update {
            update: HarnessUpdate::AgentMessageChunk(MessageChunk { content, .. }),
            ..
        } => match content {
            ContentBlock::Text { text } => format!("u {text}"),
            _ => "u ?".to_owned(),
        },
        StructuredStreamItem::Update { .. } => "u ?".to_owned(),
        StructuredStreamItem::Ended { reason, .. } => format!("ended {reason}"),
        StructuredStreamItem::Live => "live".to_owned(),
    }
}

fn seq_of(item: &StructuredStreamItem) -> Option<u64> {
    match item {
        StructuredStreamItem::Started { seq, .. }
        | StructuredStreamItem::Update { seq, .. }
        | StructuredStreamItem::Ended { seq, .. } => Some(*seq),
        _ => None,
    }
}

fn text(t: &str) -> HarnessUpdate {
    HarnessUpdate::AgentMessageChunk(MessageChunk {
        content: ContentBlock::Text { text: t.to_owned() },
        message_id: None,
        parent_tool_call_id: None,
    })
}

fn stream() -> Arc<StructuredStream> {
    Arc::new(StructuredStream::new())
}

fn attach(s: &Arc<StructuredStream>) -> (Arc<Rec>, u64) {
    let rec = Arc::new(Rec::default());
    let id = s.attach(H, Box::new(RecSink(Arc::clone(&rec))));
    (rec, id)
}

fn start(s: &StructuredStream, session: &str) {
    s.session_starting(H);
    s.session_started(H, session);
}

fn option(id: &str) -> skein_proto::harness_update::ConfigOption {
    skein_proto::harness_update::ConfigOption {
        id: id.to_owned(),
        name: id.to_owned(),
        description: None,
        category: None,
        current_value: "v".to_owned(),
        options: Vec::new(),
    }
}

#[test]
fn the_config_snapshot_comes_after_started_and_before_the_held_updates() {
    let s = stream();
    let (a, _) = attach(&s);
    s.session_starting(H);
    s.publish(H, text("held"));
    s.session_started_with(H, "s1", vec![option("model")]);
    s.publish(H, text("live"));

    let kinds: Vec<String> = a
        .items()
        .iter()
        .filter_map(|i| match i {
            StructuredStreamItem::Update {
                update: HarnessUpdate::ConfigOptionUpdate { .. },
                ..
            } => Some("config".to_owned()),
            StructuredStreamItem::Attached { .. } | StructuredStreamItem::Live => None,
            other => Some(label(other)),
        })
        .collect();
    assert_eq!(kinds, ["started s1", "config", "u held", "u live"]);
    assert_eq!(a.seqs(), [1, 2, 3, 4]);

    // A late attach replays the snapshot too.
    let (late, _) = attach(&s);
    assert_eq!(late.seqs(), [1, 2, 3, 4]);
}

#[test]
fn no_options_log_no_snapshot() {
    let s = stream();
    let (a, _) = attach(&s);
    s.session_starting(H);
    s.session_started_with(H, "s1", Vec::new());
    assert_eq!(a.seqs(), [1]);
}

#[test]
fn two_subscribers_see_the_same_items_with_increasing_seq() {
    let s = stream();
    let (a, _) = attach(&s);
    let (b, _) = attach(&s);
    start(&s, "s1");
    s.publish(H, text("one"));
    s.publish(H, text("two"));
    s.session_ended(H, "exited");

    assert_eq!(a.items(), b.items());
    assert_eq!(
        a.labels(),
        [
            "attached - false false",
            "live",
            "started s1",
            "u one",
            "u two",
            "ended exited"
        ]
    );
    assert_eq!(a.seqs(), [1, 2, 3, 4]);
}

#[test]
fn a_late_attach_replays_the_whole_log_then_goes_live_without_gap_or_duplicate() {
    let s = stream();
    start(&s, "s1");
    s.publish(H, text("one"));
    s.publish(H, text("two"));

    let (late, _) = attach(&s);
    assert_eq!(
        late.labels(),
        [
            "attached s1 true false",
            "started s1",
            "u one",
            "u two",
            "live"
        ]
    );
    s.publish(H, text("three"));
    assert_eq!(late.labels().last().unwrap(), "u three");
    assert_eq!(late.seqs(), [1, 2, 3, 4], "no gap, no duplicate");
}

#[test]
fn an_attach_with_no_session_waits_for_one_to_start() {
    let s = stream();
    let (rec, _) = attach(&s);
    assert_eq!(rec.labels(), ["attached - false false", "live"]);
    start(&s, "s1");
    assert_eq!(rec.labels()[2..], ["started s1"]);
}

#[test]
fn a_session_that_ended_replays_its_end_and_reads_as_not_running() {
    let s = stream();
    start(&s, "s1");
    s.session_ended(H, "stopped");
    let (late, _) = attach(&s);
    assert_eq!(
        late.labels(),
        [
            "attached s1 false false",
            "started s1",
            "ended stopped",
            "live"
        ]
    );
}

#[test]
fn a_restart_clears_the_log_for_a_new_attacher_but_seq_keeps_increasing() {
    let s = stream();
    let (old, _) = attach(&s);
    start(&s, "s1");
    s.publish(H, text("one"));
    start(&s, "s2");
    s.publish(H, text("two"));

    assert_eq!(old.seqs(), [1, 2, 3, 4], "the attached view sees it all");
    let (fresh, _) = attach(&s);
    assert_eq!(
        fresh.labels(),
        ["attached s2 true false", "started s2", "u two", "live"]
    );
    assert_eq!(fresh.seqs(), [3, 4]);
}

#[test]
fn updates_during_a_start_come_out_after_started_in_arrival_order() {
    let s = stream();
    let (rec, _) = attach(&s);
    s.session_starting(H);
    s.publish(H, text("first"));
    s.publish(H, text("second"));
    assert_eq!(rec.labels(), ["attached - false false", "live"], "held");

    s.session_started(H, "s1");
    assert_eq!(rec.labels()[2..], ["started s1", "u first", "u second"]);
    assert_eq!(rec.seqs(), [1, 2, 3]);
}

#[test]
fn a_failed_start_emits_nothing_and_discards_what_it_held() {
    let s = stream();
    let (rec, _) = attach(&s);
    s.session_starting(H);
    s.publish(H, text("lost"));
    s.session_ended(H, "failed");
    assert_eq!(rec.labels(), ["attached - false false", "live"]);

    // The next start is clean: the held update is gone for good.
    start(&s, "s1");
    assert_eq!(rec.labels()[2..], ["started s1"]);
    assert_eq!(rec.seqs(), [1]);
}

#[test]
fn a_failed_start_leaves_the_previous_log_for_everyone() {
    let s = stream();
    start(&s, "s1");
    s.publish(H, text("one"));
    s.session_ended(H, "exited");
    let (before, _) = attach(&s);

    s.session_starting(H);
    s.publish(H, text("lost"));
    s.session_ended(H, "failed");

    let (late, _) = attach(&s);
    assert_eq!(
        late.labels(),
        [
            "attached s1 false false",
            "started s1",
            "u one",
            "ended exited",
            "live"
        ]
    );
    assert_eq!(before.labels().len(), 5, "existing subscriber unchanged");
}

#[test]
fn a_small_cap_drops_the_oldest_items_and_flags_the_replay_but_keeps_the_newest() {
    let s = Arc::new(StructuredStream::with_cap_bytes(400));
    start(&s, "s1");
    for n in 0..20 {
        s.publish(H, text(&format!("item-{n:02}")));
    }
    let (late, _) = attach(&s);
    let labels = late.labels();
    assert_eq!(labels[0], "attached s1 true true");
    assert_eq!(labels.last().unwrap(), "live");
    assert_eq!(labels[labels.len() - 2], "u item-19", "newest kept");
    assert!(labels.len() < 22, "oldest dropped: {labels:?}");
    assert!(!labels.contains(&"started s1".to_owned()));
    // What is left is contiguous and ends at the newest seq (started = 1).
    let seqs = late.seqs();
    assert_eq!(*seqs.last().unwrap(), 21);
    assert!(seqs.windows(2).all(|w| w[1] == w[0] + 1));
}

#[test]
fn the_newest_item_stays_whatever_the_cap() {
    let s = Arc::new(StructuredStream::with_cap_bytes(1));
    start(&s, "s1");
    s.publish(H, text("a"));
    s.publish(H, text("b"));
    let (late, _) = attach(&s);
    assert_eq!(late.labels(), ["attached s1 true true", "u b", "live"]);
}

#[test]
fn detach_removes_only_that_subscriber() {
    let s = stream();
    let (a, a_id) = attach(&s);
    let (b, b_id) = attach(&s);
    assert_ne!(a_id, b_id);
    assert!(s.detach(H, a_id));
    assert!(!s.detach(H, a_id), "already gone");
    assert!(!s.detach(H, 0), "unknown id");
    assert!(!s.detach("ghost", b_id), "unknown harness");

    start(&s, "s1");
    assert_eq!(a.labels(), ["attached - false false", "live"]);
    assert_eq!(b.labels().last().unwrap(), "started s1");
}

#[test]
fn the_sinks_close_hook_removes_the_subscriber() {
    let s = stream();
    let (a, a_id) = attach(&s);
    let (b, _) = attach(&s);
    a.fire_close();
    start(&s, "s1");
    assert_eq!(a.labels().len(), 2, "nothing after the close");
    assert_eq!(b.labels().last().unwrap(), "started s1");
    assert!(!s.detach(H, a_id), "the hook already removed it");
}

#[test]
fn a_sink_whose_send_fails_is_dropped_and_the_others_keep_receiving() {
    let s = stream();
    let (bad, bad_id) = attach(&s);
    let (good, _) = attach(&s);
    start(&s, "s1");
    bad.fail.store(true, Ordering::SeqCst);
    s.publish(H, text("one"));
    bad.fail.store(false, Ordering::SeqCst);
    s.publish(H, text("two"));

    assert_eq!(bad.seqs(), [1], "dropped after its failed send");
    assert_eq!(good.seqs(), [1, 2, 3]);
    assert!(!s.detach(H, bad_id));
}

#[test]
fn an_attach_whose_replay_fails_registers_nothing() {
    let s = stream();
    start(&s, "s1");
    let rec = Arc::new(Rec::default());
    rec.fail.store(true, Ordering::SeqCst);
    let id = s.attach(H, Box::new(RecSink(Arc::clone(&rec))));
    rec.fail.store(false, Ordering::SeqCst);
    s.publish(H, text("one"));
    assert_eq!(rec.items(), vec![]);
    assert!(!s.detach(H, id));
}

#[test]
fn forget_drops_the_log_and_the_subscribers() {
    let s = stream();
    let (old, _) = attach(&s);
    start(&s, "s1");
    s.publish(H, text("one"));
    s.forget(H);
    assert_eq!(s.ids(), Vec::<String>::new());

    old.clear();
    s.publish(H, text("after"));
    assert!(old.items().is_empty(), "no subscriber left");
    let (fresh, _) = attach(&s);
    assert_eq!(fresh.labels(), ["attached - false false", "live"]);
}

#[test]
fn publishing_for_an_unknown_harness_is_a_no_op() {
    let s = stream();
    s.publish("ghost", text("x"));
    s.session_ended("ghost", "exited");
    assert!(s.ids().is_empty(), "no entry was made");
}
