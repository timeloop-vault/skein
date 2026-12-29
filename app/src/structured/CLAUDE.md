# app/src/structured

The view for a harness with `frontEnd: structured` (#938), mounted by
`HarnessPaneBody.tsx`. `docs/structured-mode.md`, "The structured view (#938)",
describes it; keep that doc in step.

## Module map
- `types.ts` mirrors the wire types (`skein-proto`; keep in lock-step).
  `api.ts`: `subscribeStructured`, permission, cancel, trust and config
  wrappers, `setHarnessFrontEnd`.
- `transcript.ts` (pure reducer), `useStructuredTranscript.ts` (applies items
  once per animation frame), `skeinTags.ts`, `claudeRows.ts` (Claude Code's own
  texts: cancel marker, filler reply, stopped call).
- Header pickers: `sessionOptions.ts`, `pickState.ts`, `OptionPicker.tsx`.
  Prompt box: `heldPrompt.ts`, `usePromptHold.ts`. Pasted images (#1170):
  `promptImages.ts` (pure: limits, refusals, label), `prepareImage.ts` (browser
  calls only), `useImagePaste.ts`, `ImageStrip.tsx`. Submit is blocked while an
  image is being prepared (`canSubmit`, `heldPrompt.ts`). The transcript shows an image as a label, never a picture: the
  daemon's per-session log is small. Permission:
  `PermissionDock.tsx`. Questions (#1169): `QuestionDock.tsx`,
  `QuestionStep.tsx`, `questionDraft.ts` (pure). `transcriptDialogs.ts` is the
  transcript side of permission and question items. Trust card (#1120): `TrustCard.tsx`, `TrustBrings.tsx`,
  `trustCard.ts`, `trust.css`.
- `../useSetFrontEnd.ts` sends the switch for the palette items and the header
  button.

## Traps
- Stream items: reset state on `attached` AND on `started`. Items between
  `skein_history_begin` and `_end` are replayed history: no turn, no time.
- A picker label changes only when the stream confirms it
  (`config_option_update`), never on the pick or the request's reply.
- The header must fit a 320px pane: a new item in the bar needs a place in the
  drop order of `headerNarrow.css`, and its widths measured again.
- Paint a message row in render or a layout effect: the transcript scrolls to the
  bottom in its own layout effect, and a later paint leaves it short (#1151).
- The dock reads dialogs with the `permissions` request (on the
  `skein://structured-permissions` event), not from the stream. The question
  dock does the same with `skein://structured-questions`.
- A half-finished question answer is kept in a capped module-level map
  (`questionDraft.ts`): it survives switching room or harness, not a window
  reload.
- Question and option text is the agent's: plain text only, never markdown or
  HTML.
- Prompts go through `sendPrompt` (the daemon's gate). A refusal keeps the held
  message queued; phase can lag `turn_ended`. A session end (`sessionEnds`)
  returns it to the draft instead, and must reach the hold before any send or
  retry in the same render: it is never sent to a later session by itself.
- "Trust and start" is never focused by default and has no shortcut: a yes lets
  the folder's hooks, env and MCP servers run. Folder content renders as plain
  text.
