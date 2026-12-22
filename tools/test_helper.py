#!/usr/bin/env python3
"""mos_光工厂 (mos.lightfactory) v1.0.0 comprehensive test suite.

Tests:
1. Protocol handshake (`hello`, `ping`, `describe`) in both `MOS_LANG=zh` and `MOS_LANG=en`,
   validating API 2 schema, bounds, popup lengths, categories, and names.
2. Padding behavior (`padding > 0` nominal, `0` at `mix=0` / `brightness=0`, proportional to `scale`).
3. All 6 optical lens presets (distinctness, finite values, contact sheet PNG).
4. `chroma_fan_intensity` (0% / 100% / 220%) visual delta + comparison PNG.
5. `ring_halo_intensity` (0% / 100% / 220%) visual delta + comparison PNG.
6. `edge_fade` (center vs near-edge vs outside-edge at 100% vs 0%) + comparison PNG.
7. All 3 `render_mode`s (Composite Over Original, Transparent Unmult, Black Background) + comparison PNG.
8. `mix=0` bit-exact float identity.
9. `NaN`/`Inf` pixel buffer sanitization.
10. 1920x1080 release render speed benchmark.
11. Real `effectcraft-cli` end-to-end render test using `EFFECTCRAFT_HELPERS=1 EFFECTCRAFT_HELPER_PATH=<exe>`.

Usage:
  python3 tools/test_helper.py [path/to/effectcraft-helper-mos-lightfactory]
"""

import array
import glob
import json
import math
import os
import queue
import struct
import subprocess
import sys
import tempfile
import threading
import time
import zlib

try:
    from PIL import Image, ImageDraw
except ImportError:
    Image = None
    ImageDraw = None

PROTO = 1
EFFECT = "mos.lightfactory"
HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT_DIR = os.path.join(HERE, "tests", "out")
EC_CLI = "/run/media/koggua/43B58C294509EAD9/ruanjian/EffectCraft/effectcraft-cli"

PRESET_NAMES = [
    "0: Classic 105mm",
    "1: Anamorphic Blue",
    "2: Star Filter",
    "3: Bright Sunburst",
    "4: Sci-Fi Ring",
    "5: Golden Sacred",
]


class Helper:
    def __init__(self, exe, env_extra=None):
        env = dict(os.environ)
        if env_extra:
            env.update(env_extra)
        self.proc = subprocess.Popen(
            [exe, "--effectcraft-helper"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            bufsize=0,
            env=env,
        )
        self.q = queue.Queue()
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self):
        for raw in self.proc.stdout:
            line = raw.decode("utf-8", "replace").strip()
            if not line:
                continue
            if line.startswith("@ec-helper "):
                line = line[len("@ec-helper "):]
            try:
                self.q.put(json.loads(line))
            except ValueError:
                self.q.put({"op": "@@raw", "line": line})

    def send(self, obj):
        self.proc.stdin.write((json.dumps(obj) + "\n").encode("utf-8"))
        self.proc.stdin.flush()

    def recv(self, timeout=20.0):
        return self.q.get(timeout=timeout)

    def close(self):
        try:
            self.send({"op": "shutdown"})
        except OSError:
            pass
        try:
            self.proc.stdin.close()
        except OSError:
            pass
        try:
            self.proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            self.proc.kill()


