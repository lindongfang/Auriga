import assert from "node:assert/strict";
import test from "node:test";

import {
  BLOB_HTTP_PREFIX,
  BLOB_URI_SCHEME,
  MAX_CONTROL_FRAME_BYTES,
  MAX_SAFE_TIMELINE_SEQ,
  PROTOCOL_VERSION,
} from "../packages/contract-client/dist/index.js";
import {
  DEFAULT_DESKTOP_PLATFORM,
  DESKTOP_BLOB_SCHEME,
  createDesktopHello,
} from "../apps/desktop/dist/main.js";

test("aligns desktop blob scheme, safe integer cap, and Hello handshake with contract constants", () => {
  assert.equal(PROTOCOL_VERSION, 1);
  assert.equal(DESKTOP_BLOB_SCHEME, BLOB_URI_SCHEME);
  assert.equal(DESKTOP_BLOB_SCHEME, "auriga-blob");
  assert.equal(BLOB_HTTP_PREFIX, "/api/access/v1/blobs");
  assert.equal(MAX_SAFE_TIMELINE_SEQ, Number.MAX_SAFE_INTEGER);
  assert.equal(MAX_CONTROL_FRAME_BYTES, 262_144);
  assert.equal(DEFAULT_DESKTOP_PLATFORM, "tauri-windows");

  const hello = createDesktopHello("0.1.0");
  assert.equal(hello.protocolVersion, PROTOCOL_VERSION);
  assert.equal(hello.clientKind, "local_workbench");
});
