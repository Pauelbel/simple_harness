import json
import sqlite3
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1] / 'apps/src-tauri/src'


class TextUsageTests(unittest.TestCase):
    def setUp(self):
        self.db = sqlite3.connect(':memory:')
        self.addCleanup(self.db.close)
        self.db.executescript("""
            CREATE TABLE registered_bots(bot_id TEXT PRIMARY KEY);
            CREATE TABLE tasks(task_id TEXT PRIMARY KEY,bot_id TEXT,position INTEGER,status TEXT);
            CREATE TABLE task_runs(id INTEGER PRIMARY KEY,task_id TEXT);
            CREATE TABLE permission_requests(id INTEGER,run_id INTEGER,decision TEXT);
            CREATE TABLE text_progress(task_id TEXT PRIMARY KEY);
            CREATE TABLE text_budget(task_id TEXT PRIMARY KEY,used_steps INTEGER);
            INSERT INTO tasks VALUES('one','a',1,'completed'),('two','b',2,'completed');
            INSERT INTO text_budget VALUES('one',2),('two',1);
        """)
        self.db.executescript((ROOT / 'token_usage.sql').read_text())

    def record(self, task, step, response):
        self.db.execute("""INSERT INTO text_step_usage VALUES(?,?,json_extract(?3,'$.usage.prompt_tokens'),
                        json_extract(?3,'$.usage.completion_tokens'))""",(task,step,json.dumps(response)))

    def report(self, bot):
        return self.db.execute((ROOT/'task_activity.sql').read_text(),(bot,)).fetchone()[-2:]

    def test_partial_missing_and_zero_are_distinct(self):
        self.record('one',1,{'usage':{'prompt_tokens':0,'completion_tokens':4}})
        self.assertEqual(self.report('a'),(None,None))
        self.record('one',2,{'usage':{'completion_tokens':5}})
        self.assertEqual(self.report('a'),(None,9))
        self.record('two',1,{'usage':{'prompt_tokens':0,'completion_tokens':0}})
        self.assertEqual(self.report('b'),(0,0))

    def test_hard_limit_pinned_and_foreign_owner_excluded(self):
        self.db.execute("INSERT INTO bot_token_limit VALUES('a',100)")
        self.db.execute("INSERT INTO text_progress SELECT task_id FROM tasks")
        self.db.execute("DELETE FROM bot_token_limit")
        self.assertEqual(self.db.execute('SELECT * FROM task_token_limit').fetchall(),[('one',100)])
