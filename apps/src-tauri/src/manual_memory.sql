BEGIN IMMEDIATE;
CREATE TABLE IF NOT EXISTS facts(id TEXT NOT NULL UNIQUE, text TEXT NOT NULL, key TEXT NOT NULL UNIQUE, chat TEXT NOT NULL);
CREATE VIRTUAL TABLE IF NOT EXISTS idx USING fts5(text, content='facts', content_rowid='rowid');
CREATE TRIGGER IF NOT EXISTS facts_ai AFTER INSERT ON facts BEGIN
  INSERT INTO idx(rowid,text) VALUES(new.rowid,new.text);
END;
CREATE TRIGGER IF NOT EXISTS facts_ad AFTER DELETE ON facts BEGIN
  INSERT INTO idx(idx,rowid,text) VALUES('delete',old.rowid,old.text);
END;
CREATE TRIGGER IF NOT EXISTS facts_au AFTER UPDATE ON facts BEGIN
  INSERT INTO idx(idx,rowid,text) VALUES('delete',old.rowid,old.text);
  INSERT INTO idx(rowid,text) VALUES(new.rowid,new.text);
END;
CREATE TABLE IF NOT EXISTS vectors(id TEXT PRIMARY KEY, endpoint TEXT NOT NULL, model TEXT NOT NULL, vector BLOB NOT NULL);
CREATE TRIGGER IF NOT EXISTS invalidate_vector_edit AFTER UPDATE ON facts BEGIN DELETE FROM vectors WHERE id=old.id; END;
CREATE TRIGGER IF NOT EXISTS invalidate_vector_delete AFTER DELETE ON facts BEGIN DELETE FROM vectors WHERE id=old.id; END;
CREATE TABLE IF NOT EXISTS extraction_config(singleton INTEGER PRIMARY KEY CHECK(singleton=1), server TEXT NOT NULL, model TEXT NOT NULL, revision TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS extracted_sources(task TEXT NOT NULL, stage TEXT NOT NULL, chat TEXT NOT NULL, fact TEXT NOT NULL, kind TEXT NOT NULL, recorded INTEGER NOT NULL DEFAULT(unixepoch()), PRIMARY KEY(task,stage));
CREATE TABLE IF NOT EXISTS fact_slots(slot TEXT PRIMARY KEY, fact TEXT NOT NULL, manual INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS extracted_by_fact ON extracted_sources(fact,recorded);
CREATE VIEW IF NOT EXISTS memory_origin AS SELECT e.fact AS id,e.kind||' · '||e.stage||' · '||datetime(e.recorded,'unixepoch')||' UTC · '||e.task AS label FROM extracted_sources e WHERE e.rowid=(SELECT min(p.rowid) FROM extracted_sources p WHERE p.fact=e.fact);
CREATE TABLE IF NOT EXISTS chat_memory_delivery(singleton INTEGER PRIMARY KEY CHECK(singleton=1),server TEXT NOT NULL,model TEXT NOT NULL,revision TEXT NOT NULL);
COMMIT;
