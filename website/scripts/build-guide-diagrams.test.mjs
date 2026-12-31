import assert from "node:assert/strict";
import test from "node:test";
import { retryOnChromiumTimeout } from "./build-guide-diagrams.mjs";

const TIMEOUTS = {
  launch: `
TimeoutError: Timed out after 30000 ms while waiting for the WS endpoint URL to appear in stdout!
    at launch (/node_modules/puppeteer/node/BrowserLauncher.js:239:27)
`,
  screenshot: `
ProtocolError: Page.captureScreenshot timed out. Increase the 'protocolTimeout' setting in launch/connect calls for a higher timeout if needed.
    at new Callback (/node_modules/puppeteer/common/CallbackRegistry.js:112:16)
`,
};

function failure(stderr) {
  return Object.assign(new Error("Command failed: mmdc"), { stderr });
}

/** A `run` that rejects with each of `errors` in turn, then resolves. */
function runFailing(...errors) {
  const run = async () => {
    const error = errors[run.calls++];
    if (error) {
      throw error;
    }
    return "done";
  };
  run.calls = 0;
  return run;
}

for (const [name, stderr] of Object.entries(TIMEOUTS)) {
  test(`a Chromium ${name} timeout is retried`, async () => {
    const run = runFailing(failure(stderr));
    assert.equal(await retryOnChromiumTimeout(run), "done");
    assert.equal(run.calls, 2);
  });
}

test("a second timeout is thrown", async () => {
  const second = failure(TIMEOUTS.screenshot);
  const run = runFailing(failure(TIMEOUTS.launch), second);
  await assert.rejects(retryOnChromiumTimeout(run), (e) => e === second);
  assert.equal(run.calls, 2);
});

test("a syntax error quoting 'timed out' is not retried", async () => {
  const error = failure(
    "Error: Parse error on line 2:\n...A[Request timed out] --> \n",
  );
  const run = runFailing(error);
  await assert.rejects(retryOnChromiumTimeout(run), (e) => e === error);
  assert.equal(run.calls, 1);
});

test("an error without stderr is not retried", async () => {
  const error = new Error("spawn mmdc ENOENT");
  const run = runFailing(error);
  await assert.rejects(retryOnChromiumTimeout(run), (e) => e === error);
  assert.equal(run.calls, 1);
});
