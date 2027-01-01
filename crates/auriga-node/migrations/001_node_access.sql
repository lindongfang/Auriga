CREATE TABLE node_identity (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    node_id TEXT NOT NULL
) STRICT;

CREATE TABLE workspaces (
    workspace_id TEXT PRIMARY KEY,
    root TEXT NOT NULL UNIQUE
) STRICT;

CREATE TABLE paired_devices (
    device_id TEXT PRIMARY KEY,
    device_name TEXT NOT NULL,
    revoked INTEGER NOT NULL DEFAULT 0 CHECK (revoked IN (0, 1)),
    generation INTEGER NOT NULL DEFAULT 0,
    issued_at INTEGER NOT NULL,
    rotation_nonce BLOB
) STRICT;

CREATE TABLE refresh_hashes (
    digest BLOB PRIMARY KEY,
    device_id TEXT NOT NULL REFERENCES paired_devices,
    generation INTEGER NOT NULL,
    UNIQUE (device_id, generation)
) STRICT;

CREATE TABLE access_grants (
    digest BLOB PRIMARY KEY,
    device_id TEXT NOT NULL REFERENCES paired_devices,
    expires_at INTEGER NOT NULL
) STRICT;
CREATE INDEX grants_expiry ON access_grants(expires_at);

PRAGMA user_version = 1;
