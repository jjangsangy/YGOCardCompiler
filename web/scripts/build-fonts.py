#!/usr/bin/env python3
# /// script
# requires-python = ">=3.11"
# dependencies = [
#     "click>=8.1",
#     "fonttools",
#     "brotli",
#     "skia-pathops",
# ]
# ///
"""Build the original YGO Series-10 card webfonts.

YGOCardTitle and YGOCardStats are original chimeric faces built on the OFL
Spectral SC base, designed to the Series-10 card-face grid:
  * YGOCardTitle  - title face: Spectral SC contours refined to the Series-10
                    title spec, custom glyph geometry from
                    `title-glyph-overrides.glyphs` for glyphs outside the base
                    face, Noto Serif Greek symbols, a centred middle dot, and
                    real-scan synthesized five-point stars.
  * YGOCardStats  - ATK/DEF footer face: Spectral SC Bold contours tailored to
                    the Series-10 stat slot and its glyph set.

Both families retain the original copyright/license metadata and strip layout
tables so Chromium follows the exact hmtx advances.

Usage:
  uv run web/scripts/build-fonts.py [all|title|stats] [--out-dir DIR]
"""
from __future__ import annotations

import ast
import json
import math
import re
import urllib.request
from copy import deepcopy
from pathlib import Path

import click
import pathops
from fontTools.misc.transform import Transform
from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import TTFont

REPO_ROOT = Path(__file__).resolve().parents[2]
FONTS_OUT_DIR = REPO_ROOT / "web" / "public" / "fonts"
BASE_DIR = REPO_ROOT / "target" / "fonts-work" / "spectral-sc-base"
RUST_METRICS = REPO_ROOT / "crates" / "ygo-psct-core" / "src" / "svg_card.rs"
TITLE_TARGETS_JSON = REPO_ROOT / "web" / "scripts" / "title-font-targets.json"
TITLE_CALIBRATION_JSON = REPO_ROOT / "web" / "scripts" / "title-font-calibration.json"
TITLE_OVERRIDES_FILE = REPO_ROOT / "web" / "scripts" / "title-glyph-overrides.glyphs"
STATS_TARGETS_JSON = REPO_ROOT / "web" / "scripts" / "stats-font-targets.json"
STATS_CALIBRATION_JSON = REPO_ROOT / "web" / "scripts" / "stats-font-calibration.json"

# ---------------------------------------------------------------------------
# Shared helpers
# ---------------------------------------------------------------------------

BASE_URLS = {
    "spectral-sc-600-latin.woff2": "https://fonts.gstatic.com/s/spectralsc/v15/Ktk0ALCRZonmalTgyPmRfs16x3TQN4a3X4ZA.woff2",
    "spectral-sc-600-latin-ext.woff2": "https://fonts.gstatic.com/s/spectralsc/v15/Ktk0ALCRZonmalTgyPmRfs16x3TeN4a3X4ZA3sU.woff2",
    "spectral-sc-700-latin.woff2": "https://fonts.gstatic.com/s/spectralsc/v15/Ktk0ALCRZonmalTgyPmRfs0exnTQN4Y.woff2",
}


def ensure_base_font(name: str) -> Path:
    BASE_DIR.mkdir(parents=True, exist_ok=True)
    dest = BASE_DIR / name
    if not dest.exists():
        req = urllib.request.Request(BASE_URLS[name], headers={"User-Agent": "Mozilla/5.0"})
        with urllib.request.urlopen(req, timeout=30) as resp:
            dest.write_bytes(resp.read())
    return dest


def load_json_dict(path: Path) -> dict:
    if not path.exists():
        return {}
    return json.loads(path.read_text(encoding="utf-8"))


def apply_embolden(path: pathops.Path, embolden: float) -> pathops.Path:
    """Expand (positive) or erode (negative) a path by a stroke width in design units."""
    if embolden > 0:
        stroked = pathops.Path()
        stroked.addPath(path)
        stroked.stroke(embolden, pathops.LineCap.ROUND_CAP, pathops.LineJoin.ROUND_JOIN, 4.0)
        stroked.convertConicsToQuads(0.25)
        path = pathops.op(path, stroked, pathops.PathOp.UNION)
    elif embolden < 0:
        eroded = pathops.Path()
        eroded.addPath(path)
        eroded.stroke(-embolden, pathops.LineCap.ROUND_CAP, pathops.LineJoin.ROUND_JOIN, 4.0)
        eroded.convertConicsToQuads(0.25)
        path = pathops.op(path, eroded, pathops.PathOp.DIFFERENCE)
    return path


def resolve_calibration(
    pre_x_scale: float,
    pre_y_scale: float,
    pre_x_offset: float,
    pre_y_offset: float,
    calib: dict[str, float],
) -> tuple[float, float, float, float, float, float]:
    """Compose per-glyph calibration onto the pre-calibration affine.

    Returns (x_scale, x_shear, y_scale, x_offset, y_offset, embolden_delta) where the
    affine maps raw coordinates as:
      x' = x_scale * x + x_shear * y + x_offset
      y' = y_scale * y + y_offset
    """
    cal_sx = calib.get("x_scale", 1.0)
    cal_sy = calib.get("y_scale", 1.0)
    cal_sh = calib.get("x_shear", 0.0)
    x_scale = pre_x_scale * cal_sx
    x_offset = pre_x_offset * cal_sx + pre_y_offset * cal_sh + calib.get("x_shift", 0.0)
    x_shear = pre_y_scale * cal_sh
    y_scale = pre_y_scale * cal_sy
    y_offset = pre_y_offset * cal_sy + calib.get("y_shift", 0.0)
    return x_scale, x_shear, y_scale, x_offset, y_offset, float(calib.get("embolden_delta", 0.0))


