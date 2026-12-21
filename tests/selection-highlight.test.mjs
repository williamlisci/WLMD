import assert from "node:assert/strict";
import test from "node:test";
import { highlightPreviewSelection } from "../src/preview/selection-highlight.ts";

class FakeBlock {
  constructor(sourceLine, sourceEnd = sourceLine) {
    this.dataset = {
      sourceLine: String(sourceLine),
      sourceEnd: String(sourceEnd),
    };
    this.classes = new Set();
    this.classList = {
      toggle: (name, force) => {
        if (force) {
          this.classes.add(name);
        } else {
          this.classes.delete(name);
        }
      },
    };
  }
}

function createPreview(...blocks) {
  return {
    blocks,
    querySelectorAll(selector) {
      assert.equal(selector, "[data-source-line]");
      return this.blocks;
    },
  };
}

test("highlights preview blocks whose source lines overlap the editor selection", () => {
  const first = new FakeBlock(1, 3);
  const second = new FakeBlock(5, 12);
  const third = new FakeBlock(14, 16);
  const preview = createPreview(first, second, third);

  highlightPreviewSelection(preview, { start: 8, end: 14 });

  assert.equal(first.classes.has("source-selection-highlight"), false);
  assert.equal(second.classes.has("source-selection-highlight"), true);
  assert.equal(third.classes.has("source-selection-highlight"), true);
});

test("clears highlights for an empty selection and ignores invalid source ranges", () => {
  const selected = new FakeBlock(4, 6);
  const invalid = new FakeBlock(8, 7);
  const preview = createPreview(selected, invalid);

  highlightPreviewSelection(preview, { start: 5, end: 5 });
  assert.equal(selected.classes.has("source-selection-highlight"), true);

  highlightPreviewSelection(preview, null);
  assert.equal(selected.classes.has("source-selection-highlight"), false);
  assert.equal(invalid.classes.has("source-selection-highlight"), false);
});
