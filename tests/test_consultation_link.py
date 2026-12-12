import json
import sqlite3
import unittest
import tempfile
from pathlib import Path

LINK = (Path(__file__).resolve().parents[1] / 'apps/src-tauri/src/consultation_link.sql').read_text()


class ConsultationLinkTests(unittest.TestCase):
    def test_exact_source_and_completed_advisor_only_once(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        path = Path(directory.name) / 'tasks.db'
        db = sqlite3.connect(path)
        self.addCleanup(db.close)
        db.executescript("""
            CREATE TABLE registered_chats(bot_id, chat_id);
            CREATE TABLE tasks(task_id,bot_id,chat_id,request_id,status,position);
            CREATE TABLE text_progress(task_id,result);
            CREATE TABLE host_effects(task_id);
            CREATE TABLE catalog_checkpoints(task_id);
            CREATE TABLE consultation_links(source_task PRIMARY KEY,advice_task UNIQUE, consumed INTEGER DEFAULT 0);
            INSERT INTO registered_chats VALUES('a','1'),('b','2');
            INSERT INTO tasks VALUES('src','a','1','request','failed',1),
                ('reply','b','2','consult-request','completed',2);
            INSERT INTO text_progress VALUES('src',NULL);
        """)
        db.execute("INSERT INTO text_progress VALUES('reply',?)", (json.dumps({'content':'fixture'}),))
        args = ('a','1','request','b','2','fixture')
        for bad in [('b','2',*args[2:]), (*args[:4],'1','fixture'), (*args[:5],'foreign')]:
            self.assertEqual(db.execute(LINK,bad).rowcount,0)
        self.assertEqual(db.execute(LINK,args).rowcount,1)
        with self.assertRaises(sqlite3.IntegrityError):
            db.execute(LINK,args)
        self.assertEqual(db.execute('SELECT source_task,advice_task FROM consultation_links').fetchall(),[('src','reply')])
        db.execute("UPDATE tasks SET status='running' WHERE task_id='src'")
        db.commit()
        reference = (Path(__file__).resolve().parents[1] /
                     'apps/src-tauri/src/consultation_reference.sql').read_text()
        with sqlite3.connect(path) as reopened:
            self.assertIsNone(reopened.execute(reference, ('b','2','request')).fetchone())
            self.assertEqual(reopened.execute(reference, ('a','1','request')).fetchone(),
                             ('src',0,'fixture'))
            reopened.execute("UPDATE consultation_links SET consumed=1 WHERE source_task='src'")
            self.assertEqual(reopened.execute(reference, ('a','1','request')).fetchone()[1],1)
            reopened.execute("UPDATE tasks SET status='cancelled' WHERE task_id='src'")
            self.assertIsNone(reopened.execute(reference, ('a','1','request')).fetchone())
