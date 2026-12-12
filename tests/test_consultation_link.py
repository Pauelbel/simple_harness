import json
import sqlite3
import unittest
from pathlib import Path

LINK = (Path(__file__).resolve().parents[1] / 'apps/src-tauri/src/consultation_link.sql').read_text()


class ConsultationLinkTests(unittest.TestCase):
    def test_exact_source_and_completed_advisor_only_once(self):
        db = sqlite3.connect(':memory:')
        self.addCleanup(db.close)
        db.executescript("""
            CREATE TABLE registered_chats(bot_id, chat_id);
            CREATE TABLE tasks(task_id,bot_id,chat_id,request_id,status,position);
            CREATE TABLE text_progress(task_id,result);
            CREATE TABLE host_effects(task_id);
            CREATE TABLE catalog_checkpoints(task_id);
            CREATE TABLE consultation_links(source_task PRIMARY KEY,advice_task UNIQUE);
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
        self.assertEqual(db.execute('SELECT * FROM consultation_links').fetchall(),[('src','reply')])
