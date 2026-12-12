import json
import sqlite3
import tempfile
import unittest
from pathlib import Path

SQL = Path(__file__).resolve().parents[1] / 'apps/src-tauri/src'


class ConsultationLinkTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.path = Path(directory.name) / 'tasks.db'
        with sqlite3.connect(self.path) as db:
            db.executescript("""
                CREATE TABLE registered_chats(bot_id,chat_id);
                CREATE TABLE tasks(task_id PRIMARY KEY,bot_id,chat_id,request_id,status,position);
                CREATE TABLE text_progress(task_id,result,paused DEFAULT 0,acknowledged DEFAULT 0);
                CREATE TABLE host_effects(task_id);
                CREATE TABLE catalog_checkpoints(task_id);
                CREATE TABLE consultation_links(source_task PRIMARY KEY,advice_task UNIQUE,consumed DEFAULT 0);
                INSERT INTO registered_chats VALUES('a','1'),('b','2');
                INSERT INTO tasks VALUES('src','a','1','request','failed',1),
                    ('reply','b','2','consult-request','running',2);
                INSERT INTO text_progress(task_id) VALUES('src'),('reply');
            """)
            db.executescript((SQL / 'consultation_intent.sql').read_text())
            db.execute("INSERT INTO consultation_intents VALUES('reply','src')")

    def finish(self, db):
        db.execute("UPDATE text_progress SET result=? WHERE task_id='reply'",
                   (json.dumps({'content':'fixture'}),))
        db.execute("UPDATE tasks SET status='completed' WHERE task_id='reply'")

    def test_reopen_before_and_after_commit(self):
        db = sqlite3.connect(self.path)
        self.finish(db)
        db.close()  # process exit before commit rolls back the answer and link together
        with sqlite3.connect(self.path) as db:
            self.assertIsNone(db.execute("SELECT result FROM text_progress WHERE task_id='reply'").fetchone()[0])
            self.assertEqual(db.execute('SELECT count(*) FROM consultation_links').fetchone(), (0,))
            self.finish(db)
        with sqlite3.connect(self.path) as db:
            self.assertEqual(db.execute("SELECT status,paused FROM tasks JOIN text_progress USING(task_id) WHERE task_id='src'").fetchone(), ('queued',1))
            self.assertEqual(db.execute("SELECT acknowledged FROM text_progress WHERE task_id='reply'").fetchone(),(1,))
            db.execute("UPDATE tasks SET status='running' WHERE task_id='src'")
            reference = (SQL / 'consultation_reference.sql').read_text()
            self.assertIsNone(db.execute(reference, ('b','2','request')).fetchone())
            self.assertEqual(db.execute(reference, ('a','1','request')).fetchone(),('src',0,'fixture'))
            db.execute("UPDATE consultation_links SET consumed=1")
            self.assertEqual(db.execute(reference, ('a','1','request')).fetchone()[1],1)
            db.execute("UPDATE tasks SET status='cancelled' WHERE task_id='src'")
            self.assertIsNone(db.execute(reference, ('a','1','request')).fetchone())

    def test_stale_or_unbound_answer_cannot_requeue(self):
        for change in [
            "DELETE FROM consultation_intents",
            "UPDATE tasks SET chat_id='other' WHERE task_id='reply'",
            "UPDATE tasks SET request_id='other' WHERE task_id='reply'",
            "INSERT INTO host_effects VALUES('src')",
            "INSERT INTO tasks VALUES('new','a','1','later','queued',3)",
        ]:
            with self.subTest(change=change), sqlite3.connect(self.path) as db:
                db.execute(change)
                self.finish(db)
                self.assertEqual(db.execute('SELECT count(*) FROM consultation_links').fetchone(), (0,))
                self.assertEqual(db.execute("SELECT status FROM tasks WHERE task_id='src'").fetchone(), ('failed',))
                db.rollback()
