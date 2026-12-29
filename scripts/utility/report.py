"""Tiny CSV build target. It accepts data, never a command or path."""
import csv
import io
import json
import sys


def build(options):
    allowed = {
        "delimiter": (",", ";", "\t", "|"),
        "crlf": (True, False),
        "quote": (True, False),
        "bom": (True, False),
    }
    if not isinstance(options, dict) or any(
        k not in allowed or type(v) is not type(allowed[k][0]) or v not in allowed[k]
        for k, v in options.items()
    ):
        raise SystemExit(2)
    output = io.StringIO(newline="")
    csv.writer(
        output,
        delimiter=options.get("delimiter", ","),
        quoting=csv.QUOTE_ALL if options.get("quote") else csv.QUOTE_MINIMAL,
        lineterminator="\r\n" if options.get("crlf") else "\n",
    ).writerows([("id", "name"), (1, "林")])
    return output.getvalue().encode("utf-8-sig" if options.get("bom") else "utf-8")


if __name__ == "__main__":
    sys.stdout.buffer.write(build(json.load(sys.stdin.buffer)))