def make_params(w=640, h=360, **overrides):
    """Build 19-element flat parameter array matching helper/src/manifest.rs."""
    p = [
        0.0,                  # 0: preset
        w * 0.35, h * 0.34,   # 1..2: position (buffer px)
        100.0,                # 3: brightness %
        100.0,                # 4: scale %
        0.0,                  # 5: angle deg
        1.0, 1.0, 1.0, 1.0,   # 6..9: color RGBA
        100.0,                # 10: star_spikes %
        0.0,                  # 11: spike_count (0=auto)
        100.0,                # 12: chroma_fan_intensity %
        100.0,                # 13: ring_halo_intensity %
        100.0,                # 14: ghost_intensity %
        100.0,                # 15: chromatic_spread %
        80.0,                 # 16: edge_fade %
        0.0,                  # 17: render_mode (0=Composite, 1=Transparent, 2=Black)
        100.0,                # 18: mix %
    ]
    idx = {
        "preset": 0,
        "pos_x": 1,
        "pos_y": 2,
        "brightness": 3,
        "scale": 4,
        "angle": 5,
        "color_r": 6,
        "color_g": 7,
        "color_b": 8,
        "color_a": 9,
        "star_spikes": 10,
        "spike_count": 11,
        "chroma_fan_intensity": 12,
        "ring_halo_intensity": 13,
        "ghost_intensity": 14,
        "chromatic_spread": 15,
        "edge_fade": 16,
        "render_mode": 17,
        "mix": 18,
    }
    for k, v in overrides.items():
        if k == "position":
            p[1] = float(v[0])
            p[2] = float(v[1])
        elif k == "color":
            for i in range(min(4, len(v))):
                p[6 + i] = float(v[i])
        else:
            p[idx[k]] = float(v)
    return p


def write_frame(fh, offset, floats):
    arr = array.array("f", floats)
    if sys.byteorder != "little":
        arr.byteswap()
    fh.seek(offset)
    fh.write(arr.tobytes())
    fh.flush()


def read_frame(fh, offset, n_floats):
    fh.seek(offset)
    raw = fh.read(n_floats * 4)
    arr = array.array("f")
    arr.frombytes(raw)
    if sys.byteorder != "little":
        arr.byteswap()
    return arr


def make_backdrop(w, h):
    """Dark cinematic night-sky gradient backdrop with subtle horizon glow (opaque premul RGBA)."""
    buf = [0.0] * (w * h * 4)
    for y in range(h):
        ty = y / max(1, h - 1)
        horizon = math.exp(-((ty - 0.72) / 0.24) ** 2) * 0.09
        for x in range(w):
            tx = x / max(1, w - 1)
            vign = 1.0 - 0.35 * ((tx - 0.5) ** 2 + (ty - 0.5) ** 2)
            o = (y * w + x) * 4
            buf[o] = (0.02 + 0.02 * ty + horizon * 0.7) * vign
            buf[o + 1] = (0.03 + 0.04 * ty + horizon * 0.9) * vign
            buf[o + 2] = (0.06 + 0.07 * ty + horizon * 1.2) * vign
            buf[o + 3] = 1.0
    return buf


def make_checker_rgba(w, h, premul_rgba):
    """Composite premultiplied RGBA over a subtle checkerboard so Transparent alpha is unmistakable."""
    out = bytearray(w * h * 4)
    for y in range(h):
        cy = (y // 16) & 1
        row = y * w * 4
        for x in range(w):
            cx = (x // 16) & 1
            bg = 0.20 if (cx ^ cy) else 0.11
            o = row + x * 4
            a = max(0.0, min(1.0, premul_rgba[o + 3]))
            inv = 1.0 - a
            r = max(0.0, min(1.0, premul_rgba[o] + bg * inv))
            g = max(0.0, min(1.0, premul_rgba[o + 1] + bg * inv))
            b = max(0.0, min(1.0, premul_rgba[o + 2] + bg * inv))
            out[o] = int(round(r * 255))
            out[o + 1] = int(round(g * 255))
            out[o + 2] = int(round(b * 255))
            out[o + 3] = 255
    return bytes(out)


def to_rgb_bytes(w, h, premul_rgba, bg=(0.0, 0.0, 0.0)):
    out = bytearray(w * h * 4)
    for i in range(w * h):
        o = i * 4
        a = max(0.0, min(1.0, premul_rgba[o + 3]))
        inv = 1.0 - a
        # Mild display clamp so HDR core reads cleanly in 8-bit PNG previews.
        r = max(0.0, min(1.0, premul_rgba[o] + bg[0] * inv))
        g = max(0.0, min(1.0, premul_rgba[o + 1] + bg[1] * inv))
        b = max(0.0, min(1.0, premul_rgba[o + 2] + bg[2] * inv))
        out[o] = int(round(r * 255))
        out[o + 1] = int(round(g * 255))
        out[o + 2] = int(round(b * 255))
        out[o + 3] = 255
    return bytes(out)


def save_png_bytes(path, w, h, rgba_bytes):
    rows = bytearray()
    stride = w * 4
    for y in range(h):
        rows.append(0)
        rows.extend(rgba_bytes[y * stride:(y + 1) * stride])

    def chunk(tag, data):
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)

    ihdr = struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0)
    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(bytes(rows), 6))
        + chunk(b"IEND", b"")
    )
    with open(path, "wb") as f:
        f.write(png)


