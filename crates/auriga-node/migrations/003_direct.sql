CREATE TABLE managed_sessions (
    session_id TEXT PRIMARY KEY,
    node_id TEXT NOT NULL,
    owner_kind TEXT NOT NULL CHECK(owner_kind = 'direct'),
    owner_id TEXT NOT NULL,
    workspace_id TEXT NOT NULL,
    driver_id TEXT NOT NULL,
    native_ref TEXT,
    capabilities TEXT NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('idle','running','waiting_approval','waiting_input','completed','failed','cancelled','interrupted','closed')),
    lease_epoch INTEGER NOT NULL DEFAULT 0,
    input_tokens INTEGER NOT NULL DEFAULT 0,
    output_tokens INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE UNIQUE INDEX active_native_session
ON managed_sessions(driver_id, workspace_id, native_ref) WHERE state <> 'closed';

CREATE TABLE turns (
    turn_id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES managed_sessions,
    lease_epoch INTEGER NOT NULL,
    state TEXT NOT NULL,
    input_tokens INTEGER NOT NULL DEFAULT 0,
    output_tokens INTEGER NOT NULL DEFAULT 0,
    UNIQUE(session_id, lease_epoch)
) STRICT;

CREATE TABLE approval_requests (
    approval_id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL,
    lease_epoch INTEGER NOT NULL,
    scope TEXT NOT NULL CHECK(scope IN ('tool_call','user_input')),
    kind TEXT NOT NULL,
    expires_at INTEGER NOT NULL,
    decision TEXT CHECK(decision IN ('approve','deny','input','timeout','invalidated','dismissed')),
    decided_at INTEGER,
    device_id TEXT,
    FOREIGN KEY (session_id, lease_epoch) REFERENCES turns(session_id, lease_epoch)
) STRICT;
CREATE INDEX pending_approvals ON approval_requests(expires_at) WHERE decision IS NULL;

CREATE TABLE commands (
    key_hash BLOB PRIMARY KEY,
    fingerprint BLOB NOT NULL,
    session_id TEXT NOT NULL REFERENCES managed_sessions,
    lease_epoch INTEGER NOT NULL,
    outcome TEXT NOT NULL
) STRICT;

PRAGMA user_version = 3;
