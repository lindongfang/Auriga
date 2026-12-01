import assert from "node:assert/strict";
import test from "node:test";

import {
  BLOB_HTTP_PREFIX,
  BLOB_URI_SCHEME,
} from "../packages/contract-client/dist/index.js";
import {
  DEFAULT_DESKTOP_PLATFORM,
  DESKTOP_BLOB_SCHEME,
} from "../apps/desktop-workbench/dist/main.js";
import {
  REMOTE_BLOB_PREFIX,
  REMOTE_PLATFORM,
} from "../apps/remote-companion/dist/main.js";

test("aligns desktop and remote blob bypass channels with contract constants", () => {
  assert.equal(DESKTOP_BLOB_SCHEME, BLOB_URI_SCHEME);
  assert.equal(DESKTOP_BLOB_SCHEME, "auriga-blob");
  assert.equal(REMOTE_BLOB_PREFIX, BLOB_HTTP_PREFIX);
  assert.equal(REMOTE_BLOB_PREFIX, "/api/access/v1/blobs");
});

test("injects distinct host platform tags for desktop and remote shells", () => {
  assert.equal(DEFAULT_DESKTOP_PLATFORM, "tauri-windows");
  assert.equal(REMOTE_PLATFORM, "browser");
});
