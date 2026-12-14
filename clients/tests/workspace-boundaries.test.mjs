import assert from "node:assert/strict";
import test from "node:test";

import {
  BLOB_HTTP_PREFIX,
  BLOB_URI_SCHEME,
  MAX_CONTROL_FRAME_BYTES,
  MAX_SAFE_TIMELINE_SEQ,
  PROTOCOL_VERSION,
} from "../packages/contract-client/dist/index.js";

test("aligns protocol, blob scheme and numeric limits", () => {
  assert.equal(BLOB_URI_SCHEME, "auriga-blob");
  assert.equal(PROTOCOL_VERSION, 1);
  assert.equal(BLOB_HTTP_PREFIX, "/api/access/v1/blobs");
  assert.equal(MAX_SAFE_TIMELINE_SEQ, Number.MAX_SAFE_INTEGER);
  assert.equal(MAX_CONTROL_FRAME_BYTES, 262_144);
});
