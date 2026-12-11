import json
import unittest
from pathlib import Path

from jsonschema import Draft202012Validator, SchemaError


FIXTURE = Path(__file__).parent / "fixtures/python-contract/echo.py"


def read_metadata():
    with FIXTURE.open(encoding="utf-8") as source:
        header = source.readline()
    prefix = "# script-contract: "
    if not header.startswith(prefix):
        raise ValueError("Missing script-contract metadata")
    return json.loads(header[len(prefix):])


def check_metadata(metadata):
    for field in ("version", "input_schema", "output_schema"):
        if field not in metadata:
            raise ValueError(f"Missing field {field}")
    if type(metadata["version"]) is not int or metadata["version"] != 1:
        raise ValueError("Unsupported contract version")
    for field in ("input_schema", "output_schema"):
        Draft202012Validator.check_schema(metadata[field])


class ScriptContractDraftTest(unittest.TestCase):
    def test_required_fields(self):
        for field in ("version", "input_schema", "output_schema"):
            with self.subTest(field=field):
                metadata = read_metadata()
                del metadata[field]
                with self.assertRaisesRegex(ValueError, field):
                    check_metadata(metadata)

    def test_version(self):
        for version in (2, True, "1"):
            with self.subTest(version=version), self.assertRaisesRegex(ValueError, "version"):
                check_metadata({**read_metadata(), "version": version})

    def test_both_schemas_apply_to_fixture_data(self):
        metadata = read_metadata()
        check_metadata(metadata)
        for field in ("input_schema", "output_schema"):
            with self.subTest(field=field):
                validator = Draft202012Validator(metadata[field])
                self.assertTrue(validator.is_valid("пример"))
                self.assertFalse(validator.is_valid(42))
                with self.assertRaises(SchemaError):
                    check_metadata({**metadata, field: {"type": "unknown"}})
