# Markdown preview (#861)

The Files harness can show a Markdown file rendered, next to or instead of
its source. Mermaid diagrams in the file are drawn too. The file is
repository content, so none of it is trusted: the preview never runs
script and never navigates the webview. Markdown images and links never
fetch from the network. Mermaid diagrams can, in one accepted way (see
"Accepted risk: Mermaid can fetch remote images while drawing").

## What it is

- A Source / Split / Preview switch for `.md`, `.markdown` and `.mdx`. The
  match is by extension only. MDX is rendered as plain Markdown.
- The mode is remembered globally (`mdViewMode` in the UI prefs) and
  starts at Source. There is no keyboard shortcut.
- The preview follows the unsaved buffer, not the file on disk. Typing is
  debounced (150 ms). Switching tabs repaints at once.
- The text stays in CodeMirror. The preview subscribes to a small store and
  pulls the text when it renders, so typing never puts the document in React
  state.

## The pipeline

Figure 1. Renders the sections below and the files under
`app/src/mdPreview/`. Non-normative: the text and the code are
authoritative.

```mermaid
flowchart TD
    buf["CodeMirror buffer (unsaved text)"] --> store["docStore notify"]
    store --> render["renderMarkdown (markdown-it)"]
    render --> sanitize["sanitizeMarkdownHtml (DOMPurify allowlist)"]
    sanitize --> sink1["paintMarkdown: innerHTML sink 1"]
    sink1 --> links["Link enhancer"]
    sink1 --> images["Image enhancer"]
    sink1 --> mermaid["Mermaid enhancer"]
    links --> act["Click action: open URL, scroll or open file"]
    images --> blob["read_image_bytes, blob URL"]
    mermaid --> cached{"Cached by theme and source?"}
    cached -->|"yes"| sink2
    cached -->|"no"| lazy["Lazy import of mermaid"]
    lazy --> strict["Strict render"]
    strict --> sink2["paintMermaidSvg: DOMPurify SVG, CSS scrub, sink 2"]
```

1. Every edit or tab switch calls `docStore.notify()`. The preview pulls
   the current buffer text.
2. `renderMarkdown` runs markdown-it with raw HTML off. It emits no `href`
   and no `src`. Link and image targets go into `data-md-*` attributes.
   A fenced `mermaid` block becomes a `div` marked `data-md-mermaid` that
   holds the source as escaped text.
3. `sanitizeMarkdownHtml` runs DOMPurify with an allowlist of exactly the
   tags and attributes the renderer can emit.
