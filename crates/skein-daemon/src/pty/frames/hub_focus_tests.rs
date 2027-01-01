//! Focus reports and size ownership. xterm answers every `?1004h` it is sent,
//! a full redraw's included, with `ESC[I` or `ESC[O`; those answers must not
//! move the size owner, or two viewers of different sizes flip the grid for
//! ever.

#![allow(clippy::assert_is_empty)]

use super::test_support::{Fx, Rec};

const FOCUS_IN: &[u8] = b"\x1b[I";
const FOCUS_OUT: &[u8] = b"\x1b[O";

/// One viewer widget: answers each `?1004h` it has not answered yet.
struct Xterm {
    id: u64,
    rec: Rec,
    focus: &'static [u8],
    answered: usize,
}

impl Xterm {
    fn new(fx: &Fx, size: (u16, u16), focus: &'static [u8]) -> Self {
        let (id, rec) = fx.viewer(Some(size));
        Self {
            id,
            rec,
            focus,
            answered: 0,
        }
    }

    /// Send the reports that are due; whether there were any.
    fn answer(&mut self, fx: &Fx) -> bool {
        let seen: usize = self
            .rec
            .datas()
            .iter()
            .map(|d| d.matches("\x1b[?1004h").count())
            .sum();
        let due = seen - self.answered;
        self.answered = seen;
        for _ in 0..due {
            fx.hub.input(self.id, self.focus);
        }
        due > 0
    }
}

/// Let the viewers answer until they are all quiet, at most 20 rounds.
fn settle(fx: &Fx, viewers: &mut [Xterm]) {
    for _ in 0..20 {
        let mut any = false;
        for v in viewers.iter_mut() {
            any |= v.answer(fx);
        }
        if !any {
            return;
        }
    }
    panic!("never quiet; resizes: {:?}", fx.resize_calls());
}

fn focus_reporting_on(fx: &Fx) {
    fx.hub.feed(b"\x1b[?1004h");
    fx.hub.cut();
}

#[test]
fn two_viewers_answering_redraws_with_focus_reports_do_not_flip_the_grid() {
    let fx = Fx::new();
    let mut viewers = [
        Xterm::new(&fx, (30, 100), FOCUS_IN),
        Xterm::new(&fx, (40, 120), FOCUS_OUT),
    ];
    focus_reporting_on(&fx);
    settle(&fx, &mut viewers);
    assert_eq!(fx.resize_calls(), [(30, 100)], "the first attach only");
    assert_eq!(fx.hub.size_owner(), Some(viewers[0].id));
}

#[test]
fn typing_in_the_other_viewer_still_takes_the_size_once() {
    let fx = Fx::new();
    let mut viewers = [
        Xterm::new(&fx, (30, 100), FOCUS_OUT),
        Xterm::new(&fx, (40, 120), FOCUS_IN),
    ];
    focus_reporting_on(&fx);
    settle(&fx, &mut viewers);
    fx.hub.input(viewers[1].id, b"a");
    settle(&fx, &mut viewers);
    assert_eq!(fx.resize_calls(), [(30, 100), (40, 120)]);
    assert_eq!(fx.hub.size_owner(), Some(viewers[1].id));
}

#[test]
fn one_viewer_alone_keeps_its_size() {
    let fx = Fx::new();
    let mut viewers = [Xterm::new(&fx, (30, 100), FOCUS_IN)];
    focus_reporting_on(&fx);
    settle(&fx, &mut viewers);
    fx.hub.input(viewers[0].id, b"a");
    assert_eq!(fx.resize_calls(), [(30, 100)]);
    assert_eq!(fx.hub.size_owner(), Some(viewers[0].id));
}

#[test]
fn only_focus_reports_leave_the_owner_alone() {
    let fx = Fx::new();
    let (a, _) = fx.viewer(Some((30, 100)));
    let (b, _) = fx.viewer(Some((40, 120)));
    for data in [&b"\x1b[I"[..], b"\x1b[O", b"\x1b[O\x1b[I\x1b[O"] {
        fx.hub.input(b, data);
        assert_eq!(fx.hub.size_owner(), Some(a), "{data:?}");
    }
}

#[test]
fn a_write_with_anything_but_focus_reports_takes_the_size() {
    for data in [
        &b"\x1b[Ia"[..],
        b"a\x1b[O",
        b"\x1b[<0;1;1M",
        b"\x1b[A",
        b"\x1b",
        b"\x1b[",
    ] {
        let fx = Fx::new();
        let (_a, _) = fx.viewer(Some((30, 100)));
        let (b, _) = fx.viewer(Some((40, 120)));
        fx.hub.input(b, data);
        assert_eq!(fx.hub.size_owner(), Some(b), "{data:?}");
        assert_eq!(fx.hub.grid_size(), (40, 120), "{data:?}");
    }
}
