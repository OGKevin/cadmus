import assert from "node:assert/strict";
import test from "node:test";
import { parseOtaBuildStatus, parseOtaPullRequest } from "./companion.ts";
import {
  buildStatusKey,
  installRequestFor,
  resolveTarget,
} from "./companion-ota.ts";

test("a looked-up Pull request installs the run its fetched status names", () => {
  const headSha = "0123456789abcdef0123456789abcdef01234567";
  const lookedUp = parseOtaPullRequest({ number: 42, headSha });
  assert.equal(lookedUp.status.state, "unspecified");

  const statuses = {
    [buildStatusKey(lookedUp)]: parseOtaBuildStatus({
      state: "BUILD_STATE_READY",
      runId: "123",
      finished: "2026-01-01T00:00:00Z",
    }),
  };

  assert.deepEqual(resolveTarget({ kind: "pr", pr: lookedUp }, statuses), {
    kind: "pr",
    pr: { ...lookedUp, status: statuses[buildStatusKey(lookedUp)] },
  });
  assert.deepEqual(installRequestFor({ kind: "pr", pr: lookedUp }, statuses), {
    kind: "pullRequest",
    number: 42,
    runId: 123,
    headSha,
  });
});

test("a Pull request without a ready status sends no install request", () => {
  const lookedUp = parseOtaPullRequest({
    number: 42,
    headSha: "0123456789abcdef0123456789abcdef01234567",
  });
  assert.equal(installRequestFor({ kind: "pr", pr: lookedUp }, {}), null);
});