def outline_to_glyph(
    recorder: DecomposingRecordingPen,
    x_scale: float,
    x_shear: float,
    y_scale: float,
    x_offset: float,
    y_offset: float,
    embolden: float = 0.0,
    thin: float = 0.0,
) -> object:
    """Replay an outline through an affine, optional weight change and thinning."""
    path = pathops.Path()
    recorder.replay(
        TransformPen(path.getPen(), Transform(x_scale, 0, x_shear, y_scale, x_offset, y_offset))
    )
    path = apply_embolden(path, embolden)
    if thin > 0:
        cutter = pathops.Path()
        cutter.addPath(path)
        cutter.stroke(thin, pathops.LineCap.ROUND_CAP, pathops.LineJoin.ROUND_JOIN, 4.0)
        cutter.convertConicsToQuads(0.25)
        path = pathops.op(path, cutter, pathops.PathOp.DIFFERENCE)
    path.convertConicsToQuads(0.25)
    pen = TTGlyphPen(None)
    path.draw(pen)
    return pen.glyph()


def rename_font_family(
    font: TTFont,
    family: str,
    style_id: str,
    name2: str | None = None,
    os2_weight: int | None = None,
    bold: bool | None = None,
) -> None:
    """Replace family/style name records while keeping OFL copyright/license IDs."""
    name_table = font["name"]
    replaced_ids = {1, 3, 4, 6, 16, 17}
    if name2 is not None:
        replaced_ids.add(2)
    name_table.names = [n for n in name_table.names if n.nameID not in replaced_ids]
    for platform_id, enc_id, lang_id in ((3, 1, 0x409), (1, 0, 0)):
        name_table.setName(family, 1, platform_id, enc_id, lang_id)
        if name2 is not None:
            name_table.setName(name2, 2, platform_id, enc_id, lang_id)
        name_table.setName(f"1.000;YGO;{family}-{style_id}", 3, platform_id, enc_id, lang_id)
        name_table.setName(f"{family} {style_id}", 4, platform_id, enc_id, lang_id)
        name_table.setName(f"{family}-{style_id}", 6, platform_id, enc_id, lang_id)
        name_table.setName(family, 16, platform_id, enc_id, lang_id)
        name_table.setName(style_id, 17, platform_id, enc_id, lang_id)
    os2 = font["OS/2"]
    if os2_weight is not None:
        os2.usWeightClass = os2_weight
    if bold is not None:
        if bold:
            os2.fsSelection = (os2.fsSelection & ~0x40) | 0x20
            font["head"].macStyle |= 0x01
        else:
            os2.fsSelection = (os2.fsSelection & ~0x20) | 0x40
            font["head"].macStyle &= ~0x01


def strip_tables(font: TTFont, tags: tuple[str, ...]) -> None:
    for table_tag in tags:
        if table_tag in font:
            del font[table_tag]


def save_woff2(font: TTFont, out_path: Path) -> None:
    font.flavor = "woff2"
    out_path.parent.mkdir(parents=True, exist_ok=True)
    font.save(out_path)


# ---------------------------------------------------------------------------
# YGOCardTitle
# ---------------------------------------------------------------------------

TITLE_LATIN = "ygocard-title-latin.woff2"
TITLE_LATIN_EXT = "ygocard-title-latin-ext.woff2"

