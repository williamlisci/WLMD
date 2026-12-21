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

export function createMermaidContainer(
  block: HTMLElement,
  svg: string,
): HTMLDivElement {
  const container = block.ownerDocument.createElement("div");
  container.className = "mermaid-diagram";
  for (const attribute of ["data-source-line", "data-source-end"]) {
    const value = block.getAttribute(attribute);
    if (value !== null) {
      container.setAttribute(attribute, value);
    }
  }
  container.innerHTML = svg;
  return container;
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
    block.replaceWith(createMermaidContainer(block, svg));
  }
}

function waitForImage(image: HTMLImageElement): Promise<void> {
  if (image.complete) {
    return Promise.resolve();
  }
  return new Promise((resolve) => {
    const finish = (): void => {
      image.removeEventListener("load", finish);
      image.removeEventListener("error", finish);
      resolve();
    };
    image.addEventListener("load", finish, { once: true });
    image.addEventListener("error", finish, { once: true });
    if (image.complete) {
      finish();
    }
  });
}

export async function renderPreview(
  container: HTMLElement,
  sanitizedHtml: string,
  tabId: string,
  isCurrent: () => boolean = () => true,
): Promise<boolean> {
  const staging = container.ownerDocument.createElement("div");
  staging.innerHTML = sanitizedHtml;
  for (const image of staging.querySelectorAll<HTMLImageElement>("img[src]")) {
    const source = image.getAttribute("src");
    if (source !== null) {
      image.setAttribute("src", toMdassetUrl(tabId, source));
    }
  }
  renderMath(staging);
  await renderMermaid(staging);
  if (!isCurrent()) {
    return false;
  }
  container.replaceChildren(...Array.from(staging.childNodes));
  await Promise.all(
    Array.from(container.querySelectorAll<HTMLImageElement>("img[src]")).map(
      waitForImage,
    ),
  );
  return true;
}
