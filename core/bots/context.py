def prepare(history: list[dict[str, str]]) -> list[dict[str, str]]:
    if not 1 <= len(history) <= 36:
        raise ValueError("Expected 1–36 messages")
    messages = []
    units = 0
    for row in history:
        if set(row) != {"role", "content"} or row["role"] not in ("user", "assistant", "system"):
            raise ValueError("Invalid message")
        text = row["content"]
        if not isinstance(text, str):
            raise ValueError("Expected text")
        units += len(text.encode("utf-16-le")) // 2
        if units > 96_000:
            raise ValueError("Context too long")
        messages.append(row.copy())
    if messages[-1]["role"] != "user" or not messages[-1]["content"].strip():
        raise ValueError("Expected a user prompt")
    return messages
