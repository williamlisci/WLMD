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
import { ScrollSync } from "./scrollsync/scroll-sync.ts";
import { SplitView, type ViewMode } from "./split/split-view.ts";
import {
  createDocumentState,
  recordDocumentSave,
  updateDocumentContent,
} from "./tabs/document-state.ts";
import { TabManager, type ManagedTab } from "./tabs/tab-manager.ts";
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

interface DocumentRuntime {
  readonly tab: ManagedTab;
  readonly surface: HTMLElement;
  readonly editorPane: HTMLElement;
  readonly previewPane: HTMLElement;
  readonly selectButton: HTMLButtonElement;
  readonly closeButton: HTMLButtonElement;
  editor: MarkdownEditor | null;
  livePreview: LivePreview | null;
  scrollSync: ScrollSync | null;
  splitView: SplitView;
  applyingExternalReload: boolean;
}

function requiredElement<T extends HTMLElement>(selector: string): T {
  const element = document.querySelector<T>(selector);
  if (!element) {
    throw new Error(`Missing required application element: ${selector}`);
  }
  return element;
}

requiredElement("#toolbar");
const workspace = requiredElement<HTMLElement>("#workspace");
const tabStrip = requiredElement<HTMLElement>("#tab-strip");
const status = requiredElement<HTMLElement>("#document-status");
const openButton = document.querySelector<HTMLButtonElement>("#open-file");
const saveButton = document.querySelector<HTMLButtonElement>("#save-file");
const modeButton = document.querySelector<HTMLButtonElement>("#toggle-view");

const tabs = new TabManager();
const runtimes = new Map<string, DocumentRuntime>();
let unlistenExternalFileChange: (() => void) | null = null;
let currentMode: ViewMode = "split";

function activeRuntime(): DocumentRuntime | null {
  const tab = tabs.activeTab;
  return tab ? runtimes.get(tab.state.tabId) ?? null : null;
}

function updateModeLabel(mode: ViewMode): void {
  currentMode = mode;
  if (modeButton) {
    modeButton.textContent = `View: ${mode}`;
    modeButton.setAttribute("aria-label", `View mode: ${mode}`);
  }
}

function updateStatus(): void {
  const state = tabs.activeTab?.state;
  status.textContent = state
    ? `${state.dirty ? "Modified" : "Saved"} · v${state.docVersion}`
    : "No file open";
}

function setError(error: unknown): void {
  const message = error instanceof Error ? error.message : JSON.stringify(error);
  status.textContent = `Error: ${message}`;
  console.error(error);
}

function setActiveTab(tabId: string): void {
  if (!tabs.activate(tabId)) {
    return;
  }
  for (const [id, runtime] of runtimes) {
    const active = id === tabId;
    runtime.surface.hidden = !active;
    runtime.selectButton.setAttribute("aria-selected", String(active));
  }
  const runtime = runtimes.get(tabId);
  if (runtime) {
    runtime.splitView.setMode(currentMode);
    updateModeLabel(currentMode);
    if (currentMode !== "preview") {
      requestAnimationFrame(() => runtime.editor?.view.requestMeasure());
    }
  }
  updateStatus();
}

function disposeRuntime(runtime: DocumentRuntime): void {
  runtime.livePreview?.dispose();
  runtime.livePreview = null;
  runtime.scrollSync?.dispose();
  runtime.scrollSync = null;
  runtime.editor?.destroy();
  runtime.editor = null;
  runtime.surface.remove();
  runtime.selectButton.parentElement?.remove();
  runtimes.delete(runtime.tab.state.tabId);
  void invoke("close_tab", { tabId: runtime.tab.state.tabId }).catch(setError);
}