TARGET_CAP_UNITS = 704.722
TARGET_SMALL_CAP_HEIGHT_UNITS = 533.917
# Five-point title star geometry fitted from real card scans (Evil★Twin / Cooky☆Yummy):
# inner radius ratio 0.467, outline hole scale 0.65, and a 978-unit wide / 775-unit tall
# glyph with a 1160-unit advance (1.16em).
STAR_ADVANCE_UNITS = 1160.0
STAR_BBOX_DESIGN = (80.0, -45.0, 1050.0, 730.0)
STAR_INNER_RATIO = 0.467
STAR_OUTLINE_SCALE = 0.65
EMBOLDEN_UNITS = 5.0
# Digits in the reference face use noticeably lighter strokes than Spectral SC;
# erode their outlines by this many font units before saving.
DIGIT_THIN_UNITS = 8.0
# Per-glyph stroke weight compensation (font units) so small-cap stroke
# contrast/weight tracks the reference title face.
GLYPH_EMBOLDEN_DELTA: dict[str, float] = {
    "D": -2.0,
    "k": -1.0,
    "a": 3.0,
    "r": 6.0,
    "c": 5.0,
    "g": 9.0,
    "n": 8.0,
    "colon": 3.0,
}
# Per-glyph horizontal adjustments (multiplied after cap normalization), tuned against the
# reference Series-10 title glyph widths.
GLYPH_X_SCALE: dict[str, float] = {
    "D": 0.97,
    "G": 1.00,
    "M": 0.91,
    "S": 1.00,
    "a": 0.94,
    "r": 0.86,
    "k": 0.97,
    "g": 0.965,
    "i": 0.78,
    "c": 0.97,
    "n": 0.88,
    "u": 0.93,
    "s": 1.03,
    "h": 0.93,
    "p": 1.00,
    "e": 0.90,
    "d": 0.94,
    "u": 0.85,
}
DEFAULT_LOWERCASE_X_SCALE = 0.96
DEFAULT_UPPERCASE_X_SCALE = 0.96
GLYPH_X_SHIFT: dict[str, float] = {
    "D": -18.0,
    "M": 30.0,
    "a": -12.0,
    "r": 12.0,
    "k": 0.0,
    "g": 48.0,
    "i": 42.0,
    "c": 34.0,
    "n": 36.0,
}
# Raw base-font outline edits (glyph name -> point index -> (x, y) absolute raw
# coordinates) that reshape Spectral SC towards Series-10 title letterforms.
RAW_GLYPH_TWEAKS: dict[str, dict[int, tuple[float | None, float | None]]] = {
    # Raise M's central vertex/notch so the V stops above the baseline.
    "M": {
        7: (None, 325.0),
        19: (None, 231.0),
        20: (None, 214.0),
    },
    # Small-cap m: same shallow-V treatment scaled to its 560-unit cap height.
    "m.sc": {
        7: (None, 276.0),
        19: (None, 196.0),
        20: (None, 182.0),
    },
    # Small-cap A: thicker left diagonal, lower/thicker crossbar, slightly wider apex.
    "a.sc": {
        2: (68.0, None),
        3: (281.0, None),
        4: (370.0, None),
        11: (None, 160.0),
        12: (None, 160.0),
        16: (None, 232.0),
        17: (None, 232.0),
    },
    # Small-cap G: raise and slightly shift the crossbar/spur assembly.
    "g.sc": {
        29: (492.0, None),
        30: (492.0, 283.0),
        31: (416.0, 320.0),
        32: (416.0, 334.0),
        33: (670.0, 334.0),
        34: (670.0, 320.0),
        35: (608.0, 281.0),
        36: (608.0, 144.0),
    },
    # Uppercase G: raise/narrow the crossbar and nudge the spur stem right.
    "G": {
        31: (542.0, None),
        32: (542.0, 293.0),
        33: (487.0, 337.0),
        34: (487.0, 353.0),
        35: (723.0, 353.0),
        36: (723.0, 337.0),
        37: (667.0, 291.0),
        38: (667.0, None),
    },
    # Small-cap N: thicken the vertical stems without bulking the diagonal.
    "n.sc": {
        2: (110.0, None),
        3: (110.0, None),
        7: (537.0, None),
        8: (537.0, None),
        13: (620.0, None),
        14: (620.0, None),
        15: (537.0, None),
        16: (193.0, None),
        17: (193.0, None),
    },
}

# Non-ASCII title codepoints whose base Spectral outlines do not match the real
# printed card face. Verified against official card scans:
#   * Ø in K9-ØØ prints as a small raised round o (not a slashed O)
#   * Ü in Barbaros Ür prints as a small-cap O with diaeresis
#   * ú/ä/ñ/é print as small-cap U/A/N/E with their accents
# Each mapping clones the referenced Spectral glyph under a private glyph name so
# per-codepoint calibration cannot collide with the source codepoint.
REAL_CARD_SOURCE_GLYPHS: dict[str, str] = {
    "Ø": "o",
    "Ü": "Odieresis",
    "ú": "Uacute",
    "ä": "Adieresis",
    "ñ": "Ntilde",
    "é": "Eacute",
}


def apply_raw_glyph_tweaks(font: TTFont) -> None:
    glyf = font["glyf"]
    for glyph_name, tweaks in RAW_GLYPH_TWEAKS.items():
        if glyph_name not in glyf:
            continue
        glyph = glyf[glyph_name]
        coords = glyph.coordinates
        for idx, (x, y) in tweaks.items():
            if idx >= len(coords):
                continue
            old_x, old_y = coords[idx]
            coords[idx] = (x if x is not None else old_x, y if y is not None else old_y)


def drop_oldstyle_digit_ccmp(font: TTFont) -> None:
    """Keep lining figures by removing Spectral's ccmp old-style digit substitution."""
    if "GSUB" not in font:
        return
    gsub = font["GSUB"].table
    cmap = font.getBestCmap()
    digit_glyphs = {cmap[ord(ch)] for ch in "0123456789" if ord(ch) in cmap}
    oldstyle_lookups: set[int] = set()
    for lookup_index, lookup in enumerate(gsub.LookupList.Lookup):
        for subtable in lookup.SubTable:
            mapping = getattr(subtable, "mapping", None)
            if not mapping:
                continue
            if any(
                glyph_name in digit_glyphs and str(target).endswith(".OT")
                for glyph_name, target in mapping.items()
            ):
                oldstyle_lookups.add(lookup_index)
    if not oldstyle_lookups:
        return
    for record in gsub.FeatureList.FeatureRecord:
        if record.FeatureTag != "ccmp":
            continue
        record.Feature.LookupListIndex = [
            idx for idx in record.Feature.LookupListIndex if idx not in oldstyle_lookups
        ]


def load_title_advances() -> dict[str, float]:
    src = RUST_METRICS.read_text(encoding="utf-8")
    section = src.split("fn title_char_advance_em", 1)[1].split("pub fn title_char_advance", 1)[0]
    advances: dict[str, float] = {}
    for line in section.splitlines():
        line = line.strip()
        m = re.match(r"(.+?)\s*=>\s*([0-9.]+),$", line)
        if not m:
            continue
        lhs, value = m.group(1), float(m.group(2))
        if lhs.startswith("_"):
            continue
        for token in lhs.split("|"):
            token = token.strip()
            if not (token.startswith("'") and token.endswith("'")):
                continue
            try:
                ch = ast.literal_eval(token)
            except (SyntaxError, ValueError):
                continue
            if isinstance(ch, str) and len(ch) == 1:
                advances[ch] = value
    return advances


