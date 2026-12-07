"""One JSON-lines conversation over private pipes. No listener or disk queue."""

import json
import sys

from .agent_loop import run
from .events import Event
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
    return receive()["content"]


def publish(event: Event):
    send("event", session=event.session, kind=event.kind)


def main():
    request = receive()
    session = Session(request["session"], request["messages"])
    # The desktop grants inference only. Text from a model never becomes a tool call.
    answer = run(session, complete, Registry(), Permissions(), publish)
    send("result", content=answer)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, KeyError, TypeError, RuntimeError, PermissionError):
        send("error")
        sys.exit(1)
