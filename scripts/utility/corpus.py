"""Produce an isolated CHM snapshot exclusively through the CLI."""
from dataclasses import dataclass
import json
import os
from pathlib import Path
import subprocess

from cases import HISTORY


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


@dataclass(frozen=True)
class Doc:
    memory_id: str
    source: str
    version: int
    body: str

    def check(self, item):
        require((item["memory_id"], item["source_id"], item["version"], item["body"],
                 item["harness"], item["status"]) ==
                (self.memory_id, self.source, self.version, self.body, "dsh", "candidate"),
                "context did not match the frozen ordinary revision")


class Corpus:
    def __init__(self, exe, directory):
        self.exe = exe.resolve(strict=True)
        self.path = Path(directory).resolve()
        self.env = {k: os.environ[k] for k in ("PATH", "SystemRoot", "WINDIR") if k in os.environ}
        for k in ("HOME", "USERPROFILE", "TMPDIR", "TEMP", "TMP", "APPDATA", "LOCALAPPDATA"):
            self.env[k] = str(self.path)
        self.key = os.urandom(32)
        self.docs = {}
        self.names = {}
        help_text = self.invoke("context", "--help")
        require(not help_text.returncode and b"--ids" in help_text.stdout, "unexpected CLI")
        self.strict = b"--expect-version" in help_text.stdout
        require(self.strict == (b"--require-clean" in help_text.stdout), "incomplete strict options")
        self.seed()

    def invoke(self, *args):
        return subprocess.run(
            [self.exe, "--state-dir", "state", "--json", "--key-stdin", "memory", *args],
            input=self.key, cwd=self.path, env=self.env, capture_output=True, timeout=30,
        )

    def call(self, *args):
        result = self.invoke(*args)
        require(result.returncode == 0 and not result.stderr, "CLI failed during " + args[0])
        return json.loads(result.stdout)

    def seed(self):
        def root(directory, harness, project="demo"):
            (self.path / directory).mkdir()
            return self.call("root", "add", "--harness", harness, "--project", project,
                             "--path", directory)["root"]["id"]

        def add(filename, body):
            (self.path / filename).write_bytes(body.encode())
            created, = [i for i in self.call("scan")["items"] if i["action"] == "created"]
            return created

        root("dsh", "dsh")
        target = root("claude", "claude")
        root("codex", "codex")
        root("other", "dsh", "other")
        foreign = add("other/build.md", "release export neonfjord FOREIGN_BODY")["memory_id"]
        sealed = add("codex/MEMORY.md", "sapphirevault SEALED_BODY")["memory_id"]
        conflict = add("dsh/divergence.md", "baseline")["memory_id"]
        bind = self.call("projection", "bind", conflict, "--root", target, "--path", "shared.md")
        plan = self.call("projection", "plan", bind["binding"]["binding_id"])
        self.call("apply", plan["plan"]["plan_id"])
        self.call("scan")
        (self.path / "dsh/divergence.md").write_bytes(b"citrinefork CONFLICT_BODY")
        self.call("scan")
        (self.path / "claude/shared.md").write_bytes(b"diverged")
        self.call("scan")
        self.conflict = conflict

        for name, body in HISTORY.items():
            filename = f"dsh/{name}.md"
            if name == "build":
                previous = add(filename, 'legacyxel OLD_BODY\n{"quote":true}')
                (self.path / filename).write_bytes(body.encode())
                item, = [i for i in self.call("scan")["items"] if i["action"] == "adopted"]
                require(item["memory_id"] == previous["memory_id"] and item["version"] == 2,
                        "expected an in-place version bump")
            else:
                item = add(filename, body)
                require(item["version"] == 1, "unexpected initial version")
            self.docs[name] = Doc(item["memory_id"], item["source_id"], item["version"], body)
            self.names[item["memory_id"]] = name

        rows = self.call("diagnose", "--project", "demo")["items"]
        eligible = {r["memory_id"]: r["version"] for r in rows
                    if r["status"] == "candidate" and not r["reasons"]}
        require(eligible == {d.memory_id: d.version for d in self.docs.values()},
                "unexpected project or eligibility")
        for mid, reason in ((conflict, "open-conflict"), (sealed, "restricted")):
            response = self.call("context", "--project", "demo", "--ids", mid)
            require(not response["items"] and reason in response["warnings"][0]["reasons"],
                    "blocked context was not withheld")
        result = self.invoke("context", "--project", "demo", "--ids",
                             self.docs["build"].memory_id + "," + foreign)
        require(result.returncode and not result.stdout and
                json.loads(result.stderr)["error"] == "item-missing", "mixed scope accepted")
        require(not self.search("legacyxel")[1], "superseded revision still indexed")

    def search(self, query):
        hits = self.call("search", query, "--project", "demo")["memories"]
        names = []
        for hit in hits:
            if hit["memory_id"] == self.conflict:
                continue  # A hit in FTS is not permission to export a conflicted head.
            name = self.names.get(hit["memory_id"])
            require(name and hit["version"] == self.docs[name].version,
                    "unexpected project, restricted source or stale hit")
            names.append(name)
        return names, len(hits)

    def context(self, names, budget):
        if not names:
            return [], False, 0
        docs = [self.docs[n] for n in names]
        args = ["context", "--project", "demo", "--ids", ",".join(d.memory_id for d in docs),
                "--max-bytes", str(budget), "--max-items", str(len(docs))]
        if self.strict:
            args += ["--require-clean", "--expect-version", ",".join(str(d.version) for d in docs)]
        result = self.invoke(*args)
        require(result.returncode == 0 and not result.stderr and len(result.stdout) <= budget,
                "context command failed or exceeded budget")
        response = json.loads(result.stdout)
        items = response["items"]
        require(not response["warnings"] and len(items) <= len(docs) and
                response["truncated"] == (len(items) < len(docs)), "unexpected context shape")
        for doc, item in zip(docs, items):
            doc.check(item)
        return [item["body"] for item in items], response["truncated"], len(result.stdout)

    def index_input(self):
        # The isolated project is immutable from here until cleanup. Do not index
        # seed files directly or bypass context by reading CHM's storage.
        names = list(self.docs)
        bodies, truncated, _ = self.context(names, 16384)
        require(not truncated, "incomplete index input")
        return dict(zip(names, bodies, strict=True))

    def tags(self, names):
        return [f"{name}@{self.docs[name].version}" for name in names]
