-- 保留旧水位和原始缺损事实。没有轮次证据时不得按最近一轮猜测。
CREATE TABLE gap_ranges (
    root_session_id TEXT NOT NULL,
    generation TEXT NOT NULL,
    first_seq INTEGER, last_seq INTEGER,
    first_turn INTEGER, last_turn INTEGER,
    stage TEXT NOT NULL,
    CHECK ((first_turn IS NULL) = (last_turn IS NULL)),
    CHECK (first_turn <= last_turn AND first_seq <= last_seq)
);
CREATE UNIQUE INDEX gap_scope ON gap_ranges(root_session_id,generation,stage);
INSERT INTO gap_ranges(root_session_id,generation,stage)
SELECT root_session_id,generation,'legacy' FROM transcript_sessions WHERE has_write_gap != 0;

CREATE TABLE transcript_recovery (
    root_session_id TEXT PRIMARY KEY,
    generation TEXT NOT NULL,
    pair_id TEXT NOT NULL,
    close_receipt TEXT,
    watermark INTEGER NOT NULL
);

-- 调用与委派实例按上游稳定锚点区分。相同命令、同一子会话也不合并实例。
CREATE TABLE execution_records (
    root_session_id TEXT NOT NULL,
    generation TEXT NOT NULL,
    subagent_session_id TEXT NOT NULL,
    turn_index INTEGER NOT NULL,
    anchor_seq INTEGER NOT NULL,
    item_key TEXT,
    kind TEXT NOT NULL,
    event_seq INTEGER NOT NULL,
    created_at_ms INTEGER,
    is_complete INTEGER NOT NULL,
    facts_json TEXT,
    PRIMARY KEY(root_session_id,generation,anchor_seq),
    FOREIGN KEY(root_session_id,generation,anchor_seq)
      REFERENCES transcript_events(root_session_id,generation,anchor_seq) ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED
);
CREATE INDEX execution_scope ON execution_records
    (root_session_id,generation,subagent_session_id,turn_index,anchor_seq);
CREATE INDEX execution_item ON execution_records
    (root_session_id,generation,subagent_session_id,item_key);

INSERT INTO execution_records
SELECT root_session_id,generation,subagent_session_id,turn_index,anchor_seq,
       CASE WHEN json_valid(payload_json) THEN json_extract(payload_json,'$.itemKey') END,
       item_kind,event_seq,created_at_ms,is_complete,NULL
FROM transcript_events WHERE item_kind != 'turn_usage';

CREATE TRIGGER record_insert AFTER INSERT ON transcript_events
WHEN NEW.item_kind != 'turn_usage'
BEGIN
    INSERT INTO execution_records
    VALUES (NEW.root_session_id,NEW.generation,NEW.subagent_session_id,NEW.turn_index,
        NEW.anchor_seq,json_extract(NEW.payload_json,'$.itemKey'),NEW.item_kind,
        NEW.event_seq,NEW.created_at_ms,NEW.is_complete,json_remove(json_extract(NEW.payload_json,'$.display'),'$.input','$.output'));
END;

CREATE TRIGGER record_update AFTER UPDATE OF payload_json ON transcript_events
WHEN NEW.item_kind != 'turn_usage'
BEGIN
    UPDATE execution_records SET facts_json=json_remove(json_extract(NEW.payload_json,'$.display'),'$.input','$.output'),event_seq=NEW.event_seq,created_at_ms=NEW.created_at_ms,
        is_complete=NEW.is_complete,kind=NEW.item_kind,item_key=json_extract(NEW.payload_json,'$.itemKey'),
        subagent_session_id=NEW.subagent_session_id,turn_index=NEW.turn_index
    WHERE root_session_id=NEW.root_session_id AND generation=NEW.generation AND anchor_seq=NEW.anchor_seq;
END;

CREATE TABLE history_segments (
    root_session_id TEXT NOT NULL, generation TEXT NOT NULL,
    anchor_seq INTEGER NOT NULL, field TEXT NOT NULL,
    byte_offset INTEGER NOT NULL, byte_len INTEGER NOT NULL,
    blob_id TEXT NOT NULL,
    PRIMARY KEY(root_session_id,generation,anchor_seq,field,byte_offset),
    FOREIGN KEY(root_session_id,generation,anchor_seq)
      REFERENCES transcript_events(root_session_id,generation,anchor_seq) ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED
);
CREATE INDEX history_segment_object ON history_segments(blob_id);
CREATE TABLE pending_blob_gc (blob_id TEXT PRIMARY KEY);
CREATE TRIGGER enqueue_blob_gc AFTER DELETE ON blobs BEGIN
    INSERT OR IGNORE INTO pending_blob_gc VALUES (OLD.blob_id);
END;
CREATE TRIGGER cancel_blob_gc AFTER INSERT ON blobs BEGIN
    DELETE FROM pending_blob_gc WHERE blob_id=NEW.blob_id;
END;
PRAGMA user_version = 7;
