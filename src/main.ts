import { invoke } from "@tauri-apps/api/core";
import { createMarkdownEditor, type MarkdownEditor } from "./editor/editor.ts";
import { renderPreview } from "./preview/render.ts";
import {
  invokeWithAbort,
  LivePreview,
  type RenderRequest,
  type RenderResponse,
} from "./preview/live-preview.ts";
import { SplitView, type ViewMode } from "./split/split-view.ts";
import {
  createDocumentState,
  recordDocumentSave,
  type DocumentState,
} from "./tabs/document-state.ts";
import "./styles.css";

interface OpenDocumentResponse {
  tab_id: string;
  content: string;
  html: string;
  hash: string;
  line_ending: "Lf" | "Crlf" | "Cr";
  has_bom: boolean;
  doc_version: number;
}

interface SaveDocumentResponse {
  new_hash: string;
  line_ending: "Lf" | "Crlf" | "Cr";
  has_bom: boolean;
}

interface CommandConflict {
  kind: "conflict";
  disk_hash: string;
  disk_line_ending: string;
  disk_has_bom: boolean;
}

function requiredElement<T extends HTMLElement>(selector: string): T {
  const element = document.querySelector<T>(selector);
  if (!element) {
    throw new Error(`Missing required application element: ${selector}`);
  }
  return element;
}

requiredElement("#toolbar");
const root = requiredElement<HTMLElement>("#workspace");
const editorPane = requiredElement<HTMLElement>("#editor-pane");
const previewPane = requiredElement<HTMLElement>("#preview-pane");
const status = requiredElement<HTMLElement>("#document-status");
const openButton = document.querySelector<HTMLButtonElement>("#open-file");
const saveButton = document.querySelector<HTMLButtonElement>("#save-file");
const modeButton = document.querySelector<HTMLButtonElement>("#toggle-view");

let documentState: DocumentState | null = null;
let editor: MarkdownEditor | null = null;
let livePreview: LivePreview | null = null;

const splitView = new SplitView(root, editorPane, previewPane, (mode) => {
  if (mode !== "preview") {
    requestAnimationFrame(() => editor?.view.requestMeasure());
  }
  updateModeLabel(mode);
});

function updateModeLabel(mode: ViewMode): void {
  if (modeButton) {
    modeButton.textContent = `View: ${mode}`;
    modeButton.setAttribute("aria-label", `View mode: ${mode}`);
  }
}

function updateStatus(): void {
  status.textContent = documentState
    ? `${documentState.dirty ? "Modified" : "Saved"} · v${documentState.docVersion}`
    : "No file open";
}

function setError(error: unknown): void {
  const message =
    error instanceof Error ? error.message : JSON.stringify(error);
  status.textContent = `Error: ${message}`;
  console.error(error);
}

function capturePreviewLine(): number {
  if (!documentState) {
    return 1;
  }
  const previewRect = previewPane.getBoundingClientRect();
  const blocks = previewPane.querySelectorAll<HTMLElement>("[data-source-line]");
  for (const block of blocks) {
    if (block.getBoundingClientRect().bottom >= previewRect.top) {
      const line = Number(block.dataset.sourceLine);
      if (Number.isFinite(line)) {
        return line;
      }
    }
  }
  return documentState.previewAnchorLine;
}

function restorePreviewLine(line: number): void {
  if (!documentState) {
    return;
  }
  const blocks = Array.from(
    previewPane.querySelectorAll<HTMLElement>("[data-source-line]"),
  );
  const exact = blocks.find((block) => Number(block.dataset.sourceLine) === line);
  const target =
    exact ??
    blocks.reduce<HTMLElement | null>((nearest, block) => {
      if (!nearest) {
        return block;
      }
      const distance = Math.abs(Number(block.dataset.sourceLine) - line);
      const nearestDistance = Math.abs(
        Number(nearest.dataset.sourceLine) - line,
      );
      return distance < nearestDistance ? block : nearest;
    }, null);
  if (target) {
    const paneTop = previewPane.getBoundingClientRect().top;
    previewPane.scrollTop += target.getBoundingClientRect().top - paneTop;
    documentState.previewAnchorLine = Number(target.dataset.sourceLine);
  }
}

async function applyPreviewResponse(
  response: RenderResponse,
  isCurrent: () => boolean,
): Promise<void> {
  if (!documentState) {
    return;
  }
  const anchorLine = capturePreviewLine();
  const staging = document.createElement("div");
  await renderPreview(staging, response.html, documentState.tabId);
  if (!isCurrent()) {
    return;
  }
  previewPane.replaceChildren(...Array.from(staging.childNodes));
  restorePreviewLine(anchorLine);
}

function disposeCurrentDocument(): void {
  livePreview?.dispose();
  livePreview = null;
  editor?.destroy();
  editor = null;
  if (documentState) {
    documentState.resizeObserver?.disconnect();
    void invoke("close_tab", { tabId: documentState.tabId }).catch(setError);
  }
  documentState = null;
  editorPane.replaceChildren();
  previewPane.replaceChildren();
}

async function openFile(): Promise<void> {
  const path = window.prompt("Enter the full path to a Markdown file:");
  if (!path?.trim()) {
    return;
  }
  if (documentState?.dirty && !window.confirm("Discard unsaved changes?")) {
    return;
  }

  try {
    const opened = await invoke<OpenDocumentResponse>("open_file", { path });
    if (opened.tab_id === documentState?.tabId) {
      return;
    }
    disposeCurrentDocument();
    documentState = createDocumentState(opened);
    await renderPreview(previewPane, opened.html, opened.tab_id);
    documentState.cachedHtml = opened.html;
    livePreview = new LivePreview(
      documentState,
      (request: RenderRequest, signal: AbortSignal) =>
        invokeWithAbort(
          () =>
            invoke<RenderResponse>("render_markdown", {
              tabId: request.tab_id,
              requestId: request.request_id,
              docVersion: request.doc_version,
              content: request.content,
            }),
          signal,
        ),
      applyPreviewResponse,
      { onError: setError },
    );
    editor = createMarkdownEditor(editorPane, documentState, (content) => {
      livePreview?.update(content);
      updateStatus();
    });
    updateStatus();
  } catch (error) {
    setError(error);
  }
}

async function saveFile(): Promise<void> {
  if (!documentState) {
    return;
  }
  const savedDocVersion = documentState.docVersion;
  try {
    const saved = await invoke<SaveDocumentResponse>("save_file", {
      tabId: documentState.tabId,
      content: documentState.content,
      expectedHash: documentState.hash,
    });
    recordDocumentSave(documentState, savedDocVersion, saved);
    updateStatus();
  } catch (error) {
    const conflict = error as Partial<CommandConflict>;
    if (conflict.kind === "conflict") {
      status.textContent = `Conflict: file changed on disk (${conflict.disk_hash ?? "unknown hash"}).`;
      return;
    }
    setError(error);
  }
}

openButton?.addEventListener("click", () => void openFile());
saveButton?.addEventListener("click", () => void saveFile());
modeButton?.addEventListener("click", () => splitView.cycleMode());
window.addEventListener("beforeunload", disposeCurrentDocument);
updateModeLabel("split");
updateStatus();
