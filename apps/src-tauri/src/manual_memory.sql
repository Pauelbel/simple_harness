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
COMMIT;
