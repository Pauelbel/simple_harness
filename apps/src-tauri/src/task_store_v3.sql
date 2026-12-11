ALTER TABLE tasks RENAME TO tasks_v2;
CREATE TABLE tasks (
    position INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id TEXT NOT NULL UNIQUE DEFAULT (lower(hex(randomblob(16)))),
    bot_id TEXT NOT NULL, chat_id TEXT NOT NULL, request_id TEXT NOT NULL UNIQUE,
    message TEXT NOT NULL, snapshot TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'queued' CHECK(status IN
        ('queued','running','waiting_permission','approved','completed','failed','cancelled'))
);
INSERT INTO tasks SELECT position,task_id,bot_id,chat_id,request_id,message,snapshot,status FROM tasks_v2;
DROP TABLE tasks_v2;
CREATE UNIQUE INDEX one_running_per_bot ON tasks(bot_id) WHERE status='running';
CREATE INDEX queued_by_bot ON tasks(bot_id,status,position);
CREATE TABLE task_runs(
    id INTEGER PRIMARY KEY, task_id TEXT NOT NULL REFERENCES tasks(task_id),
    attempt INTEGER NOT NULL, status TEXT NOT NULL, UNIQUE(task_id,attempt)
);
INSERT INTO task_runs(task_id,attempt,status)
    SELECT task_id,1,'running' FROM tasks WHERE status='running';
CREATE TABLE task_checkpoints(
    run_id INTEGER PRIMARY KEY REFERENCES task_runs(id), detail TEXT NOT NULL
);
CREATE TABLE permission_requests(
    id INTEGER PRIMARY KEY, run_id INTEGER NOT NULL UNIQUE REFERENCES task_checkpoints(run_id),
    decision TEXT CHECK(decision IN ('approved','denied')), reason TEXT
);
CREATE TABLE pending_updates(
    id INTEGER PRIMARY KEY, task_id TEXT NOT NULL REFERENCES tasks(task_id),
    request_id TEXT NOT NULL UNIQUE, message TEXT NOT NULL, snapshot TEXT NOT NULL,
    delivered_run INTEGER REFERENCES task_runs(id)
);
CREATE VIEW ready_tasks AS SELECT position,task_id,bot_id,status FROM tasks t
    WHERE status IN ('approved','queued') AND NOT EXISTS
    (SELECT 1 FROM tasks r WHERE r.bot_id=t.bot_id AND r.status='running');
CREATE TRIGGER start_run AFTER UPDATE OF status ON tasks WHEN NEW.status='running'
BEGIN
    INSERT INTO task_runs(task_id,attempt,status)
    SELECT NEW.task_id,COALESCE(MAX(attempt),0)+1,'running' FROM task_runs WHERE task_id=NEW.task_id;
END;
CREATE TRIGGER close_run AFTER UPDATE OF status ON tasks WHEN OLD.status='running'
BEGIN
    UPDATE task_runs SET status=NEW.status WHERE task_id=NEW.task_id AND status='running';
END;
PRAGMA user_version=3;
