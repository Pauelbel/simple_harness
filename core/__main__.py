"""One JSON-lines conversation over private pipes. No listener or disk queue."""

import json
import sys

from .agent_loop import run
from .events import Event
from .models import ToolCall
from .permissions import Permissions
from .sessions import Session
from .tools import Registry


def receive():
    line = sys.stdin.buffer.readline(1024 * 1024)
    if not line.endswith(b"\n"):
        raise ValueError("Missing or oversized frame")
    return json.loads(line)


def send(frame_type, **fields):
    print(json.dumps({"type": frame_type, **fields}, ensure_ascii=True), flush=True)


def complete(messages):
    send("model", messages=messages)
    response = receive()
    if "call" in response:
        call = response["call"]
        return ToolCall(call["name"], call["arguments"], call["id"])
    return response["content"]


def publish(event: Event):
    send("event", session=event.session, kind=event.kind)


def main():
    request = receive()
    session = Session(request["session"], request["messages"])
    allowed = frozenset(request.get("tools", []))
    registry = Registry()
    def broker(name):
        def invoke(**arguments):
            send("tool", name=name, arguments=arguments)
            return receive()["result"]
        return invoke
    for name in allowed:
        registry.register(name, broker(name))
    answer = run(session, complete, registry, Permissions(allowed), publish)
    send("result", content=answer)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, KeyError, TypeError, RuntimeError, PermissionError):
        send("error")
        sys.exit(1)
