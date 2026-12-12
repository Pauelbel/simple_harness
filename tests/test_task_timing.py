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
