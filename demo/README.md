# CHM Product Demo

An interactive, single-file product demo for **Cross-Harness Memory Manager (`chm`)**:

- **What it is** — a local, versioned memory bridge between DSH, Claude Code and Codex
- **Interactive walkthrough** — the README `orchard` quickstart as a playable terminal stepper
- **How to use** — CLI daily loop, desktop app, auto-recall hooks, previewed write-back & undo
- **Good** — local-first privacy, stable IDs/versioning, preview-first writes, honest evidence states
- **Weaknesses / still developing** — v0.1.0, narrow adapters, manual setup, experimental retrieval,
  unsigned builds, and unverified platforms (see the on-page “What’s not there yet” section)

## Open it

No build step. Serve the repo root and visit `demo/`:

```sh
python3 -m http.server 8000 --bind 0.0.0.0
# → http://localhost:8000/demo/
```

Screenshots are loaded from `../desktop/screenshots/`, so keep the folder structure intact.

Facts in the demo are drawn from `../README.md`, `../desktop/README.md`, `../docs/` and `../handoff.md`.
The terminal walkthrough is illustrative (IDs shortened); run the real quickstart in the root README to try it.