def advance_for_char(ch: str, table: dict[str, float]) -> float | None:
    if ch in table:
        return table[ch] * 1000.0
    code = ord(ch)
    if code <= 0x7F:
        return 600.0
    if 0x80 <= code <= 0x24F:
        return 620.0
    return None


def apply_sc_remap(font: TTFont) -> None:
    """Map lowercase codepoints onto Spectral's `.sc` small-caps glyphs."""
    glyph_order = set(font.getGlyphOrder())
    for table in font["cmap"].tables:
        if not hasattr(table, "cmap"):
            continue
        for code, gname in list(table.cmap.items()):
            ch = chr(code)
            if ch.islower() and f"{ch}.sc" in glyph_order:
                table.cmap[code] = f"{ch}.sc"


def _raw_star_points(scale: float) -> list[tuple[float, float]]:
    pts: list[tuple[float, float]] = []
    for i in range(10):
        angle = math.pi / 2.0 + i * math.pi / 5.0
        radius = scale * (1.0 if i % 2 == 0 else STAR_INNER_RATIO)
        pts.append((radius * math.cos(angle), radius * math.sin(angle)))
    return pts


def build_star_glyph(outline: bool) -> tuple[object, float]:
    raw_outer = _raw_star_points(1.0)
    raw_xs = [p[0] for p in raw_outer]
    raw_ys = [p[1] for p in raw_outer]
    rmin_x, rmax_x = min(raw_xs), max(raw_xs)
    rmin_y, rmax_y = min(raw_ys), max(raw_ys)
    tx0, ty0, tx1, ty1 = STAR_BBOX_DESIGN

    def map_point(pt: tuple[float, float]) -> tuple[float, float]:
        nx = (pt[0] - rmin_x) / (rmax_x - rmin_x)
        ny = (pt[1] - rmin_y) / (rmax_y - rmin_y)
        return (round(tx0 + nx * (tx1 - tx0), 2), round(ty0 + ny * (ty1 - ty0), 2))

    pen = TTGlyphPen(None)

    def draw_contour(points: list[tuple[float, float]]) -> None:
        pen.moveTo(points[0])
        for pt in points[1:]:
            pen.lineTo(pt)
        pen.closePath()

    draw_contour([map_point(p) for p in raw_outer])
    if outline:
        # Reverse the inner contour winding so TrueType treats it as a hole.
        draw_contour([map_point(p) for p in reversed(_raw_star_points(STAR_OUTLINE_SCALE))])
    glyph = pen.glyph()
    x_min = min(map_point(p)[0] for p in raw_outer)
    return glyph, x_min


def apply_real_card_remaps(font: TTFont) -> None:
    glyf = font["glyf"]
    hmtx = font["hmtx"]
    cmap = font.getBestCmap()
    order = list(font.getGlyphOrder())
    order_set = set(order)
    for ch, src_name in REAL_CARD_SOURCE_GLYPHS.items():
        code = ord(ch)
        if code not in cmap or src_name not in glyf:
            continue
        new_name = f"ygo_u{code:04X}"
        if new_name not in order_set:
            glyf[new_name] = deepcopy(glyf[src_name])
            hmtx[new_name] = hmtx[src_name]
            order.append(new_name)
            order_set.add(new_name)
        for table in font["cmap"].tables:
            if hasattr(table, "cmap") and code in table.cmap:
                table.cmap[code] = new_name
    font.setGlyphOrder(order)
    font["maxp"].numGlyphs = len(order)


def build_override_glyph(recording: list) -> object:
    """Build a glyph from a parsed pen recording in design units."""
    pen = TTGlyphPen(None)
    for op, points in recording:
        pts = [tuple(p) if p is not None else None for p in points]
        if op == "moveTo":
            pen.moveTo(pts[0])
        elif op == "lineTo":
            pen.lineTo(pts[0])
        elif op == "qCurveTo":
            pen.qCurveTo(*pts)
        elif op == "curveTo":
            pen.curveTo(*pts)
        elif op == "closePath":
            pen.closePath()
        elif op == "endPath":
            pen.endPath()
    return pen.glyph()


_OVERRIDE_PATH_OPS = {
    "M": "moveTo",
    "L": "lineTo",
    "Q": "qCurveTo",
    "C": "curveTo",
    "Z": "closePath",
    "E": "endPath",
}


def _parse_override_path(lines: list[str], path: Path, ch: str) -> list:
    recording: list = []
    for line in lines:
        parts = line.split()
        cmd = parts[0]
        op = _OVERRIDE_PATH_OPS.get(cmd)
        if op is None:
            raise click.ClickException(f"{path}: unknown path command {cmd!r} in glyph {ch!r}")
        if op in ("closePath", "endPath"):
            recording.append([op, []])
            continue
        try:
            nums = [float(tok) for tok in parts[1:]]
        except ValueError as exc:
            raise click.ClickException(f"{path}: bad coordinate in glyph {ch!r}: {line!r}") from exc
        if len(nums) % 2:
            raise click.ClickException(f"{path}: odd coordinate count in glyph {ch!r}: {line!r}")
        points = [[nums[i], nums[i + 1]] for i in range(0, len(nums), 2)]
        recording.append([op, points])
    return recording


