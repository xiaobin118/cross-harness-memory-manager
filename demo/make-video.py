#!/usr/bin/env python3
"""Render the CHM product demo video (demo/chm-product-demo.mp4 + .gif preview).

No browser needed: scenes are drawn with Pillow and encoded with the ffmpeg
binary bundled in the `imageio-ffmpeg` wheel.

    pip install pillow imageio imageio-ffmpeg
    python3 demo/make-video.py

Scenes mirror demo/index.html: what CHM is -> terminal walkthrough ->
desktop screenshot -> how to use -> strengths -> still developing -> CTA.
Terminal lines are illustrative (same orchard quickstart as the README).
"""
import pathlib
import imageio.v2 as imageio
import numpy as np
from PIL import Image, ImageDraw, ImageFont

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT_MP4 = pathlib.Path(__file__).resolve().parent / "chm-product-demo.mp4"
OUT_GIF = pathlib.Path(__file__).resolve().parent / "chm-product-demo.gif"
SHOT = ROOT / "desktop" / "screenshots" / "library.png"

W, H, FPS = 1280, 720, 24
BG = (247, 247, 245); INK = (23, 23, 23); MUTED = (107, 107, 102)
LINE = (222, 222, 214); GREEN = (23, 138, 76); AMBER = (168, 108, 0)
RED = (180, 35, 24); CARD = (255, 255, 255); DARK = (17, 24, 39)
DARK2 = (11, 18, 32); TOUT = (203, 213, 225); TOK = (52, 211, 153); TDIM = (148, 163, 184)

FD = "/usr/share/fonts/truetype/dejavu/"
def font(name, size): return ImageFont.truetype(FD + name, size)
SANS = lambda s: font("DejaVuSans.ttf", s)
BOLD = lambda s: font("DejaVuSans-Bold.ttf", s)
MONO = lambda s: font("DejaVuSansMono.ttf", s)
MONOB = lambda s: font("DejaVuSansMono-Bold.ttf", s)

def rr(d, box, r, **kw): d.rounded_rectangle(box, radius=r, **kw)

def text(d, xy, s, fnt, fill=INK, anchor="la"):
    d.text(xy, s, font=fnt, fill=fill, anchor=anchor)

def wrap(d, s, fnt, maxw):
    words, lines, cur = s.split(), [], ""
    for w in words:
        t = (cur + " " + w).strip()
        if d.textlength(t, font=fnt) <= maxw: cur = t
        else: lines.append(cur); cur = w
    if cur: lines.append(cur)
    return lines

def header(d, kicker, title):
    text(d, (70, 52), kicker.upper(), BOLD(19), MUTED)
    size = 46
    while size > 28 and d.textlength(title, font=BOLD(size)) > W - 140:
        size -= 2
    text(d, (70, 82), title, BOLD(size), INK)

def footer(d, n, total="CHM  ·  Cross-Harness Memory Manager  ·  demo/chm-product-demo.mp4"):
    text(d, (70, H - 42), total, SANS(17), (150, 150, 142))
    text(d, (W - 70, H - 42), n, SANS(17), (150, 150, 142), "ra")

def ease_fade(p, span=0.10):
    """Fade-in alpha-ish trick: blend toward BG at scene start via tint factor."""
    return min(1.0, p / span) if p < 0.5 else min(1.0, (1 - p) / span) if p > 0.92 else 1.0

# ---------------------------------------------------------------- scenes
def scene_title(d, p, img):
    # logo mark
    rr(d, (70, 66, 138, 134), 18, fill=INK)
    text(d, (104, 100), "CHM", BOLD(26), (255, 255, 255), "mm")
    text(d, (158, 86), "Cross-Harness Memory Manager", BOLD(24), INK)
    text(d, (158, 116), "v0.1.0  ·  local-first  ·  Rust CLI + Tauri desktop", MONO(19), MUTED)
    text(d, (70, 215), "One memory,", BOLD(84), INK)
    text(d, (70, 308), "every coding agent.", BOLD(84), (138, 138, 132))
    for i, s in enumerate(wrap(d, "CHM collects the memory files written by DeepSeek Harness (DSH), "
                                   "Claude Code and Codex into one versioned library on your machine — so a "
                                   "release checklist taught to one agent is recalled by the others, "
                                   "without re-teaching it.", SANS(28), 1020)):
        text(d, (70, 438 + i * 42), s, SANS(28), (63, 63, 58))
    chips = ["DSH", "Claude Code", "Codex", "SQLite on your disk", "Preview-first writes", "Undo"]
    x = 70
    for c in chips:
        f = BOLD(20); w = d.textlength(c, font=f) + 36
        rr(d, (x, 590, x + w, 634), 22, fill=CARD, outline=LINE, width=2)
        text(d, (x + 18, 612), c, f, INK, "lm")
        x += w + 14

