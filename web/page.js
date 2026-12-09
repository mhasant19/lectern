// Preview runtime. Rust calls the functions on `window.lectern` through
// webkit_web_view_call_async_javascript_function; this script typesets math
// (KaTeX) and diagrams (Mermaid) inside the sanitized HTML. `update` returns a
// promise that settles only once the page is fully laid out, and Rust awaits
// it before printing, which guarantees diagrams and fonts are complete in PDFs.
"use strict";

(() => {
  const root = () => document.getElementById("doc");

  // Rendering is async (Mermaid, font loading). Each update gets a number so a
  // slow render that finishes after a newer one does not restore its scroll.
  let generation = 0;
  let dark = false;

  // Replaces the document with `html` (already sanitized by Rust) and renders
  // it in the light or dark palette. The theme travels with every update
  // because Mermaid bakes colours into its SVG, so a theme change is simply a
  // re-render.
  async function update(html, isDark) {
    const current = ++generation;
    const scrollY = window.scrollY;

    dark = isDark;
    document.documentElement.classList.toggle("dark", dark);
    root().innerHTML = html;
    typesetMath();
    await renderDiagrams();
    await document.fonts.ready;

    if (current === generation) {
      window.scrollTo(0, scrollY);
      // The old matches belonged to the replaced DOM.
      if (finder.pattern) refreshMatches();
    }
  }

  // Find in page. Matches are DOM Ranges over the rendered text, painted
  // with the CSS Custom Highlight API so the DOM itself is never modified.
  const finder = { pattern: null, ranges: [], index: -1 };

  // Block elements whose text never runs on into the next block's text, so
  // a query cannot match across a heading and the paragraph below it.
  const BLOCKS =
    "p, li, h1, h2, h3, h4, h5, h6, td, th, pre, blockquote, dt, dd, div, figcaption, text";

  // Searches for `query` and shows the first match on or below the top of
  // the window. Returns { current, total, error } for the find bar.
  function find(query, caseSensitive, isRegex) {
    const source = isRegex ? query : query.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    try {
      finder.pattern = new RegExp(source, caseSensitive ? "gu" : "giu");
    } catch (error) {
      clearFind();
      return { current: 0, total: 0, error: error.message };
    }

    finder.ranges = collectMatches(finder.pattern);
    finder.index = Math.max(
      0,
      finder.ranges.findIndex((range) => range.getBoundingClientRect().bottom >= 0),
    );
    showMatches(true);
    return status();
  }

  // Moves to the next (step 1) or previous (step -1) match, wrapping around.
  function findStep(step) {
    const count = finder.ranges.length;
    if (count > 0) {
      finder.index = (finder.index + step + count) % count;
      showMatches(true);
    }
    return status();
  }

  function clearFind() {
    finder.pattern = null;
    finder.ranges = [];
    finder.index = -1;
    CSS.highlights?.clear();
  }

  // Re-runs the active search on a new render without moving the view.
  function refreshMatches() {
    finder.ranges = collectMatches(finder.pattern);
    finder.index = Math.min(finder.index, finder.ranges.length - 1);
    showMatches(false);
  }

  function status() {
    const total = finder.ranges.length;
    return { current: total > 0 ? finder.index + 1 : 0, total, error: null };
  }

  // Joins the visible text into one string (blocks separated by a newline)
  // and maps each regex match back to a Range over the text nodes, so a
  // match may span inline formatting such as "foo **bar**".
  function collectMatches(pattern) {
    const segments = [];
    let text = "";
    let lastBlock = null;

    const walker = document.createTreeWalker(root(), NodeFilter.SHOW_TEXT, {
      // KaTeX also emits a hidden MathML copy of every formula.
      acceptNode: (node) =>
        node.parentElement?.closest(".katex-mathml, style, script")
          ? NodeFilter.FILTER_REJECT
          : NodeFilter.FILTER_ACCEPT,
    });
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const block = node.parentElement.closest(BLOCKS);
      if (block !== lastBlock && text) text += "\n";
      lastBlock = block;
      segments.push({ node, start: text.length });
      text += node.data;
    }

    // Matches come in order, so the segment search only moves forward.
    const ranges = [];
    let segment = 0;
    for (const match of text.matchAll(pattern)) {
      if (match[0] === "") continue;
      const end = match.index + match[0].length;
      segment = locate(segments, segment, (s) => s.start <= match.index);
      const last = locate(segments, segment, (s) => s.start < end);

      const range = document.createRange();
      range.setStart(segments[segment].node, offset(segments[segment], match.index));
      range.setEnd(segments[last].node, offset(segments[last], end));
      ranges.push(range);
      segment = last;
    }
    return ranges;
  }

  // The last segment from `from` onwards whose start satisfies `before`.
  function locate(segments, from, before) {
    let index = from;
    while (index + 1 < segments.length && before(segments[index + 1])) index++;
    return index;
  }

  // Offset inside a segment's node; positions on the block separator
  // clamp to the end of the node.
  function offset(segment, position) {
    return Math.min(position - segment.start, segment.node.length);
  }

  // Paints all matches and the current one; optionally scrolls the current
  // match into the middle of the window when it is not already visible.
  function showMatches(scroll) {
    const current = finder.ranges[finder.index];

    // ponytail: without the Highlight API (WebKitGTK < 2.44) only the
    // current match is shown, as the selection.
    if (window.Highlight && CSS.highlights) {
      CSS.highlights.set("find", new Highlight(...finder.ranges));
      const highlight = current ? new Highlight(current) : new Highlight();
      highlight.priority = 1;
      CSS.highlights.set("find-current", highlight);
    } else if (current) {
      getSelection().removeAllRanges();
      getSelection().addRange(current);
    }

    if (!scroll || !current) return;
    const rect = current.getBoundingClientRect();
    if (rect.top < 0 || rect.bottom > window.innerHeight) {
      window.scrollBy(0, rect.top - window.innerHeight / 3);
    }
  }

  // Keeps the preview roughly aligned with the editor while typing.
  // ponytail: proportional scroll sync; drifts on documents with tall
  // diagrams. Upgrade path: map editor lines to heading offsets.
  function scrollToFraction(fraction) {
    const max = document.documentElement.scrollHeight - window.innerHeight;
    window.scrollTo(0, Math.max(0, max * fraction));
  }

  // Renders every comrak math node with KaTeX. Display math written as a
  // ```math fence arrives as <pre><code>; the <pre> is replaced so the
  // formula is not styled as a code block.
  function typesetMath() {
    for (const node of root().querySelectorAll("[data-math-style]")) {
      const displayMode = node.dataset.mathStyle === "display";
      const target = displayMode ? blockTarget(node) : node;
      katex.render(node.textContent, target, {
        displayMode,
        throwOnError: false,
        output: "htmlAndMathml",
      });
    }
  }

  // Replaces ```mermaid fences with Mermaid containers and renders them.
  // htmlLabels=false makes labels plain SVG <text> instead of HTML inside
  // <foreignObject>, which is what keeps them intact in exported PDFs.
  async function renderDiagrams() {
    const nodes = [];
    for (const code of root().querySelectorAll("pre > code.language-mermaid")) {
      const container = document.createElement("div");
      container.className = "mermaid";
      container.textContent = code.textContent;
      code.parentElement.replaceWith(container);
      nodes.push(container);
    }
    if (nodes.length === 0) return;

    mermaid.initialize({
      startOnLoad: false,
      securityLevel: "strict",
      theme: dark ? "dark" : "default",
      htmlLabels: false,
      flowchart: { htmlLabels: false },
    });
    await mermaid.run({ nodes, suppressErrors: true });
  }

  // Swaps a math node inside <pre> for a <div> so KaTeX renders into a block.
  function blockTarget(node) {
    const pre = node.parentElement;
    if (pre?.tagName !== "PRE") return node;
    const div = document.createElement("div");
    pre.replaceWith(div);
    return div;
  }

  // In-page anchors (#heading, footnotes) would otherwise resolve against
  // <base> and navigate away, so they scroll here instead. All other links
  // reach the Rust navigation policy.
  document.addEventListener("click", (event) => {
    const link = event.target.closest?.('a[href^="#"]');
    if (!link) return;
    event.preventDefault();
    const id = decodeURIComponent(link.getAttribute("href").slice(1));
    document.getElementById(id)?.scrollIntoView({ behavior: "smooth" });
  });

  window.lectern = { update, scrollToFraction, find, findStep, clearFind };
})();