def load_glyph_overrides(path: Path) -> dict:
    """Parse the line-oriented `.glyphs` outline override format."""
    glyphs: dict[str, dict] = {}
    current_ch: str | None = None
    current: dict | None = None
    path_lines: list[str] = []

    def flush() -> None:
        nonlocal path_lines
        if current is not None and current_ch is not None:
            current["recording"] = _parse_override_path(path_lines, path, current_ch)
            glyphs[current_ch] = current
        path_lines = []

    for raw_line in path.read_text(encoding="utf-8").splitlines():
        line = raw_line.strip()
        if not line or line.startswith("#"):
            continue
        header = re.match(r"^\[U\+([0-9A-Fa-f]{4,6})\]\s*(.*)$", line)
        if header:
            flush()
            current_ch = chr(int(header.group(1), 16))
            current = {"recording": []}
            meta = header.group(2).split("#", 1)[0]
            for token in meta.split():
                key, sep, value = token.partition("=")
                if not sep:
                    continue
                if key == "adv":
                    current["advance_units"] = int(value)
                elif key == "src":
                    current["source"] = value
                elif key == "ref":
                    current["source_glyph"] = value
            continue
        if current is None:
            raise click.ClickException(f"{path}: path command before glyph header: {line!r}")
        path_lines.append(line)
    flush()
    return {"glyphs": glyphs}


def compute_title_scales(font: TTFont) -> tuple[float, float]:
    apply_sc_remap(font)
    glyf = font["glyf"]
    cmap = font.getBestCmap()
    cap_height = glyf[cmap[ord("D")]].yMax
    cap_norm = TARGET_CAP_UNITS / float(cap_height)
    small_height_after_cap = glyf[cmap[ord("a")]].yMax * cap_norm
    lower_y_scale = (
        TARGET_SMALL_CAP_HEIGHT_UNITS / small_height_after_cap
        if small_height_after_cap > 0
        else 1.0
    )
    return cap_norm, lower_y_scale


