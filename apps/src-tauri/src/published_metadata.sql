SELECT v.id, v.name, v.description
FROM text_skill_heads h
JOIN local_text_skill_versions v ON v.id=h.id AND v.owner=h.owner AND v.name=h.name
WHERE v.contract=1
ORDER BY v.rowid DESC
