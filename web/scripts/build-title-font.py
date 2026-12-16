#!/usr/bin/env python3
# /// script
# requires-python = ">=3.11"
# dependencies = [
#     "fonttools",
#     "brotli",
#     "skia-pathops",
# ]
# ///
"""Build the OFL-derived YGOCardTitle webfont from Spectral SC SemiBold.

The generated font is a modified SIL OFL 1.1 derivative of Spectral SC:
- outlines normalized so title metrics keep cap height at 714/1000 em,
- lowercase small-cap glyphs sourced from Spectral's `.sc` glyphs and vertically scaled to
  the Series-10 ~0.723 cap ratio,
- glyph advances aligned with `title_char_advance_em` in
  `crates/ygo-psct-core/src/svg_card.rs`,
- family renamed to `YGOCardTitle` with the original copyright/license metadata retained.

Run:
  uv run --with fonttools --with brotli --with skia-pathops python web/scripts/build-title-font.py
"""
from __future__ import annotations

import ast
import re
import urllib.request
from pathlib import Path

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

BASE_URLS = {
    "spectral-sc-600-latin.woff2": "https://fonts.gstatic.com/s/spectralsc/v15/Ktk0ALCRZonmalTgyPmRfs16x3TQN4a3X4ZA.woff2",
    "spectral-sc-600-latin-ext.woff2": "https://fonts.gstatic.com/s/spectralsc/v15/Ktk0ALCRZonmalTgyPmRfs16x3TeN4a3X4ZA3sU.woff2",
}

TARGET_CAP_UNITS = 714.0
TARGET_SMALL_CAP_HEIGHT_UNITS = 516.0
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


def ensure_base_fonts() -> None:
    BASE_DIR.mkdir(parents=True, exist_ok=True)
    for name, url in BASE_URLS.items():
        dest = BASE_DIR / name
        if not dest.exists():
            req = urllib.request.Request(url, headers={"User-Agent": "Mozilla/5.0"})
            with urllib.request.urlopen(req, timeout=30) as resp:
                dest.write_bytes(resp.read())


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


def compute_scales(font: TTFont) -> tuple[float, float]:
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