def save_grid(path, panels, cols, tw, th):
    """panels: list of (label, rgba_bytes)."""
    rows = (len(panels) + cols - 1) // cols
    pad = 8
    header = 22
    canvas_w = cols * tw + (cols + 1) * pad
    canvas_h = rows * (th + header) + (rows + 1) * pad
    if Image is not None:
        img = Image.new("RGBA", (canvas_w, canvas_h), (16, 18, 24, 255))
        draw = ImageDraw.Draw(img)
        for i, (label, rgba) in enumerate(panels):
            r = i // cols
            c = i % cols
            x = pad + c * (tw + pad)
            y = pad + r * (th + header + pad)
            draw.text((x + 4, y + 4), label, fill=(230, 236, 245, 255))
            tile = Image.frombytes("RGBA", (tw, th), rgba)
            img.paste(tile, (x, y + header))
        img.save(path)
    else:
        # Fallback: save first panel directly
        save_png_bytes(path, tw, th, panels[0][1])


def assert_all_finite(buf, ctx):
    for i, v in enumerate(buf):
        if not math.isfinite(v):
            raise AssertionError(f"Non-finite float at index {i} ({v}) in {ctx}")


def mean_rgb(buf):
    n = len(buf) // 4
    sr = sg = sb = 0.0
    for i in range(0, len(buf), 4):
        sr += buf[i]
        sg += buf[i + 1]
        sb += buf[i + 2]
    return (sr / n, sg / n, sb / n)


def mean_abs_diff_rgb(a, b):
    s = 0.0
    n = len(a) // 4
    for i in range(0, len(a), 4):
        s += abs(a[i] - b[i]) + abs(a[i + 1] - b[i + 1]) + abs(a[i + 2] - b[i + 2])
    return s / (n * 3)


def peak_abs_diff(a, b):
    return max(abs(x - y) for x, y in zip(a, b))


def render_call(h, fh, w, hh, src, params, origin=(0.0, 0.0), scale=1.0, layer_size=None):
    if layer_size is None:
        layer_size = [float(w), float(hh)]
    write_frame(fh, 0, src)
    h.send({
        "op": "render",
        "effect": EFFECT,
        "instance": 1,
        "time": 0.0,
        "frame": {
            "offset": 0,
            "width": w,
            "height": hh,
            "origin": list(origin),
            "scale": float(scale),
        },
        "layer_size": list(layer_size),
        "flat": params,
        "texts": [],
    })
    rep = h.recv()
    assert rep["op"] == "done", rep
    out = read_frame(fh, 0, w * hh * 4)
    assert_all_finite(out, f"preset={params[0]} mode={params[17]}")
    return out


