"""Trusted P2 acceptance guest. All cases and effects are fixed by the fixture."""
import json
import sys

request = json.load(sys.stdin)
if type(request["version"]) is not int or request["version"] != 1:
    raise ValueError("unsupported input version")
value = request["value"]
if value == "guest-error":
    raise ValueError("fixture error")
if value == "deadline":
    while True:
        pass
if value == "bad-output":
    value = 42
elif value == "unexpected":
    value = "different"
json.dump({"version": 1, "value": value}, sys.stdout)
