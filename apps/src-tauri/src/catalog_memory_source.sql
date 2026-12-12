-- Only return the host task identifier and a boolean. No model-controlled text crosses here.
SELECT t.task_id, json_array_length(k.metadata)>0
FROM tasks t JOIN registered_chats USING(bot_id,chat_id)
JOIN catalog_checkpoints k USING(task_id) JOIN text_progress progress USING(task_id)
WHERE t.bot_id=?1 AND t.chat_id=?2 AND t.request_id=?3 AND t.status='completed'
  AND progress.result IS NOT NULL
  AND EXISTS (
      SELECT 1 FROM task_runs r JOIN permission_requests p ON p.run_id=r.id
      JOIN task_checkpoints c ON c.run_id=r.id
      WHERE r.task_id=t.task_id AND p.decision='approved'
        AND c.detail=json_object('scope','search_published_skills','query',k.query)
  )
