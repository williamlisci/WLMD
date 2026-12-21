import assert from "node:assert/strict";
import test from "node:test";

import {
  createMermaidContainer,
  renderKatexToString,
  renderMermaidDiagram,
  renderPreview,
  toMdassetUrl,
} from "../src/preview/render.ts";
import mermaid from "mermaid";

test("KaTeX renders an inline formula to the golden HTML", () => {
  assert.equal(
    renderKatexToString("x^2"),
    '<span class="katex"><span class="katex-html" aria-hidden="true"><span class="katex-base"><span class="katex-strut" style="height:0.8141em;"></span><span class="mord"><span class="mord mathnormal">x</span><span class="msupsub"><span class="vlist-t"><span class="vlist-r"><span class="vlist" style="height:0.8141em;"><span style="top:-3.063em;margin-right:0.05em;"><span class="pstrut" style="height:2.7em;"></span><span class="katex-sizing reset-size6 size3 mtight"><span class="mord mtight">2</span></span></span></span></span></span></span></span></span></span></span>',
  );
});

test("KaTeX renders display math and does not trust HTML-producing macros", () => {
  assert.ok(renderKatexToString("\\frac{1}{2}", true).includes("katex-display"));
  assert.ok(!renderKatexToString("\\href{https://example.test}{link}").includes("<a "));
});

test("local image URLs are encoded as mdasset paths", () => {
  assert.equal(
    toMdassetUrl("tab-1", "images/figure one%20.png"),
    "mdasset://localhost/tab-1/images/figure%20one%20.png",
  );
  assert.equal(
    toMdassetUrl("tab-1", "https://example.test/image.png"),
    "https://example.test/image.png",
  );
  assert.equal(
    toMdassetUrl("tab-1", "/images/figure.png"),
    "mdasset://localhost/tab-1/images/figure.png",
  );
});

test("Mermaid renders a strict flowchart to the golden SVG geometry", async () => {
  const initialize = mermaid.initialize;
  let configuration;
  mermaid.initialize = (options) => {
    configuration = options;
    initialize(options);
  };
  let svg;
  try {
    svg = await renderMermaidDiagram("flowchart TD\n A-->B", "golden");
  } finally {
    mermaid.initialize = initialize;
  }
  assert.deepEqual(configuration, {
    startOnLoad: false,
    securityLevel: "strict",
  });
  assert.ok(
    svg.startsWith(
      '<svg xmlns="http://www.w3.org/2000/svg" id="golden" class="mermaid mermaid-flowchart" viewBox="0 0 168 147" width="100%" role="img" aria-roledescription="flowchart" data-mermaid-version="13.0.0"',
    ),
  );
  assert.ok(
    svg.includes(
      '<path d="M84,48.1L84,84.6" fill="none"/><path class="marker" d="M84,94.1L77.61,83.6L90.39,83.6Z"',
    ),
  );
  assert.ok(
    svg.includes(
      '<text x="0" y="4.62" text-anchor="middle">A</text></g><g class="node default" data-id="B"',
    ),
  );
  assert.ok(svg.includes('<text x="0" y="4.62" text-anchor="middle">B</text>'));
  assert.ok(svg.endsWith("</svg>"));
});

test("Mermaid containers retain source-line anchors after replacing the code block", () => {
  const attributes = new Map([
    ["data-source-line", "12"],
    ["data-source-end", "37"],
  ]);
  const container = {
    setAttribute(name, value) {
      this.attributes.set(name, value);
    },
    getAttribute(name) {
      return this.attributes.get(name) ?? null;
    },
    attributes: new Map(),
  };
  const block = {
    ownerDocument: {
      createElement(tagName) {
        assert.equal(tagName, "div");
        return container;
      },
    },
    getAttribute(name) {
      return attributes.get(name) ?? null;
    },
  };

  const rendered = createMermaidContainer(block, "<svg></svg>");

  assert.equal(rendered.className, "mermaid-diagram");
  assert.equal(rendered.getAttribute("data-source-line"), "12");
  assert.equal(rendered.getAttribute("data-source-end"), "37");
  assert.equal(rendered.innerHTML, "<svg></svg>");
});

function createPreviewContainer(initialHtml) {
  const ownerDocument = {
    createElement() {
      return {
        ownerDocument,
        childNodes: [],
        querySelectorAll() {
          return [];
        },
        set innerHTML(value) {
          this.childNodes = [value];
        },
      };
    },
  };
  return {
    ownerDocument,
    childNodes: [initialHtml],
    querySelectorAll() {
      return [];
    },
    replaceChildren(...children) {
      this.childNodes = children;
    },
  };
}

test("stale asynchronous preview rendering cannot replace current content", async () => {
  const container = createPreviewContainer("current");
  let current = true;
  const rendering = renderPreview(
    container,
    "<p>stale</p>",
    "tab-1",
    () => current,
  );
  current = false;

  assert.equal(await rendering, false);
  assert.deepEqual(container.childNodes, ["current"]);
});

test("preview rendering commits only after processing has completed", async () => {
  const container = createPreviewContainer("old");

  assert.equal(
    await renderPreview(container, "<p>new</p>", "tab-1"),
    true,
  );
  assert.deepEqual(container.childNodes, ["<p>new</p>"]);
});
