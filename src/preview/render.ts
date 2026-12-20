import katex from "katex";
import mermaid from "mermaid";

const katexOptions = {
  throwOnError: false,
  trust: false,
  strict: "warn" as const,
};

const mermaidOptions = {
  startOnLoad: false,
  securityLevel: "strict" as const,
};

let nextMermaidId = 0;
const absoluteUrlPattern = /^(?:[a-z][a-z\d+.-]*:|#)/i;

function encodePathComponent(component: string): string {
  return encodeURIComponent(component).replace(
    /%25([a-f\d]{2})/gi,
    "%$1",
  );
}

export function toMdassetUrl(tabId: string, source: string): string {
  if (absoluteUrlPattern.test(source) || source.startsWith("//")) {
    return source;
  }
  const suffixIndex = source.search(/[?#]/);
  const rawPath = suffixIndex < 0 ? source : source.slice(0, suffixIndex);
  const path = rawPath.startsWith("/") ? rawPath.slice(1) : rawPath;
  const suffix = suffixIndex < 0 ? "" : source.slice(suffixIndex);
  const encodedTabId = encodePathComponent(tabId);
  const encodedPath = path
    .split("/")
    .map(encodePathComponent)
    .join("/");
  return `mdasset://localhost/${encodedTabId}/${encodedPath}${suffix}`;
}

export function renderKatexToString(
  source: string,
  displayMode = false,
): string {
  return katex.renderToString(source, {
    ...katexOptions,
    output: "html",
    displayMode,
  });
}

export async function renderMermaidDiagram(
  source: string,
  id: string,
): Promise<string> {
  mermaid.initialize(mermaidOptions);
  const result = await mermaid.render(id, source);
  return result.svg;
}

export function renderMath(root: ParentNode): void {
  for (const element of root.querySelectorAll<HTMLElement>(
    "span.math-inline, div.math-display",
  )) {
    katex.render(element.textContent ?? "", element, {
      ...katexOptions,
      displayMode: element.classList.contains("math-display"),
    });
  }
}

export async function renderMermaid(root: ParentNode): Promise<void> {
  const blocks = root.querySelectorAll<HTMLElement>("pre.mermaid");
  for (const block of blocks) {
    const svg = await renderMermaidDiagram(
      block.textContent ?? "",
      `wlmd-mermaid-${nextMermaidId++}`,
    );
    block.insertAdjacentHTML("beforebegin", svg);
    block.remove();
  }
}

export async function renderPreview(
  container: HTMLElement,
  sanitizedHtml: string,
  tabId: string,
): Promise<void> {
  container.innerHTML = sanitizedHtml;
  for (const image of container.querySelectorAll<HTMLImageElement>("img[src]")) {
    const source = image.getAttribute("src");
    if (source !== null) {
      image.setAttribute("src", toMdassetUrl(tabId, source));
    }
  }
  renderMath(container);
  await renderMermaid(container);
}