function createRuntime(tab: ManagedTab, html: string): DocumentRuntime {
  const surface = document.createElement("section");
  surface.className = "tab-workspace";
  surface.dataset.viewMode = currentMode;
  surface.hidden = true;
  const editorPane = document.createElement("section");
  editorPane.className = "pane editor-pane";
  editorPane.setAttribute("aria-label", "Markdown editor");
  const previewPane = document.createElement("section");
  previewPane.className = "pane preview-pane";
  previewPane.setAttribute("aria-label", "Markdown preview");
  surface.append(editorPane, previewPane);
  workspace.append(surface);

  const tabItem = document.createElement("div");
  tabItem.className = "tab-item";
  const selectButton = document.createElement("button");
  selectButton.className = "tab-select";
  selectButton.type = "button";
  const pathParts = tab.path.split(/[\\/]/);
  selectButton.textContent = pathParts[pathParts.length - 1] || tab.path;
  selectButton.setAttribute("role", "tab");
  selectButton.addEventListener("click", () => setActiveTab(tab.state.tabId));
  const closeButton = document.createElement("button");
  closeButton.className = "tab-close";
  closeButton.type = "button";
  closeButton.textContent = "×";
  closeButton.setAttribute("aria-label", `Close ${selectButton.textContent}`);
  closeButton.addEventListener("click", () => {
    void closeTab(tab.state.tabId);
  });
  tabItem.append(selectButton, closeButton);
  tabStrip.append(tabItem);

  const splitView = new SplitView(surface, editorPane, previewPane, updateModeLabel);
  const runtime: DocumentRuntime = {
    tab,
    surface,
    editorPane,
    previewPane,
    selectButton,
    closeButton,
    editor: null,
    livePreview: null,
    scrollSync: null,
    splitView,
    applyingExternalReload: false,
  };
  runtimes.set(tab.state.tabId, runtime);

  void renderPreview(previewPane, html, tab.state.tabId).then(() => {
    runtime.scrollSync?.refresh();
  }).catch(setError);

  runtime.livePreview = new LivePreview(
    tab.state,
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
    async (response, isCurrent) => {
      const staging = document.createElement("div");
      await renderPreview(staging, response.html, tab.state.tabId);
      if (!isCurrent()) {
        return;
      }
      previewPane.replaceChildren(...Array.from(staging.childNodes));
      runtime.scrollSync?.refresh();
    },
    { onError: setError },
  );
  runtime.editor = createMarkdownEditor(editorPane, tab.state, (content) => {
    if (!runtime.applyingExternalReload) {
      updateDocumentContent(tab.state, content);
      runtime.livePreview?.update(content);
    }
    if (tabs.activeTab?.state.tabId === tab.state.tabId) {
      updateStatus();
    }
  });
  const view = runtime.editor.view;
  runtime.scrollSync = new ScrollSync(
    {
      scrollElement: view.scrollDOM,
      getSourcePosition: () => {
        const block = view.lineBlockAtHeight(view.scrollDOM.scrollTop);
        const line = view.state.doc.lineAt(block.from);
        const height = block.bottom - block.top;
        const progress =
          height > 0
            ? Math.max(0, Math.min(1, (view.scrollDOM.scrollTop - block.top) / height))
            : 0;
        return Math.min(view.state.doc.lines, line.number + progress);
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
    tab.state,
  );
  return runtime;
}

async function openFile(): Promise<void> {
  const path = window.prompt("Enter the full path to a Markdown file:");
  if (!path?.trim()) {
    return;
  }
  try {
    const opened = await invoke<OpenDocumentResponse>("open_file", { path });
    const state = createDocumentState(opened);
    const added = tabs.add(path, state, () => {
      const runtime = runtimes.get(opened.tab_id);
      if (runtime) {
        disposeRuntime(runtime);
      } else {
        void invoke("close_tab", { tabId: opened.tab_id }).catch(setError);
      }
    });
    if (!added.created) {
      setActiveTab(added.tab.state.tabId);
      return;
    }
    createRuntime(added.tab, opened.html);
    setActiveTab(added.tab.state.tabId);
  } catch (error) {
    setError(error);
  }
}

async function closeTab(tabId: string): Promise<void> {
  const tab = tabs.tabs.find((item) => item.state.tabId === tabId);
  if (!tab) {
    return;
  }
  if (tab.state.dirty && !window.confirm("Discard unsaved changes?")) {
    return;
  }
  tabs.close(tabId);
  const active = tabs.activeTab;
  if (active) {
    setActiveTab(active.state.tabId);
  } else {
    updateStatus();
  }
}

async function reloadFromDisk(tabId: string): Promise<void> {
  const runtime = runtimes.get(tabId);
  if (!runtime) {
    return;
  }
  const loaded = await invoke<ReloadedDocumentResponse>("reload_file", { tabId });
  const state = runtime.tab.state;
  state.content = loaded.content;
  state.hash = loaded.hash;
  state.lineEnding = loaded.line_ending;
  state.hasBom = loaded.has_bom;
  state.docVersion = loaded.doc_version;
  state.dirty = false;
  state.cachedHtml = loaded.html;
  state.content = loaded.content;
  const view = runtime.editor?.view;
  if (view) {
    runtime.applyingExternalReload = true;
    try {
      view.dispatch({
        changes: {
          from: 0,
          to: view.state.doc.length,
          insert: loaded.content,
        },
      });
    } finally {
      runtime.applyingExternalReload = false;
    }
  }
  await renderPreview(runtime.previewPane, loaded.html, tabId);
  runtime.scrollSync?.refresh();
  if (tabs.activeTab?.state.tabId === tabId) {
    updateStatus();
  }
}

function showExternalConflict(change: ExternalFileChange, tab: ManagedTab): void {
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
    void reloadFromDisk(tab.state.tabId).catch(setError);
  });

  const keepButton = document.createElement("button");
  keepButton.type = "button";
  keepButton.textContent = "Keep my version";
  keepButton.addEventListener("click", () => {
    if (change.disk_hash) {
      tab.state.hash = change.disk_hash;
    }
    tab.state.dirty = true;
    dialog.close();
    if (change.disk_hash) {
      void saveFile(tab.state.tabId);
    } else if (tabs.activeTab?.state.tabId === tab.state.tabId) {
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
    localText.textContent = tab.state.content;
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
          tabId: tab.state.tabId,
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
  const tab = tabs.tabs.find((item) => item.state.tabId === change.tab_id);
  if (
    !tab ||
    (change.disk_hash !== null && change.disk_hash === tab.state.hash)
  ) {
    return;
  }
  if (!tab.state.dirty && change.exists) {
    await reloadFromDisk(change.tab_id);
    return;
  }
  showExternalConflict(change, tab);
}

async function saveFile(tabId = tabs.activeTab?.state.tabId): Promise<void> {
  if (!tabId) {
    return;
  }
  const tab = tabs.tabs.find((item) => item.state.tabId === tabId);
  if (!tab) {
    return;
  }
  const state = tab.state;
  const savedDocVersion = state.docVersion;
  try {
    const saved = await invoke<SaveDocumentResponse>("save_file", {
      tabId,
      content: state.content,
      expectedHash: state.hash,
    });
    recordDocumentSave(state, savedDocVersion, saved);
    if (tabs.activeTab?.state.tabId === tabId) {
      updateStatus();
    }
  } catch (error) {
    const conflict = error as Partial<CommandConflict>;
    if (conflict.kind === "conflict") {
      await handleExternalFileChange({
        tab_id: tabId,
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
modeButton?.addEventListener("click", () => activeRuntime()?.splitView.cycleMode());
window.addEventListener("beforeunload", () => {
  for (const tab of [...tabs.tabs]) {
    tabs.close(tab.state.tabId);
  }
  unlistenExternalFileChange?.();
});
void listen<ExternalFileChange>("external-file-change", ({ payload }) => {
  void handleExternalFileChange(payload).catch(setError);
})
  .then((unlisten) => {
    unlistenExternalFileChange = unlisten;
  })
  .catch(setError);
updateModeLabel(currentMode);
updateStatus();