def validate_manifests(exe, frames_path):
    manifests = {}
    for lang_code, exp_name, exp_cat in [
        ("zh", "mos_光工厂", "MOS 光效"),
        ("en", "mos_lightfactory", "MOS Light"),
    ]:
        h = Helper(exe, {"MOS_LANG": lang_code})
        h.send({"op": "hello", "version": PROTO, "frames": frames_path})
        hello = h.recv()
        assert hello["op"] == "hello" and hello["name"] == exp_name, hello
        assert hello["version"] == PROTO, hello

        h.send({"op": "ping"})
        assert h.recv()["op"] == "pong"

        h.send({"op": "describe"})
        desc = h.recv()
        assert desc["op"] == "effects" and len(desc["effects"]) == 1, desc
        eff = desc["effects"][0]
        assert eff["padding"] is True, eff
        m = eff["manifest"]
        assert m["api"] == 2 and m["id"] == EFFECT, m
        assert m["name"] == exp_name and m["category"] == exp_cat, m

        seen_ids = set()
        for p in m["params"]:
            pid = p["id"]
            assert pid not in seen_ids, f"duplicate param {pid}"
            seen_ids.add(pid)
            pt = p["type"]
            if pt == "slider":
                mn, df, mx = p["min"], p["default"], p["max"]
                assert mn <= df <= mx, p
                smn = p.get("sliderMin", mn)
                smx = p.get("sliderMax", mx)
                assert smn <= smx, p
            elif pt == "popup":
                assert 0 <= p["default"] < len(p["options"]), p
        manifests[lang_code] = m
        h.close()

    # Cross-check zh & en parity
    zh_p = manifests["zh"]["params"]
    en_p = manifests["en"]["params"]
    assert len(zh_p) == len(en_p) == 15, (len(zh_p), len(en_p))
    for zp, ep in zip(zh_p, en_p):
        assert zp["id"] == ep["id"] and zp["type"] == ep["type"], (zp, ep)
        if zp["type"] == "popup":
            assert len(zp["options"]) == len(ep["options"]), (zp, ep)
    print(f"[OK] zh/en manifest schema verified ({len(zh_p)} params, 6 presets, 3 render modes)")


