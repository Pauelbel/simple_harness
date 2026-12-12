SELECT t.position, max(r.attempt), timing.queued_at, timing.started_at, timing.finished_at,
       (SELECT count(*) FROM host_effects e WHERE e.task_id=t.task_id AND e.status='confirmed' AND e.step='save_task_result')
FROM (SELECT position,task_id FROM tasks WHERE bot_id=?1 ORDER BY position DESC LIMIT 100) t
LEFT JOIN task_timing timing USING(task_id)
LEFT JOIN task_runs r USING(task_id)
GROUP BY t.position ORDER BY t.position DESC
