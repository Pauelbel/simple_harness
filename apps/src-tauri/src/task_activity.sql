WITH recent AS (
    SELECT position, task_id, status FROM tasks
    WHERE bot_id = ?1 ORDER BY position DESC LIMIT 100
)
SELECT t.position, t.status,
       count(CASE WHEN p.decision = 'approved' THEN 1 END),
       count(CASE WHEN p.decision = 'denied' THEN 1 END),
       count(CASE WHEN p.id IS NOT NULL AND p.decision IS NULL THEN 1 END),
       u.input_tokens,u.output_tokens
FROM recent t
LEFT JOIN text_token_totals u ON u.task_id=t.task_id
LEFT JOIN task_runs r ON r.task_id = t.task_id
LEFT JOIN permission_requests p ON p.run_id = r.id
GROUP BY t.position, t.status
ORDER BY t.position DESC