def build_title_font(
    src_path: Path,
    out_path: Path,
    advances: dict[str, float],
    scales: tuple[float, float],
    bbox_targets: dict[str, list[float]],
    calibration: dict[str, dict[str, float]],
    overrides: dict | None = None,
) -> None:
    font = TTFont(src_path)
    apply_sc_remap(font)
    apply_raw_glyph_tweaks(font)
    drop_oldstyle_digit_ccmp(font)
    apply_real_card_remaps(font)
    glyf = font["glyf"]
    cmap = font.getBestCmap()
    hmtx = font["hmtx"]
    glyph_order = font.getGlyphOrder()
    cap_norm, lower_y_scale = scales

    # Chimeric replacement glyphs (title-glyph-overrides.glyphs): bespoke Series-10
    # title geometry for glyphs outside the base face, plus Noto Serif Greek
    # symbols (Ω, α, β) and a centred middle dot (・). Registered unconditionally
    # so the title font alone draws every glyph in card names.
    override_glyphs: dict[str, object] = {}
    if overrides:
        for ch, data in overrides.get("glyphs", {}).items():
            code = ord(ch)
            new_name = f"ygo_title_u{code:04X}"
            override_glyphs[new_name] = build_override_glyph(data["recording"])
            for table in font["cmap"].tables:
                if hasattr(table, "cmap"):
                    table.cmap[code] = new_name
        cmap = font.getBestCmap()

    glyph_is_lowercase: set[str] = set()
    glyph_char: dict[str, str] = {}
    glyph_unicode: dict[str, str] = {}
    glyph_advance_override: dict[str, float] = {}
    for code, glyph_name in cmap.items():
        ch = chr(code)
        if ch.islower():
            glyph_is_lowercase.add(glyph_name)
        if glyph_name not in glyph_unicode:
            glyph_unicode[glyph_name] = ch
        if ch.isalpha() and glyph_name not in glyph_char:
            glyph_char[glyph_name] = ch
        adv = advance_for_char(ch, advances)
        if adv is not None:
            glyph_advance_override[glyph_name] = adv
    digit_glyph_names = {cmap[ord(c)] for c in "0123456789" if ord(c) in cmap}

    # Decode all original glyph outlines before mutating the font.
    glyph_set = font.getGlyphSet()
    new_glyphs = {}
    for glyph_name in glyph_order:
        recorder = DecomposingRecordingPen(glyph_set)
        glyph_set[glyph_name].draw(recorder)
        if not recorder.value:
            new_glyphs[glyph_name] = TTGlyphPen(None).glyph()
            continue

        is_lower = glyph_name in glyph_is_lowercase
        base_x = cap_norm
        y_scale = cap_norm * (lower_y_scale if is_lower else 1.0)
        key = glyph_char.get(glyph_name, glyph_name)
        extra_x = 1.0
        if glyph_name in glyph_char:
            if key in GLYPH_X_SCALE:
                extra_x = GLYPH_X_SCALE[key]
            else:
                extra_x = DEFAULT_LOWERCASE_X_SCALE if is_lower else DEFAULT_UPPERCASE_X_SCALE

        bounds_pen = BoundsPen(glyph_set)
        recorder.replay(bounds_pen)
        x_min_base = (bounds_pen.bounds[0] * base_x) if bounds_pen.bounds else 0.0
        x_max_base = (bounds_pen.bounds[2] * base_x) if bounds_pen.bounds else 0.0
        shift = GLYPH_X_SHIFT.get(key, 0.0)
        if glyph_name not in glyph_char and glyph_name != "space" and bounds_pen.bounds:
            # Keep punctuation/symbols/digits inside their advance without collisions.
            adv_units = glyph_advance_override.get(glyph_name)
            if adv_units is None:
                adv_units = hmtx[glyph_name][0] * cap_norm
            margin = 14.0
            width_final = (x_max_base - x_min_base) * extra_x
            left_edge = x_min_base + shift
            right_edge = left_edge + width_final
            if left_edge < margin or right_edge > adv_units - margin:
                allowed = max(adv_units - 2.0 * margin, 1.0)
                if width_final > allowed:
                    extra_x = extra_x * (allowed / width_final)
                    width_final = allowed
                shift = (adv_units - width_final) / 2.0 - x_min_base
        x_scale = base_x * extra_x
        x_offset = x_min_base * (1.0 - extra_x) + shift
        y_offset = 0.0

        # Design-target bounding boxes for digits and punctuation so they sit on
        # the baseline/cap-height grid and fill their advances like the card face.
        if bounds_pen.bounds:
            bx0 = bounds_pen.bounds[0] * x_scale + x_offset
            bx1 = bounds_pen.bounds[2] * x_scale + x_offset
            by0 = bounds_pen.bounds[1] * y_scale
            by1 = bounds_pen.bounds[3] * y_scale
            adv_units = glyph_advance_override.get(glyph_name)
            if adv_units is None:
                adv_units = hmtx[glyph_name][0] * cap_norm
            target: tuple[float, float, float, float] | None = None
            unicode_ch = glyph_unicode.get(glyph_name)
            if unicode_ch is not None and unicode_ch in bbox_targets:
                tx0, ty0, tx1, ty1 = bbox_targets[unicode_ch]
                target = (tx0, tx1, ty0, ty1)
            elif glyph_name in digit_glyph_names:
                tw = max(adv_units - 84.0, 1.0)
                target = ((adv_units - tw) / 2.0, adv_units - (adv_units - tw) / 2.0, -8.0, 714.0)
            elif key == "slash":
                target = (2.0, adv_units - 2.0, 4.0, 752.0)
            elif key == "colon":
                tw = min(131.0, adv_units - 28.0)
                target = ((adv_units - tw) / 2.0, adv_units - (adv_units - tw) / 2.0, 5.0, 411.0)
            if target is not None and bx1 > bx0 and by1 > by0:
                tx0, tx1, ty0, ty1 = target
                sx = (tx1 - tx0) / (bx1 - bx0)
                sy = (ty1 - ty0) / (by1 - by0)
                x_offset = x_offset * sx + (tx0 - bx0 * sx)
                x_scale = x_scale * sx
                y_offset = ty0 - by0 * sy
                y_scale = y_scale * sy

        unicode_key = glyph_unicode.get(glyph_name)
        calib = calibration.get(unicode_key, {}) if unicode_key is not None else {}
        x_scale, x_shear, y_scale, x_offset, y_offset, cal_emb = resolve_calibration(
            x_scale, y_scale, x_offset, y_offset, calib
        )
        embolden = EMBOLDEN_UNITS + GLYPH_EMBOLDEN_DELTA.get(key, 0.0) + cal_emb
        new_glyphs[glyph_name] = outline_to_glyph(
            recorder,
            x_scale,
            x_shear,
            y_scale,
            x_offset,
            y_offset,
            embolden=embolden,
            thin=DIGIT_THIN_UNITS if glyph_name in digit_glyph_names else 0.0,
        )

    # Register synthesized replacement glyphs (skips transforms/calibration/embolden;
    # their outlines are already in final card-space design units).
    for glyph_name, glyph in override_glyphs.items():
        new_glyphs[glyph_name] = glyph
        glyph_order.append(glyph_name)

    # Synthesized title stars fitted to real printed cards (not present in Spectral SC).
    for code, glyph_name, outline in (
        (0x2605, "ygo_star_filled", False),
        (0x2606, "ygo_star_outline", True),
    ):
        if glyph_name in new_glyphs:
            continue
        star_glyph, star_x_min = build_star_glyph(outline)
        new_glyphs[glyph_name] = star_glyph
        glyph_order.append(glyph_name)
        hmtx[glyph_name] = (int(round(STAR_ADVANCE_UNITS)), int(round(star_x_min)))
        glyph_advance_override[glyph_name] = STAR_ADVANCE_UNITS
        for table in font["cmap"].tables:
            if hasattr(table, "cmap"):
                table.cmap[code] = glyph_name
    font.setGlyphOrder(glyph_order)
    font["maxp"].numGlyphs = len(glyph_order)

    for glyph_name, glyph in new_glyphs.items():
        glyf[glyph_name] = glyph
        glyph.recalcBounds(glyf)
        if glyph_name in glyph_advance_override:
            advance = int(round(glyph_advance_override[glyph_name]))
        else:
            advance = int(round(hmtx[glyph_name][0] * cap_norm))
        x_min = getattr(glyph, "xMin", 0) if glyph.numberOfContours else 0
        hmtx[glyph_name] = (advance, x_min)

    # Scale vertical font metrics alongside the outlines.
    if "hhea" in font:
        hhea = font["hhea"]
        hhea.ascent = int(round(hhea.ascent * cap_norm))
        hhea.descent = int(round(hhea.descent * cap_norm))
        hhea.lineGap = int(round(hhea.lineGap * cap_norm))
    if "OS/2" in font:
        os2 = font["OS/2"]
        os2.sTypoAscender = int(round(os2.sTypoAscender * cap_norm))
        os2.sTypoDescender = int(round(os2.sTypoDescender * cap_norm))
        os2.sTypoLineGap = int(round(os2.sTypoLineGap * cap_norm))
        os2.usWinAscent = int(round(os2.usWinAscent * cap_norm))
        os2.usWinDescent = int(round(os2.usWinDescent * cap_norm))

    # Rename the derivative family while preserving OFL copyright/license metadata.
    rename_font_family(
        font,
        family="YGOCardTitle",
        style_id="Medium",
        name2=None,
        os2_weight=500,
        bold=None,
    )
    # The Series-10 title layout uses no GSUB/GPOS features. Drop the inherited
    # Spectral kerning/ligature tables so Chromium uses the exact hmtx advances
    # (matching the Rust title layout model) with no kerning surprises.
    strip_tables(font, ("GPOS", "GSUB", "GDEF"))
    save_woff2(font, out_path)


