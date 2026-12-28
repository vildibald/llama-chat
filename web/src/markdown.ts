import hljs from "highlight.js/lib/common";
import MarkdownIt from "markdown-it";

/**
 * Answers can contain anything, also text from web pages that tools have read. So HTML is shown as
 * text, and markdown-it does not make links from addresses such as `javascript:`.
 */
const markdown = new MarkdownIt({ html: false, linkify: true });
const { escapeHtml } = markdown.utils;
const { rules } = markdown.renderer;

function code(text: string, language: string): string {
  const html = hljs.getLanguage(language)
    ? hljs.highlight(text, { language, ignoreIllegals: true }).value
    : escapeHtml(text);
  // The button works through a listener, see Message.svelte.
  return `<div class="code"><div class="bar"><span>${escapeHtml(language)}</span><button type="button" data-copy>Copy</button></div><pre><code>${html}</code></pre></div>\n`;
}

rules.fence = (tokens, index) => {
  const token = tokens[index];
  const language = token?.info.trim().split(/\s+/)[0] ?? "";
  return code(token?.content ?? "", language);
};
rules.code_block = (tokens, index) => code(tokens[index]?.content ?? "", "");

rules.link_open = (tokens, index, options, _env, self) => {
  tokens[index]?.attrSet("target", "_blank");
  tokens[index]?.attrSet("rel", "noopener noreferrer");
  return self.renderToken(tokens, index, options);
};

// Loading a picture would tell its server who reads the answer, and the content security policy
// does not allow it.
rules.image = (tokens, index) => {
  const address = escapeHtml(String(tokens[index]?.attrGet("src") ?? ""));
  const text = escapeHtml(tokens[index]?.content || "Picture");
  return `<a href="${address}" target="_blank" rel="noopener noreferrer">${text}</a>`;
};

// Wide tables scroll on their own.
rules.table_open = () => '<div class="table"><table>\n';
rules.table_close = () => "</table></div>\n";

// The policy does not allow style attributes either.
for (const name of ["th_open", "td_open"]) {
  rules[name] = (tokens, index, options, _env, self) => {
    const token = tokens[index];
    const align = /^text-align:(\w+)$/.exec(
      String(token?.attrGet("style") ?? ""),
    )?.[1];
    if (token && align) {
      token.attrs = [["class", align]];
    }
    return self.renderToken(tokens, index, options);
  };
}

/** Safe HTML from the text of a model. */
export function render(text: string): string {
  return markdown.render(text);
}
