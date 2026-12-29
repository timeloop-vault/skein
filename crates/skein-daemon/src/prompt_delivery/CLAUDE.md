# prompt_delivery

The ONE deliverer (#733): mail nudge, review nudge, context-limit nudge (#689),
prompt-library items and deliver-now all write through here. The webview writes no
prompt bytes. The `skein-delivery` worker owns the pure `DeliveryCore`; `daemon_env.rs`
is the real environment (PTY behind `PtyPort`); `structured_port.rs` sends
`session/prompt` for structured harnesses.

## Rules

- `gate.rs` is the only send gate. `can_insert` (file drop) is the looser one, and
  `harness_gate_check` is the read-only answer for client tooltips. A post-exit
  shell gets no prompt. Refusal strings are shown to users as they are.
- A structured harness (#937): a prompt goes out as one `session/prompt`, the launch-settle and
  paste-mode rules are skipped, and the gate treats the record as running its tool whatever
  `launch` says.
- A sidecar adapter (opencode v2's own `opencode serve`) is heard before the TUI runs, and the
  TUI silently drops a paste sent before its prompt box is drawn, which is after paste mode
  turns on. So it needs paste mode and launch quiet, or the ready cap since spawn; a held
  mail nudge goes out by the ordinary mail retry (#1199).
- Reading a message is deliberately NOT evidence that a nudge was delivered; only
  phase evidence is (`mail_settle.rs`, #388, #404).
- `DeliveryHandle`: the phase listener runs under the phase lock and may only use
  `notify`; the output tap and client facts take one short mutex (`shared.rs`), never
  the channel. The worker never holds one lock while taking another.
- Fed by the phase listener, `AgentApiState::set_mail_hook` and
  `HarnessRunner::set_output_tap` (`daemon.rs`, `start_delivery`).
- `supervisor_facts.rs` gives the supervisor's `mail_held` check the worker's last
  nudge and refusal plus a fresh unread count.

## Constants

Submit 150 ms after the paste, retried at 2, 4.5 and 8 s (#380, #381); mail nudge
settle 13 s; mail retry every 2 s for 60 s (#386); launch quiet 1.5 s, ready cap
15 s; context recheck 2 s, quiet 10 s, refused window 60 s
(`docs/context-limit-nudge.md`).

Design: `docs/skeind-p2-design.md`, "Slice 5 as built, part A (#733)" and part B.
