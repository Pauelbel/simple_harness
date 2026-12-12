"""Executable continuation contract, deliberately outside the shipping dispatcher."""
import json
import sqlite3
import unittest
from pathlib import Path

METADATA = (Path(__file__).resolve().parents[1] /
            "apps/src-tauri/src/published_metadata.sql").read_text()


def checkpoint(db, call, *, granted, previous):
    if not granted or previous is not None:
        raise ValueError("unavailable")
    if set(call) != {"id", "name", "arguments"} or call["name"] != "search_published_skills":
        raise ValueError("unknown call")
    call_id, args = call["id"], call["arguments"]
    if not isinstance(call_id, str) or not 1 <= len(call_id) <= 120:
        raise ValueError("invalid id")
    if not isinstance(args, dict) or set(args) != {"query"}:
        raise ValueError("invalid arguments")
    query = args["query"]
    if not isinstance(query, str) or len(query) > 160:
        raise ValueError("invalid query")
    words = query.lower().split()
    rows = []
    for ident, name, description in db.execute(METADATA):
        if all(w in (name+" "+description).lower() for w in words):
            row = {"id": ident, "name": name, "description": description}
            if len(json.dumps(rows+[row], ensure_ascii=False).encode()) > 4096:
                break
            rows.append(row)
            if len(rows) == 20:
                break
    return {"role":"tool", "tool_call_id":call_id, "content":json.dumps(rows, ensure_ascii=False)}


class CatalogContract(unittest.TestCase):
    def test_one_granted_call_then_text(self):
        db = sqlite3.connect(":memory:")
        self.addCleanup(db.close)
        db.executescript("""
            CREATE TABLE local_text_skill_versions(id,owner,name,description,body,contract);
            CREATE TABLE text_skill_heads(id,owner,name);
            CREATE TABLE bot_skill_drafts(name,body);
            INSERT INTO bot_skill_drafts VALUES ('foreign draft','private');
        """)
        for i in range(30):
            entry = (str(i),"owner","entry "+str(i))
            db.execute("INSERT INTO local_text_skill_versions VALUES (?,?,?,'visible','private',1)",entry)
            db.execute("INSERT INTO text_skill_heads VALUES (?,?,?)",entry)
        call = {"id":"c1","name":"search_published_skills","arguments":{"query":"entry"}}
        result = checkpoint(db,call,granted=True,previous=None)
        rows = json.loads(result["content"])
        self.assertEqual(len(rows),20)
        self.assertLessEqual(len(result["content"].encode()),4096)
        self.assertEqual(set(rows[0]),{"id","name","description"})
        self.assertNotIn("private",result["content"])
        self.assertEqual(result["tool_call_id"],call["id"])
        # Fixture's second model turn consumes only the correlated tool message.
        def synthetic_reply(message):
            return "Нашёл "+json.loads(message["content"])[0]["name"]
        self.assertEqual(synthetic_reply(result),"Нашёл entry 29")
        private = dict(call,arguments={"query":"foreign draft"})
        self.assertEqual(json.loads(checkpoint(db,private,granted=True,previous=None)["content"]),[])
        for request, grant, previous in [(call,False,None),(call,True,result),
                (dict(call,name="read_skill"),True,None),
                (dict(call,arguments={"query":"","owner":"other"}),True,None)]:
            with self.assertRaises(ValueError):
                checkpoint(db,request,granted=grant,previous=previous)
