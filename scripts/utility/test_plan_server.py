"""Offline tests of the plan bridge. No server process, weights or sockets."""
from io import BytesIO, StringIO
import json
from pathlib import Path
import unittest
from unittest.mock import Mock, patch

import plan_server


REQUEST = '{"messages":[{"role":"user","content":"矩阵"}],"cache_prompt":false}'.encode()


def response(content="中文", finish="stop", prompt=13, completion=2):
    reply = dict(choices=[dict(message=dict(content=content), finish_reason=finish)],
                 usage=dict(prompt_tokens=prompt, completion_tokens=completion))
    return json.dumps(reply, ensure_ascii=False).encode()


class PlanServerTests(unittest.TestCase):
    def setUp(self):
        self.process = Mock()
        self.process.poll.return_value = None
        self.headers = {"Authorization": "Bearer synthetic"}
        self.server = (9876, self.headers, self.process)
        self.connect = self.enterContext(patch.object(plan_server, "HTTPConnection"))
        self.conn = self.connect.return_value
        self.reply = self.conn.getresponse.return_value
        self.reply.status = 200
        self.reply.read.return_value = response()

    def test_exact_body_bytes_and_truncation_are_preserved(self):
        raw = response(finish="length")
        self.reply.read.return_value = raw
        result = plan_server.complete(self.server, REQUEST)
        self.assertEqual(result, dict(content="中文", finish="length", prompt_tokens=13,
                                      completion_tokens=2, request_bytes=len(REQUEST),
                                      response_bytes=len(raw)))
        self.connect.assert_called_once_with("127.0.0.1", 9876, timeout=90)
        self.conn.request.assert_called_once_with("POST", "/v1/chat/completions",
                                                  REQUEST, self.headers)
        self.conn.close.assert_called_once_with()

    def test_bad_response_is_not_scored_as_an_empty_answer(self):
        for raw in (b"not-json", response(content=None), response(finish=42),
                    response(prompt=True), response(completion=-1)):
            with self.subTest(raw=raw):
                self.reply.read.return_value = raw
                self.conn.close.reset_mock()
                with self.assertRaises(ValueError):
                    plan_server.complete(self.server, REQUEST)
                self.conn.close.assert_called_once_with()

    def test_exited_process_and_invalid_input_never_open_a_connection(self):
        with self.assertRaises(ValueError):
            plan_server.complete(self.server, b"[]")
        self.process.poll.return_value = 0
        with self.assertRaises(RuntimeError):
            plan_server.complete(self.server, REQUEST)
        self.connect.assert_not_called()

    def bridge(self, data):
        server = self.enterContext(patch.object(plan_server, "offline_server"))
        server.return_value.__enter__.return_value = self.server
        stdout = StringIO()
        self.enterContext(patch.object(plan_server.sys, "argv", ["bridge", "exe", "model"]))
        self.enterContext(patch.object(plan_server.sys, "stdin", Mock(buffer=BytesIO(data))))
        self.enterContext(patch.object(plan_server.sys, "stdout", stdout))
        return server, stdout

    def test_timeout_then_success_and_cleanup_at_eof(self):
        server, stdout = self.bridge(REQUEST + b"\r\n" + REQUEST + b"\n")
        self.reply.read.side_effect = [TimeoutError(), response()]
        plan_server.main()
        ready, timeout, success = map(json.loads, stdout.getvalue().splitlines())
        self.assertEqual(ready, {"ready": True})
        self.assertEqual(timeout, {"error": "timeout"})
        self.assertEqual(success["request_bytes"], len(REQUEST))
        self.assertEqual(success["content"], "中文")
        self.assertEqual(self.process.poll.call_count, 2)
        self.assertEqual(self.conn.close.call_count, 2)
        server.assert_called_once_with(Path("exe"), Path("model"), slots=1)
        server.return_value.__exit__.assert_called_once_with(None, None, None)

    def test_http_failure_stops_batch_and_releases_server(self):
        server, stdout = self.bridge((REQUEST + b"\n") * 2)
        self.reply.status = 503
        with self.assertRaises(RuntimeError):
            plan_server.main()
        self.assertEqual(json.loads(stdout.getvalue()), {"ready": True})
        self.conn.request.assert_called_once()
        self.reply.read.assert_not_called()
        self.conn.close.assert_called_once_with()
        server.return_value.__exit__.assert_called_once()


if __name__ == "__main__":
    unittest.main()