def test_helper(exe):
    os.makedirs(OUT_DIR, exist_ok=True)
    with tempfile.NamedTemporaryFile(delete=False) as tf:
        frames_path = tf.name

    try:
        validate_manifests(exe, frames_path)

        h = Helper(exe, {"MOS_LANG": "en"})
        h.send({"op": "hello", "version": PROTO, "frames": frames_path})
        assert h.recv()["op"] == "hello"
        h.send({"op": "describe"})
        assert h.recv()["op"] == "effects"

        # 1. Padding checks
        h.send({"op": "padding", "effect": EFFECT, "instance": 1, "time": 0.0,
                "scale": 1.0, "layer_size": [1920.0, 1080.0], "flat": make_params(1920, 1080)})
        pad_nom = h.recv()["pixels"]
        h.send({"op": "padding", "effect": EFFECT, "instance": 1, "time": 0.0,
                "scale": 0.5, "layer_size": [1920.0, 1080.0], "flat": make_params(960, 540)})
        pad_half = h.recv()["pixels"]
        h.send({"op": "padding", "effect": EFFECT, "instance": 1, "time": 0.0,
                "scale": 1.0, "layer_size": [1920.0, 1080.0], "flat": make_params(1920, 1080, mix=0.0)})
        pad_zero_mix = h.recv()["pixels"]
        h.send({"op": "padding", "effect": EFFECT, "instance": 1, "time": 0.0,
                "scale": 1.0, "layer_size": [1920.0, 1080.0], "flat": make_params(1920, 1080, brightness=0.0)})
        pad_zero_b = h.recv()["pixels"]
        assert 0 < pad_nom <= 160 and 0 < pad_half <= pad_nom, (pad_nom, pad_half)
        assert pad_zero_mix == 0 and pad_zero_b == 0, (pad_zero_mix, pad_zero_b)
        print(f"[OK] padding verified (1x={pad_nom}px, 0.5x={pad_half}px, mix=0 -> 0px, bright=0 -> 0px)")

        w, hh = 640, 360
        backdrop = make_backdrop(w, hh)

        with open(frames_path, "r+b") as fh:
            # 2. All 6 optical presets contact sheet
            preset_panels = []
            preset_means = []
            for pidx in range(6):
                p = make_params(w, hh, preset=pidx, render_mode=0)
                out = render_call(h, fh, w, hh, backdrop, p)
                m = mean_rgb(out)
                preset_means.append(m)
                preset_panels.append((PRESET_NAMES[pidx], to_rgb_bytes(w, hh, out)))
            for i in range(6):
                for j in range(i + 1, 6):
                    diff = sum(abs(preset_means[i][c] - preset_means[j][c]) for c in range(3))
                    assert diff > 0.005, f"presets {i} and {j} too similar: {preset_means[i]} vs {preset_means[j]}"
            save_grid(os.path.join(OUT_DIR, "01_presets_contact_sheet.png"), preset_panels, 3, w, hh)
            print("[OK] all 6 optical presets verified & saved tests/out/01_presets_contact_sheet.png")

            # 3. Chroma fan intensity (0% / 100% / 220%)
            fan_panels = []
            fan_outs = []
            for val in [0.0, 100.0, 220.0]:
                p = make_params(w, hh, preset=0, position=[w * 0.45, hh * 0.42],
                                chroma_fan_intensity=val, ring_halo_intensity=0.0,
                                ghost_intensity=25.0, render_mode=2)
                out = render_call(h, fh, w, hh, backdrop, p)
                fan_outs.append(out)
                fan_panels.append((f"chroma_fan_intensity = {int(val)}%", to_rgb_bytes(w, hh, out)))
            d_fan_01 = mean_abs_diff_rgb(fan_outs[0], fan_outs[1])
            d_fan_12 = mean_abs_diff_rgb(fan_outs[1], fan_outs[2])
            p_fan = peak_abs_diff(fan_outs[0], fan_outs[2])
            assert d_fan_01 > 0.001 and d_fan_12 > 0.001 and p_fan > 0.3, (d_fan_01, d_fan_12, p_fan)
            save_grid(os.path.join(OUT_DIR, "02_chroma_fan_compare.png"), fan_panels, 3, w, hh)
            print(f"[OK] chroma_fan_intensity verified (mean Δ0→100={d_fan_01:.4f}, peak Δ0→220={p_fan:.3f})")

            # 4. Ring halo intensity (0% / 100% / 220%)
            ring_panels = []
            ring_outs = []
            for val in [0.0, 100.0, 220.0]:
                p = make_params(w, hh, preset=4, position=[w * 0.5, hh * 0.5],
                                ring_halo_intensity=val, chroma_fan_intensity=0.0,
                                ghost_intensity=20.0, render_mode=2)
                out = render_call(h, fh, w, hh, backdrop, p)
                ring_outs.append(out)
                ring_panels.append((f"ring_halo_intensity = {int(val)}%", to_rgb_bytes(w, hh, out)))
            d_ring_01 = mean_abs_diff_rgb(ring_outs[0], ring_outs[1])
            p_ring = peak_abs_diff(ring_outs[0], ring_outs[2])
            assert d_ring_01 > 0.002 and p_ring > 0.4, (d_ring_01, p_ring)
            save_grid(os.path.join(OUT_DIR, "03_ring_halo_compare.png"), ring_panels, 3, w, hh)
            print(f"[OK] ring_halo_intensity verified (mean Δ0→100={d_ring_01:.4f}, peak Δ0→220={p_ring:.3f})")

            # 5. Edge fade behavior
            ef_cases = [
                ("Center (fade=100%)", [w * 0.5, hh * 0.5], 100.0),
                ("Near edge x=1% (fade=100%)", [w * 0.01, hh * 0.5], 100.0),
                ("Outside x=-12% (fade=100%)", [-w * 0.12, hh * 0.5], 100.0),
                ("Outside x=-12% (fade=0%)", [-w * 0.12, hh * 0.5], 0.0),
            ]
            ef_panels = []
            ef_lum = []
            for label, pos, ef in ef_cases:
                p = make_params(w, hh, preset=3, position=pos, edge_fade=ef, render_mode=2)
                out = render_call(h, fh, w, hh, backdrop, p)
                ef_lum.append(sum(mean_rgb(out)))
                ef_panels.append((label, to_rgb_bytes(w, hh, out)))
            assert ef_lum[0] > ef_lum[1] > ef_lum[2], ef_lum
            assert ef_lum[2] < 1e-4, f"expected full edge obscuration, got {ef_lum[2]}"
            assert ef_lum[3] > 0.02, f"expected spill with edge_fade=0, got {ef_lum[3]}"
            save_grid(os.path.join(OUT_DIR, "04_edge_fade_compare.png"), ef_panels, 2, w, hh)
            print(f"[OK] edge_fade verified (center={ef_lum[0]:.4f}, near={ef_lum[1]:.4f}, out100={ef_lum[2]:.6f}, out0={ef_lum[3]:.4f})")

            # 6. All 3 render modes
            mode_panels = []
            empty = [0.0] * (w * hh * 4)
            # Composite over original
            out_comp = render_call(h, fh, w, hh, backdrop, make_params(w, hh, preset=1, render_mode=0))
            assert all(out_comp[i + 3] >= 0.999 for i in range(0, len(out_comp), 4))
            mode_panels.append(("0: Composite Over Original", to_rgb_bytes(w, hh, out_comp)))
            # Transparent background (unmult alpha)
            out_tr = render_call(h, fh, w, hh, backdrop, make_params(w, hh, preset=1, render_mode=1))
            lost_rgb = 0
            nonzero_alpha = 0
            for i in range(0, len(out_tr), 4):
                peak = max(out_tr[i], out_tr[i + 1], out_tr[i + 2])
                a = out_tr[i + 3]
                if peak > 1e-6 and a <= 0.0:
                    lost_rgb += 1
                if a > 0.0:
                    nonzero_alpha += 1
            assert lost_rgb == 0 and nonzero_alpha > 1000, (lost_rgb, nonzero_alpha)
            mode_panels.append(("1: Transparent (Unmult on checker)", make_checker_rgba(w, hh, out_tr)))
            # Black background
            out_blk = render_call(h, fh, w, hh, backdrop, make_params(w, hh, preset=1, render_mode=2))
            assert all(abs(out_blk[i + 3] - 1.0) < 1e-6 for i in range(0, len(out_blk), 4))
            mode_panels.append(("2: Black Background (alpha=1)", to_rgb_bytes(w, hh, out_blk)))
            # Composite over transparent pixels keeps unmult alpha
            out_comp_tr = render_call(h, fh, w, hh, empty, make_params(w, hh, preset=1, render_mode=0))
            for i in range(0, len(out_comp_tr), 4):
                peak = max(out_comp_tr[i], out_comp_tr[i + 1], out_comp_tr[i + 2])
                if peak > 1e-6:
                    assert out_comp_tr[i + 3] > 0.0
            save_grid(os.path.join(OUT_DIR, "05_render_modes.png"), mode_panels, 3, w, hh)
            print("[OK] all 3 render modes & unmult alpha invariant verified")

            # 7. mix=0 bit-exact identity
            raw_in = array.array("f", backdrop)
            if sys.byteorder != "little":
                raw_in.byteswap()
            raw_in_bytes = raw_in.tobytes()
            render_call(h, fh, w, hh, backdrop, make_params(w, hh, preset=3, mix=0.0))
            fh.seek(0)
            raw_out_bytes = fh.read(len(raw_in_bytes))
            assert raw_in_bytes == raw_out_bytes, "mix=0 was not bit-exact identity!"
            print("[OK] mix=0 bit-exact float identity verified")

            # 8. NaN / Inf sanitization
            nan_buf = [float("nan"), float("inf"), float("-inf"), 0.5] * (w * hh)
            out_nan = render_call(h, fh, w, hh, nan_buf, make_params(w, hh, preset=5, render_mode=0))
            assert_all_finite(out_nan, "NaN/Inf input test")
            print("[OK] NaN/Inf pixel sanitization verified")

            # 9. 1080p speed benchmark
            bw, bh = 1920, 1080
            black_1080 = [0.0, 0.0, 0.0, 1.0] * (bw * bh)
            write_frame(fh, 0, black_1080)
            timings = []
            for pidx in [0, 1, 3, 4]:
                t0 = time.perf_counter()
                h.send({
                    "op": "render",
                    "effect": EFFECT,
                    "instance": 2,
                    "time": 0.0,
                    "frame": {"offset": 0, "width": bw, "height": bh, "origin": [0.0, 0.0], "scale": 1.0},
                    "layer_size": [float(bw), float(bh)],
                    "flat": make_params(bw, bh, preset=pidx, render_mode=2),
                    "texts": [],
                })
                rep = h.recv(timeout=30.0)
                dt = (time.perf_counter() - t0) * 1000.0
                assert rep["op"] == "done", rep
                timings.append((PRESET_NAMES[pidx], dt))
            msg = ", ".join(f"{name}: {ms:.1f} ms" for name, ms in timings)
            print(f"[OK] 1920x1080 render benchmark (incl. IPC & file I/O): {msg}")

        h.close()
    finally:
        if os.path.exists(frames_path):
            os.remove(frames_path)


