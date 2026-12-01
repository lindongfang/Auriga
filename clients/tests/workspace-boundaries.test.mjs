import assert from "node:assert/strict";
import test from "node:test";

import {
  BLOB_HTTP_PREFIX,
  BLOB_URI_SCHEME,
} from "../packages/contract-client/dist/index.js";
import { ALLOW_RAW_HTML_INJECTION } from "../packages/timeline-kit/dist/index.js";
import {
  DEFAULT_DESKTOP_PLATFORM,
  DESKTOP_BLOB_SCHEME,
  DESKTOP_XSS_GUARD,
} from "../apps/desktop-workbench/dist/main.js";
import {
  ALLOW_HOST_OWNER_MUTATION_PANELS,
  REMOTE_BLOB_PREFIX,
  REMOTE_PLATFORM,
} from "../apps/remote-companion/dist/main.js";

test("aligns desktop and remote blob bypass channels with contract constants", () => {
  assert.equal(DESKTOP_BLOB_SCHEME, BLOB_URI_SCHEME);
  assert.equal(DESKTOP_BLOB_SCHEME, "auriga-blob");
  assert.equal(REMOTE_BLOB_PREFIX, BLOB_HTTP_PREFIX);
  assert.equal(REMOTE_BLOB_PREFIX, "/api/access/v1/blobs");
});

test("enforces zero raw HTML injection and isolates host owner panels from remote web", () => {
  assert.equal(ALLOW_RAW_HTML_INJECTION, false);
  assert.equal(DESKTOP_XSS_GUARD, true);
  assert.equal(DEFAULT_DESKTOP_PLATFORM, "tauri-windows");
  assert.equal(REMOTE_PLATFORM, "browser");
  assert.equal(ALLOW_HOST_OWNER_MUTATION_PANELS, false);
});
