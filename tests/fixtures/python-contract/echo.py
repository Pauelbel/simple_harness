# script-contract: {"version":1,"input_schema":{"type":"string"},"output_schema":{"type":"string"}}
"""RFC fixture. The contract tests read the first line as text."""
import json
import sys


if __name__ == "__main__":
    json.dump(json.load(sys.stdin), sys.stdout)
