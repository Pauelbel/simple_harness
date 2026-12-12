CREATE TABLE IF NOT EXISTS bot_text_limits(
    bot TEXT PRIMARY KEY REFERENCES registered_bots(bot_id),
    steps INTEGER CHECK(steps BETWEEN 1 AND 10000),
    attempts INTEGER CHECK(attempts BETWEEN 1 AND 10000),
    seconds INTEGER CHECK(seconds BETWEEN 1 AND 86400)
);
CREATE TABLE IF NOT EXISTS text_budget(
    task_id TEXT PRIMARY KEY REFERENCES tasks(task_id),
    steps INTEGER, attempts INTEGER, seconds INTEGER,
    used_steps INTEGER NOT NULL DEFAULT 0, used_attempts INTEGER NOT NULL DEFAULT 0,
    used_ms INTEGER NOT NULL DEFAULT 0, last_run INTEGER, last_input INTEGER,
    repeated INTEGER NOT NULL DEFAULT 0, reason TEXT, final_result INTEGER NOT NULL DEFAULT 0
);
CREATE TRIGGER IF NOT EXISTS pin_text_limits AFTER INSERT ON text_progress
BEGIN
    INSERT INTO text_budget(task_id,steps,attempts,seconds)
    SELECT NEW.task_id,b.steps,b.attempts,b.seconds FROM tasks t
    LEFT JOIN bot_text_limits b ON b.bot=t.bot_id WHERE t.task_id=NEW.task_id;
END;
CREATE INDEX IF NOT EXISTS paused_text_budget ON text_budget(task_id) WHERE reason IS NOT NULL;
CREATE VIEW IF NOT EXISTS ready_text_budget AS SELECT * FROM ready_tasks
WHERE task_id NOT IN (SELECT task_id FROM text_budget WHERE reason IS NOT NULL);
