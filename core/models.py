from collections.abc import Callable
from dataclasses import dataclass


@dataclass(frozen=True)
class ToolCall:
    name: str
    arguments: dict


Model = Callable[[list[dict[str, str]]], str | ToolCall]
