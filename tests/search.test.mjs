import assert from "node:assert/strict";
import test from "node:test";

import { findSearchMatches } from "../src/search/search.ts";

test("finds plain text matches case-insensitively", () => {
  const matches = findSearchMatches(
    "Alpha alpha ALPHA",
    "alpha",
  );

  assert.deepEqual(
    matches.map(({ start, end }) => [start, end]),
    [[0, 5], [6, 11], [12, 17]],
  );
});

test("supports case-sensitive and whole-word options", () => {
  const text = "cat Catalog cat";
  assert.equal(
    findSearchMatches(text, "cat", {
      caseSensitive: true,
      useRegex: false,
      wholeWord: false,
    }).length,
    2,
  );
  assert.deepEqual(
    findSearchMatches(text, "cat", {
      caseSensitive: true,
      useRegex: false,
      wholeWord: true,
    }).map(({ start }) => start),
    [0, 12],
  );
});

test("supports regular expressions and ignores invalid patterns", () => {
  assert.deepEqual(
    findSearchMatches("one 22 three 44", "\\b\\d+\\b", {
      caseSensitive: true,
      useRegex: true,
      wholeWord: false,
    }).map(({ text }) => text),
    ["22", "44"],
  );
  assert.deepEqual(
    findSearchMatches("text", "[", {
      caseSensitive: false,
      useRegex: true,
      wholeWord: false,
    }),
    [],
  );
});
