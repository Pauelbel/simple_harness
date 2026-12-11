import json
from .context import prepare
from .events import Event, Listener
from .models import Model, ToolCall
from .permissions import Permissions
from .sessions import Session
from .tools import Registry

DEFAULT_MODEL_STEPS = 9


def run(session: Session, model: Model, tools: Registry, permissions: Permissions,
        emit: Listener, goal_review_budget: int = 0, max_model_steps: int = DEFAULT_MODEL_STEPS) -> str:
    session.begin()
    try:
        messages = prepare(session.messages)
        emit(Event(session.id, "started"))
        seen = set()
        for step in range(max_model_steps):
            final_step = step + 1 == max_model_steps
            answer = model(messages)
            if isinstance(answer, ToolCall):
                if final_step:
                    break
                if answer.call_id:
                    if answer.call_id in seen:
                        raise ValueError("Duplicate tool call")
                    seen.add(answer.call_id)
                    messages.append(answer.request_message())
                result = tools.invoke(answer, permissions)
                emit(Event(session.id, "tool", answer.name, answer.call_id))
                messages.append(answer.result_message(result))
                continue
            if not isinstance(answer, str) or not answer.strip() or len(answer) > 24_000:
                raise ValueError("Invalid model reply")
            if goal_review_budget and not final_step:
                review = [
                    {"role": "assistant", "content": answer},
                    {"role": "user", "content": "Сверь ответ с закреплённой целью и результатами действий. "
                     "Если остался доступный шаг по текущей просьбе, выполни его. "
                     "Учитывай отказы и уже выполненные изменения. Если работа завершена или "
                     "требует решения пользователя, дай итоговый ответ."},
                ]
                size = len(json.dumps(messages + review, ensure_ascii=False).encode("utf-8"))
                if size <= goal_review_budget:
                    messages.extend(review)
                    goal_review_budget = 0
                    continue
            session.status = "completed"
            emit(Event(session.id, "completed"))
            return answer
        raise RuntimeError("Agent step limit reached")
    except Exception:
        session.status = "failed"
        emit(Event(session.id, "failed"))
        raise
