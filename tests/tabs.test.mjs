import assert from "node:assert/strict";
import test from "node:test";

import { TabManager } from "../src/tabs/tab-manager.ts";
import { ScrollSync } from "../src/scrollsync/scroll-sync.ts";
import { createDocumentState } from "../src/tabs/document-state.ts";

class FakeElement {
  constructor() {
    this.listeners = new Map();
    this.blocks = [];
    this.scrollTop = 0;
  }

  addEventListener(type, listener) {
    const listeners = this.listeners.get(type) ?? new Set();
    listeners.add(listener);
    this.listeners.set(type, listeners);
  }

  removeEventListener(type, listener) {
    this.listeners.get(type)?.delete(listener);
  }

  querySelectorAll() {
    return this.blocks;
  }
}

class FakeResizeObserver {
  static instances = [];

  constructor() {
    this.disconnected = false;
    FakeResizeObserver.instances.push(this);
  }

  observe() {}

  disconnect() {
    this.disconnected = true;
  }
}

function documentState(tabId) {
  return createDocumentState({
    tab_id: tabId,
    content: `# ${tabId}`,
    hash: "hash",
    line_ending: "Lf",
    has_bom: false,
    doc_version: 0,
    html: "<h1>cached</h1>",
  });
}

test("opening an already-open file focuses its existing tab", () => {
  const tabs = new TabManager();
  const first = tabs.add("C:\\notes\\first.md", documentState("first"), () => {});
  const second = tabs.add("D:\\notes\\second.md", documentState("second"), () => {});

  const reopened = tabs.add("c:/NOTES/first.md", documentState("duplicate"), () => {});

  assert.equal(first.created, true);
  assert.equal(second.created, true);
  assert.equal(reopened.created, false);
  assert.equal(reopened.tab, first.tab);
  assert.equal(tabs.activeTab, first.tab);
  assert.equal(tabs.tabs.length, 2);
});

test("repeated open-close cycles release preview resources and watcher ownership", () => {
  const previousResizeObserver = globalThis.ResizeObserver;
  globalThis.ResizeObserver = FakeResizeObserver;
  FakeResizeObserver.instances = [];
  const tabs = new TabManager();
  let watcherCount = 0;
  const cycles = [];

  try {
    for (let index = 0; index < 5; index += 1) {
      const state = documentState(`tab-${index}`);
      const editorScroll = new FakeElement();
      const preview = new FakeElement();
      preview.blocks = [{
        dataset: { sourceLine: "1", sourceEnd: "1" },
        offsetParent: preview,
        offsetTop: 0,
        offsetHeight: 10,
      }];
      const scrollSync = new ScrollSync(
        {
          scrollElement: editorScroll,
          getSourcePosition: () => 1,
          scrollToSourcePosition: () => {},
        },
        preview,
        state,
      );
      state.renderController = new AbortController();
      watcherCount += 1;
      const entry = tabs.add(`C:\\notes\\${index}.md`, state, () => {
        scrollSync.dispose();
        watcherCount -= 1;
      });
      cycles.push({
        entry,
        state,
        editorScroll,
        preview,
        scrollSync,
        observer: FakeResizeObserver.instances[index],
      });
    }

    for (const {
      entry,
      state,
      editorScroll,
      preview,
      scrollSync,
      observer,
    } of cycles) {
      tabs.close(entry.tab.state.tabId);
      assert.equal(state.renderController, null);
      assert.equal(state.cachedHtml, "");
      assert.deepEqual(state.anchorTable, []);
      assert.equal(state.resizeObserver, null);
      assert.equal(editorScroll.listeners.get("scroll")?.size ?? 0, 0);
      assert.equal(preview.listeners.get("scroll")?.size ?? 0, 0);
      assert.equal(observer.disconnected, true);
      assert.deepEqual(scrollSync.anchors, []);
    }

    assert.equal(watcherCount, 0);
    assert.equal(tabs.tabs.length, 0);
  } finally {
    if (previousResizeObserver === undefined) {
      delete globalThis.ResizeObserver;
    } else {
      globalThis.ResizeObserver = previousResizeObserver;
    }
  }
});

test("closing the same tab twice succeeds", () => {
  const tabs = new TabManager();
  const added = tabs.add("C:\\notes\\first.md", documentState("first"), () => {});

  assert.doesNotThrow(() => tabs.close(added.tab.state.tabId));
  assert.doesNotThrow(() => tabs.close(added.tab.state.tabId));
  assert.equal(tabs.tabs.length, 0);
});
