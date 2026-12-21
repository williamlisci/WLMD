import type { ScrollAnchor } from "../scrollsync/scroll-sync.ts";

export type LineEnding = "Lf" | "Crlf" | "Cr";

export interface DocumentState {
  readonly tabId: string;
  content: string;
  hash: string;
  dirty: boolean;
  lineEnding: LineEnding;
  hasBom: boolean;
  docVersion: number;
  nextRequestId: number;
  lastAppliedRequestId: number;
  renderController: AbortController | null;
  cachedHtml: string;
  previewAnchorLine: number;
  anchorTable: ScrollAnchor[];
  resizeObserver: ResizeObserver | null;
}

export function createDocumentState(document: {
  tab_id: string;
  content: string;
  hash: string;
  line_ending: LineEnding;
  has_bom: boolean;
  doc_version: number;
  html?: string;
}): DocumentState {
  return {
    tabId: document.tab_id,
    content: document.content,
    hash: document.hash,
    dirty: false,
    lineEnding: document.line_ending,
    hasBom: document.has_bom,
    docVersion: document.doc_version,
    nextRequestId: 0,
    lastAppliedRequestId: 0,
    renderController: null,
    cachedHtml: document.html ?? "",
    previewAnchorLine: 1,
    anchorTable: [],
    resizeObserver: null,
  };
}

export function updateDocumentContent(
  state: DocumentState,
  content: string,
): void {
  if (state.content === content) {
    return;
  }
  state.content = content;
  state.docVersion += 1;
  state.dirty = true;
}

export function recordDocumentSave(
  state: DocumentState,
  savedDocVersion: number,
  response: {
    new_hash: string;
    line_ending: LineEnding;
    has_bom: boolean;
  },
): void {
  state.hash = response.new_hash;
  state.lineEnding = response.line_ending;
  state.hasBom = response.has_bom;
  if (state.docVersion === savedDocVersion) {
    state.dirty = false;
  }
}
