"""Offline checks for the optional model runner. No weights or runtime required."""
import json
import unittest
from unittest.mock import Mock, patch

from local_model import completion_request, infer


def fixture():
    return dict(id="synthetic-identifier", arm="oracle", gold="do not send",
                prompt=dict(instructions="Only JSON", request="缓存", notes=["sample"],
                            index=[], unexpected="metadata"))


class ModelTests(unittest.TestCase):
    def test_prompt_is_blind_and_uses_identical_inputs_in_both_modes(self):
        raw = completion_request(fixture(), False)
        schema = completion_request(fixture(), True)
        self.assertEqual(raw["messages"], schema["messages"])
        self.assertEqual(raw["messages"][0], {"role": "system", "content": "Only JSON"})
        user = json.loads(raw["messages"][1]["content"])
        self.assertEqual(user, {"request": "缓存", "notes": ["sample"], "index": []})
        self.assertNotIn("schema", raw["response_format"])
        self.assertFalse(schema["response_format"]["schema"]["additionalProperties"])
        self.assertFalse(raw["cache_prompt"])

    @patch("local_model.HTTPConnection")
    def test_invalid_or_truncated_replies_cannot_turn_into_defaults(self, connection):
        proc = Mock()
        proc.poll.return_value = None
        for finish, content, valid in [("stop", "{}", True), ("stop", "[1]", False),
                                       ("stop", "{", False), ("length", "{}", False)]:
            reply = connection.return_value.getresponse.return_value
            reply.status = 200
            reply.read.return_value = json.dumps(dict(
                usage={"total_tokens": 12},
                choices=[dict(message=dict(content=content), finish_reason=finish)]
            )).encode()
            result = infer((9876, {}, proc), fixture(), "test", True)
            self.assertEqual(result.get("error"), None if valid else "failure")
            self.assertEqual("config" in result, valid)
            self.assertEqual(result["tokens"], 12)
            connection.assert_called_with("127.0.0.1", 9876, timeout=90)
