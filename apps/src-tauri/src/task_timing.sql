CREATE TABLE IF NOT EXISTS task_timing (
    task_id TEXT PRIMARY KEY REFERENCES tasks(task_id) ON DELETE CASCADE,
    queued_at INTEGER NOT NULL,
    started_at INTEGER,
    finished_at INTEGER
);
CREATE TRIGGER IF NOT EXISTS task_timing_queued AFTER INSERT ON tasks
BEGIN
    INSERT INTO task_timing(task_id, queued_at) VALUES(NEW.task_id, unixepoch());
END;
CREATE TRIGGER IF NOT EXISTS task_timing_changed AFTER UPDATE OF status ON tasks
WHEN OLD.status <> NEW.status
BEGIN
    UPDATE task_timing
    SET started_at = CASE WHEN NEW.status='running' THEN coalesce(started_at,unixepoch()) ELSE started_at END,
        finished_at = CASE WHEN NEW.status IN ('completed','failed','cancelled') THEN unixepoch() ELSE NULL END
    WHERE task_id=NEW.task_id;
END;
