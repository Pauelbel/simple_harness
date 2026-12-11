"""One JSON-lines conversation over private pipes. No listener or disk queue."""

import json
import sys

from .bots.agent_loop import run
from .bots.events import Event
from .bots.models import ToolCall
from .bots.permissions import Permissions
from .bots.sessions import Session
from .bots.tools import Registry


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


def summarize(messages):
    send("model", messages=messages, summary=True)
    return receive()["content"]


def publish(event: Event):
    details = {"tool": event.tool, "callId": event.call_id} if event.tool else {}
    send("event", session=event.session, kind=event.kind, **details)


def main():
    request = receive()
    session = Session(request["session"], request["messages"])
    allowed = frozenset(request.get("tools", []))
    if allowed and session.messages and session.messages[0].get("role") == "system":
        session.messages[0]["content"] += (
            "\n\nПодбери подходящий инструмент или сохранённый навык проекта. "
            "При необходимости напиши Python-скрипт. Проверяй результат по данным задачи. "
            "Когда проверенный способ стоит повторять, предложи сохранить краткую инструкцию "
            "в файл *.skill.md проекта через write_file: приложение покажет её пользователю. "
            "После каждого результата выполняй следующий доступный шаг самостоятельно. "
            "Когда результат готов, сообщи его. Если нужны данные пользователя, кратко укажи, "
            "что уже выполнено, и задай конкретный вопрос. "
            "Уважай отказ и продолжай только разрешёнными действиями."
        )
    registry = Registry()
    def broker(name):
        def invoke(**arguments):
            send("tool", name=name, arguments=arguments)
            return receive()["result"]
        return invoke
    for name in allowed:
        registry.register(name, broker(name))
    answer = run(session, complete, registry, Permissions(allowed), publish,
                 goal_review_budget=request.get("goalReviewBudget", 0),
                 max_model_steps=request.get("maxModelSteps"), context_budget=request.get("contextBudget", 0),
                 summarize=summarize, summary_budget=request.get("summaryBudget", 0))
    send("result", content=answer)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, KeyError, TypeError, RuntimeError, PermissionError) as error:
        send("error", message=str(error)[:500])
        sys.exit(1)
