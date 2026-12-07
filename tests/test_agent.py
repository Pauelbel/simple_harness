import json
import subprocess
import sys
import unittest
from pathlib import Path

from core.agent_loop import run
from core.models import ToolCall
from core.permissions import Permissions
from core.sessions import Session
from core.tools import Registry


class AgentTests(unittest.TestCase):
    def setUp(self):
        self.session = Session("test", [{"role": "user", "content": "Привет"}])
        self.events = []
        self.calls = []
        self.tools = Registry()
        self.tools.register("lookup", lambda word: self.calls.append(word) or "найдено")

    def execute(self, model, allowed=()):
        return run(self.session, model, self.tools, Permissions(frozenset(allowed)), self.events.append)

    def test_tool_round_trip(self):
        def model(messages):
            if messages[-1]["role"] == "user":
                return ToolCall("lookup", {"word": "пример"})
            return messages[-1]["content"]

        self.assertEqual(self.execute(model, ["lookup"]), "найдено")
        self.assertEqual(self.calls, ["пример"])
        self.assertEqual([event.kind for event in self.events], ["started", "tool", "completed"])
        self.assertTrue(all(event.session == "test" for event in self.events))
        with self.assertRaises(RuntimeError):
            self.execute(model)

    def test_denied_and_unknown_tools_never_run(self):
        for name in ["lookup", "unknown"]:
            self.setUp()
            with self.assertRaises(PermissionError):
                self.execute(lambda _: ToolCall(name, {}), ["unknown"])
            self.assertEqual(self.calls, [])
            self.assertEqual(self.session.status, "failed")

    def test_loop_limit(self):
        with self.assertRaises(RuntimeError):
            self.execute(lambda _: ToolCall("lookup", {"word": "a"}), ["lookup"])
        self.assertLessEqual(len(self.calls), 8)

    def test_context_rejects_invalid_or_excessive_input_before_inference(self):
        for content in ["", "   ", "🙂" * 48001]:
            self.setUp()
            self.session.messages[0]["content"] = content
            with self.assertRaises(ValueError):
                self.execute(lambda _: self.fail("unexpected inference"))

    def test_process_uses_only_the_current_turn(self):
        for message in ["Первый", "Второй"]:
            request = {"session": "test", "messages": [{"role": "user", "content": message}]}
            response = {"content": "OK"}
            stdin = "".join(json.dumps(data) + "\n" for data in (request, response))
            result = subprocess.run([sys.executable, "-B", "-m", "core"], input=stdin,
                                    capture_output=True, encoding="utf8", timeout=5, check=True,
                                    cwd=Path(__file__).resolve().parents[1])
            frames = [json.loads(line) for line in result.stdout.splitlines()]
            self.assertEqual([frame["type"] for frame in frames], ["event", "model", "event", "result"])
            self.assertEqual(frames[1]["messages"], request["messages"])
            self.assertEqual(frames[-1]["content"], "OK")