def build_title_fonts(
    out_dir: Path | None = None,
    targets_path: Path | None = None,
    calibration_path: Path | None = None,
) -> None:
    out_dir = out_dir or FONTS_OUT_DIR
    targets_path = targets_path or TITLE_TARGETS_JSON
    calibration_path = calibration_path or TITLE_CALIBRATION_JSON
    for name in ("spectral-sc-600-latin.woff2", "spectral-sc-600-latin-ext.woff2"):
        ensure_base_font(name)
    advances = load_title_advances()
    targets = load_json_dict(targets_path)
    bbox_targets = targets.get("bbox_design", {})
    calibration = load_json_dict(calibration_path)
    overrides = load_glyph_overrides(TITLE_OVERRIDES_FILE)
    targets_list = [
        ("spectral-sc-600-latin.woff2", TITLE_LATIN),
        ("spectral-sc-600-latin-ext.woff2", TITLE_LATIN_EXT),
    ]
    latin_src = BASE_DIR / targets_list[0][0]
    scales = compute_title_scales(TTFont(latin_src))
    for src_name, out_name in targets_list:
        build_title_font(
            BASE_DIR / src_name,
            out_dir / out_name,
            advances,
            scales,
            bbox_targets,
            calibration,
            overrides,
        )
        click.echo(f"built {out_name}")


# ---------------------------------------------------------------------------
# YGOCardStats
# ---------------------------------------------------------------------------

STATS_BASE_FILE = "spectral-sc-700-latin.woff2"
STATS_LATIN = "ygocard-stats-latin.woff2"
STATS_OVERRIDES_FILE = REPO_ROOT / "web" / "scripts" / "stats-glyph-overrides.glyphs"


def load_stats_targets(targets_path: Path) -> dict:
    if not targets_path.exists():
        raise click.ClickException(
            f"missing stats targets file {targets_path}; run target/font-similarity/stats_extract_targets.py"
        )
    return json.loads(targets_path.read_text(encoding="utf-8"))


def build_stats_font(
    src_path: Path,
    out_path: Path,
    targets: dict,
    calibration: dict[str, dict[str, float]],
    overrides: dict | None = None,
) -> None:
    font = TTFont(src_path)
    glyf = font["glyf"]
    cmap = font.getBestCmap()
    hmtx = font["hmtx"]
    glyph_order = font.getGlyphOrder()
    target_cap = float(targets["cap_height_units"])
    target_glyphs: dict[str, dict] = targets["glyphs"]

    # Chimeric replacement glyphs (stats-glyph-overrides.glyphs): bespoke Series-10
    # ATK/DEF geometry for glyphs outside the Spectral SC Bold base.
    override_glyphs: dict[str, object] = {}
    override_advances: dict[str, int] = {}
    if overrides:
        for ch, data in overrides.get("glyphs", {}).items():
            code = ord(ch)
            new_name = f"ygo_stats_u{code:04X}"
            override_glyphs[new_name] = build_override_glyph(data["recording"])
            override_advances[new_name] = int(round(data["advance_units"]))
            for table in font["cmap"].tables:
                if hasattr(table, "cmap"):
                    table.cmap[code] = new_name
        cmap = font.getBestCmap()

    # Normalize the OFL base so uppercase cap height equals the Series-10 590/1000 em.
    glyph_set = font.getGlyphSet()
    h_pen = BoundsPen(glyph_set)
    glyph_set[cmap[ord("H")]].draw(h_pen)
    base_cap_raw = h_pen.bounds[3] - min(h_pen.bounds[1], 0.0)
    cap_norm = target_cap / base_cap_raw

    glyph_char: dict[str, str] = {}
    for code, gname in cmap.items():
        ch = chr(code)
        if ch in target_glyphs and gname not in glyph_char:
            glyph_char[gname] = ch

    new_glyphs = {}
    for gname in glyph_order:
        recorder = DecomposingRecordingPen(glyph_set)
        glyph_set[gname].draw(recorder)
        if not recorder.value:
            new_glyphs[gname] = TTGlyphPen(None).glyph()
            continue

        bounds_pen = BoundsPen(glyph_set)
        recorder.replay(bounds_pen)
        bounds = bounds_pen.bounds
        ch = glyph_char.get(gname)
        spec = target_glyphs.get(ch) if ch is not None else None

        if spec is not None and spec.get("bbox") is not None and bounds is not None:
            tx0, ty0, tx1, ty1 = spec["bbox"]
            bx0, by0 = bounds[0] * cap_norm, bounds[1] * cap_norm
            bx1, by1 = bounds[2] * cap_norm, bounds[3] * cap_norm
            fit_x = (tx1 - tx0) / (bx1 - bx0) if bx1 > bx0 else 1.0
            fit_y = (ty1 - ty0) / (by1 - by0) if by1 > by0 else 1.0
            x_scale_pre = cap_norm * fit_x
            y_scale_pre = cap_norm * fit_y
            x_offset_pre = tx0 - bx0 * fit_x
            y_offset_pre = ty0 - by0 * fit_y
        else:
            x_scale_pre = cap_norm
            y_scale_pre = cap_norm
            x_offset_pre = 0.0
            y_offset_pre = 0.0

        calib = calibration.get(ch, {}) if ch is not None else {}
        x_scale, x_shear, y_scale, x_offset, y_offset, cal_emb = resolve_calibration(
            x_scale_pre, y_scale_pre, x_offset_pre, y_offset_pre, calib
        )
        new_glyphs[gname] = outline_to_glyph(
            recorder, x_scale, x_shear, y_scale, x_offset, y_offset, embolden=cal_emb
        )

    for gname, glyph in override_glyphs.items():
        new_glyphs[gname] = glyph
        glyph_order.append(gname)
    font.setGlyphOrder(glyph_order)
    font["maxp"].numGlyphs = len(glyph_order)

    for gname, glyph in new_glyphs.items():
        glyf[gname] = glyph
        glyph.recalcBounds(glyf)
        if gname in override_advances:
            advance = override_advances[gname]
        else:
            ch = glyph_char.get(gname)
            spec = target_glyphs.get(ch) if ch is not None else None
            if spec is not None:
                advance = int(round(spec["advance"]))
            else:
                advance = int(round(hmtx[gname][0] * cap_norm))
        x_min = getattr(glyph, "xMin", 0) if glyph.numberOfContours else 0
        hmtx[gname] = (advance, x_min)

    metrics = targets["metrics"]
    font["head"].unitsPerEm = 1000
    hhea = font["hhea"]
    hhea.ascent = metrics["hhea_ascent"]
    hhea.descent = metrics["hhea_descent"]
    hhea.lineGap = metrics["hhea_line_gap"]
    os2 = font["OS/2"]
    os2.sTypoAscender = metrics["os2_typo_ascender"]
    os2.sTypoDescender = metrics["os2_typo_descender"]
    os2.sTypoLineGap = metrics["os2_typo_line_gap"]
    os2.usWinAscent = metrics["os2_win_ascent"]
    os2.usWinDescent = metrics["os2_win_descent"]
    os2.usWidthClass = 5
    if hasattr(os2, "sCapHeight"):
        os2.sCapHeight = int(round(target_cap))
    if hasattr(os2, "sxHeight"):
        os2.sxHeight = 0

    rename_font_family(
        font,
        family="YGOCardStats",
        style_id="Bold",
        name2="Bold",
        os2_weight=700,
        bold=True,
    )
    strip_tables(font, ("GPOS", "GSUB", "GDEF", "FFTM", "DSIG"))
    save_woff2(font, out_path)


