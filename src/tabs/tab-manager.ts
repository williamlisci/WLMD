import type { DocumentState } from "./document-state.ts";

export interface ManagedTab {
  readonly path: string;
  readonly state: DocumentState;
}

interface TabRecord {
  tab: ManagedTab;
  pathKey: string;
  dispose: () => void;
}

export interface AddTabResult {
  tab: ManagedTab;
  created: boolean;
}

function normalizePath(path: string): string {
  const normalized = path.replace(/\\/g, "/").replace(/\/+/g, "/");
  return normalized.toLocaleLowerCase("en-US");
}

export class TabManager {
  private readonly records = new Map<string, TabRecord>();
  private readonly pathToTabId = new Map<string, string>();
  private activeTabId: string | null = null;

  get tabs(): readonly ManagedTab[] {
    return Array.from(this.records.values(), ({ tab }) => tab);
  }

  get activeTab(): ManagedTab | null {
    return this.activeTabId ? this.records.get(this.activeTabId)?.tab ?? null : null;
  }

  add(
    path: string,
    state: DocumentState,
    dispose: () => void,
  ): AddTabResult {
    const pathKey = normalizePath(path);
    const existingId =
      this.pathToTabId.get(pathKey) ??
      (this.records.has(state.tabId) ? state.tabId : undefined);
    if (existingId) {
      const existing = this.records.get(existingId);
      if (existing) {
        this.pathToTabId.set(pathKey, existingId);
        this.activeTabId = existingId;
        return { tab: existing.tab, created: false };
      }
    }

    const tab: ManagedTab = { path, state };
    this.records.set(state.tabId, { tab, pathKey, dispose });
    this.pathToTabId.set(pathKey, state.tabId);
    this.activeTabId = state.tabId;
    return { tab, created: true };
  }

  activate(tabId: string): boolean {
    if (!this.records.has(tabId)) {
      return false;
    }
    this.activeTabId = tabId;
    return true;
  }

  close(tabId: string): void {
    const record = this.records.get(tabId);
    if (!record) {
      return;
    }
    this.records.delete(tabId);
    for (const [pathKey, existingId] of this.pathToTabId) {
      if (existingId === tabId) {
        this.pathToTabId.delete(pathKey);
      }
    }
    if (this.activeTabId === tabId) {
      const remainingIds = Array.from(this.records.keys());
      this.activeTabId = remainingIds[remainingIds.length - 1] ?? null;
    }

    const { state } = record.tab;
    state.renderController?.abort();
    state.renderController = null;
    state.cachedHtml = "";
    state.anchorTable = [];
    state.resizeObserver?.disconnect();
    state.resizeObserver = null;
    record.dispose();
  }
}
