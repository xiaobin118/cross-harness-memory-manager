"""Offline, review-only assistant for explicitly selected ordinary CHM memories."""
import argparse
import datetime as dt
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys

import numpy as np
from sklearn.feature_extraction.text import TfidfVectorizer
from sklearn.metrics.pairwise import cosine_similarity

# Qdrant/paraphrase-multilingual-MiniLM-L12-v2-onnx-Q at faf4aa4225822f3bc6376869cb1164e8e3feedd0.
MODEL = "sentence-transformers/paraphrase-multilingual-MiniLM-L12-v2"
HASHES = {
    "config.json": "c8ec081fdad2df991bf5abbf18418fec7a5cdaa421f60ffb060a30040b8c376f",
    "special_tokens_map.json": "8c785abebea9ae3257b61681b4e6fd8365ceafde980c21970d001e834cf10835",
    "tokenizer_config.json": "0666eebf692422757e1dddf3c9fb1ded73ba3dc726c5828671fc89e45bf3609f",
    "tokenizer.json": "fa685fc160bbdbab64058d4fc91b60e62d207e8dc60b9af5c002c5ab946ded00",
    "model_optimized.onnx": "634d0f66c29dc934c8fa72b8a4fe91dd4d420a22f1d82a241058d4316e659a99",
}
MAX_ITEMS = 64
MAX_BYTES = 262144
MAX_CHUNKS = 2048
SEMANTIC_THRESHOLD = 0.80
LEXICAL_THRESHOLD = 0.85
NEGATION = re.compile(r"\b(?:not|never|without|no|cannot)\b|n['’]t\b|不|禁止|无需|严禁|勿", re.I)


def load_model(folder):
    if not folder.is_absolute() or not folder.is_dir():
        raise ValueError()
    for name, expected in HASHES.items():
        with (folder / name).open("rb") as file:
            if hashlib.file_digest(file, "sha256").hexdigest() != expected:
                raise ValueError()
    os.environ["HF_HUB_OFFLINE"] = "1"
    from fastembed import TextEmbedding

    return TextEmbedding(model_name=MODEL, specific_model_path=str(folder),
                         local_files_only=True, threads=2)


def stale(text, today):
    """Explicit per-line metadata only. Neither age nor similarity proves expiry."""
    reasons = set()
    for line in text.splitlines():
        value = line.strip()
        if re.fullmatch(r"(?:status|状态)\s*[:：]\s*(?:deprecated|superseded|obsolete|已废弃|已过时)",
                        value, re.I):
            reasons.add("marked-obsolete")
        date = re.fullmatch(r"(?:expires|valid-until|有效期至)\s*[:：]\s*(\d{4}-\d\d-\d\d)",
                            value, re.I)
        if date:
            try:
                if dt.date.fromisoformat(date[1]) < today:
                    reasons.add("past-validity-date")
            except ValueError:
                continue
    return sorted(reasons)


def ref(item):
    return {"memory_id": item["memory_id"], "version": item["version"]}


def analyze(items, today, model, threshold):
    if not 0 < threshold <= 1 or len(items) > MAX_ITEMS:
        raise ValueError()
    mode = "semantic" if model is not None else "lexical"
    result = dict(schema_version=1, mode=mode, model=MODEL if model is not None else None,
                  threshold=threshold, as_of=today.isoformat(), items=[], pairs=[])
    chunks = []
    spans = []
    for item in items:
        start = len(chunks)
        text = item["body"].strip()
        for line in re.split(r"[\r\n]+|(?<=[。！？!?])|(?<=\.)\s+", text):
            line = line.strip()
            # Short excerpts keep CJK sentences within the model's token window.
            for pos in range(0, len(line), 96):
                chunk = line[pos:pos + 96].strip()
                if chunk:
                    chunks.append(chunk)
                    if len(chunks) > MAX_CHUNKS:
                        raise ValueError()
        spans.append(slice(start, len(chunks)))
        row = {key: value for key, value in item.items() if key != "body"}
        result["items"].append(dict(row, summary="", stale_reasons=stale(text, today)))
    if not chunks:
        return result
    if model is None:
        vectors = TfidfVectorizer(analyzer="char", ngram_range=(1, 4),
                                  dtype=np.float32).fit_transform(chunks)
    else:
        vectors = np.asarray(list(model.embed(chunks, batch_size=32)))
    # One centroid per memory. Do not build an all-sentence similarity matrix.
    centers = []
    for i, span in enumerate(spans):
        if span.stop == span.start:
            centers.append(np.zeros(vectors.shape[1], dtype=np.float32))
            continue
        part = vectors[span]
        center = np.asarray(part.mean(axis=0)).ravel()
        centers.append(center)
        best = cosine_similarity(part, center[None, :]).argmax()
        result["items"][i]["summary"] = chunks[span.start + best]
    scores = cosine_similarity(np.stack(centers))
    for i, a in enumerate(items):
        if not a["body"].strip():
            continue
        for j in range(i + 1, len(items)):
            b = items[j]
            exact = a["body"] == b["body"]
            if not exact and scores[i, j] < threshold:
                continue
            numbers = re.findall(r"\d+", a["body"]) != re.findall(r"\d+", b["body"])
            negation = bool(NEGATION.search(a["body"])) != bool(NEGATION.search(b["body"]))
            result["pairs"].append(dict(left=ref(a), right=ref(b),
                                         kind="exact" if exact else mode, check_numbers=numbers,
                                         check_negation=negation,
                                         next="review-conflict" if numbers or negation else "review-duplicates",
                                         similarity=1.0 if exact else round(min(1.0, float(scores[i, j])), 4)))
    result["pairs"].sort(key=lambda pair: -pair["similarity"])
    return result