def build_font(
    src_path: Path, out_path: Path, advances: dict[str, float], scales: tuple[float, float]
) -> None:
    font = TTFont(src_path)
    apply_sc_remap(font)
    apply_raw_glyph_tweaks(font)
    drop_oldstyle_digit_ccmp(font)
    glyf = font["glyf"]
    cmap = font.getBestCmap()
    hmtx = font["hmtx"]
    glyph_order = font.getGlyphOrder()
    cap_norm, lower_y_scale = scales

    glyph_is_lowercase: set[str] = set()
    glyph_char: dict[str, str] = {}
    glyph_advance_override: dict[str, float] = {}
    for code, glyph_name in cmap.items():
        ch = chr(code)
        if ch.islower():
            glyph_is_lowercase.add(glyph_name)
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

        # Reference-calibrated bounding boxes for digits and punctuation so they sit
        # on the baseline/cap-height grid and fill their advances like the card face.
        if bounds_pen.bounds:
            bx0 = bounds_pen.bounds[0] * x_scale + x_offset
            bx1 = bounds_pen.bounds[2] * x_scale + x_offset
            by0 = bounds_pen.bounds[1] * y_scale
            by1 = bounds_pen.bounds[3] * y_scale
            adv_units = glyph_advance_override.get(glyph_name)
            if adv_units is None:
                adv_units = hmtx[glyph_name][0] * cap_norm
            target: tuple[float, float, float, float] | None = None
            if glyph_name in digit_glyph_names:
                tw = max(adv_units - 84.0, 1.0)
                target = ((adv_units - tw) / 2.0, adv_units - (adv_units - tw) / 2.0, -8.0, 714.0)
            elif key == "slash":
                target = (2.0, adv_units - 2.0, 4.0, 752.0)
            elif key == "colon":
                tw = min(131.0, adv_units - 28.0)
                target = ((adv_units - tw) / 2.0, adv_units - (adv_units - tw) / 2.0, 5.0, 411.0)
            elif glyph_name == "ampersand.sc":
                w = bx1 - bx0
                h = by1 - by0
                nw = w * 0.852
                nh = h * 0.86
                tx0 = bx0 + (w - nw) / 2.0
                target = (tx0, tx0 + nw, 0.0, nh)
            if target is not None and bx1 > bx0 and by1 > by0:
                tx0, tx1, ty0, ty1 = target
                sx = (tx1 - tx0) / (bx1 - bx0)
                sy = (ty1 - ty0) / (by1 - by0)
                x_offset = x_offset * sx + (tx0 - bx0 * sx)
                x_scale = x_scale * sx
                y_offset = ty0 - by0 * sy
                y_scale = y_scale * sy

        path = pathops.Path()
        recorder.replay(TransformPen(path.getPen(), Transform(x_scale, 0, 0, y_scale, x_offset, y_offset)))
        embolden = EMBOLDEN_UNITS + GLYPH_EMBOLDEN_DELTA.get(key, 0.0)
        if embolden > 0:
            stroked = pathops.Path()
            stroked.addPath(path)
            stroked.stroke(
                embolden,
                pathops.LineCap.ROUND_CAP,
                pathops.LineJoin.ROUND_JOIN,
                4.0,
            )
            stroked.convertConicsToQuads(0.25)
            path = pathops.op(path, stroked, pathops.PathOp.UNION)
        if glyph_name in digit_glyph_names and DIGIT_THIN_UNITS > 0:
            cutter = pathops.Path()
            cutter.addPath(path)
            cutter.stroke(
                DIGIT_THIN_UNITS,
                pathops.LineCap.ROUND_CAP,
                pathops.LineJoin.ROUND_JOIN,
                4.0,
            )
            cutter.convertConicsToQuads(0.25)
            path = pathops.op(path, cutter, pathops.PathOp.DIFFERENCE)
        path.convertConicsToQuads(0.25)
        tt_pen = TTGlyphPen(None)
        path.draw(tt_pen)
        new_glyphs[glyph_name] = tt_pen.glyph()

    for glyph_name, glyph in new_glyphs.items():
        glyf[glyph_name] = glyph
        glyph.recalcBounds(glyf)
        old_advance = hmtx[glyph_name][0]
        if glyph_name in glyph_advance_override:
            advance = int(round(glyph_advance_override[glyph_name]))
        else:
            advance = int(round(old_advance * cap_norm))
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
        os2.usWeightClass = 500

    # Rename the derivative family while preserving OFL copyright/license metadata.
    name_table = font["name"]
    replaced_ids = {1, 3, 4, 6, 16, 17}
    name_table.names = [n for n in name_table.names if n.nameID not in replaced_ids]
    for platform_id, enc_id, lang_id in ((3, 1, 0x409), (1, 0, 0)):
        name_table.setName("YGOCardTitle", 1, platform_id, enc_id, lang_id)
        name_table.setName("YGOCardTitle Medium", 4, platform_id, enc_id, lang_id)
        name_table.setName("YGOCardTitle-Medium", 6, platform_id, enc_id, lang_id)
        name_table.setName("1.000;YGO;YGOCardTitle-Medium", 3, platform_id, enc_id, lang_id)
        name_table.setName("YGOCardTitle", 16, platform_id, enc_id, lang_id)
        name_table.setName("Medium", 17, platform_id, enc_id, lang_id)

    font.flavor = "woff2"
    out_path.parent.mkdir(parents=True, exist_ok=True)
    font.save(out_path)


def main() -> None:
    ensure_base_fonts()
    advances = load_title_advances()
    targets = [
        ("spectral-sc-600-latin.woff2", "ygocard-title-latin.woff2"),
        ("spectral-sc-600-latin-ext.woff2", "ygocard-title-latin-ext.woff2"),
    ]
    latin_src = BASE_DIR / targets[0][0]
    scales = compute_scales(TTFont(latin_src))
    for src_name, out_name in targets:
        build_font(BASE_DIR / src_name, FONTS_OUT_DIR / out_name, advances, scales)
        print(f"built {out_name}")


if __name__ == "__main__":
    main()
