import assert from "node:assert/strict";
import test from "node:test";

import { AutoSaveTimer } from "../src/tabs/auto-save.ts";

test("auto-save timer resets its 5-second delay", async () => {
  let calls = 0;
  const timer = new AutoSaveTimer(20);
  timer.schedule(() => {
    calls += 1;
  });
  await new Promise((resolve) => setTimeout(resolve, 10));
  timer.schedule(() => {
    calls += 1;
  });
  await new Promise((resolve) => setTimeout(resolve, 30));
  assert.equal(calls, 1);
  timer.cancel();
});

test("cancel prevents a pending auto-save", async () => {
  let calls = 0;
  const timer = new AutoSaveTimer(10);
  timer.schedule(() => {
    calls += 1;
  });
  timer.cancel();
  await new Promise((resolve) => setTimeout(resolve, 20));
  assert.equal(calls, 0);
  assert.equal(timer.pending, false);
});