4. `paintMarkdown` assigns the result to `innerHTML`. This is sink 1.
5. Three enhancers then work on the live DOM.
   - Links: one delegated handler (click, middle click, Enter). The action
     is decided from the `data-md-*` attributes and checked again at click
     time. `http`, `https` and `mailto` go to the OS opener. A `#anchor`
     scrolls to the heading (`findAnchorIndex` matches the raw anchor
     first, then the slugified one). A relative file link opens that file
     in Files; if it has a `#section`, the slug is kept as pending and
     scrolled to after that file's first paint, and dropped after 10 s. A
     blocked link does nothing.
   - Images: a local image asks `read_image_bytes` for the bytes. Rust
     enforces the room scope and the size cap. The preview wraps the bytes
     in a blob URL it creates itself. Images are not draggable, and the
     context menu is suppressed on them: a local SVG is shown from a
     same-origin blob URL and must never be opened as a document. Bytes
     that cannot be decoded show the failure placeholder. A remote image
     is never fetched. It shows a placeholder with its URL.
   - Mermaid: `enhanceMermaid` loads `mermaid` (major version 11) with a
     dynamic import, so it stays out of the main bundle. The import is
     skipped when the document has no diagram or every diagram is already
     cached. It renders with `securityLevel: "strict"`, HTML labels off
     (`htmlLabels` and `flowchart.htmlLabels`), `startOnLoad` off, and a
     theme that always follows Skein's light or dark mode, and flips at
     once when the app theme changes (a `MutationObserver` on the `.sk-app`
     class repaints). Mermaid's `secure` list (`MERMAID_SECURE_KEYS`, 18
     keys) locks `secure`, `securityLevel`, `startOnLoad`, `maxTextSize`,
     `suppressErrorRendering`, `maxEdges`, `themeCSS`, `themeVariables`,
     `theme`, `look`, `darkMode`, `layout`, `handDrawnSeed`, `fontFamily`,
     `altFontFamily`, `htmlLabels`, `flowchart` and `dompurifyConfig`. The
     lock covers both `%%{init}%%` directives and YAML frontmatter
     `config:`, so a diagram cannot override any of them, its own theme
     included. The SVG it returns goes through `sanitizeMermaidSvg`, which
     produces the string that is cached. `paintMermaidSvg` is the only place
     SVG reaches the live DOM, and it sanitises again, also on a cache hit.
     The sanitiser is DOMPurify's SVG profile (`FORBID_TAGS` script,
     `foreignObject`, iframe; links (`<a>`) lose their href, other elements
     keep only same-document `#fragment` references;
     `ALLOW_DATA_ATTR: false`, with only `data-look` and `data-color-id`
     allowed because Mermaid's CSS selects on them). It then scrubs every
     `<style>` and `style` attribute: `@import` is removed, a `url(...)`
     that is not a `#fragment` becomes `none`, and `image-set`,
     `cross-fade`, `src`, `element` and `paint` calls are disarmed. If the
     CSS has a backslash escape that decodes to any of those, the whole
     stylesheet or value is dropped, because decoding escapes is where
     bypasses hide. Every attribute, on every element, whose value holds a
     non-fragment `url(...)` is removed, not only `style`. `image`, `use`
     and `feImage` elements with a non-local href are removed. The result
     is the live DOM write. This is sink 2.
6. A block that fails to parse or render shows the error (one line, cut at
   600 characters) above its source. The rest of the page is not affected.
   Rendered diagrams are cached by (theme, source), at most 50, oldest
   dropped first. A finished render is cached even when its paint was
   aborted. A newer render aborts the older one through an `AbortSignal`,
   and an aborted render writes nothing more to the DOM.

## Security model

