CREATE TABLE IF NOT EXISTS consultation_intents(
    advice_task TEXT PRIMARY KEY REFERENCES tasks(task_id),
    source_task TEXT NOT NULL UNIQUE REFERENCES tasks(task_id)
);
-- The registered host creates this intent with the consultant queue row.
-- Finalize only after the dispatcher has saved the answer and completed the run.
CREATE TRIGGER IF NOT EXISTS finish_consultation
AFTER UPDATE OF status ON tasks
WHEN NEW.status='completed' AND OLD.status='running'
 AND EXISTS(SELECT 1 FROM consultation_intents WHERE advice_task=NEW.task_id)
BEGIN
    INSERT INTO consultation_links(source_task,advice_task)
    SELECT s.task_id,NEW.task_id FROM consultation_intents i
    JOIN tasks s ON s.task_id=i.source_task
    JOIN registered_chats sc ON sc.chat_id=s.chat_id AND sc.bot_id=s.bot_id
    JOIN registered_chats ac ON ac.chat_id=NEW.chat_id AND ac.bot_id=NEW.bot_id
    JOIN text_progress sp ON sp.task_id=s.task_id
    JOIN text_progress ap ON ap.task_id=NEW.task_id
    WHERE i.advice_task=NEW.task_id AND NEW.bot_id<>s.bot_id
      AND NEW.request_id='consult-'||s.request_id AND s.status='failed'
      AND sp.result IS NULL AND json_type(ap.result,'$.content')='text'
      AND length(CAST(json_extract(ap.result,'$.content') AS BLOB)) BETWEEN 1 AND 2048
      AND NOT EXISTS(SELECT 1 FROM tasks n WHERE n.chat_id=s.chat_id AND n.position>s.position)
      AND NOT EXISTS(SELECT 1 FROM host_effects e WHERE e.task_id=s.task_id)
      AND NOT EXISTS(SELECT 1 FROM catalog_checkpoints c WHERE c.task_id=s.task_id);
    UPDATE text_progress SET acknowledged=1 WHERE task_id=NEW.task_id;
    UPDATE text_progress SET paused=1 WHERE task_id IN
       (SELECT source_task FROM consultation_links WHERE advice_task=NEW.task_id);
    UPDATE tasks SET status='queued' WHERE task_id IN
       (SELECT source_task FROM consultation_links WHERE advice_task=NEW.task_id);
END;
