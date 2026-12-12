SELECT l.source_task,l.consumed,json_extract(p.result,'$.content')
FROM tasks s JOIN consultation_links l ON l.source_task=s.task_id
JOIN tasks a ON a.task_id=l.advice_task AND a.bot_id<>s.bot_id
AND a.request_id='consult-'||s.request_id AND a.status='completed'
JOIN text_progress p ON p.task_id=l.advice_task
WHERE s.bot_id=? AND s.chat_id=? AND s.request_id=? AND s.status='running'
