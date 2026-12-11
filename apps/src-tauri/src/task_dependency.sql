-- Optional host-only records. No triggers, scheduling state or permission decisions.
CREATE TABLE IF NOT EXISTS dependency_proposals (
    task_id TEXT PRIMARY KEY NOT NULL REFERENCES tasks(task_id),
    folder TEXT NOT NULL,
    record TEXT
);
