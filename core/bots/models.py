from collections.abc import Callable
from dataclasses import dataclass
import json


@dataclass(frozen=True)
class ToolCall:
    name: str
    arguments: dict
    call_id: str | None = None

    def request_message(self):
        return {
            "role": "assistant", "content": None,
            "tool_calls": [{
                "id": self.call_id, "type": "function",
                "function": {"name": self.name, "arguments": json.dumps(self.arguments)},
            }],
        }

    def result_message(self, content):
        message = {"role": "tool", "content": content}
        if self.call_id:
            message["tool_call_id"] = self.call_id
        else:
            message["name"] = self.name
        return message


Model = Callable[[list[dict[str, str]]], str | ToolCall]