The webview has no Content Security Policy (#174, out of scope here) and it
has Tauri IPC. Script that ran in the preview could call any command. So
repository content must not run script or navigate the webview, and
Markdown content must not reach the network. Mermaid is the one accepted
exception, described below.

Two rules hold the design together.

- The renderer never emits `href` or `src`.
- HTML reaches the DOM only through the two sinks above, each behind
  DOMPurify.

| Threat | What stops it |
| --- | --- |
| Raw `<script>`, `<iframe>`, event-handler attributes | markdown-it has raw HTML off, so it is escaped to text. DOMPurify allowlist is the second layer. |
| `javascript:` or other schemes in links and images | `classifyLink` and `classifyImage` allow only http, https and mailto (links) or http and https (images). The allowlist drops `href` and `src` anyway. |
| A link navigating the webview | Links have no `href`. The handler calls `preventDefault` and acts only on the decided action. |
| Remote image beacons (Markdown) | Markdown images and links never fetch. Remote images are never fetched. Local ones load from our own blob URL. |
| Remote image fetch by a Mermaid diagram | NOT stopped while drawing. Accepted risk, see below. The painted SVG has the reference stripped. |
| Path escape with `../` | `resolveLocal` normalises the path and requires it to stay inside the room. `read_image_bytes` checks the room scope again in Rust. |
| DOM clobbering through heading ids | Headings carry `data-md-anchor`, not `id`. The allowlist has no `id` or `name`. |
| Mermaid click callbacks, HTML labels, init-directive and frontmatter overrides | Strict security level, HTML labels off, `secure` list locks 18 keys (theme included) for `%%{init}%%` and frontmatter `config:`, and the SVG is sanitised again. |
| CSS `url()`, `@import` or escaped variants in diagram styles | The CSS scrub removes them (or drops the whole style when an escape hides one) before the SVG is inserted. Any attribute with a non-fragment `url(...)` is removed too. |
| A local SVG opened as a document through the image context menu | The context menu is suppressed on preview images, and they are not draggable. |

### Accepted risk: Mermaid can fetch remote images while drawing

Decided with the user on 2026-12-04. Mermaid 11 itself loads images during
`render`, before Skein's second sanitiser sees the SVG, and
`securityLevel: "strict"` does not prevent it. Known shapes:

- A flowchart image shape (`A@{ img: "https://..." }`). Mermaid preloads
  the URL with `new Image()` and appends an `<image>` to a temporary
  element in the live document.
- A sequence-diagram actor icon given as a URL.

Effect: a GET request to an address chosen by the file's author, such as a
tracking beacon or a request to a local port. No script runs, nothing
reaches Tauri IPC, and the final painted SVG has the reference stripped.

This is accepted until the app has a Content-Security-Policy (#174). The
engine-level fix is an `img-src 'self' blob: data:` policy.

Raw HTML in a document is shown as literal text. This was decided with the
user. The cost is plain: READMEs that use HTML for layout, such as centred
badges, look rougher than on a forge.

## Where the code lives

All under `app/src/mdPreview/`, plus the wiring in `FilesBody.tsx` and
`useFileBuffers.ts`.

- `mdTargets.ts`: classifies link and image targets, resolves relative
  paths inside the room, makes heading slugs, and `findAnchorIndex`
  (which heading an anchor names). Pure.
- `mdRender.ts`: markdown-it setup and the `data-md-*` output. Pure.
- `mdActions.ts`: turns a clicked link's dataset into an action. Pure.
- `mdModes.ts`: the view-mode type, extension check, parsing the stored
  mode. Pure.
- `docStore.ts`: the version-bump store over the live buffer text. Pure.
- `mdSanitize.ts`: the DOMPurify allowlist.
- `mdSafe.ts`: `paintMarkdown`, the one sanctioned sink, plus the link
  focus helper.
- `mdImages.ts`: blob-URL cache and image hydration.
- `mdMermaid.ts`: the Mermaid enhancer, entry `enhanceMermaid`: config
  (`MERMAID_SECURE_KEYS`), lazy import, render, error display.
- `mdMermaidSink.ts`: `sanitizeMermaidSvg` (DOMPurify, then the scrub, to
  a string) and `paintMermaidSvg`, the SVG sink.
- `mdMermaidScrub.ts`: the CSS and href scrubber. Pure.
- `mdMermaidUtil.ts`: the render cache, id factory and error text. Pure.
- `MarkdownPreview.tsx`, `MdModeSwitch.tsx` and their CSS: the component and
  the switch.

The pure modules (including `mdMermaidScrub.ts` and `mdMermaidUtil.ts`) have
vitest suites (`*.test.ts`), and so does the image URL cache
(`mdImages.test.ts`). The DOMPurify calls, the image hydration, the
Mermaid enhancer, the SVG sink and the component need a real webview.
Vitest here has no DOM, so they have no tests. Check them by running the
app.

## Known limits

- No scroll sync between source and preview.
- A relative link whose first path segment contains a colon is blocked. A
  colon inside the `#fragment` is fine.
- Code blocks have no syntax highlighting.
- An image over the 16 MiB cap, or outside the room, shows a placeholder.
- MDX is rendered as plain Markdown. JSX shows as text.
- Diagrams always follow the app theme. A diagram's own theme, from
  `%%{init}%%` or frontmatter, is ignored.
- Mermaid can fetch remote images while drawing (see the accepted risk
  above).
- A cross-file `#section` link scrolls right after the first paint, before
  images and diagrams have loaded, so on a long document the target heading
  can end up off-screen.
