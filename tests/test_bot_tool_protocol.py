import json
import subprocess
import sys
import unittest


class FileBrokerProtocolTests(unittest.TestCase):
    def begin(self, tools, **options):
        process = subprocess.Popen([sys.executable, "-B", "-m", "core"], encoding="utf-8",
                                   stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        def close():
            if process.poll() is None:
                process.kill()
            process.communicate(timeout=3)
        self.addCleanup(close)
        def write(value):
            process.stdin.write(json.dumps(value) + "\n")
            process.stdin.flush()
        def read():
            return json.loads(process.stdout.readline())
        write({"session":"test","tools":tools,"messages":[{"role":"user","content":"Read the fixture"}],**options})
        self.assertEqual(read()["kind"],"started")
        self.assertEqual(read()["type"],"model")
        return write,read

    def test_typed_tool_result_is_linked_and_returned_to_model(self):
        write,read=self.begin(["read_file"])
        write({"call":{"id":"a","name":"read_file","arguments":{"path":"fixture.txt","count":20,"offset":0}}})
        self.assertEqual(read(),{"type":"tool","name":"read_file","arguments":{"count":20,"offset":0,"path":"fixture.txt"}})
        write({"result":"fixture text"})
        self.assertEqual(read(),{"type":"event","session":"test","kind":"tool","tool":"read_file","callId":"a"})
        before,after=read()["messages"][-2:]
        self.assertEqual(before["tool_calls"][0]["id"],"a")
        self.assertEqual(after,{"role":"tool","tool_call_id":"a","content":"fixture text"})
        write({"content":"Finished"})
        self.assertEqual(read()["kind"],"completed")
        self.assertEqual(read()["content"],"Finished")

    def test_unregistered_call_never_reaches_broker(self):
        write,read=self.begin(["read_file"])
        write({"call":{"id":"a","name":"write_file","arguments":{}}})
        self.assertEqual(read()["kind"],"failed")
        self.assertEqual(read()["type"],"error")

    def test_host_can_limit_turn_to_one_model_request(self):
        write,read=self.begin(["read_file"],maxModelSteps=1)
        write({"call":{"id":"a","name":"read_file","arguments":{}}})
        self.assertEqual(read()["kind"],"failed")
        self.assertEqual(read()["type"],"error")

    def test_duplicate_provider_call_id_is_not_replayed(self):
        write,read=self.begin(["read_file"])
        call={"call":{"id":"same","name":"read_file","arguments":{"path":"fixture.txt"}}}
        write(call)
        self.assertEqual(read()["type"],"tool")
        write({"result":"ok"})
        self.assertEqual(read()["kind"],"tool")
        self.assertEqual(read()["type"],"model")
        write(call)
        self.assertEqual(read()["kind"],"failed")
        self.assertEqual(read()["type"],"error")
