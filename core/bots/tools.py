from collections.abc import Callable

from .models import ToolCall
from .permissions import Permissions


class Registry:
    def __init__(self):
        self._tools: dict[str, Callable[..., str]] = {}

    def register(self, name: str, handler: Callable[..., str]):
        if not name or name in self._tools or not callable(handler):
            raise ValueError("Invalid or duplicate tool")
        self._tools[name] = handler

    def invoke(self, call: ToolCall, permissions: Permissions) -> str:
        permissions.require(call.name)
        handler = self._tools.get(call.name)
        if handler is None:
            raise PermissionError("Unknown tool: " + call.name)
        result = handler(**call.arguments)
        if not isinstance(result, str) or len(result) > 24_000:
            raise ValueError("Invalid tool result")
        return result
