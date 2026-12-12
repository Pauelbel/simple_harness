SELECT EXISTS (
    SELECT 1 FROM tasks t JOIN registered_chats USING(bot_id,chat_id)
    JOIN task_runs r ON r.task_id=t.task_id
    WHERE t.bot_id=?1 AND t.chat_id=?2 AND t.task_id=?3 AND r.id=?4
      AND t.status='running' AND r.status='running'
      AND r.attempt=(SELECT max(last.attempt) FROM task_runs last WHERE last.task_id=t.task_id)
)
