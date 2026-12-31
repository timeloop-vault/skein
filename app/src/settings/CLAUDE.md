# app/src/settings

The Settings dialog (#1036, epic #1035; mockup in
`docs/explainers/settings-redesign.html`).

## Structure
- `SettingsDialog.tsx`: section list + one page. Visited pages stay mounted
  until close, so drafts survive a page switch. An outside click does not close.
- `pages.ts`: the page registry (id, label, group); section list and palette
  items (`settingsPaletteItems.ts`, #1041) read it. `pageComponents.tsx` maps
  id to component, `pages/` has one file per page.
- `daemonTarget.tsx`: the host the daemon-group pages follow; the selector is at
  that group's head (`SettingsSectionList.tsx`), shown only while a host is
  enabled. Remote rules: `../hosts/CLAUDE.md`. `StatusPage` reads the target
  directly, so it works when that daemon's settings failed to load.
- Shared pieces: `SettingsRows.tsx`, `SettingsSwitch.tsx`. Only the switch
  toggles, not its label text: name it by `aria-labelledby`, not `<label for>`
  (#1058).

- `pages/TrustedFoldersPage.tsx` (#1134) skips `DaemonPage`, as Status does.
  A host that is not connected cannot be selected, so the page names it itself.

## Saving: two models, do not mix
- Environment page (#1040): the one save-required form. One draft
  (`useEnvDraft.ts`) with Save / Discard (`EnvSaveBar.tsx`, `Env*Card.tsx`);
  first dismissal warns, second discards. Lists expand one entry in place
  (`EnvListRow.tsx`, `envLists.ts`, #1049); PATH is one textarea.
- Instant controls (Tools page `SettingsTools.tsx`, Review page
  `SettingsReview.tsx` (model: `../spawnEnv/signoffSettings.ts`), "What Skein
  injects" `SettingsInjection.tsx`): save on toggle via
  `../spawnEnv/useInstantSetting.ts`
  (load, patch one field, whole-settings save in the write queue; refused while
  `settings.json` is unreadable).
- The Environment save takes those instant fields and the Context values from a
  fresh load, never from its draft (`envSave.ts`), and refuses if the file
  cannot be read, so it never writes defaults over it.
- Context page (#1063): saves as edited. `contextLimitsDraft.ts` (pure; keeps
  the last valid rule per row), `useContextLimitsDraft.ts` (when it writes;
  flushes on unmount because Escape closes without a blur),
  `useContextWrite.ts`, `ContextLimitDetail.tsx`.
- "Did this change?" is asked of the last REQUESTED value while a write is in
  flight (`../pendingValue.ts`), so A, B, A still writes the second A.
- `prompts/` (#1062): the Prompt library. `useDraft.ts` saves on blur and
  unmount, not per keystroke (bodies can be a page long, #358).
