# Context-limit nudge (#689)

When a harness's context grows past a limit the user set, Skein pastes
one short message into that harness at its next stopping point. The
message states facts only: the context size and the limit. What the agent
does about it is up to its own role prompt. Skein does nothing else: no
compaction, no restart, no handover.

## Configuration

All of it lives in Settings and is saved in `settings.json`
(`SpawnSettings`, `crates/skein-daemon/src/spawn_settings.rs`). The
Context page has no Save button: each change is saved as it is made.

- **The default limit**: `contextThreshold`, in tokens, the "Default
  threshold" row in Settings > Context, "Context limit" card. It is saved
  when you leave the field or press Enter; an invalid entry stores nothing.
  Unset means off for every harness that no rule below matches.
  While no limit applies to a harness the marks still follow the newest
  row, armed, so a limit set later judges only rows that land after it.
- **Per-agent limits**: `contextLimits`, an ordered list of
  `{pattern, limit, body?}`, under the default threshold in the same
  "Context limit" card (`app/src/ContextLimitsEditor.tsx`).
  - The table shows each rule's Agent and Limit. **Edit** expands the row
    in place (pattern, limit, nudge text, Move up, Move down, Remove) and
    then reads **Done**. One row is open at a time. **Add** opens a new,
    expanded row.
  - A row is saved when you leave a field, press Enter, or use one of its
    actions (Done, Move up, Move down, Remove).
  - An invalid row stores nothing and shows why, and the last saved limit
    stays in effect. Done, or closing Settings, drops the invalid text (a
    new row that was never valid goes away).
  - `pattern` is a glob on the harness's agent name (`Harness.agent`):
    `*` is any run of characters, `?` is one character. It is
    case-sensitive and must match the whole name. A blank pattern never
    matches.
  - `limit` is in tokens and applies even when the default limit is unset.
  - `body` is optional text for this rule only.
- **The nudge**: `contextNudge { enabled, body }`, set in the "Context limit
  nudge" card of Settings > Context (`app/src/ContextNudgeRow.tsx`). It is on by default, and the
  switch is global: it covers every rule. A blank `body` means the
  default text. The Message row has "Reset to default" and **Edit**, which
  shows the text box (it reads **Done** while open, and is disabled while
  the nudge is off). The text is saved when you leave the box, press Done
  or close Settings.

The text may use three placeholders: `{tokens}` and `{limit}` become plain
integers, and `{agent}` becomes the agent name, or `this harness` when
there is none. The default text is:

> Your context is at {tokens} tokens, over the limit of {limit} set in
> Skein for {agent}.

The text that is sent comes from the first of these that is not blank:

1. The matching rule's `body`.
2. The global `contextNudge.body`. A saved body equal to the old default
   text (the one that asked the agent to tell the user to hand over) is
   treated as unset.
3. The default text.