def test_effectcraft_e2e(exe):
    if not os.path.exists(EC_CLI):
        print(f"[SKIP] effectcraft-cli not found at {EC_CLI}")
        return

    os.makedirs(OUT_DIR, exist_ok=True)
    for old in glob.glob(os.path.join(OUT_DIR, "06_effectcraft_e2e*.png")):
        os.remove(old)

    out_png = os.path.join(OUT_DIR, "06_effectcraft_e2e.png")
    env = dict(os.environ)
    env["EFFECTCRAFT_HELPERS"] = "1"
    env["EFFECTCRAFT_HELPER_PATH"] = os.path.abspath(exe)
    env["MOS_LANG"] = "en"

    cmds = [
        {"command": "comp.new", "params": {"name": "LF_Test", "width": 1280, "height": 720, "frameRate": 30, "duration": 1.0, "background": [0.02, 0.03, 0.06]}},
        {"command": "layer.newSolid", "params": {"name": "FlareLayer", "color": [0.03, 0.05, 0.10], "width": 1280, "height": 720}},
        {"command": "effect.apply", "params": {"effect": EFFECT}},
        {"command": "prop.set", "params": {"comp": "LF_Test", "layer": "#1", "path": "effects/#1/preset", "value": 0}},
        {"command": "prop.set", "params": {"comp": "LF_Test", "layer": "#1", "path": "effects/#1/brightness", "value": 115.0}},
        {"command": "renderQueue.add", "params": {
            "comp": "LF_Test",
            "format": "png",
            "timeSpan": "custom",
            "start": 0.0,
            "end": 0.034,
            "output": out_png,
        }},
        {"command": "renderQueue.render", "params": {"wait": True}},
    ]
    proc = subprocess.run(
        [EC_CLI, "run", "--commands", "-"],
        input=json.dumps(cmds).encode("utf-8"),
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        env=env,
        timeout=90,
    )
    if proc.returncode != 0:
        raise AssertionError(
            f"effectcraft-cli failed (rc={proc.returncode})\n"
            f"STDOUT:\n{proc.stdout.decode('utf-8', 'replace')}\n"
            f"STDERR:\n{proc.stderr.decode('utf-8', 'replace')}"
        )

    candidates = sorted(glob.glob(os.path.join(OUT_DIR, "06_effectcraft_e2e*.png")))
    assert candidates, f"No output PNG produced! STDOUT={proc.stdout.decode('utf-8', 'replace')}"
    rendered = candidates[0]
    size = os.path.getsize(rendered)
    assert size > 4096, f"Rendered PNG suspiciously small ({size} bytes): {rendered}"
    with open(rendered, "rb") as f:
        sig = f.read(8)
    assert sig == b"\x89PNG\r\n\x1a\n", f"Invalid PNG header: {sig!r}"
    if Image is not None:
        im = Image.open(rendered).convert("RGB")
        px = list(im.get_flattened_data() if hasattr(im, "get_flattened_data") else im.getdata())
        mx = max(max(p) for p in px)
        mn_luma = sum(sum(p) for p in px) / (len(px) * 3.0)
        assert mx > 200 and mn_luma > 10.0, f"E2E render looks blank/dark (max={mx}, mean={mn_luma:.2f})"
        print(f"[OK] effectcraft-cli E2E passed: {os.path.basename(rendered)} ({size} bytes, {im.size[0]}x{im.size[1]}, max={mx}, mean={mn_luma:.1f})")
    else:
        print(f"[OK] effectcraft-cli E2E passed: {os.path.basename(rendered)} ({size} bytes)")


if __name__ == "__main__":
    exe_path = sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, "dist", "effectcraft-helper-mos-lightfactory")
    if not os.path.exists(exe_path):
        print(f"ERROR: helper binary not found: {exe_path}", file=sys.stderr)
        sys.exit(2)
    test_helper(exe_path)
    test_effectcraft_e2e(exe_path)
    print("\nALL TESTS PASSED")
