CREATE TABLE IF NOT EXISTS bot_token_limit(
    bot TEXT PRIMARY KEY REFERENCES registered_bots(bot_id),
    tokens INTEGER NOT NULL CHECK(tokens BETWEEN 1 AND 2147483647)
);
CREATE TABLE IF NOT EXISTS task_token_limit(
    task_id TEXT PRIMARY KEY REFERENCES tasks(task_id),
    tokens INTEGER NOT NULL
);
CREATE TRIGGER IF NOT EXISTS pin_text_token_limit AFTER INSERT ON text_progress
BEGIN
    INSERT INTO task_token_limit SELECT NEW.task_id,l.tokens FROM tasks t
    JOIN bot_token_limit l ON l.bot=t.bot_id WHERE t.task_id=NEW.task_id;
END;
CREATE TABLE IF NOT EXISTS text_step_usage(
    task_id TEXT NOT NULL REFERENCES tasks(task_id),
    step INTEGER NOT NULL, input_tokens INTEGER, output_tokens INTEGER,
    PRIMARY KEY(task_id,step)
);
CREATE VIEW IF NOT EXISTS text_token_totals AS
SELECT b.task_id,
    CASE WHEN b.used_steps>0 AND count(u.input_tokens)=b.used_steps THEN sum(u.input_tokens) END AS input_tokens,
    CASE WHEN b.used_steps>0 AND count(u.output_tokens)=b.used_steps THEN sum(u.output_tokens) END AS output_tokens
FROM text_budget b LEFT JOIN text_step_usage u USING(task_id) GROUP BY b.task_id;
CREATE TABLE IF NOT EXISTS timed_text_call(
    task_id TEXT PRIMARY KEY REFERENCES tasks(task_id),
    run_id INTEGER NOT NULL REFERENCES task_runs(id)
);
