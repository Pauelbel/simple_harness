"""Exercise the queue's production SQL at deterministic dispatch boundaries."""
import sqlite3
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1] / 'apps/src-tauri/src'
CHECK = (ROOT / 'text_budget_check.sql').read_text()


class TextLimitTests(unittest.TestCase):
    def setUp(self):
        self.db = sqlite3.connect(':memory:')
        self.addCleanup(self.db.close)
        self.db.executescript("""
            CREATE TABLE tasks(task_id TEXT PRIMARY KEY,bot_id TEXT,status TEXT);
            CREATE TABLE text_progress(task_id TEXT PRIMARY KEY);
            CREATE TABLE registered_bots(bot_id TEXT PRIMARY KEY);
            CREATE VIEW ready_tasks AS SELECT * FROM tasks WHERE status='queued';
        """)
        self.db.executescript((ROOT / 'text_limits.sql').read_text())
        self.db.executescript("""
            INSERT INTO bot_text_limits VALUES('a',2,1,5),('b',NULL,NULL,NULL);
            INSERT INTO tasks VALUES('first','a','queued'),('next','a','queued'),('other','b','queued');
            INSERT INTO text_progress SELECT task_id FROM tasks;
        """)

    def reason(self, task='first', run=1, revision=0):
        return self.db.execute(CHECK,(task,run,revision)).fetchone()[0]

    def test_pinned_limits_and_dispatch_boundaries(self):
        self.db.execute("UPDATE bot_text_limits SET steps=9 WHERE bot='a'")
        self.assertIsNone(self.reason())
        self.db.execute("UPDATE text_budget SET used_steps=1,used_attempts=1,last_run=1,used_ms=4999 WHERE task_id='first'")
        self.assertIsNone(self.reason())
        self.assertEqual(self.reason(run=2),'attempts')
        self.db.execute("UPDATE text_budget SET used_ms=5000 WHERE task_id='first'")
        self.assertEqual(self.reason(),'time')
        self.db.execute("UPDATE text_budget SET used_steps=2 WHERE task_id='first'")
        self.assertEqual(self.reason(),'steps')
        self.assertIsNone(self.reason('other'))

    def test_parked_task_releases_queue_until_owner_resumes(self):
        self.db.execute("UPDATE text_budget SET reason='steps',used_steps=2 WHERE task_id='first'")
        self.assertEqual(self.db.execute("SELECT task_id FROM ready_text_budget WHERE bot_id='a'").fetchall(),[('next',)])
        self.db.execute("UPDATE bot_text_limits SET steps=4 WHERE bot='a'")
        self.assertEqual(self.reason(),'steps')
        self.db.execute("UPDATE text_budget SET steps=(SELECT steps FROM bot_text_limits WHERE bot='a'),reason=NULL WHERE task_id='first'")
        self.assertIsNone(self.reason())

    def test_identical_updates_reuse_marker_and_new_text_advances(self):
        self.db.executescript("""
            CREATE TABLE pending_updates(id INTEGER PRIMARY KEY,task_id TEXT,message TEXT,delivered_run INTEGER);
            INSERT INTO pending_updates VALUES(1,'other','again',1),(2,'first','again',1),(3,'first','again',2);
        """)
        query = (ROOT / 'text_budget_input.sql').read_text()
        self.assertEqual(self.db.execute(query, ('first',)).fetchone(), (2,))
        self.db.execute("INSERT INTO pending_updates VALUES(4,'first','new input',2)")
        self.assertEqual(self.db.execute(query, ('first',)).fetchone(), (4,))

    def test_same_input_guard_survives_disabled_budgets(self):
        self.db.execute("UPDATE text_budget SET repeated=3,last_input=7 WHERE task_id='other'")
        self.assertEqual(self.reason('other',4,7),'loop')
        self.assertIsNone(self.reason('other',4,8))
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute("UPDATE bot_text_limits SET seconds=-1")
