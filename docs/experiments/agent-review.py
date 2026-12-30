"""Measure the existing CLI's review signals using only temporary fixtures."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def measure(binary, base):
    home = base / "home"
    config = home / ".claude"
    project = base / "orchard"
    dsh = project / ".dsh" / "memory"
    claude = config / "projects" / "one" / "memory"
    state = base / "state"
    env = dict(os.environ, HOME=str(home), USERPROFILE=str(home),
               DSH_HOME=str(home / ".dsh"), CLAUDE_CONFIG_DIR=str(config),
               CODEX_HOME=str(home / ".codex"))

    def run(*args, allow_error=False):
        result = subprocess.run(
            [binary, "--json", "--state-dir", state, "memory", *args],
            env=env, cwd=project, capture_output=True, stdin=subprocess.DEVNULL,
            timeout=30,
        )
        if result.returncode:
            if not allow_error or result.stdout:
                raise RuntimeError(result.stderr.decode("utf-8", errors="replace"))
            return json.loads(result.stderr)
        return json.loads(result.stdout)

    dsh.mkdir(parents=True)
    claude.mkdir(parents=True)
    prod = b"Orchard production listens on port 8080.\n"
    (dsh / "deploy.md").write_bytes(prod)
    shared = claude / "shared.md"
    shared.write_bytes(prod)
    found = run("discover")["discovery"]
    candidates = found["candidates"]
    if (found["warnings"] or found["truncated"] or state.exists()
            or len(candidates) != 2
            or {Path(c["path"]) for c in candidates} != {dsh, claude}):
        raise RuntimeError("Unexpected discovery scope. No registration attempted.")

    scope = ["--project", "orchard"]
    manage = ["agent", "manage", *scope]
    results = {}

    def observe(label, *accept):
        report = run(*manage, *accept)["management"]
        rows = report["items"]
        results[label] = {
            "actions": sorted(row["next"] for row in rows),
            "duplicate_pairs": sum(len(row["duplicate_ids"]) for row in rows) // 2,
            "open_conflicts": sum("open-conflict" in row["reasons"] for row in rows),
        }

    observe("same_text_different_roots", "--accept", candidates[0]["id"],
            "--accept", candidates[1]["id"])
    shared.write_bytes(b"Orchard production listens on port 9090.\n")
    observe("same_scope_different_ports")

    # Simulate an explicit request to inspect BOTH ordinary versions in this lab.
    rows = sorted(run("load-status", *scope)["items"], key=lambda r: r["harness"])
    pins = ["context", *scope, "--require-clean",
            "--ids", ",".join(r["memory_id"] for r in rows),
            "--expect-version", ",".join(str(r["version"]) for r in rows),
            "--expect-binding", ",".join(
                f'{r["source_id"]}@{r["binding_position"]}' for r in rows)]
    pack = run(*pins)
    if (pack["warnings"] or pack["truncated"] or len(pack["items"]) != 2
            or any(r.get("capture_warnings") for r in pack["items"])):
        raise RuntimeError("Expected two complete, ordinary evidence items.")
    results["same_scope_different_ports"]["exported_items"] = len(pack["items"])

    # No watcher. Editing the source alone does not advance the stored version.
    shared.write_bytes(b"Orchard staging listens on port 9090.\n")
    results["before_refresh"] = {
        "previous_pack_still_returned": run(*pins)["items"] == pack["items"]
    }
    observe("different_scopes")
    results["after_refresh"] = {"old_selection": run(*pins, allow_error=True).get("error")}
    (dsh / "copy.md").write_bytes(prod)
    observe("same_text_same_root")
    return results


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("Usage: python agent-review.py PATH_TO_CHM")
    executable = Path(sys.argv[1]).resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="chm-review-") as temp:
        print(json.dumps(measure(executable, Path(temp).resolve()), indent=2))