def build_stats_fonts(
    out_dir: Path | None = None,
    targets_path: Path | None = None,
    calibration_path: Path | None = None,
) -> None:
    out_dir = out_dir or FONTS_OUT_DIR
    targets_path = targets_path or STATS_TARGETS_JSON
    calibration_path = calibration_path or STATS_CALIBRATION_JSON
    src = ensure_base_font(STATS_BASE_FILE)
    targets = load_stats_targets(targets_path)
    calibration = load_json_dict(calibration_path)
    overrides = load_glyph_overrides(STATS_OVERRIDES_FILE) if STATS_OVERRIDES_FILE.exists() else None
    build_stats_font(src, out_dir / STATS_LATIN, targets, calibration, overrides)
    click.echo(f"built {STATS_LATIN}")


# ---------------------------------------------------------------------------
# CLI
# ---------------------------------------------------------------------------


def _resolve_dir(out_dir: Path | None) -> Path:
    return out_dir or FONTS_OUT_DIR


@click.group(invoke_without_command=True)
@click.pass_context
def cli(ctx: click.Context) -> None:
    """Build derived OFL webfonts (title + ATK/DEF stats)."""
    if ctx.invoked_subcommand is None:
        ctx.invoke(all_cmd)


@cli.command("title")
@click.option(
    "--out-dir",
    type=click.Path(path_type=Path),
    default=None,
    help="Output font directory (default: web/public/fonts).",
)
@click.option("--targets", type=click.Path(path_type=Path), default=None, help="Title targets JSON.")
@click.option(
    "--calibration",
    type=click.Path(path_type=Path),
    default=None,
    help="Title calibration JSON.",
)
def title_cmd(out_dir: Path | None, targets: Path | None, calibration: Path | None) -> None:
    """Build YGOCardTitle latin + latin-ext."""
    build_title_fonts(_resolve_dir(out_dir), targets, calibration)


@cli.command("stats")
@click.option(
    "--out-dir",
    type=click.Path(path_type=Path),
    default=None,
    help="Output font directory (default: web/public/fonts).",
)
@click.option("--targets", type=click.Path(path_type=Path), default=None, help="Stats targets JSON.")
@click.option(
    "--calibration",
    type=click.Path(path_type=Path),
    default=None,
    help="Stats calibration JSON.",
)
def stats_cmd(out_dir: Path | None, targets: Path | None, calibration: Path | None) -> None:
    """Build YGOCardStats ATK/DEF face."""
    build_stats_fonts(_resolve_dir(out_dir), targets, calibration)


@cli.command("all")
@click.option(
    "--out-dir",
    type=click.Path(path_type=Path),
    default=None,
    help="Output font directory (default: web/public/fonts).",
)
def all_cmd(out_dir: Path | None) -> None:
    """Build every derived YGO webfont."""
    out = _resolve_dir(out_dir)
    build_title_fonts(out)
    build_stats_fonts(out)


if __name__ == "__main__":
    cli()
