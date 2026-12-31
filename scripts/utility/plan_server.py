"""Line-oriented bridge from synthetic plan trials to an isolated llama.cpp."""
from http.client import HTTPConnection
import json
from pathlib import Path
import sys

from local_model import offline_server


def complete(server, payload):
    port, headers, process = server
    if process.poll() is not None:
        raise RuntimeError("server exited")
    if not isinstance(json.loads(payload), dict):
        raise ValueError("expected request object")
    conn = HTTPConnection("127.0.0.1", port, timeout=90)
    try:
        conn.request("POST", "/v1/chat/completions", payload, headers)
        response = conn.getresponse()
        if response.status != 200:
            raise RuntimeError("completion failed")
        raw = response.read()
    except TimeoutError:
        return {"error": "timeout"}
    finally:
        conn.close()

    reply = json.loads(raw)
    choice = reply["choices"][0]
    usage = reply["usage"]
    result = dict(content=choice["message"]["content"], finish=choice["finish_reason"],
                  prompt_tokens=usage["prompt_tokens"], completion_tokens=usage["completion_tokens"],
                  request_bytes=len(payload), response_bytes=len(raw))
    if not all(isinstance(result[k], str) for k in ("content", "finish")) or not all(
        type(result[k]) is int and result[k] >= 0 for k in ("prompt_tokens", "completion_tokens")
    ):
        raise ValueError("invalid completion")
    return result


def main():
    exe, model = map(Path, sys.argv[1:])
    with offline_server(exe, model, slots=1) as server:
        print('{"ready":true}', flush=True)
        for line in sys.stdin.buffer:
            result = complete(server, line.rstrip(b"\r\n"))
            print(json.dumps(result, allow_nan=False), flush=True)


if __name__ == "__main__":
    try:
        main()
    except Exception:
        sys.exit("Offline plan bridge failed")
