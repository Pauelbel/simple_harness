from collections import deque
from hashlib import sha256
from .context import prepare
from .events import Event, Listener
from .models import Model, ToolCall
from .permissions import Permissions
from .sessions import Session
from .tools import Registry
from .turn_context import compact, encoded, size


def run(session: Session, model: Model, tools: Registry, permissions: Permissions,
        emit: Listener, goal_review_budget: int = 0, max_model_steps: int | None = None,
        context_budget: int = 0, summarize=None, summary_budget: int = 0) -> str:
    session.begin()
    try:
        messages = prepare(session.messages)
        emit(Event(session.id, "started"))
        task = messages[-1]
        seen = set()
        recent = deque(maxlen=16)
        stalled = 0
        step = 0
        while max_model_steps is None or step < max_model_steps:
            if context_budget and summarize:
                messages = compact(messages, task, context_budget, summarize, summary_budget or context_budget)
            step += 1
            final_step = step == max_model_steps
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
                observation = sha256(encoded([answer.name, answer.arguments, result]).encode()).digest()
                stalled = stalled + 1 if observation in recent else 0
                recent.append(observation)
                if stalled == 3:
                    messages[-1]["content"] += ("\nНесколько действий подряд дали уже известные результаты. "
                                                "Выбери другой способ проверки или объясни, каких данных не хватает.")
                if stalled >= 7:
                    session.status = "completed"
                    emit(Event(session.id, "completed"))
                    return ("Работа остановилась: вызовы инструментов повторяются без нового результата. "
                            f"Последний инструмент: {answer.name}. Последний результат: {result[:500]}")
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
                if size(messages + review) <= goal_review_budget:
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
