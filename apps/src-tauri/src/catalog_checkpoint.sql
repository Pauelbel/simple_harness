CREATE TABLE IF NOT EXISTS catalog_checkpoints (
    task_id TEXT PRIMARY KEY REFERENCES tasks(task_id),
    call_id TEXT NOT NULL CHECK(length(CAST(call_id AS BLOB)) BETWEEN 1 AND 120),
    query TEXT NOT NULL CHECK(length(query)<=160),
    metadata TEXT NOT NULL CHECK(length(CAST(metadata AS BLOB))<=4096
        AND json_type(metadata)='array' AND json_array_length(metadata)<=20)
);
