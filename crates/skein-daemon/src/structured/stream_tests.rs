//! The structured update stream (#938): replay, ordering, the bounded log,
//! held updates during a start and the subscribers' lifecycle. Pure: a
//! recording sink stands in for the client.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use parking_lot::Mutex;
use skein_proto::harness_update::{ContentBlock, HarnessUpdate, MessageChunk};
use skein_proto::structured::StructuredStreamItem;

use super::stream::{HISTORY_BEGIN_TAG, HISTORY_END_TAG, START_FAILED_TAG, StructuredStream};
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
        StructuredStreamItem::Update {
            update: HarnessUpdate::Unknown { tag, raw },
            ..
        } if tag == HISTORY_BEGIN_TAG => format!("begin {}", raw["truncated"]),
        StructuredStreamItem::Update {
            update: HarnessUpdate::Unknown { tag, .. },
            ..
        } if tag == HISTORY_END_TAG => "end".to_owned(),
        StructuredStreamItem::Update {
            update: HarnessUpdate::Unknown { tag, raw },
            ..
        } if tag == START_FAILED_TAG => {
            format!("failed {}", raw["message"].as_str().unwrap_or("?"))
        }
        StructuredStreamItem::Update {
            update: HarnessUpdate::ConfigOptionUpdate { .. },
            ..
        } => "config".to_owned(),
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
fn a_start_failure_with_an_empty_log_reaches_attached_and_later_subscribers() {
    let s = stream();
    let (early, _) = attach(&s);
    s.start_failed(H, "no adapter", None);
    assert_eq!(
        early.labels(),
        ["attached - false false", "live", "failed no adapter"]
    );
    let (late, _) = attach(&s);
    assert_eq!(
        late.labels(),
        ["attached - false false", "failed no adapter", "live"]
    );
    assert_eq!(late.seqs(), [1]);

    // With no entry at all, one is made.
    let fresh = stream();
    fresh.start_failed(H, "no adapter", None);
    assert_eq!(fresh.ids(), [H]);
}

#[test]
fn a_start_failure_after_an_ended_session_keeps_the_log_and_appends() {
    let s = stream();
    start(&s, "s1");
    s.publish(H, text("one"));
    s.session_ended(H, "exited");
    s.start_failed(H, "boom", None);

    let (late, _) = attach(&s);
    assert_eq!(
        late.labels(),
        [
            "attached s1 false false",
            "started s1",
            "u one",
            "ended exited",
            "failed boom",
            "live"
        ]
    );
    assert_eq!(late.seqs(), [1, 2, 3, 4]);
}

#[test]
fn a_failure_while_starting_discards_what_was_held_and_publishes_one_item() {
    let s = stream();
    let (a, _) = attach(&s);
    s.session_starting(H);
    s.publish(H, text("lost"));
    s.history_replayed(H);
    s.publish(H, text("also lost"));
    s.start_failed(H, "boom", None);
    assert_eq!(a.labels()[2..], ["failed boom"]);

    // No longer starting: an update is logged, not held.
    s.publish(H, text("after"));
    assert_eq!(a.labels()[2..], ["failed boom", "u after"]);
}

#[test]
fn the_start_failure_has_this_wire_form() {
    let s = stream();
    let (a, _) = attach(&s);
    s.start_failed(H, "no adapter", None);
    assert_eq!(
        serde_json::to_string(&a.items()[2]).unwrap(),
        r#"{"kind":"update","seq":1,"update":{"sessionUpdate":"unknown","tag":"skein_start_failed","raw":{"message":"no adapter"}}}"#
    );
}

#[test]
fn a_dropped_option_notice_has_this_wire_form_with_and_without_a_current_value() {
    let s = stream();
    start(&s, "s1");
    let (a, _) = attach(&s);
    a.clear();
    s.option_dropped(H, "model", "gone", Some("opus"));
    s.option_dropped(H, "effort", "max", None);
    let wire: Vec<_> = a
        .items()
        .iter()
        .map(|i| serde_json::to_string(i).unwrap())
        .collect();
    assert_eq!(
        wire,
        [
            r#"{"kind":"update","seq":2,"update":{"sessionUpdate":"unknown","tag":"skein_option_dropped","raw":{"configId":"model","current":"opus","value":"gone"}}}"#,
            r#"{"kind":"update","seq":3,"update":{"sessionUpdate":"unknown","tag":"skein_option_dropped","raw":{"configId":"effort","value":"max"}}}"#,
        ]
    );
}

#[test]
fn a_later_start_clears_the_failure() {
    let s = stream();
    s.start_failed(H, "boom", None);
    start(&s, "s1");
    let (late, _) = attach(&s);
    assert_eq!(
        late.labels(),
        ["attached s1 true false", "started s1", "live"]
    );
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
    assert_eq!(labels[1], "started s1", "the head is pinned");
    // After `started` (seq 1), what is left is contiguous and ends at the
    // newest seq.
    let seqs = late.seqs();
    assert_eq!(seqs[0], 1);
    assert_eq!(*seqs.last().unwrap(), 21);
    assert!(seqs[1..].windows(2).all(|w| w[1] == w[0] + 1));
}

#[test]
fn the_newest_item_stays_whatever_the_cap() {
    let s = Arc::new(StructuredStream::with_cap_bytes(1));
    start(&s, "s1");
    s.publish(H, text("a"));
    s.publish(H, text("b"));
    let (late, _) = attach(&s);
    assert_eq!(
        late.labels(),
        ["attached s1 true true", "started s1", "u b", "live"]
    );
}

