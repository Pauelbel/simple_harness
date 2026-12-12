SELECT CASE
    WHEN repeated>=3 AND last_input=?3 THEN 'loop'
    WHEN steps IS NOT NULL AND used_steps>=steps THEN 'steps'
    WHEN attempts IS NOT NULL AND last_run IS NOT ?2 AND used_attempts>=attempts THEN 'attempts'
    WHEN seconds IS NOT NULL AND used_ms>=seconds*1000 THEN 'time'
END FROM text_budget WHERE task_id=?1