def scene_problem(d, p, img):
    header(d, "Why this exists", "Three silos. One lesson, taught thrice.")
    boxes = [("DSH", ".dsh/memory/\n*.md topics"), ("Claude Code", "project memory/\nshared.md"), ("Codex", "$CODEX_HOME/\nmemories/  (sealed)")]
    for i, (t, s) in enumerate(boxes):
        x = 70 + i * 255; y = 185
        rr(d, (x, y, x + 228, y + 170), 18, fill=CARD, outline=LINE, width=2)
        text(d, (x + 26, y + 30), t, BOLD(27), INK)
        for j, ln in enumerate(s.split("\n")): text(d, (x + 26, y + 82 + j * 32), ln, MONO(19), MUTED)
        text(d, (x + 26, y + 132), "knows only itself", BOLD(18), RED)
        if i < 2: text(d, (x + 228, y + 72), "→", BOLD(34), (170, 170, 162), "mm")
    # arrow down into CHM
    text(d, (W // 2, 415), "▼", BOLD(30), MUTED, "mm")
    rr(d, (270, 455, 1010, 600), 22, fill=INK)
    text(d, (640, 492), "CHM  ·  one library, versioned", BOLD(31), (255, 255, 255), "ma")
    text(d, (640, 538), "source tracked  ·  v1 → v2 → v3  ·  project-scoped recall", SANS(23), (190, 190, 190), "ma")
    text(d, (640, 632), "Teach once. Switch agents freely. Don’t start over.", BOLD(26), GREEN, "ma")

def terminal_frame(d, title, lines, p):
    rr(d, (70, 168, 1210, 640), 20, fill=DARK)
    rr(d, (70, 168, 1210, 228), 20, fill=DARK2)
    d.rectangle((70, 208, 1210, 228), fill=DARK2)
    for i, c in enumerate([(248, 113, 113), (251, 191, 36), (52, 211, 153)]):
        d.ellipse((94 + i * 26, 188, 110 + i * 26, 204), fill=c)
    text(d, (190, 196), title, SANS(20), (156, 163, 175))
    fnt = MONO(21); y = 256
    p = min(1.0, p / 0.78)  # finish revealing by 78%, then hold the full frame
    n = len(lines)
    for i, (kind, s) in enumerate(lines):
        slot = 1.0 / n
        local = (p - i * slot) / slot
        if local <= 0: break
        if kind == "cmd":
            show = s if local >= 1 else s[: int(len(s) * local)]
            d.text((100, y), "$ ", font=fnt, fill=TOK)
            d.text((100 + d.textlength("$ ", font=fnt), y), show, font=fnt, fill=(255, 255, 255))
            if local < 1:
                cx = 100 + d.textlength("$ " + show, font=fnt)
                d.rectangle((cx + 2, y + 2, cx + 14, y + 24), fill=TOK)
        else:
            # fade output in during second half of its slot
            text(d, (124, y), s, fnt, TOUT if local > 0.45 else (110, 122, 140))
        y += 34
    if p >= 1:
        d.rectangle((100, y + 2, 112, y + 24), fill=TOK)

TERM = [
 ("1 · Register + scan → v1", [
   ("cmd", "chm memory root add --harness dsh --path $lab/dsh"),
   ("out", '  root: dsh · project demo · 1 root registered'),
   ("cmd", "chm memory scan --project demo"),
   ("out", '  action=created · version=1'),
   ("out", '  memory_id=mem_7c1… · source_id=src_demo_dsh_…'),
 ]),
 ("2 · Edit the file → adopted as v2 (same IDs)", [
   ("cmd", "printf 'orchard: run tests, then check build cache.'"),
   ("cmd", "chm memory scan --project demo"),
   ("out", '  action=adopted · version=2'),
   ("out", '  memory_id=mem_7c1… (unchanged) ✓'),
   ("cmd", "chm memory search cache --project demo"),
   ("out", '  hits: mem_7c1… v2  ✓'),
 ]),
 ("3 · Export v2, then recall it", [
   ("cmd", "chm memory context --ids $mem --expect-version 2"),
   ("out", '"orchard: run tests, then check build cache."'),
   ("out", '  truncated=false · require-clean ✓'),
   ("cmd", "chm memory recall --cwd $lab --query orchard"),
   ("out", '  status=ok · scope=project · v2'),
   ("out", '  → Claude Code / Codex start knowing v2'),
 ]),
 ("4 · Write-back: preview first", [
   ("cmd", "chm memory projection plan $binding"),
   ("out", '  create shared.md · version=2 · not written yet'),
   ("cmd", "chm memory apply $plan_id   # after checking diff"),
   ("out", '  file_published=confirmed'),
   ("out", '  session_loaded=unknown · tool_read=unknown'),
   ("out", '  undo → reverse plan (central v2 survives)'),
 ]),
]

def scene_shot(d, p, img):
    header(d, "Desktop app · real screenshot (synthetic data)", "Browse, verify source, then act.")
    src = Image.open(SHOT).convert("RGB")
    # slow zoom into a 16:9-ish stage 1080x430
    stage_w, stage_h, x0, y0 = 1080, 430, 100, 190
    zoom = 1.0 + 0.08 * p
    sw, sh = int(src.width * zoom), int(src.height * zoom)
    big = src.resize((sw, sh), Image.LANCZOS)
    cx, cy = sw // 2, int(sh * 0.30)
    left = max(0, min(sw - stage_w, cx - stage_w // 2)); top = max(0, min(sh - stage_h, cy - stage_h // 2))
    crop = big.crop((left, top, left + stage_w, top + stage_h))
    rr(d, (x0 + 10, y0 + 12, x0 + stage_w + 10, y0 + stage_h + 12), 18, fill=(215, 215, 208))
    img.paste(crop, (x0, y0))
    rr(d, (x0, y0, x0 + stage_w, y0 + stage_h), 18, outline=LINE, width=3)
    caps = ["Search by project — hits labelled by harness and version",
            "Each hit shows its harness source and current version"]
    cap = caps[0] if p < 0.5 else caps[1]
    text(d, (640, 655), cap, BOLD(23), INK, "ma")

def scene_how(d, p, img):
    header(d, "How to use", "Three ways in — pick one, same library.")
    cards = [
        ("1 · CLI", "the core", ["cargo build --release", "root add → scan", "search → context", "watch = stay fresh"]),
        ("2 · Desktop", "browse & curate", ["open the same state-dir", "Ctrl+K search & read", "curation, conflicts", "WSL sources (Windows)"]),
        ("3 · Auto-recall", "in each host", ["map cwd → project", "install one hook/plugin", "task starts recalled", "cross-project: approve 1 version"]),
    ]
    for i, (t, s, items) in enumerate(cards):
        x = 70 + i * 385; y = 190
        rr(d, (x, y, x + 355, y + 360), 20, fill=CARD, outline=LINE, width=2)
        text(d, (x + 30, y + 32), t, BOLD(30), INK)
        text(d, (x + 30, y + 76), s, SANS(21), MUTED)
        d.line((x + 30, y + 116, x + 325, y + 116), fill=LINE, width=2)
        for j, it in enumerate(items):
            text(d, (x + 30, y + 142 + j * 48), "✓  " + it, SANS(22), (63, 63, 58))
    rr(d, (270, 578, 1010, 638), 30, fill=GREEN)
    text(d, (640, 608), "Daily loop:  scan  →  search  →  context", BOLD(25), (255, 255, 255), "mm")

def scene_good(d, p, img):
    header(d, "Strengths", "What’s genuinely good.")
    items = [
        ("Local-first & private", "SQLite on your disk — core needs no cloud, model key, or DB server."),
        ("Versioned & source-tracked", "Stable IDs survive edits; unchanged files add no version."),
        ("Safe writes", "Scan never writes back. Write-back is previewed, backed up, undoable."),
        ("Honest evidence", "Published ≠ loaded ≠ read ≠ adopted — “unknown” stays unknown."),
        ("Cross-host, incl. WSL", "Verified 3-host recall on Windows; WSL sources from the Windows app."),
    ]
    y = 182
    for i, (t, s) in enumerate(items):
        on = p > (i / len(items)) * 0.75
        c = GREEN if on else (200, 200, 192)
        d.ellipse((78, y + 4, 112, y + 38), fill=c)
        text(d, (95, y + 21), "✓", BOLD(22), (255, 255, 255), "mm")
        text(d, (134, y), t, BOLD(27), INK if on else MUTED)
        text(d, (134, y + 38), s, SANS(21), MUTED)
        y += 92

def scene_weak(d, p, img):
    header(d, "Still developing · v0.1.0", "What’s not there yet.")
    items = [
        ("SETUP", AMBER, "Not zero-config: register roots, map cwd, install hooks, keep scanning."),
        ("ADAPTERS", AMBER, "Narrow: DSH topics only · Claude shared.md only · Codex sealed + key."),
        ("EXPERIMENTAL", RED, "Layered / semantic recall — small synthetic tests, not real-model proof."),
        ("PLATFORMS", RED, "macOS, independent-Linux Codex, power-loss durability: unverified."),
        ("PACKAGING", AMBER, "Windows builds unsigned; source build needs Rust + Node/MSVC."),
    ]
    y = 188
    for i, (tag, col, s) in enumerate(items):
        on = p > (i / len(items)) * 0.75
        f = BOLD(17); w = d.textlength(tag, font=f) + 28
        rr(d, (78, y, 78 + w, y + 34), 17, fill=col if on else (225, 225, 218))
        text(d, (78 + w / 2, y + 17), tag, f, (255, 255, 255) if on else MUTED, "mm")
        for j, ln in enumerate(wrap(d, s, SANS(23), 830)):
            text(d, (78 + w + 24, y + 4 + j * 32), ln, SANS(23), INK if on else (170, 170, 162))
        y += 86
    text(d, (70, 622), "Core loop is solid. The edges are the roadmap.", BOLD(24), INK)

def scene_close(d, p, img):
    rr(d, (250, 128, 1030, 600), 28, fill=INK)
    text(d, (640, 182), "Teach once.", BOLD(56), (255, 255, 255), "ma")
    text(d, (640, 255), "Switch agents freely.", BOLD(56), (52, 211, 153), "ma")
    rows = [("Try it (5 min, synthetic files):", "cargo build --release --locked"),
            ("Interactive demo:", "demo/index.html"),
            ("Repo:", "github.com/xiaobin118/cross-harness-memory-manager")]
    y = 362
    for a, b in rows:
        text(d, (640, y), a, SANS(23), (170, 170, 170), "ma")
        text(d, (640, y + 32), b, MONO(22), (255, 255, 255), "ma")
        y += 78
    text(d, (640, 630), "Back up your state dir before the one-way schema-v7 upgrade.", SANS(21), AMBER, "ma")

SCENES = [
    ("One memory, every coding agent.", 4.0, scene_title, None),
    ("The problem CHM solves", 4.5, scene_problem, None),
    (TERM[0][0], 5.0, None, TERM[0][1]),
    (TERM[1][0], 5.0, None, TERM[1][1]),
    (TERM[2][0], 5.0, None, TERM[2][1]),
    (TERM[3][0], 5.0, None, TERM[3][1]),
    ("Desktop app (real screenshot)", 4.5, scene_shot, None),
    ("How to use CHM", 4.5, scene_how, None),
    ("What’s genuinely good", 4.5, scene_good, None),
    ("Still developing (v0.1.0)", 5.0, scene_weak, None),
    ("Try CHM", 4.0, scene_close, None),
]

def render_frame(scene_idx, p):
    img = Image.new("RGB", (W, H), BG)
    d = ImageDraw.Draw(img)
    title, _dur, fn, term_lines = SCENES[scene_idx]
    if fn is None:
        header(d, "Terminal walkthrough · README quickstart (illustrative)", title)
        terminal_frame(d, "chm — quickstart", term_lines, p)
    else:
        fn(d, p, img)
    footer(d, f"{scene_idx+1} / {len(SCENES)}")
    # gentle fade in/out at scene edges
    a = ease_fade(p)
    if a < 1.0:
        overlay = Image.new("RGB", (W, H), BG)
        img = Image.blend(overlay, img, a)
    return img

def main():
    writer = imageio.get_writer(str(OUT_MP4), fps=FPS, codec="libx264",
                                quality=7, pixelformat="yuv420p", macro_block_size=8)
    gif_frames = []
    total = 0
    for si, (title, dur, _fn, _t) in enumerate(SCENES):
        frames = int(dur * FPS)
        for f in range(frames):
            p = f / max(1, frames - 1)
            frame = render_frame(si, p)
            writer.append_data(np.asarray(frame))
            if total % 3 == 0:  # 8 fps preview gif
                gif_frames.append(frame.resize((640, 360), Image.LANCZOS))
            total += 1
        print(f"scene {si+1}/{len(SCENES)} {title} done")
    writer.close()
    print(f"video: {OUT_MP4}  frames={total}  duration={total/FPS:.1f}s")
    gif_frames[0].save(str(OUT_GIF), save_all=True, append_images=gif_frames[1:],
                       duration=125, loop=0, optimize=True)
    print(f"gif preview: {OUT_GIF}")

if __name__ == "__main__":
    main()

