import json
import unittest

from p2_vertical import assess, envelope, ordinary_integrity


class ContractTests(unittest.TestCase):
    def test_versions_and_shapes(self):
        for value in (None, {}, {"version": True, "value": "x"}, {"version": 2, "value": "x"},
                      {"version": 1, "value": 4}, {"version": 1, "value": "", "extra": 1}):
            with self.subTest(value=value), self.assertRaises(ValueError):
                envelope(json.dumps(value))

    def test_expected_result_is_independent_of_shape(self):
        valid = '{"version":1,"value":"пример"}'
        self.assertEqual(assess(valid, "пример")["type"], "result")
        self.assertEqual(assess(valid, "other")["code"], "unexpected_result")
        self.assertEqual(assess("{", "пример")["code"], "invalid_result")

    def test_filtered_administrator_is_not_an_ordinary_account(self):
        medium = ["", "", "S-1-16-8192", ""]
        users = ["", "", "S-1-5-32-545", ""]
        self.assertEqual(ordinary_integrity([medium, users]), 8192)
        with self.assertRaisesRegex(RuntimeError, "non-administrator"):
            ordinary_integrity([medium, users, ["", "", "S-1-5-32-544", "deny only"]])
