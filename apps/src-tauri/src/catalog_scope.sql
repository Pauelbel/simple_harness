-- Only the immediately preceding owner decision authorizes the resumed run.
SELECT json_extract(c.detail,'$.query')
FROM tasks t JOIN registered_chats USING(bot_id,chat_id)
JOIN task_runs live ON live.task_id=t.task_id AND live.status='running'
JOIN task_runs prior ON prior.task_id=t.task_id AND prior.attempt=live.attempt-1
JOIN permission_requests p ON p.run_id=prior.id AND p.decision='approved'
JOIN task_checkpoints c ON c.run_id=p.run_id
WHERE t.task_id=?1 AND t.bot_id=?2 AND t.chat_id=?3 AND t.status='running'
AND CASE WHEN json_valid(c.detail) THEN
  json_type(c.detail,'$.query')='text'
  AND length(json_extract(c.detail,'$.query'))<=160
  AND c.detail=json_object('scope','search_published_skills','query',json_extract(c.detail,'$.query'))
END
