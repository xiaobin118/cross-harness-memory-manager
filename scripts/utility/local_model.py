"""Run only the synthetic M12 prompts against a local, offline llama.cpp server."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from http.client import HTTPConnection
import json
import os
from pathlib import Path
import secrets
import socket
import subprocess
from tempfile import TemporaryDirectory
from time import monotonic, sleep


@contextmanager
def offline_server(exe, model, slots):
    with TemporaryDirectory(prefix="chm-llama-") as directory:
        # Dedicated process, independent requests and no shared prompt cache.
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        key = secrets.token_hex(32)
        key_file = Path(directory, "api-key")
        key_file.write_text(key + "\n", encoding="ascii")
        env = {k: os.environ[k] for k in ("PATH", "SystemRoot", "WINDIR") if k in os.environ}
        env.update({name: directory for name in ("HOME", "TEMP", "TMP", "TMPDIR", "USERPROFILE")})
        args = [str(exe.resolve(strict=True)), "-m", str(model.resolve(strict=True)),
                "--host", "127.0.0.1", "--port", str(port), "--offline", "--no-webui",
                "--api-key-file", str(key_file), "--no-cache-prompt", "--parallel", str(slots),
                "-ngl", "0", "-t", "4", "-tb", "4", "-c", str(2048 * slots)]
        process = subprocess.Popen(args, cwd=directory, env=env, stdin=subprocess.DEVNULL,
                                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                   creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        try:
            headers = {"Content-Type": "application/json", "Authorization": "Bearer " + key}
            for _ in range(240):
                if process.poll() is not None:
                    raise RuntimeError("llama-server exited during startup")
                conn = HTTPConnection("127.0.0.1", port, timeout=2)
                try:
                    conn.request("GET", "/v1/models", headers=headers)
                    reply = conn.getresponse()
                    if reply.status == 200 and json.load(reply)["data"]:
                        break
                except OSError:
                    pass
                finally:
                    conn.close()
                sleep(0.25)
            else:
                raise TimeoutError("llama-server startup")
            yield port, headers, process
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()


def completion_request(trial, constrained):
    data = trial["prompt"]
    prompt = {field: data[field] for field in ("request", "notes", "index")}
    instructions = data["instructions"]
    # No IDs, gold data, or retrieval conditions go into the model request.
    messages = [{"role": "system", "content": instructions},
                {"role": "user", "content": json.dumps(prompt, ensure_ascii=False)}]
    response_format = {"type": "json_object"}
    if constrained:
        # Only the output vocabulary is constrained. No reference answer or
        # defaults are supplied here. An empty object remains a valid choice.
        response_format["schema"] = {
            "type": "object", "additionalProperties": False,
            "properties": {
                "delimiter": {"enum": [",", ";", "\t", "|"]},
                "crlf": {"type": "boolean"}, "quote": {"type": "boolean"}, "bom": {"type": "boolean"},
            },
        }
    return dict(messages=messages, seed=42, temperature=0, max_tokens=64,
                response_format=response_format, cache_prompt=False)


def infer(server, trial, model, constrained):
    port, headers, process = server
    request = completion_request(trial, constrained)
    if process.poll() is not None:
        raise RuntimeError("llama-server stopped")
    conn = HTTPConnection("127.0.0.1", port, timeout=90)
    result = dict(id=trial["id"], harness="llama.cpp-schema" if constrained else "llama.cpp",
                  model=model, steps=1, tokens=0, cost_usd=0)
    start = monotonic()
    try:
        conn.request("POST", "/v1/chat/completions", json.dumps(request).encode(), headers)
        response = conn.getresponse()
        if response.status != 200:
            raise RuntimeError(f"llama-server HTTP {response.status}")
        reply = json.load(response)
        result["tokens"] = reply["usage"]["total_tokens"]
        choice = reply["choices"][0]
        try:
            config = json.loads(choice["message"]["content"])
        except json.JSONDecodeError:
            config = None
        if choice["finish_reason"] == "stop" and isinstance(config, dict):
            result["config"] = config
        else:
            result["error"] = "failure"
    except TimeoutError:
        result["error"] = "timeout"
    finally:
        conn.close()
    result["milliseconds"] = round(1000 * (monotonic() - start), 3)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("server", type=Path)
    parser.add_argument("model", type=Path)
    parser.add_argument("prompts", type=Path)
    parser.add_argument("predictions", type=Path)
    parser.add_argument("--schema", action="store_true",
                        help="constrain decoding to CSV config keys and types")
    parser.add_argument("--slots", type=int, choices=range(1, 5), default=1)
    args = parser.parse_args()
    trials = [json.loads(s) for s in args.prompts.read_text(encoding="utf-8").splitlines()]
    if not trials or len({r["id"] for r in trials}) != len(trials):
        raise ValueError("empty or duplicate trial set")
    with offline_server(args.server, args.model, args.slots) as server:
        with (args.predictions.open("x", encoding="utf-8", newline="\n") as output,
              ThreadPoolExecutor(args.slots) as pool):
            for result in pool.map(lambda trial: infer(server, trial, args.model.name, args.schema), trials):
                print(json.dumps(result, allow_nan=False), file=output, flush=True)


if __name__ == "__main__":
    main()
