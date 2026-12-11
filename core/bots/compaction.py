"""Choose complete turns for one summary request using sizes, without copying chat text."""
import json
import sys


def plan(batch):
    rows = batch["rows"]
    remaining = batch["fixed"] + sum(row[1] for row in rows)
    probe_bytes = batch["envelopeBytes"]
    probe_chars = batch["envelopeChars"]
    last = 0
    for index, (_, size, encoded, chars) in enumerate(rows[:-1]):
        remaining -= size
        probe_bytes += encoded + int(index > 0)
        probe_chars += chars + int(index > 0)
        if probe_bytes > batch["maximum"] or probe_chars > 90_000:
            break
        if not rows[index + 1][0]:
            continue
        last = index + 1
        if len(rows) - last + 2 <= 36 and remaining <= batch["target"]:
            break
    return last


if __name__ == "__main__":
    print(plan(json.load(sys.stdin.buffer)))
