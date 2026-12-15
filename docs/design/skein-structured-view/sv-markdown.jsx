// A small Markdown-subset renderer for agent messages. No HTML is ever
// injected: everything becomes React elements, so text stays selectable and
// nothing needs sanitizing. Supported: paragraphs, #/##/### headings, bullet
// and numbered lists, **bold**, *italic*, `code`, fenced code with a language
// label, [text](url), bare https links and path:line references.

// A source string, not a shared /g regex: svInline recurses (bold, italic),
// and a shared lastIndex would be reset by the inner call.
const SV_INLINE_SRC =
  [
    "(`[^`\\n]+`)", // 1 code
    "(\\*\\*[^*\\n]+\\*\\*)", // 2 bold
    "(\\*[^*\\s][^*\\n]*\\*)", // 3 italic
    "(\\[[^\\]\\n]+\\]\\([^)\\s]+\\))", // 4 [text](url)
    "(https?:\\/\\/[^\\s<>)\\]]*[^\\s<>)\\].,;:!?])", // 5 bare url
    "((?:[\\w.-]+\\/)+[\\w.-]+\\.\\w+:\\d+(?::\\d+)?)", // 6 path:line
  ].join("|");

function SvExtLink({ href, children }) {
  return (
    <a className="sv-link" href={href} target="_blank" rel="noreferrer noopener">
      {children}
      <span className="sv-ext" aria-hidden="true">↗</span>
    </a>
  );
}

function SvFileRef({ text }) {
  return (
    <a
      className="sv-link sv-fileref"
      href="#"
      title="Open in the Files harness"
      onClick={(e) => e.preventDefault()}
    >
      {text}
    </a>
  );
}

function svInline(text, kp) {
  const out = [];
  let last = 0;
  let n = 0;
  const re = new RegExp(SV_INLINE_SRC, "g");
  let m = re.exec(text);
  while (m) {
    if (m.index > last) out.push(text.slice(last, m.index));
    const key = `${kp}-${n++}`;
    const tok = m[0];
    if (m[1]) out.push(<code key={key} className="sv-icode">{tok.slice(1, -1)}</code>);
    else if (m[2]) out.push(<strong key={key}>{svInline(tok.slice(2, -2), key)}</strong>);
    else if (m[3]) out.push(<em key={key}>{svInline(tok.slice(1, -1), key)}</em>);
    else if (m[4]) {
      const mm = tok.match(/^\[([^\]]+)\]\(([^)]+)\)$/);
      out.push(
        /^https?:/.test(mm[2])
          ? <SvExtLink key={key} href={mm[2]}>{mm[1]}</SvExtLink>
          : <SvFileRef key={key} text={mm[1]} />,
      );
    } else if (m[5]) out.push(<SvExtLink key={key} href={tok}>{tok}</SvExtLink>);
    else out.push(<SvFileRef key={key} text={tok} />);
    last = m.index + tok.length;
    m = re.exec(text);
  }
  if (last < text.length) out.push(text.slice(last));
  return out;
}

const SV_BLOCK_START = /^(```|#{1,3}\s|\s*[-*]\s+|\s*\d+\.\s+)/;

function svParseBlocks(src) {
  const lines = src.split("\n");
  const out = [];
  let i = 0;
  while (i < lines.length) {
    const ln = lines[i];
    if (/^\s*$/.test(ln)) { i++; continue; }
    const fence = ln.match(/^```(\w*)\s*$/);
    if (fence) {
      const body = [];
      i++;
      while (i < lines.length && !/^```\s*$/.test(lines[i])) body.push(lines[i++]);
      i++;
      out.push({ type: "code", lang: fence[1], text: body.join("\n") });
      continue;
    }
    const h = ln.match(/^(#{1,3})\s+(.*)$/);
    if (h) { out.push({ type: "h", level: h[1].length, text: h[2] }); i++; continue; }
    const ul = /^\s*[-*]\s+/;
    const ol = /^\s*\d+\.\s+/;
    const re = ul.test(ln) ? ul : ol.test(ln) ? ol : null;
    if (re) {
      const items = [];
      while (i < lines.length && re.test(lines[i])) items.push(lines[i++].replace(re, ""));
      out.push({ type: re === ul ? "ul" : "ol", items });
      continue;
    }
    const para = [];
    while (i < lines.length && !/^\s*$/.test(lines[i]) && !(para.length && SV_BLOCK_START.test(lines[i]))) {
      para.push(lines[i++]);
    }
    out.push({ type: "p", text: para.join(" ") });
  }
  return out;
}

function SvCode({ lang, text }) {
  return (
    <div className="sv-codeblock">
      <div className="sv-codehead">{lang || "text"}</div>
      <pre className="sv-codepre">{text}</pre>
    </div>
  );
}

// `caret` shows the soft blinking caret of a message that is still streaming.
function SvMarkdown({ text, caret }) {
  const blocks = svParseBlocks(text);
  const tail = caret ? <span className="sv-caret" aria-hidden="true" /> : null;
  return (
    <div className="sv-prose">
      {blocks.map((b, i) => {
        const last = i === blocks.length - 1;
        const k = `b${i}`;
        if (b.type === "code") return <SvCode key={k} lang={b.lang} text={b.text} />;
        if (b.type === "h") {
          const Tag = `h${b.level + 1}`;
          return <Tag key={k} className={`sv-h sv-h${b.level}`}>{svInline(b.text, k)}{last ? tail : null}</Tag>;
        }
        if (b.type === "ul" || b.type === "ol") {
          const Tag = b.type;
          return (
            <Tag key={k} className="sv-list">
              {b.items.map((it, j) => (
                <li key={`${k}-${j}`}>
                  {svInline(it, `${k}-${j}`)}
                  {last && j === b.items.length - 1 ? tail : null}
                </li>
              ))}
            </Tag>
          );
        }
        return <p key={k}>{svInline(b.text, k)}{last ? tail : null}</p>;
      })}
      {blocks.length > 0 && blocks[blocks.length - 1].type === "code" ? tail : null}
    </div>
  );
}

Object.assign(window, { SvMarkdown, SvFileRef, SvExtLink, svInline });
