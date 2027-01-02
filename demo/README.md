# CHM Product Demo

An interactive, single-file product demo for **Cross-Harness Memory Manager (`chm`)**:

- **What it is** — a local, versioned memory bridge between DSH, Claude Code and Codex
- **Interactive walkthrough** — the README `orchard` quickstart as a playable terminal stepper
- **How to use** — CLI daily loop, desktop app, auto-recall hooks, previewed write-back & undo
- **Good** — local-first privacy, stable IDs/versioning, preview-first writes, honest evidence states
- **Weaknesses / still developing** — v0.1.0, narrow adapters, manual setup, experimental retrieval,
  unsigned builds, and unverified platforms (see the on-page “What’s not there yet” section)

## Product demo video

[`chm-product-demo.mp4`](chm-product-demo.mp4) is a 51-second, 1280×720 rendering of this
demo — what CHM is, the terminal walkthrough, a real desktop screenshot, how to use it,
its strengths, and its still-developing limits. [`chm-product-demo.gif`](chm-product-demo.gif)
is the animated preview embedded in the root README.

Regenerate both (needs Pillow + imageio-ffmpeg from PyPI; no browser required):

```sh
pip install pillow imageio imageio-ffmpeg
python3 demo/make-video.py
```

> Note: the video is rendered with DejaVu fonts, so its drawn text is English-only;
> the Chinese in the desktop screenshot scene is part of the screenshot image itself.
> Terminal lines are illustrative, like the walkthrough above.

## Open it

No build step. Serve the repo root and visit `demo/`:

```sh
python3 -m http.server 8000 --bind 0.0.0.0
# → http://localhost:8000/demo/
```

Screenshots are loaded from `../desktop/screenshots/`, so keep the folder structure intact.

Facts in the demo are drawn from `../README.md`, `../desktop/README.md`, `../docs/` and `../handoff.md`.
The terminal walkthrough is illustrative (IDs shortened); run the real quickstart in the root README to try it.
