# docs

Design docs, user guides and records. GitHub issues are the only backlog; no
doc here states issue status reliably. A `Status:` header can lag behind the
code (several skeind headers do): check the "as built" sections and the code.

Every architecture or design doc should have an illustration; a change that alters what
a picture shows updates it in the same change.

## Current: how things work now

- `agent-api.md`: agent API verbs, headers, error codes, injection (#213, #215)
- `context-limit-nudge.md`: context-limit nudge, per-agent limits (#689, #843)
- `plan-usage.md`: plan-usage status bar segment (#900)
- `markdown-preview.md`: Files Markdown preview, security model, limits (#861)
- `structured-mode.md`: structured mode for Claude, requests, pin, limits (#937)
- `remote-mode.md`: user guide: security model, pairing, host states, the
  release-notes rule for `PROTO_VERSION` bumps (#995)
- `skeind-host.md`: set up a headless skeind host, `skeind update` (#993, #994)
- `remote-harness.md`: the `remote` harness kind, ssh + tmux, no daemon (#568)
- `e2e-dev-driving.md`: drive a dev Skein from an agent (Windows)
- `windows-check.md`: run the full gate on a Windows machine over ssh, for
  main or an unpushed branch; the tests that always fail there
- `personal-instructions-design.md`: personal instructions (the user's own
  rules, added to harnesses at start), decisions and live test results; design,
  not built
- `agent-messages-design.md`: the right-pane Messages tab (what agents post for the
  user to read), decisions and implementation steps; design, not built
- `backlog.md`: parked ideas; read before adding to any plan

## Current: skeind design (epic #575; "as built" sections win)

- `skeind-design.md`: the overall design (its "not yet implemented" header is old)
- `skeind-p2-design.md`: the daemon owns the harness lifecycle (#583)
- `skeind-p2b-design.md`: detached local mode (#584)
- `skeind-terminal-design.md`: the daemon-owned terminal (#584)
- `skeind-p3-design.md`: remote mode (#585)
- `skeind-p3b-design.md`: daemon-to-daemon link, partly built (#586)
- `skeind-p4-design.md`: approvals while unattended, not built (#587)
- `skeind-one-per-machine-design.md`: one skeind per machine, accepting
  connections as a setting (#1204); only that setting (#1208, "Step 1 as
  built"), the Windows gates (#1209, "Step 2 as built") and the "This
  computer" page (#1210, "Step 3 as built") are built
- `mobile-client-design.md`: the mobile client (Android first), decisions M1
  to M12, not built (#1171, #1172)
- `skeind-crates.md`: how the server side left the app (#580)
- `skeind-event-sink.md`, `skeind-stream-sink.md`, `skeind-paths.md`: the
  daemon's events, per-call streams and paths seams (#577, #578, #579)

## Historical: useful for "why", may be wrong about "what is"

- `working-prototype-plan.md`, `chapter-2-plan.md`, `chapter-2-phase-1.md`,
  `chapter-3-plan.md`, `chapter-4-plan.md`, `chapter-5-plan.md`,
  `chapter-5-recon.md`, `chapter-6-plan.md`, `chapter-7-plan.md`,
  `chapter-7-recon.md`, `chapter-8-plan.md`: build chapters 1-8
- `epic-50-l2c-plan.md`, `epic-50-l2c-2-recon.md`: harness event adapters (#50)
- `audit-2026-07-03.md`: full-codebase audit; section 5 is a snapshot, not a
  roadmap, and predates the review decisions of #52
- `triage-2026-11-17.md`: dated issue triage, applied
- `grok-build-recon-2026-07-16.md`: reference designs for the review surface
  (section 3) and git writes (section 6)
- `background-task-recon.md` (#439), `design-surface-recon.md` (#431),
  `hermes-recon.md` (#621), `opencode-v2-recon.md` (#617),
  `structured-harness-recon.md` (#935, ACP and A2A; the Claude part is built)
- `skeind-recon.md`, `skeind-port-review.md`, `skeind-issues-draft.md`
- `remote-mode-acceptance.md`: live acceptance and measurements (#585)
- `files-pillar-design-brief.md`: brief behind #49, #184, #185
- `live-context-design-brief.md`, `live-context-handover.md`,
  `live-context-d2-buildmap.md`, `live-context-recon.md`: Live Context specs
  (#80). Shipped code wins; authority order is in the root CLAUDE.md, "Design
  references".

## Folders and pictures

- `design/`: design handoff bundles (`skein`, `skein-files-pillar`,
  `skein-structured-view`, `skein-agent-messages`), read-only reference
- `design-fixtures/`: static pages to test the `design` harness by hand
- `explainers/`: single-file HTML (inline CSS and SVG, light and dark, no
  network): `skeind-remote-mode.html`, `hosts-pairing.html`,
  `daemon-owned-terminal.html`, `mail-between-daemons.html`,
  `accept-connections.html` (the accept setting and pairing from the app,
  #1208, #1210),
  `settings-redesign.html` (mockup, #1035). The doc each renders stays
  authoritative.
- `skeind-scenarios.html` and `skeind/*.svg`: skeind scenario pictures
