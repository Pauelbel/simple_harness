import json
from .context import prepare
from .events import Event, Listener
from .models import Model, ToolCall
from .permissions import Permissions
from .sessions import Session
from .tools import Registry


def run(session: Session, model: Model, tools: Registry, permissions: Permissions,
        emit: Listener) -> str:
    session.begin()
    try:
        messages = prepare(session.messages)
        emit(Event(session.id, "started"))
        seen = set()
        for step in range(9):
            answer = model(messages)
            if isinstance(answer, ToolCall):
                if step == 8:
                    break
                if answer.call_id:
                    if answer.call_id in seen:
                        raise ValueError("Duplicate tool call")
                    seen.add(answer.call_id)
                    messages.append({"role":"assistant","content":None,"tool_calls":[{"id":answer.call_id,
                        "type":"function","function":{"name":answer.name,"arguments":json.dumps(answer.arguments)}}]})
                result = tools.invoke(answer, permissions)
                emit(Event(session.id, "tool", answer.name))
                messages.append({"role": "tool", "tool_call_id": answer.call_id, "content": result} if answer.call_id else
                    {"role": "tool", "name": answer.name, "content": result})
                continue
            if not isinstance(answer, str) or not answer.strip() or len(answer) > 24_000:
                raise ValueError("Invalid model reply")
            session.status = "completed"
            emit(Event(session.id, "completed"))
            return answer
        raise RuntimeError("Agent step limit reached")
    except Exception:
        session.status = "failed"
        emit(Event(session.id, "failed"))
        raise
