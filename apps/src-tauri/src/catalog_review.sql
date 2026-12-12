SELECT r.id FROM tasks t JOIN registered_chats USING(bot_id,chat_id)
JOIN task_runs r USING(task_id) JOIN text_progress USING(task_id)
WHERE t.bot_id=?1 AND t.chat_id=?2 AND t.task_id=?3 AND r.id=?4
AND t.status='running' AND r.status='running' AND r.attempt=(
    SELECT max(attempt) FROM task_runs WHERE task_id=t.task_id)
AND NOT EXISTS(SELECT 1 FROM task_checkpoints WHERE run_id=r.id)
AND NOT EXISTS(SELECT 1 FROM catalog_checkpoints WHERE task_id=t.task_id)
AND NOT EXISTS(SELECT 1 FROM task_checkpoints c JOIN task_runs prev ON prev.id=c.run_id
    WHERE prev.task_id=t.task_id AND CASE WHEN json_valid(c.detail)
    THEN json_extract(c.detail,'$.scope')='search_published_skills' END)
