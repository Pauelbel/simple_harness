import json
import unittest

from p2_vertical import assess, envelope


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
