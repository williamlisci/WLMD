import assert from "node:assert/strict";
import test from "node:test";
import { EditorState } from "@codemirror/state";
import {
  searchHighlightConfigEffect,
  searchHighlightField,
} from "../src/editor/search-highlight.ts";

const options = {
  caseSensitive: false,
  useRegex: false,
  wholeWord: false,
};

test("decorates all matches and marks the selected match as active", () => {
  let state = EditorState.create({
    doc: "Needle needle",
    selection: { anchor: 7, head: 13 },
    extensions: [searchHighlightField],
  });
  state = state.update({
    effects: searchHighlightConfigEffect("needle", options),
  }).state;
  const field = state.field(searchHighlightField);
  const ranges = [];
  field.decorations.between(0, state.doc.length, (from, to, decoration) => {
    ranges.push({ from, to, className: decoration.spec.class });
  });

  assert.deepEqual(field.matches.map(({ start, end }) => [start, end]), [
    [0, 6],
    [7, 13],
  ]);
  assert.deepEqual(ranges, [
    { from: 0, to: 6, className: "cm-search-match" },
    {
      from: 7,
      to: 13,
      className: "cm-search-match cm-search-match-active",
    },
  ]);
});

test("updates highlights with document edits and clears them for no results", () => {
  let state = EditorState.create({
    doc: "needle",
    extensions: [searchHighlightField],
  });
  state = state.update({
    effects: searchHighlightConfigEffect("needle", options),
  }).state;
  state = state.update({ changes: { from: 0, to: 6, insert: "other" } }).state;

  assert.equal(state.field(searchHighlightField).matches.length, 0);
});
