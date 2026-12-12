import sqlite3
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1] / 'apps/src-tauri/src'


class TaskTimingTest(unittest.TestCase):
    def test_history_is_scoped_and_old_rows_keep_unknown_times(self):
        with sqlite3.connect(':memory:') as db:
            db.executescript("""
                CREATE TABLE tasks(position INTEGER PRIMARY KEY, task_id TEXT UNIQUE, bot_id TEXT, status TEXT);
                CREATE TABLE task_runs(task_id TEXT, attempt INTEGER);
                CREATE TABLE host_effects(task_id TEXT, step TEXT, status TEXT);
                INSERT INTO tasks VALUES(1,'old','a','completed');
            """)
            db.executescript((ROOT / 'task_timing.sql').read_text())
            db.executescript("""
                INSERT INTO tasks VALUES(2,'live','a','queued'),(3,'foreign','b','queued');
                UPDATE tasks SET status='running' WHERE task_id='live';
                INSERT INTO task_runs VALUES('live',1),('live',2);
                INSERT INTO host_effects VALUES('live','save_task_result','confirmed');
                UPDATE tasks SET status='completed' WHERE task_id='live';
            """)
            query = (ROOT / 'task_run_details.sql').read_text()
            live, old = db.execute(query, ('a',)).fetchall()
            self.assertEqual(old, (1, None, None, None, None, 0))
            self.assertEqual((live[0], live[1], live[5]), (2, 2, 1))
            self.assertLessEqual(live[2], live[3])
            self.assertLessEqual(live[3], live[4])
            self.assertEqual(len(db.execute(query, ('b',)).fetchall()), 1)

    def test_open_save_links_exclude_private_text_and_stale_attempts(self):
        with sqlite3.connect(':memory:') as db:
            db.executescript("""
                CREATE TABLE registered_chats(bot_id, chat_id);
                CREATE TABLE tasks(bot_id, chat_id, task_id, position, status);
                CREATE TABLE task_runs(id, task_id, attempt);
                CREATE TABLE permission_requests(id, run_id, decision);
                CREATE TABLE task_checkpoints(run_id, detail);
                INSERT INTO registered_chats VALUES('owner','sibling'),('foreign','other');
                INSERT INTO tasks VALUES('owner','sibling','a',7,'waiting_permission'),
                    ('foreign','other','b',8,'waiting_permission');
                INSERT INTO task_runs VALUES(1,'a',1),(2,'a',2),(3,'b',1);
                INSERT INTO permission_requests VALUES(11,1,NULL),(12,2,NULL),(13,3,NULL);
                INSERT INTO task_checkpoints SELECT id,'save_task_result'||char(10)||'private fixture' FROM task_runs;
            """)
            query = (ROOT / 'open_save_requests.sql').read_text()
            self.assertEqual(db.execute(query, ('owner',)).fetchall(), [('owner','sibling',7,12,2,0)])
            db.execute("UPDATE permission_requests SET decision='approved' WHERE id=12")
            self.assertEqual(db.execute(query, ('owner',)).fetchall(), [('owner','sibling',7,12,2,1)])
            db.execute("UPDATE tasks SET status='completed' WHERE task_id='a'")
            self.assertEqual(db.execute(query, ('owner',)).fetchall(), [])