The agent can also read the limit that applies to it, and which pattern
chose it, with the `context_status` verb, see
[agent-api.md](agent-api.md#context_status). That verb sends nothing.

## Which limit applies

Resolved for each check (`ContextSettings::resolved`,
`prompt_delivery/env.rs`, over `context_limits.rs`):

1. A harness with an agent is matched against `contextLimits` in order.
   The first matching pattern wins, and its limit and text are used.
2. No match, or no agent: the default limit `contextThreshold` applies.
   If that is unset too, the harness has no limit.

## Rules

1. Each new `turn_cost` row is judged once. Its context size is compared
   with the limit. A size equal to the limit counts as over.
2. A row below the limit arms the harness. Only a row below the limit
   arms it.
3. A row at or over the limit while the harness is armed is due: one
   nudge, then the harness is disarmed.
4. A row over the limit while the harness is not armed sends nothing.
   So a harness that is already over the limit when first seen is not
   nudged until it drops below and crosses again.
5. A crossing while the nudge is switched off is recorded as sent. It
   never fires later when the nudge is switched on.
6. The mark (newest row id and armed flag) is stored per harness in the
   table `context_nudge_marks`. A restart of Skein does not re-nudge.
7. A spawn marks the newest row as seen, so a stale row (left by the
   previous session or written while the daemon was down) sends nothing.
   The mark is armed if that row is below the limit or there is no limit;
   otherwise it keeps its armed flag.
8. The mark is stored when the paste succeeds. A nudge that is refused
   (mail in flight, a user draft, the gate closed) stays due and is tried
   again. If the submit is then skipped (the user typed, or the harness
   left its stopping point), the previous mark is put back and the nudge
   is due again at the next stopping point.
9. Mail goes first. The check runs after the mail layer for the same
   transition.
10. A change of limit (a rule edit, a default edit, or the harness's agent
    changing) does not re-judge anything. The mark is per harness, not per
    limit. The next `turn_cost` row is judged against the limit then in
    effect. So a lowered limit nudges at the next row over it if the
    harness is armed, and a raised limit re-arms the harness at the next
    row below it.
11. Hermes reports no context size, so it never gets a nudge.

## Flow

Renders the sections above and `prompt_delivery/context_nudge.rs`,
`context_flow.rs` and `context_limits.rs`. Non-normative: the text is authoritative.

```mermaid
flowchart TD
    A["Turn ends"] --> B["New turn_cost row"]
    B --> R["Resolve the limit: agent, first matching pattern, else default"]
    R --> C{"Decide"}
    C -->|"below limit"| D["Store mark armed"]
    C -->|"over and armed"| E["Due"]
    C -->|"over and not armed"| F["Store mark not armed, no nudge"]
    E --> G{"Nudge enabled"}
    G -->|"no"| F
    G -->|"yes"| H["At waiting: mail first"]
    H --> I{"Gate and draft check"}
    I -->|"sent"| J["Store mark not armed"]
    I -->|"refused"| K["Stays due"]
    K --> L["Recheck every 2 s, or when the draft is released"]
    L --> C
    J --> M{"Submit skipped"}
    M -->|"yes"| N["Put previous mark back"]
    N --> K
```

1. The harness ends a turn and the daemon records a `turn_cost` row.
2. The harness's limit is resolved: its agent against `contextLimits`,
   first match wins, else the default. `decide` then compares the newest
   row with the stored mark and that limit.
3. Below the limit, the mark is stored as armed. Over the limit and
   armed, a nudge is due. Over the limit and not armed, the mark is
   stored and nothing is sent.
4. A due nudge is dropped (mark stored, nothing sent) when the nudge is
   switched off.
5. Otherwise the nudge waits for the harness to be `waiting`, after any
   mail.
6. The send gate and the draft check run. If the paste succeeds, the
   mark is stored as not armed.
7. If the send is refused, the nudge stays due and is rechecked.

## Rechecks and the opencode late row

opencode writes its `turn_cost` row in a separate SSE frame, so the row
can land after the transition to `waiting`. One check on the transition
would miss it. So after a check on a transition to `waiting`, the
harness is rechecked every 2 s (`RECHECK_INTERVAL_MS`):

- For 10 s when the check found nothing due (`QUIET_WINDOW_MS`).
- For 60 s while a due nudge keeps being refused (`REFUSED_WINDOW_MS`).

Rechecks stop when a check stores a mark or sends a nudge, when the
harness leaves `waiting`, on a new spawn, and when the harness is
forgotten (stopped, removed, room archived). A new spawn gives a harness
with no mark its first one, so a first turn that passes the limit is
nudged.

A refused nudge is rechecked for 60 s only, but a user draft can last
longer. So when the client reports that the draft was released or input
changed (`ClientFactsChanged`), a `waiting` harness is checked at once,
after the mail layer.

## Where the code is

All under `crates/skein-daemon/src/`:

- `prompt_delivery/context_nudge.rs`: `DEFAULT_BODY`, `render` (with the
  `{agent}` placeholder), and the pure `decide`.
- `prompt_delivery/context_flow.rs`: `ContextFlow`, the layer in
  `DeliveryCore` that checks on transitions, sends through the `Sender`
  and runs the rechecks.
- `db/context_nudge.rs`: the `context_nudge_marks` table.
- `context_limits.rs`: the pattern rules, the glob match and the
  first-match lookup.
- `spawn_settings.rs`: `context_threshold`, `context_limits` and
  `context_nudge`.
- `agent_api/verbs/context_status.rs`: the read-only verb.

The Settings side, under `app/src/`, mounted by
`settings/pages/ContextPage.tsx`:

- `ContextThresholdField.tsx`: the default limit.
- `ContextLimitsEditor.tsx`: the per-agent table, with the expanded row in
  `settings/ContextLimitDetail.tsx`, the draft rules (pure) in
  `settings/contextLimitsDraft.ts` and the draft's saving in
  `settings/useContextLimitsDraft.ts`. Matching and validation are in
  `contextLimits.ts`, the store in `contextLimitsStore.ts`.
- `ContextNudgeRow.tsx`: the nudge card.
- `settings/useContextWrite.ts`: the read, patch, save write all three use.
- `pendingValue.ts`: what a field last asked to have saved, while the write
  is in flight.
