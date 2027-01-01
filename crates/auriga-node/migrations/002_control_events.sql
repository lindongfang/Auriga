CREATE TABLE control_events (
    node_boot_id TEXT NOT NULL,
    node_sequence INTEGER NOT NULL,
    topic TEXT NOT NULL,
    session_id TEXT,
    PRIMARY KEY(node_boot_id, node_sequence)
) STRICT;

PRAGMA user_version = 2;
