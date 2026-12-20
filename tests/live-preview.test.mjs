import assert from "node:assert/strict";
import test from "node:test";
import { performance } from "node:perf_hooks";

import {
  invokeWithAbort,
  LivePreview,
} from "../src/preview/live-preview.ts";
import { renderKatexToString } from "../src/preview/render.ts";

function createState() {
  return {
    tabId: "tab-1",
    content: "",
    hash: "disk-hash",
    dirty: false,
    lineEnding: "Lf",
    hasBom: false,
    docVersion: 0,
    nextRequestId: 0,
    lastAppliedRequestId: 0,
    renderController: null,
    cachedHtml: "",
    previewAnchorLine: 1,
  };
}

function deferredRender() {
  const pending = [];
  return {
    pending,
    render(request, signal) {
      return new Promise((resolve, reject) => {
        pending.push({ request, signal, resolve, reject });
      });
    },
  };
}

test("latest render wins when completion order is randomized", async () => {
  const state = createState();
  const applied = [];
  const requests = [];
  const preview = new LivePreview(
    state,
    (request) =>
      new Promise((resolve) => {
        requests.push(request);
        const delayMs = Math.floor(Math.random() * 80);
        setTimeout(
          () =>
            resolve({
              request_id: request.request_id,
              doc_version: request.doc_version,
              html: `render ${request.request_id}`,
            }),
          delayMs,
        );
      }),
    async (response) => applied.push(response.html),
    { debounceMs: 1 },
  );

  for (let index = 0; index < 8; index += 1) {
    preview.update(`document ${index}`);
    await new Promise((resolve) => setTimeout(resolve, 3));
  }
  await new Promise((resolve) => setTimeout(resolve, 100));

  assert.equal(requests.length, 8);
  assert.deepEqual(applied, ["render 8"]);
  assert.equal(state.lastAppliedRequestId, 8);
  assert.equal(state.docVersion, 8);
  assert.equal(state.dirty, true);
  preview.dispose();
});

test("lower request ids cannot replace a newer result for the same document version", async () => {
  const state = createState();
  const renderer = deferredRender();
  const applied = [];
  const preview = new LivePreview(
    state,
    renderer.render,
    async (response) => applied.push(response.html),
    { debounceMs: 1 },
  );

  preview.update("unchanged document");
  await new Promise((resolve) => setTimeout(resolve, 3));
  preview.update("unchanged document");
  await new Promise((resolve) => setTimeout(resolve, 3));

  renderer.pending[1].resolve({
    request_id: 2,
    doc_version: 1,
    html: "newer",
  });
  renderer.pending[0].resolve({
    request_id: 1,
    doc_version: 1,
    html: "older",
  });
  await new Promise((resolve) => setTimeout(resolve, 0));

  assert.deepEqual(applied, ["newer"]);
  assert.equal(state.lastAppliedRequestId, 2);
  preview.dispose();
});

test("responses at or below last_applied_request_id are ignored", async () => {
  const state = createState();
  state.content = "same";
  state.nextRequestId = 2;
  state.lastAppliedRequestId = 2;
  state.docVersion = 4;
  const applied = [];
  const preview = new LivePreview(
    state,
    async () => ({
      request_id: 2,
      doc_version: 4,
      html: "stale request",
    }),
    async (response) => applied.push(response.html),
    { debounceMs: 1 },
  );

  preview.update("same");
  await new Promise((resolve) => setTimeout(resolve, 3));

  assert.deepEqual(applied, []);
  preview.dispose();
});

test("responses for an old document version are ignored", async () => {
  const state = createState();
  const renderer = deferredRender();
  const applied = [];
  const preview = new LivePreview(
    state,
    renderer.render,
    async (response) => applied.push(response.html),
    { debounceMs: 1 },
  );

  preview.update("old");
  await new Promise((resolve) => setTimeout(resolve, 3));
  preview.update("new");
  await new Promise((resolve) => setTimeout(resolve, 3));

  renderer.pending[0].resolve({
    request_id: 1,
    doc_version: 1,
    html: "stale",
  });
  renderer.pending[1].resolve({
    request_id: 2,
    doc_version: 2,
    html: "current",
  });
  await new Promise((resolve) => setTimeout(resolve, 0));

  assert.deepEqual(applied, ["current"]);
  preview.dispose();
});

test("editing aborts the pending renderer request", async () => {
  const state = createState();
  const renderer = deferredRender();
  const preview = new LivePreview(
    state,
    renderer.render,
    () => {},
    { debounceMs: 1 },
  );

  preview.update("first");
  await new Promise((resolve) => setTimeout(resolve, 3));
  const firstSignal = renderer.pending[0].signal;
  preview.update("second");

  assert.equal(firstSignal.aborted, true);
  preview.dispose();
});

test("aborting rejects the pending JavaScript invocation", async () => {
  const controller = new AbortController();
  const pending = invokeWithAbort(() => new Promise(() => {}), controller.signal);
  controller.abort();

  await assert.rejects(pending, { name: "AbortError" });
});

test("1500-line math document updates within 1.5 seconds", async () => {
  const state = createState();
  const document = Array.from(
    { length: 1500 },
    (_, index) => `Line ${index + 1}: $x_${index + 1}^2 + y^2 = z^2$`,
  ).join("\n");
  const preview = new LivePreview(
    state,
    async (request) => ({
      request_id: request.request_id,
      doc_version: request.doc_version,
      html: request.content,
    }),
    async (response) => {
      state.cachedHtml = response.html
        .split("\n")
        .map((line) => {
          const formula = line.match(/\$(.*?)\$/)?.[1];
          return formula ? renderKatexToString(formula) : line;
        })
        .join("");
    },
    { debounceMs: 250 },
  );

  const startedAt = performance.now();
  preview.update(document);
  await new Promise((resolve) => {
    const poll = () => {
      if (state.cachedHtml) {
        resolve();
      } else {
        setTimeout(poll, 5);
      }
    };
    poll();
  });
  const elapsedMs = performance.now() - startedAt;

  assert.ok(state.cachedHtml.length > 0);
  assert.ok(elapsedMs < 1500, `preview took ${elapsedMs.toFixed(1)} ms`);
  preview.dispose();
  console.log(`1500-line Live Preview: ${elapsedMs.toFixed(1)} ms`);
});
