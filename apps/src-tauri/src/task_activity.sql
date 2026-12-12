WITH recent AS (
    SELECT position, task_id, status FROM tasks
    WHERE bot_id = ?1 ORDER BY position DESC LIMIT 100
)
SELECT t.position, t.status,
       count(CASE WHEN p.decision = 'approved' THEN 1 END),
       count(CASE WHEN p.decision = 'denied' THEN 1 END),
       count(CASE WHEN p.id IS NOT NULL AND p.decision IS NULL
                  AND t.status='waiting_permission'
                  AND r.attempt=(SELECT max(last.attempt) FROM task_runs last WHERE last.task_id=t.task_id) THEN 1 END),
       u.input_tokens,u.output_tokens,
       (SELECT c.detail FROM task_runs step JOIN task_checkpoints c ON c.run_id=step.id
        WHERE step.task_id=t.task_id AND c.detail IN
          ('text_limit:steps','text_limit:attempts','text_limit:time',
           'text_limit:tokens','text_limit:loop','text_limit:time_unknown')
        ORDER BY step.id DESC LIMIT 1)
FROM recent t
LEFT JOIN text_token_totals u ON u.task_id=t.task_id
LEFT JOIN task_runs r ON r.task_id = t.task_id
LEFT JOIN permission_requests p ON p.run_id = r.id
GROUP BY t.position, t.status
ORDER BY t.position DESC
