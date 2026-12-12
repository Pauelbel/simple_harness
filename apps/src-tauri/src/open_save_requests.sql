SELECT t.bot_id,t.chat_id,t.position,p.id,r.attempt,p.decision IS NOT NULL
FROM tasks t JOIN registered_chats USING(bot_id,chat_id)
JOIN task_runs r USING(task_id)
JOIN permission_requests p ON p.run_id=r.id
JOIN task_checkpoints c ON c.run_id=r.id
WHERE t.bot_id=?1 AND t.status='waiting_permission'
  AND instr(c.detail,'save_task_result'||char(10))=1
  AND r.attempt=(SELECT max(last.attempt) FROM task_runs last WHERE last.task_id=t.task_id)
ORDER BY t.position
