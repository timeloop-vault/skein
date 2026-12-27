# app/src/mdPreview

Markdown preview for the Files harness (#861): unsaved buffer, markdown-it,
DOMPurify, `innerHTML`, then link / image / Mermaid enhancers on the live DOM.
Pipeline, security model and limits: `docs/markdown-preview.md`.

The file is repository content, the webview has Tauri IPC and no CSP (#174).
Two rules must not break:
- The renderer never emits `href` or `src`; targets go in `data-md-*`.
- HTML reaches the DOM only through `paintMarkdown` (`mdSafe.ts`) and
  `paintMermaidSvg` (`mdMermaidSink.ts`), each behind DOMPurify.

Also:
- Images load only as blob URLs from `read_image_bytes` (room scope and size cap
  in Rust); remote images are never fetched. Mermaid can fetch remote images
  while drawing: accepted risk until there is a CSP (the doc has it).
- The text stays in CodeMirror; `docStore.ts` only bumps a version, so typing
  never puts the document in React state.
- DOMPurify, hydration and the component have no tests (no DOM): check them by
  running the app.
