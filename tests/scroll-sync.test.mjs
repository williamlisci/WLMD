import assert from "node:assert/strict";
import test from "node:test";
import {
  buildAnchorTable,
  previewTopAtSourcePosition,
  sourcePositionAtPreviewTop,
  ScrollSync,
} from "../src/scrollsync/scroll-sync.ts";

class FakeElement {
  constructor({ sourceLine, sourceEnd, top, height, parent = null, kind } = {}) {
    this.dataset = {};
    if (sourceLine !== undefined) {
      this.dataset.sourceLine = String(sourceLine);
      this.dataset.sourceEnd = String(sourceEnd);
    }
    this.offsetTop = top ?? 0;
    this.offsetHeight = height ?? 0;
    this.offsetParent = parent;
    this._scrollTop = 0;
    this.scrollAssignments = 0;
    Object.defineProperty(this, "scrollTop", {
      get: () => this._scrollTop,
      set: (value) => {
        this._scrollTop = value;
        this.scrollAssignments += 1;
      },
    });
    this.kind = kind;
    this.listeners = new Map();
    this.blocks = [];
  }

  addEventListener(type, listener) {
    const listeners = this.listeners.get(type) ?? new Set();
    listeners.add(listener);
    this.listeners.set(type, listeners);
  }

  removeEventListener(type, listener) {
    this.listeners.get(type)?.delete(listener);
  }

  dispatch(type) {
    for (const listener of this.listeners.get(type) ?? []) {
      listener({ target: this });
    }
  }

  querySelectorAll(selector) {
    assert.equal(selector, "[data-source-line]");
    return this.blocks;
  }

}

function createLayout() {
  const preview = new FakeElement();
  preview.blocks = [
    new FakeElement({ sourceLine: 1, sourceEnd: 3, top: 0, height: 40, parent: preview }),
    new FakeElement({ sourceLine: 5, sourceEnd: 15, top: 200, height: 400, parent: preview, kind: "katex" }),
    new FakeElement({ sourceLine: 17, sourceEnd: 37, top: 800, height: 800, parent: preview, kind: "mermaid" }),
    new FakeElement({ sourceLine: 39, sourceEnd: 40, top: 1700, height: 40, parent: preview }),
  ];
  return preview;
}

test("maps regular, tall matrix, and Mermaid anchors in both directions", () => {
  const preview = createLayout();
  const anchors = buildAnchorTable(preview);

  assert.equal(previewTopAtSourcePosition(anchors, 2), 20);
  assert.equal(previewTopAtSourcePosition(anchors, 10), 400);
  assert.equal(previewTopAtSourcePosition(anchors, 27), 1200);
  assert.equal(sourcePositionAtPreviewTop(anchors, 400), 10);
  assert.equal(sourcePositionAtPreviewTop(anchors, 1200), 27);
});

test("measures editor-preview synchronization error for tall rendered blocks", () => {
  const preview = createLayout();
  const editor = createEditorPort();
  const scrollSync = new ScrollSync(editor, preview);
  const lineHeight = 20;
  const sourcePositions = [2, 4, 7.5, 10, 14, 18, 27, 35, 39];
  const errorsInPixels = sourcePositions.map((sourcePosition) => {
    editor.sourcePosition = sourcePosition;
    editor.scrollElement.dispatch("scroll");
    const previewPosition = sourcePositionAtPreviewTop(
      scrollSync.anchors,
      preview.scrollTop,
    );
    return Math.abs(previewPosition - sourcePosition) * lineHeight;
  });
  const maxError = Math.max(...errorsInPixels);
  const meanError =
    errorsInPixels.reduce((sum, error) => sum + error, 0) /
    errorsInPixels.length;

  console.log(
    `ScrollSync position error: max ${maxError.toFixed(2)} px, mean ${meanError.toFixed(2)} px`,
  );
  assert.ok(maxError <= 1, `maximum synchronization error was ${maxError}px`);
  scrollSync.dispose();
});

class FakeResizeObserver {
  static instances = [];

  constructor(callback) {
    this.callback = callback;
    this.targets = new Set();
    this.disconnected = false;
    FakeResizeObserver.instances.push(this);
  }

  observe(target) {
    this.targets.add(target);
  }

  disconnect() {
    this.disconnected = true;
    this.targets.clear();
  }

  notify() {
    this.callback([], this);
  }
}

function createEditorPort() {
  const scrollElement = new FakeElement();
  return {
    scrollElement,
    sourcePosition: 1,
    scrollCalls: 0,
    getSourcePosition() {
      return this.sourcePosition;
    },
    scrollToSourcePosition(sourcePosition) {
      this.sourcePosition = sourcePosition;
      this.scrollCalls += 1;
    },
  };
}

test("syncs each direction once without a feedback loop", () => {
  const preview = createLayout();
  const editor = createEditorPort();
  const scrollSync = new ScrollSync(editor, preview);

  editor.sourcePosition = 10;
  editor.scrollElement.dispatch("scroll");
  assert.equal(preview.scrollTop, 400);
  preview.dispatch("scroll");
  assert.equal(editor.scrollCalls, 0);

  preview.scrollTop = 1200;
  const assignmentsAfterUserScroll = preview.scrollAssignments;
  preview.dispatch("scroll");
  assert.equal(editor.sourcePosition, 27);
  assert.equal(editor.scrollCalls, 1);
  editor.scrollElement.dispatch("scroll");
  assert.equal(preview.scrollAssignments, assignmentsAfterUserScroll);

  scrollSync.dispose();
});

test("rebuilds anchors after rendered block heights change and cleans up", () => {
  const previousResizeObserver = globalThis.ResizeObserver;
  globalThis.ResizeObserver = FakeResizeObserver;
  FakeResizeObserver.instances = [];
  const preview = createLayout();
  const editor = createEditorPort();
  const scrollSync = new ScrollSync(editor, preview);
  const observer = FakeResizeObserver.instances.at(-1);
  const mathBlock = preview.blocks[1];
  const diagram = preview.blocks[2];

  mathBlock.offsetHeight = 800;
  diagram.offsetTop = 1200;
  preview.blocks[3].offsetTop = 2100;
  observer.notify();
  assert.equal(previewTopAtSourcePosition(scrollSync.anchors, 10), 600);

  diagram.offsetHeight = 1000;
  preview.blocks[3].offsetTop = 2300;
  observer.notify();
  assert.equal(previewTopAtSourcePosition(scrollSync.anchors, 27), 1700);

  scrollSync.refresh();
  assert.equal(observer.disconnected, true);
  assert.equal(preview.listeners.get("scroll").size, 1);
  assert.equal(editor.scrollElement.listeners.get("scroll").size, 1);

  scrollSync.dispose();
  assert.equal(preview.listeners.get("scroll").size, 0);
  assert.equal(editor.scrollElement.listeners.get("scroll").size, 0);
  assert.equal(FakeResizeObserver.instances.at(-1).disconnected, true);
  if (previousResizeObserver === undefined) {
    delete globalThis.ResizeObserver;
  } else {
    globalThis.ResizeObserver = previousResizeObserver;
  }
});
