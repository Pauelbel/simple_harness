-- Link the completed text recommendation to the same failed request. Keep its
-- content in the consultant's existing result row, without a second copy.
INSERT INTO consultation_links(source_task, advice_task)
SELECT s.task_id, a.task_id FROM tasks s
JOIN registered_chats sc ON sc.bot_id=s.bot_id AND sc.chat_id=s.chat_id
JOIN text_progress sp ON sp.task_id=s.task_id
JOIN tasks a ON a.request_id='consult-' || s.request_id AND a.bot_id<>s.bot_id
JOIN registered_chats ac ON ac.bot_id=a.bot_id AND ac.chat_id=a.chat_id
JOIN text_progress ap ON ap.task_id=a.task_id
WHERE s.bot_id=?1 AND s.chat_id=?2 AND s.request_id=?3 AND s.status='failed'
  AND a.bot_id=?4 AND a.chat_id=?5 AND a.status='completed'
  AND json_extract(ap.result,'$.content')=?6 AND sp.result IS NULL
  AND NOT EXISTS(SELECT 1 FROM tasks n WHERE n.chat_id=s.chat_id AND n.position>s.position)
  AND NOT EXISTS(SELECT 1 FROM host_effects e WHERE e.task_id=s.task_id)
  AND NOT EXISTS(SELECT 1 FROM catalog_checkpoints c WHERE c.task_id=s.task_id)