def checked(pack, expected):
    if (pack["schema_version"] != 1 or pack["warnings"] or pack["truncated"]
            or [ref(record) for record in pack["items"]] != [ref(row) for row in expected]
            or any(record.get("capture_warnings") for record in pack["items"])):
        raise ValueError()
    return pack["items"]


def review(args):
    if not args.chm.is_absolute() or not args.state_dir.is_absolute():
        raise ValueError()
    model = load_model(args.model_dir) if args.model_dir else None

    def run(*argv):
        output = subprocess.run([str(args.chm), "--state-dir", str(args.state_dir),
                                 "--json", "memory", *argv],
                                check=True, timeout=60, capture_output=True, stdin=subprocess.DEVNULL)
        return json.loads(output.stdout)

    meta = run("agent", "curate", "--project", args.project)
    if meta["schema_version"] != 1:
        raise ValueError()
    candidates = meta["curation"]["items"]
    if args.item:
        available = {f"{r['memory_id']}@{r['version']}": r for r in candidates}
        candidates = [available[key] for key in dict.fromkeys(args.item)]
    if len(candidates) > MAX_ITEMS:
        raise ValueError()

    def context():
        if not candidates:
            return []
        pack = run("context", "--project", args.project, "--require-clean",
                   "--ids", ",".join(r["memory_id"] for r in candidates),
                   "--expect-version", ",".join(str(r["version"]) for r in candidates),
                   "--max-items", str(MAX_ITEMS), "--max-bytes", str(MAX_BYTES))
        return checked(pack, candidates)

    records = context()
    items = [{**meta_row, "body": record["body"], "source_id": record["source_id"]}
             for meta_row, record in zip(candidates, records, strict=True)]
    today = dt.datetime.fromtimestamp(meta["curation"]["as_of"], dt.timezone.utc).date()
    report = analyze(items, today, model, args.threshold)
    # Inference can be slow. Do not release excerpts if the verified selection changed.
    if records != context():
        raise ValueError()
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--chm", type=Path, required=True, help="trusted absolute binary path")
    parser.add_argument("--state-dir", type=Path, required=True)
    parser.add_argument("--project", required=True)
    selection = parser.add_mutually_exclusive_group(required=True)
    selection.add_argument("--item", action="append", help="approved MEMORY_ID@VERSION, repeatable")
    selection.add_argument("--all", action="store_true", help="review every eligible project head")
    parser.add_argument("--model-dir", type=Path, help="verified local MiniLM directory")
    parser.add_argument("--threshold", type=float, help="cosine cutoff, default 0.80 semantic / 0.85 lexical")
    args = parser.parse_args()
    if args.threshold is None:
        args.threshold = SEMANTIC_THRESHOLD if args.model_dir else LEXICAL_THRESHOLD
    try:
        report = review(args)
    except Exception:
        # Never echo a command, input path, model exception or untrusted memory on failure.
        print("Review unavailable. Check dependencies, model hashes, project health, "
              "versions and selection limits.", file=sys.stderr)
        return 1
    print(json.dumps(report, allow_nan=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())
