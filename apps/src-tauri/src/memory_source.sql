-- Extract only the final owner declaration. Neither the reply nor saved content
-- establishes whether the method used to produce it solved the owner's task.
SELECT t.task_id, json_extract(t.message, '$[#-1].content')
FROM tasks t
JOIN registered_chats USING(bot_id, chat_id)
JOIN text_progress p USING(task_id)
WHERE t.bot_id=?1 AND t.chat_id=?2 AND t.request_id=?3
  AND t.status='completed' AND p.result IS NOT NULL
  AND json_extract(t.message, '$[#-1].role')='user'
  AND json_type(t.message, '$[#-1].content')='text'
  AND length(CAST(json_extract(t.message, '$[#-1].content') AS BLOB)) BETWEEN 1 AND 1024
  AND (NOT ?4 OR EXISTS (
      SELECT 1 FROM host_effects e WHERE e.task_id=t.task_id
      AND e.step='save_task_result' AND e.status='confirmed'
  ))
