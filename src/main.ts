import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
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
  ScrollSync,
} from "./scrollsync/scroll-sync.ts";
import {
  createDocumentState,
  recordDocumentSave,
  updateDocumentContent,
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

interface ExternalFileChange {
  tab_id: string;
  exists: boolean;
  disk_hash: string | null;
}

interface DiskVersionResponse {
  content: string;
  hash: string;
  line_ending: "Lf" | "Crlf" | "Cr";
  has_bom: boolean;
}

interface ReloadedDocumentResponse extends DiskVersionResponse {
  tab_id: string;
  doc_version: number;
  html: string;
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
let scrollSync: ScrollSync | null = null;
let applyingExternalReload = false;
let unlistenExternalFileChange: (() => void) | null = null;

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

async function applyPreviewResponse(
  response: RenderResponse,
  isCurrent: () => boolean,
): Promise<void> {
  if (!documentState) {
    return;
  }
  const staging = document.createElement("div");
  await renderPreview(staging, response.html, documentState.tabId);
  if (!isCurrent()) {
    return;
  }
  previewPane.replaceChildren(...Array.from(staging.childNodes));
  scrollSync?.refresh();
}

function disposeCurrentDocument(): void {
  livePreview?.dispose();
  livePreview = null;
  scrollSync?.dispose();
  scrollSync = null;
  editor?.destroy();
  editor = null;
  if (documentState) {
    void invoke("close_tab", { tabId: documentState.tabId }).catch(setError);
  }
  documentState = null;
  editorPane.replaceChildren();
  previewPane.replaceChildren();
}

async function applyDiskVersion(
  response: ReloadedDocumentResponse,
): Promise<void> {
  const current = documentState;
  if (!current || response.tab_id !== current.tabId) {
    return;
  }
  current.content = response.content;
  current.hash = response.hash;
  current.lineEnding = response.line_ending;
  current.hasBom = response.has_bom;
  current.docVersion = response.doc_version;
  current.dirty = false;
  current.cachedHtml = response.html;

  applyingExternalReload = true;
  try {
    const view = editor?.view;
    if (view) {
      view.dispatch({
        changes: {
          from: 0,
          to: view.state.doc.length,
          insert: response.content,
        },
      });
    }
  } finally {
    applyingExternalReload = false;
  }
  await renderPreview(previewPane, response.html, response.tab_id);
  if (documentState !== current) {
    return;
  }
  scrollSync?.refresh();
  updateStatus();
}

async function reloadFromDisk(): Promise<void> {
  const current = documentState;
  if (!current) {
    return;
  }
  const loaded = await invoke<ReloadedDocumentResponse>("reload_file", {
    tabId: current.tabId,
  });
  await applyDiskVersion(loaded);
}

function showExternalConflict(
  change: ExternalFileChange,
  current: DocumentState,
): void {
  const dialog = document.createElement("dialog");
  dialog.className = "conflict-dialog";
  const title = document.createElement("h2");
  title.textContent = "File changed on disk";
  const message = document.createElement("p");
  message.textContent = change.exists
    ? "The disk version differs from your editor buffer."
    : "The file was removed from disk.";

  const choices = document.createElement("div");
  choices.className = "conflict-actions";
  const reloadButton = document.createElement("button");
  reloadButton.type = "button";
  reloadButton.textContent = "Reload from disk";
  reloadButton.disabled = !change.exists;
  reloadButton.addEventListener("click", () => {
    dialog.close();
    void reloadFromDisk().catch(setError);
  });

  const keepButton = document.createElement("button");
  keepButton.type = "button";
  keepButton.textContent = "Keep my version";
  keepButton.addEventListener("click", () => {
    if (change.disk_hash) {
      current.hash = change.disk_hash;
    }
    current.dirty = true;
    dialog.close();
    if (change.disk_hash) {
      void saveFile();
    } else {
      status.textContent = "File was removed; your version remains unsaved.";
    }
  });

  const compareButton = document.createElement("button");
  compareButton.type = "button";
  compareButton.textContent = "View differences";
  const comparison = document.createElement("div");
  comparison.className = "conflict-comparison";
  comparison.hidden = true;
  compareButton.addEventListener("click", async () => {
    comparison.hidden = false;
    comparison.replaceChildren();
    const localColumn = document.createElement("section");
    const localTitle = document.createElement("h3");
    localTitle.textContent = "Your version";
    const localText = document.createElement("pre");
    localText.textContent = current.content;
    localColumn.append(localTitle, localText);
    const diskColumn = document.createElement("section");
    const diskTitle = document.createElement("h3");
    diskTitle.textContent = "Disk version";
    const diskText = document.createElement("pre");
    diskText.textContent = change.exists ? "Loading disk version..." : "(file removed)";
    diskColumn.append(diskTitle, diskText);
    comparison.append(localColumn, diskColumn);
    if (change.exists) {
      try {
        const disk = await invoke<DiskVersionResponse>("read_external_file", {
          tabId: current.tabId,
        });
        diskText.textContent = disk.content;
      } catch (error) {
        diskText.textContent = `Unable to read disk version: ${String(error)}`;
      }
    }
  });

  const closeButton = document.createElement("button");
  closeButton.type = "button";
  closeButton.textContent = "Close";
  closeButton.addEventListener("click", () => dialog.close());
  choices.append(reloadButton, keepButton, compareButton, closeButton);
  dialog.append(title, message, choices, comparison);
  dialog.addEventListener("close", () => dialog.remove(), { once: true });
  document.body.append(dialog);
  dialog.showModal();
}

async function handleExternalFileChange(change: ExternalFileChange): Promise<void> {
  const current = documentState;
  if (
    !current ||
    change.tab_id !== current.tabId ||
    (change.disk_hash !== null && change.disk_hash === current.hash)
  ) {
    return;
  }
  if (!current.dirty && change.exists) {
    await reloadFromDisk();
    return;
  }
  showExternalConflict(change, current);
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
      if (!applyingExternalReload && documentState) {
        updateDocumentContent(documentState, content);
        livePreview?.update(content);
      }
      updateStatus();
    });
    const view = editor.view;
    scrollSync = new ScrollSync(
      {
        scrollElement: view.scrollDOM,
        getSourcePosition: () => {
          const block = view.lineBlockAtHeight(view.scrollDOM.scrollTop);
          const line = view.state.doc.lineAt(block.from);
          const height = block.bottom - block.top;
          const progress =
            height > 0
              ? Math.max(
                  0,
                  Math.min(1, (view.scrollDOM.scrollTop - block.top) / height),
                )
              : 0;
          return Math.min(
            view.state.doc.lines,
            line.number + progress,
          );
        },
        scrollToSourcePosition: (sourcePosition) => {
          const lineNumber = Math.max(
            1,
            Math.min(view.state.doc.lines, Math.floor(sourcePosition)),
          );
          const line = view.state.doc.line(lineNumber);
          const block = view.lineBlockAt(line.from);
          const progress =
            lineNumber < view.state.doc.lines
              ? Math.max(0, Math.min(1, sourcePosition - lineNumber))
              : 0;
          view.scrollDOM.scrollTop =
            block.top + progress * (block.bottom - block.top);
        },
      },
      previewPane,
      documentState,
    );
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
      await handleExternalFileChange({
        tab_id: documentState.tabId,
        exists: true,
        disk_hash: conflict.disk_hash ?? null,
      });
      return;
    }
    setError(error);
  }
}

openButton?.addEventListener("click", () => void openFile());
saveButton?.addEventListener("click", () => void saveFile());
modeButton?.addEventListener("click", () => splitView.cycleMode());
window.addEventListener("beforeunload", disposeCurrentDocument);
void listen<ExternalFileChange>("external-file-change", ({ payload }) => {
  void handleExternalFileChange(payload).catch(setError);
})
  .then((unlisten) => {
    unlistenExternalFileChange = unlisten;
  })
  .catch(setError);
window.addEventListener("beforeunload", () => unlistenExternalFileChange?.());
updateModeLabel("split");
updateStatus();