/// A resumed start: `history` updates, the load reply, then `live` ones.
fn resume(s: &StructuredStream, history: &[&str], live: &[&str]) {
    s.session_starting(H);
    for t in history {
        s.publish(H, text(t));
    }
    s.history_replayed(H);
    for t in live {
        s.publish(H, text(t));
    }
    s.session_started_with(H, "s1", vec![option("model")]);
}

#[test]
fn replayed_history_is_logged_between_its_markers_before_the_live_updates() {
    let s = stream();
    let (a, _) = attach(&s);
    resume(&s, &["asked", "answered"], &["banner"]);
    let logged = [
        "started s1",
        "config",
        "begin false",
        "u asked",
        "u answered",
        "end",
        "u banner",
    ];
    assert_eq!(a.labels()[2..], logged);
    assert_eq!(a.seqs(), [1, 2, 3, 4, 5, 6, 7]);
    let (late, _) = attach(&s);
    assert_eq!(late.labels()[1..8], logged);
}

#[test]
fn the_history_markers_have_this_wire_form() {
    let s = stream();
    let (a, _) = attach(&s);
    resume(&s, &["asked"], &[]);
    let items = a.items();
    let wire = |i: usize| serde_json::to_string(&items[i]).unwrap();
    assert_eq!(
        wire(4),
        r#"{"kind":"update","seq":3,"update":{"sessionUpdate":"unknown","tag":"skein_history_begin","raw":{"truncated":false}}}"#
    );
    assert_eq!(
        wire(6),
        r#"{"kind":"update","seq":5,"update":{"sessionUpdate":"unknown","tag":"skein_history_end","raw":{}}}"#
    );
}

#[test]
fn a_start_without_history_logs_no_markers() {
    let s = stream();
    let (a, _) = attach(&s);
    resume(&s, &[], &["banner"]);
    assert_eq!(a.labels()[2..], ["started s1", "config", "u banner"]);
}

#[test]
fn history_held_over_the_cap_keeps_the_head_and_says_it_is_truncated() {
    let s = Arc::new(StructuredStream::with_cap_bytes(600));
    let names: Vec<String> = (0..20).map(|n| format!("item-{n:02}")).collect();
    let history: Vec<&str> = names.iter().map(String::as_str).collect();
    let (a, _) = attach(&s);
    resume(&s, &history, &[]);
    assert_eq!(a.labels()[2..5], ["started s1", "config", "begin true"]);
    let (late, _) = attach(&s);
    let labels = late.labels();
    assert_eq!(
        labels[..4],
        [
            "attached s1 true true",
            "started s1",
            "config",
            "begin true"
        ]
    );
    assert_eq!(labels[labels.len() - 2..], ["end", "live"]);
    assert!(!labels.contains(&"u item-00".to_owned()), "{labels:?}");
}

/// Publish live items until a fresh attach no longer replays `gone`; that
/// attach's labels.
fn publish_until_gone(s: &Arc<StructuredStream>, gone: &str) -> Vec<String> {
    for n in 0..30 {
        s.publish(H, text(&format!("item-{n:02}")));
        let (late, _) = attach(s);
        let labels = late.labels();
        if !labels.iter().any(|l| l == gone) {
            return labels;
        }
    }
    panic!("{gone} was never evicted");
}

#[test]
fn later_updates_evict_the_history_before_its_markers() {
    let s = Arc::new(StructuredStream::with_cap_bytes(1200));
    resume(&s, &["h0", "h1", "h2"], &[]);
    let labels = publish_until_gone(&s, "u h0");
    assert_eq!(
        labels[..4],
        [
            "attached s1 true true",
            "started s1",
            "config",
            "begin false"
        ]
    );
    assert!(labels.contains(&"end".to_owned()), "{labels:?}");
}

#[test]
fn evicting_the_end_marker_removes_the_begin_marker_too() {
    let s = Arc::new(StructuredStream::with_cap_bytes(1200));
    resume(&s, &["h0", "h1", "h2"], &[]);
    let labels = publish_until_gone(&s, "end");
    assert_eq!(
        labels[..3],
        ["attached s1 true true", "started s1", "config"]
    );
    assert!(
        labels[3..labels.len() - 1]
            .iter()
            .all(|l| l.starts_with("u item-")),
        "no marker and no history, only live items: {labels:?}"
    );
    assert_eq!(labels.last().unwrap(), "live");
}

#[test]
fn eviction_without_history_keeps_the_head() {
    let s = Arc::new(StructuredStream::with_cap_bytes(900));
    resume(&s, &[], &[]);
    for n in 0..30 {
        s.publish(H, text(&format!("item-{n:02}")));
    }
    let (late, _) = attach(&s);
    let labels = late.labels();
    assert_eq!(
        labels[..3],
        ["attached s1 true true", "started s1", "config"]
    );
    assert!(labels[3].starts_with("u item-"), "{labels:?}");
    assert_eq!(labels[labels.len() - 2], "u item-29");
}

#[test]
fn a_failed_load_discards_its_history() {
    let s = stream();
    let (a, _) = attach(&s);
    s.session_starting(H);
    s.publish(H, text("lost"));
    s.history_replayed(H);
    s.start_failed(H, "boom", None);
    start(&s, "s1");
    // One failure item, and nothing of the history in the next start's log.
    assert_eq!(a.labels()[2..], ["failed boom", "started s1"]);
    let (late, _) = attach(&s);
    assert_eq!(late.labels()[1..], ["started s1", "live"]);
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
