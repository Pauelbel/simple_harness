-- Equal follow-up text shares one marker within the task, even across attempts.
-- Keep only a row ID in the budget checkpoint.
SELECT coalesce(min(id),0) FROM pending_updates
WHERE task_id=?1 AND message=(
    SELECT message FROM pending_updates WHERE task_id=?1 AND delivered_run IS NOT NULL
    ORDER BY id DESC LIMIT 1
)
