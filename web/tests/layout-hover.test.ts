import assert from "node:assert/strict";
import fs from "node:fs";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import {
  resolveStaticHomeShortcut,
} from "../src/home-bridge.ts";
import {
  clearHoverTargetTracking,
  clickActiveExpandSectionBtn,
  clickBoardScrubberEndpoint,
  clickElementById,
  clickModalBranchTab,
  computeHoverPlacement,
  computeHoverPlacementBox,
  computeHoverPreviewDimensions,
  computeLoreFitSignature,
  computeWorkspaceFallbackLayout,
  coupleDualLoreBoxFontSizes,
  ensureHoverPreviewResizeObserver,
  fitHoverPreviewStageToViewport,
  focusInlineSectionControl,
  handleExpandedSectionPageFallback,
  HOVER_COMPACT_LAYOUT_WIDTH_PX,
  HOVER_COMPACT_SPLIT_WIDTH_PX,
  HOVER_MIN_SPLIT_WIDTH_PX,
  HOVER_NARROW_RECIPES_WIDTH_PX,
  HOVER_TARGET_SELECTOR,
  HOVER_TARGET_WIDTH_PX,
  installCardHoverController,
  isLoreBoxAttributeMutationTarget,
  LORE_OBSERVER_ATTRIBUTE_FILTER,
  MAX_PENDULUM_LORE_FONT_DELTA_PX,
  packShortcutModifierBits,
  type RectBounds,
  readModalGridFocusState,
  readShortcutDomFlags,
  registerHoverCallbacks,
  resolveHoverHorizontalBounds,
  S10_PRELOAD_ASSETS,
} from "../src/storage-cache.ts";

function makeRect(
  left: number,
  top: number,
  width: number,
  height: number,
): RectBounds {
  return {
    left,
    top,
    right: left + width,
    bottom: top + height,
    width,
    height,
  };
}

function rectsOverlap(a: RectBounds, b: RectBounds): boolean {
  return (
    a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
  );
}

describe("computeWorkspaceFallbackLayout", () => {
  it("matches exact CSS min(2400px, 100%), padding clamp, gap clamp, and left-column clamp across desktop widths", () => {
    const desktopCases: Array<[number, number, number]> = [
      [1121, 800, 1121],
      [1280, 720, 1280],
      [1366, 768, 1366],
      [1440, 900, 1440],
      [1728, 1117, 1728],
      [1920, 1080, 1920],
      [1920, 1080, 1905], // Classic 15px vertical scrollbar (clientW < vw)
      [2400, 1350, 2400],
      [2560, 1440, 2560],
      [3440, 1440, 3440],
    ];

    for (const [vw, vh, clientW] of desktopCases) {
      const layout = computeWorkspaceFallbackLayout(vw, vh, clientW);
      const expectedOuter = Math.min(clientW, 2400);
      const expectedPad = Math.min(40, Math.max(20, vw * 0.022)) * 2;
      const expectedLeft = Math.min(580, Math.max(400, vw * 0.31));
      const expectedGap = Math.min(32, Math.max(20, vw * 0.016));
      const expectedRight =
        expectedOuter - expectedPad - expectedLeft - expectedGap;

      assert.ok(
        Math.abs(layout.workspaceOuterW - expectedOuter) < 1e-9,
        `workspaceOuterW mismatch at ${vw}x${vh}`,
      );
      assert.ok(
        Math.abs(layout.workspacePad - expectedPad) < 1e-9,
        `workspacePad mismatch at ${vw}x${vh}`,
      );
      assert.ok(
        Math.abs(layout.leftColumnW - expectedLeft) < 1e-9,
        `leftColumnW mismatch at ${vw}x${vh}`,
      );
      assert.ok(
        Math.abs(layout.gridGap - expectedGap) < 1e-9,
        `gridGap mismatch at ${vw}x${vh}`,
      );
      assert.ok(
        Math.abs(layout.rightStageW - expectedRight) < 1e-9,
        `rightStageW mismatch at ${vw}x${vh} (clientW=${clientW})`,
      );
      assert.equal(layout.drawerInnerPad, 68.0);
      assert.ok(
        Math.abs(layout.drawerW - (expectedRight - 68.0)) < 1e-9,
        `drawerW mismatch at ${vw}x${vh}`,
      );
    }

    // Verify fluid progression from compact laptop to full-screen widescreen
    const l1280 = computeWorkspaceFallbackLayout(1280, 720);
    const l1440 = computeWorkspaceFallbackLayout(1440, 900);
    const l1920 = computeWorkspaceFallbackLayout(1920, 1080);
    const l2560 = computeWorkspaceFallbackLayout(2560, 1440);
    const l3440 = computeWorkspaceFallbackLayout(3440, 1440);

    assert.equal(l1280.leftColumnW, 400);
    assert.ok(l1440.leftColumnW > 440 && l1440.leftColumnW < 455);
    assert.equal(l1920.leftColumnW, 580);
    assert.equal(l2560.leftColumnW, 580);
    assert.ok(l1920.workspaceOuterW > 1780);
    assert.equal(l2560.workspaceOuterW, 2400);
    assert.equal(l3440.workspaceOuterW, 2400);
    assert.ok(l2560.rightStageW > l1920.rightStageW);
  });

  it("preserves exact single-column tablet, portrait mobile, and 2-column landscape fallbacks on <= 1120px", () => {
    // Tablet & split-screen single-column workspace (960x1080, 1024x768, 768x1024, 1120x800, 720x900)
    for (const [vw, vh] of [
      [1120, 800],
      [1024, 768],
      [960, 1080],
      [768, 1024],
      [720, 900],
    ] as const) {
      const layout = computeWorkspaceFallbackLayout(vw, vh);
      assert.equal(layout.leftColumnW, 0);
      assert.equal(layout.gridGap, 0);
      assert.equal(layout.workspacePad, 48.0);
      assert.equal(layout.rightStageW, vw - 48.0);
    }

    // Portrait mobile (390x844, 375x667, and 360x640)
    const m390 = computeWorkspaceFallbackLayout(390, 844);
    assert.equal(m390.leftColumnW, 0);
    assert.equal(m390.workspacePad, 14.4);
    assert.equal(m390.rightStageW, 390 - 14.4);

    const m375 = computeWorkspaceFallbackLayout(375, 667);
    assert.equal(m375.leftColumnW, 0);
    assert.equal(m375.workspacePad, 14.4);
    assert.equal(m375.rightStageW, 375 - 14.4);

    const m360 = computeWorkspaceFallbackLayout(360, 640);
    assert.equal(m360.workspacePad, 11.2);
    assert.equal(m360.rightStageW, 360 - 11.2);

    // Small landscape 2-column across compact (481..640px) and standard/large phones (641..1120px)
    const landscapeCases: Array<[number, number, number]> = [
      [568, 320, Math.min(192, Math.max(172, 568 * 0.3))],
      [640, 360, Math.min(192, Math.max(172, 640 * 0.3))],
      [667, 375, Math.min(264, Math.max(204, 667 * 0.28))],
      [740, 360, Math.min(264, Math.max(204, 740 * 0.28))],
      [844, 390, Math.min(264, Math.max(204, 844 * 0.28))],
      [932, 430, Math.min(264, Math.max(204, 932 * 0.28))],
      [1024, 500, Math.min(264, Math.max(204, 1024 * 0.28))],
    ];

    for (const [vw, vh, expectedLeft] of landscapeCases) {
      const land = computeWorkspaceFallbackLayout(vw, vh);
      const expectedRight = vw - 20.8 - expectedLeft - 8.8;
      assert.equal(land.workspacePad, 20.8, `workspacePad at ${vw}x${vh}`);
      assert.equal(land.gridGap, 8.8, `gridGap at ${vw}x${vh}`);
      assert.equal(land.drawerInnerPad, 40.8, `drawerInnerPad at ${vw}x${vh}`);
      assert.ok(
        Math.abs(land.leftColumnW - expectedLeft) < 1e-9,
        `leftColumnW mismatch at ${vw}x${vh}: got ${land.leftColumnW}, expected ${expectedLeft}`,
      );
      assert.ok(
        Math.abs(land.rightStageW - expectedRight) < 1e-9,
        `rightStageW mismatch at ${vw}x${vh}: got ${land.rightStageW}, expected ${expectedRight}`,
      );
    }
  });
});

describe("computeHoverPlacementBox & resolveHoverHorizontalBounds", () => {
  it("places CardHoverPreviewView cleanly beside #svg-card-container / .svg-card-stage without obscuring .ygo-lore-box across viewports", () => {
    const viewports: Array<{
      vw: number;
      vh: number;
      cardW: number;
    }> = [
      { vw: 1280, vh: 720, cardW: 320 },
      { vw: 1440, vh: 900, cardW: 360 },
      { vw: 1920, vh: 1080, cardW: 460 },
      { vw: 2560, vh: 1440, cardW: 460 },
    ];

    for (const { vw, vh, cardW } of viewports) {
      const ws = computeWorkspaceFallbackLayout(vw, vh);
      const outerMargin = (vw - ws.workspaceOuterW) * 0.5;
      const heroLeft = outerMargin + ws.workspacePad * 0.5;
      const heroPad = vw >= 1600 ? 13.6 : 11.2;
      const svgStageRect = makeRect(
        heroLeft + heroPad,
        96,
        ws.leftColumnW - heroPad * 2,
        Math.round((cardW * 1185) / 813) + 24,
      );
      const cardLeft = svgStageRect.left + (svgStageRect.width - cardW) * 0.5;
      const cardH = Math.round((cardW * 1185) / 813);
      const svgContainerRect = makeRect(cardLeft, 108, cardW, cardH);
      const loreBoxRect = makeRect(
        svgContainerRect.left + cardW * 0.076,
        svgContainerRect.top + cardH * 0.75,
        cardW * 0.848,
        cardH * 0.18,
      );

      // Simulate inline .psct-entity-card chips at left, center, and right of .ygo-lore-box
      for (const fracX of [0.05, 0.45, 0.78]) {
        const chipRect = makeRect(
          loreBoxRect.left + loreBoxRect.width * fracX,
          loreBoxRect.top + loreBoxRect.height * 0.4,
          Math.min(110, loreBoxRect.width * 0.2),
          16,
        );
        const horizBounds = resolveHoverHorizontalBounds(
          chipRect,
          svgContainerRect,
          svgStageRect,
          vw,
          vh,
        );
        const res = computeHoverPlacementBox(
          chipRect,
          horizBounds,
          vw,
          vh,
          chipRect.left + chipRect.width * 0.5,
        );
        assert.ok(res !== null, `expected placement at ${vw}x${vh}`);
        const [left, top, pw, ph, placementCode] = res;
        const previewRect = makeRect(left, top, pw, ph);

        assert.equal(
          placementCode,
          0,
          `expected right-side placement beside hero stage at ${vw}x${vh}`,
        );
        assert.equal(
          rectsOverlap(previewRect, svgContainerRect),
          false,
          `hover preview overlapped #svg-card-container at ${vw}x${vh}`,
        );
        assert.equal(
          rectsOverlap(previewRect, loreBoxRect),
          false,
          `hover preview overlapped .ygo-lore-box at ${vw}x${vh}`,
        );
        assert.equal(
          rectsOverlap(previewRect, svgStageRect),
          false,
          `hover preview overlapped .svg-card-stage at ${vw}x${vh}`,
        );
        assert.ok(left >= 12 && left + pw <= vw - 12);
        assert.ok(top >= 12 && top + ph <= vh - 12);
      }
    }
  });

  it("scales target width proportionally up to 920px (and 980px dense) across desktop viewports", () => {
    assert.equal(HOVER_TARGET_WIDTH_PX, 920);
    assert.deepEqual(computeHoverPreviewDimensions(1280, 720), [762, 380]);
    assert.deepEqual(computeHoverPreviewDimensions(1440, 900), [857, 380]);
    assert.deepEqual(computeHoverPreviewDimensions(1920, 1080), [920, 380]);
    assert.deepEqual(computeHoverPreviewDimensions(2560, 1440), [920, 380]);
    assert.deepEqual(
      computeHoverPreviewDimensions(1920, 1080, 520, true),
      [980, 520],
    );
  });

  it("places right-stage inspector chips within viewport bounds without overlapping the hovered chip (and clears #svg-card-container on widescreen)", () => {
    for (const [vw, vh, cardW] of [
      [1280, 720, 320],
      [1440, 900, 360],
      [1920, 1080, 460],
      [2560, 1440, 460],
      [3440, 1440, 460],
    ] as const) {
      const ws = computeWorkspaceFallbackLayout(vw, vh);
      const outerMargin = (vw - ws.workspaceOuterW) * 0.5;
      const heroLeft = outerMargin + ws.workspacePad * 0.5;
      const svgContainerRect = makeRect(
        heroLeft + (ws.leftColumnW - cardW) * 0.5,
        108,
        cardW,
        Math.round((cardW * 1185) / 813),
      );
      const rightStageLeft = heroLeft + ws.leftColumnW + ws.gridGap;

      // Chip near left edge of right stage -> places right
      const leftEdgeChip = makeRect(rightStageLeft + 24, 220, 120, 20);
      const resLeftChip = computeHoverPlacementBox(
        leftEdgeChip,
        leftEdgeChip,
        vw,
        vh,
        leftEdgeChip.left + 60,
      );
      assert.ok(resLeftChip !== null);
      assert.equal(resLeftChip[4], 0);
      assert.equal(
        rectsOverlap(
          makeRect(
            resLeftChip[0],
            resLeftChip[1],
            resLeftChip[2],
            resLeftChip[3],
          ),
          svgContainerRect,
        ),
        false,
      );

      // Chip near right edge of right stage -> flips left without hitting hero card or overflowing viewport
      const rightEdgeChip = makeRect(
        rightStageLeft + ws.rightStageW - 140,
        220,
        120,
        20,
      );
      const resRightChip = computeHoverPlacementBox(
        rightEdgeChip,
        rightEdgeChip,
        vw,
        vh,
        rightEdgeChip.left + 60,
      );
      assert.ok(resRightChip !== null);
      const expectedRightEdgePlacement =
        vw - rightEdgeChip.right >= resRightChip[2] + 26 ? 0 : 1;
      assert.equal(resRightChip[4], expectedRightEdgePlacement);
      const flipRect = makeRect(
        resRightChip[0],
        resRightChip[1],
        resRightChip[2],
        resRightChip[3],
      );
      assert.equal(rectsOverlap(flipRect, rightEdgeChip), false);
      if (vw >= 1920) {
        assert.equal(rectsOverlap(flipRect, svgContainerRect), false);
      }
      assert.ok(flipRect.left >= 12 && flipRect.right <= vw - 12);
      assert.ok(flipRect.top >= 12 && flipRect.bottom <= vh - 12);

      // Content-adaptive height clamping: short Spell vs tall 4-effect Pendulum monster
      const bottomAnchor = makeRect(rightStageLeft + 40, vh - 96, 140, 64);
      const shortPlacement = computeHoverPlacementBox(
        bottomAnchor,
        bottomAnchor,
        vw,
        vh,
        bottomAnchor.left + 70,
        216,
      );
      assert.ok(shortPlacement !== null);
      const [targetPw] = computeHoverPreviewDimensions(vw, vh);
      const expectedShortPw = Math.min(
        targetPw,
        Math.floor(vw - bottomAnchor.right - 14 - 12),
      );
      assert.equal(shortPlacement[2], expectedShortPw);
      assert.ok(shortPlacement[2] >= HOVER_MIN_SPLIT_WIDTH_PX);
      assert.equal(
        rectsOverlap(
          makeRect(
            shortPlacement[0],
            shortPlacement[1],
            shortPlacement[2],
            shortPlacement[3],
          ),
          bottomAnchor,
        ),
        false,
      );
      assert.equal(shortPlacement[3], 216);
      assert.equal(shortPlacement[1] + shortPlacement[3], vh - 12);

      const tallPlacement = computeHoverPlacementBox(
        bottomAnchor,
        bottomAnchor,
        vw,
        vh,
        bottomAnchor.left + 70,
        vh + 200,
      );
      assert.ok(tallPlacement !== null);
      assert.equal(tallPlacement[3], vh - 24);
      assert.equal(tallPlacement[1], 12);
      assert.equal(tallPlacement[1] + tallPlacement[3], vh - 12);
    }
  });

  it("adapts cleanly across all 7 #view-corpus columns at 1280x720 with zero tile or cursor overlap", () => {
    const vw = 1280;
    const vh = 720;
    const [targetPw] = computeHoverPreviewDimensions(vw, vh);
    assert.equal(targetPw, 762);
    // Exact 7-column #view-corpus layout at 1280x720 (Column 4 = [561, 719], cursor = [640, 200])
    const columns: Array<[number, number]> = [
      [45, 203],
      [217, 375],
      [389, 547],
      [561, 719],
      [733, 891],
      [905, 1063],
      [1077, 1235],
    ];

    for (let colIdx = 0; colIdx < columns.length; colIdx += 1) {
      const [tileLeft, tileRight] = columns[colIdx];
      const tile = makeRect(tileLeft, 120, tileRight - tileLeft, 170);
      const cx = (tileLeft + tileRight) * 0.5;
      const cy = 200;
      const expectedSidePw = colIdx === 2 || colIdx === 4 ? 707 : 762;

      // 1. Standard-height card (380px): Col 4 places full 762px cleanly below; inner side cols adapt to 707px; outer cols get full 762px
      const normalSolved = computeHoverPlacementBox(
        tile,
        tile,
        vw,
        vh,
        cx,
        380,
        cy,
      );
      assert.ok(normalSolved !== null);
      assert.equal(normalSolved[2], colIdx === 3 ? 762 : expectedSidePw);
      if (colIdx === 3) {
        assert.equal(normalSolved[4], 2); // 2 = below
      }
      assert.equal(
        rectsOverlap(
          makeRect(
            normalSolved[0],
            normalSolved[1],
            normalSolved[2],
            normalSolved[3],
          ),
          tile,
        ),
        false,
      );

      // 2. Tall multi-effect card (520px): Col 4 shrinks to 535px beside tile; inner side cols get 707px; outer cols get full 762px
      const solved = computeHoverPlacementBox(tile, tile, vw, vh, cx, 520, cy);
      assert.ok(solved !== null);
      const [left, top, pw, ph] = solved;
      const popRect = makeRect(left, top, pw, ph);

      assert.ok(
        pw >= HOVER_COMPACT_SPLIT_WIDTH_PX && pw <= HOVER_TARGET_WIDTH_PX,
        `expected adaptive width in [480, 920] on col ${colIdx + 1}, got ${pw}`,
      );
      if (colIdx === 3) {
        assert.equal(pw, 535);
        assert.equal(left, 733);
      } else {
        assert.equal(pw, expectedSidePw);
      }
      assert.equal(
        rectsOverlap(popRect, tile),
        false,
        `hover popover overlapped hovered tile in column ${colIdx + 1}: pop=[${left}, ${left + pw}] vs tile=[${tileLeft}, ${tileRight}]`,
      );
      const coversCursor =
        cx >= popRect.left &&
        cx <= popRect.right &&
        cy >= popRect.top &&
        cy <= popRect.bottom;
      assert.equal(
        coversCursor,
        false,
        `hover popover covered cursor (${cx}, ${cy}) in column ${colIdx + 1}`,
      );
      assert.ok(left >= 12 && left + pw <= vw - 12);
      assert.ok(top >= 12 && top + ph <= vh - 12);
    }
  });

  it("places popover above or below target on narrower 861px..1080px viewports when side space < 480px", () => {
    // Upper-row center tile on 960x900 -> places cleanly below target
    const topCenterTile = makeRect(410, 130, 140, 160);
    const belowRes = computeHoverPlacementBox(
      topCenterTile,
      topCenterTile,
      960,
      900,
      480,
      360,
      210,
    );
    assert.ok(belowRes !== null);
    assert.equal(belowRes[4], 2); // 2 = below
    const belowRect = makeRect(
      belowRes[0],
      belowRes[1],
      belowRes[2],
      belowRes[3],
    );
    assert.equal(rectsOverlap(belowRect, topCenterTile), false);
    assert.ok(belowRect.left >= 12 && belowRect.right <= 960 - 12);
    assert.ok(belowRect.top >= 12 && belowRect.bottom <= 900 - 12);

    // Lower-row center tile on 1024x768 -> places cleanly above target
    const bottomCenterTile = makeRect(420, 490, 140, 160);
    const aboveRes = computeHoverPlacementBox(
      bottomCenterTile,
      bottomCenterTile,
      1024,
      768,
      490,
      320,
      570,
    );
    assert.ok(aboveRes !== null);
    assert.equal(aboveRes[4], 3); // 3 = above
    const aboveRect = makeRect(
      aboveRes[0],
      aboveRes[1],
      aboveRes[2],
      aboveRes[3],
    );
    assert.equal(rectsOverlap(aboveRect, bottomCenterTile), false);
    assert.ok(aboveRect.left >= 12 && aboveRect.right <= 1024 - 12);
    assert.ok(aboveRect.top >= 12 && aboveRect.bottom <= 768 - 12);

    // Dense multi-effect / Pendulum cards (contentHeight = 504) on 960x900 and 1024x768
    // center-column Row 1 and Row 2 tiles: shrinks pw to fit max(cursorRight, cursorLeft)
    // when neither spaceBelow/spaceAbove nor cursorBelow/cursorAbove fits ph, ensuring zero cursor overlap.
    const centerTallCases: Array<{
      vw: number;
      vh: number;
      tile: RectBounds;
      cx: number;
      cy: number;
      expectedPw: number;
    }> = [
      {
        vw: 1024,
        vh: 768,
        tile: makeRect(424, 186, 176, 185),
        cx: 512,
        cy: 279,
        expectedPw: 482,
      },
      {
        vw: 1024,
        vh: 768,
        tile: makeRect(424, 385, 176, 184),
        cx: 512,
        cy: 477,
        expectedPw: 482,
      },
      {
        vw: 1024,
        vh: 768,
        tile: makeRect(424, 385, 176, 184),
        cx: 516,
        cy: 477,
        expectedPw: 486,
      },
      {
        vw: 960,
        vh: 900,
        tile: makeRect(398, 186, 164, 185),
        cx: 480,
        cy: 279,
        expectedPw: 700,
      },
      {
        vw: 960,
        vh: 900,
        tile: makeRect(398, 385, 164, 184),
        cx: 480,
        cy: 477,
        expectedPw: 450,
      },
      {
        vw: 960,
        vh: 900,
        tile: makeRect(398, 385, 164, 184),
        cx: 485,
        cy: 477,
        expectedPw: 455,
      },
    ];

    for (const { vw, vh, tile, cx, cy, expectedPw } of centerTallCases) {
      const solved = computeHoverPlacementBox(tile, tile, vw, vh, cx, 504, cy);
      assert.ok(solved !== null);
      const [left, top, pw, ph] = solved;
      assert.equal(
        pw,
        expectedPw,
        `unexpected width on ${vw}x${vh} at cursor (${cx}, ${cy})`,
      );
      assert.ok(left >= 12 && left + pw <= vw - 12);
      assert.ok(top >= 12 && top + ph <= vh - 12);
      const coversCursor =
        cx >= left && cx <= left + pw && cy >= top && cy <= top + ph;
      assert.equal(
        coversCursor,
        false,
        `hover popover [${left}, ${top}, ${left + pw}, ${top + ph}] covered cursor (${cx}, ${cy}) on ${vw}x${vh}`,
      );
    }

    // Dense multi-effect expansion (`allowDenseExpand = true`) widens up to 980px when unobstructed side space exists
    const dense1280Tile = makeRect(43, 108, 158, 185);
    const denseSolved = computeHoverPlacementBox(
      dense1280Tile,
      dense1280Tile,
      1280,
      720,
      122,
      640,
      200,
      true,
    );
    assert.ok(denseSolved !== null);
    assert.equal(denseSolved[2], 980);
    assert.equal(denseSolved[4], 0);
    assert.ok(denseSolved[0] + denseSolved[2] <= 1280 - 12);

    // Dense/overflowing center-column placement avoids narrow 534px-611px side crushing:
    assert.equal(HOVER_COMPACT_LAYOUT_WIDTH_PX, 720);
    assert.equal(HOVER_NARROW_RECIPES_WIDTH_PX, 520);
    const col3Tile1440 = makeRect(631, 120, 172, 185);
    const col3BelowSolved = computeHoverPlacementBox(
      col3Tile1440,
      col3Tile1440,
      1440,
      900,
      717,
      540,
      212,
      true,
    );
    assert.ok(col3BelowSolved !== null);
    assert.equal(col3BelowSolved[2], 980);
    assert.equal(col3BelowSolved[4], 2); // below

    for (const { vw, vh, tile, expectedPw } of [
      {
        vw: 1440,
        vh: 900,
        tile: makeRect(631, 280, 172, 185),
        expectedPw: 611,
      },
      {
        vw: 1280,
        vh: 720,
        tile: makeRect(528, 220, 194, 184),
        expectedPw: 532,
      },
      {
        vw: 1024,
        vh: 768,
        tile: makeRect(280, 220, 200, 184),
        expectedPw: 518,
      },
    ]) {
      for (const fracX of [0.15, 0.5, 0.9]) {
        const cx = tile.left + tile.width * fracX;
        const cy = tile.top + tile.height * 0.5;
        const solvedSide = computeHoverPlacementBox(
          tile,
          tile,
          vw,
          vh,
          cx,
          960,
          cy,
          true,
        );
        assert.ok(solvedSide !== null);
        assert.equal(solvedSide[2], expectedPw);
        assert.equal(solvedSide[4], 0); // right of tile
        const popRect = makeRect(
          solvedSide[0],
          solvedSide[1],
          solvedSide[2],
          solvedSide[3],
        );
        assert.equal(
          rectsOverlap(popRect, tile),
          false,
          `dense interior-column popover overlapped tile on ${vw}x${vh}`,
        );
        const coversCursor =
          cx >= popRect.left &&
          cx <= popRect.right &&
          cy >= popRect.top &&
          cy <= popRect.bottom;
        assert.equal(
          coversCursor,
          false,
          `dense interior-column popover covered cursor (${cx}, ${cy}) on ${vw}x${vh}`,
        );
      }
    }
  });
});

describe("fitHoverPreviewStageToViewport monotonic vertical overflow fitting", () => {
  function createMockHoverPreviewDom(
    baseUnscaledHeight: number,
    maxAvailH: number,
  ) {
    const attrs = new Map<string, string>();
    const stageVars = new Map<string, string>();

    const computeScrollHeight = (): number => {
      const fit = attrs.get("data-hover-fit") ?? "normal";
      const tierFactor = fit === "ultra" ? 0.72 : fit === "tight" ? 0.85 : 1.0;
      const rawScale = Number.parseFloat(
        stageVars.get("--hover-fit-scale") ?? "1",
      );
      const scale = Number.isFinite(rawScale) ? rawScale : 1;
      // Fixed-width text reflow + line-height reduction scales height super-linearly (~ scale^1.6)
      return Math.round(baseUnscaledHeight * tierFactor * scale ** 1.6);
    };

    const stage = {
      get scrollHeight(): number {
        return computeScrollHeight();
      },
      get clientHeight(): number {
        return Math.min(maxAvailH, computeScrollHeight());
      },
      style: {
        setProperty(k: string, v: string): void {
          stageVars.set(k, v);
        },
        removeProperty(k: string): void {
          stageVars.delete(k);
        },
        getPropertyValue(k: string): string {
          return stageVars.get(k) ?? "";
        },
      },
    };

    const preview = {
      setAttribute(k: string, v: string): void {
        attrs.set(k, v);
      },
      removeAttribute(k: string): void {
        attrs.delete(k);
      },
      getAttribute(k: string): string | null {
        return attrs.get(k) ?? null;
      },
      querySelector(sel: string): unknown {
        return sel === ".card-hover-preview-stage" ? stage : null;
      },
    };

    return { preview, stage, attrs, stageVars };
  }

  it("keeps normal cards untouched and progressively fits tight, ultra, and extreme outliers with scrollHeight <= clientHeight + 1", () => {
    // 1. Normal card (460px <= 876px): untouched generous proportions
    const normal = createMockHoverPreviewDom(460, 876);
    const resNormal = fitHoverPreviewStageToViewport(
      normal.preview as unknown as HTMLElement,
      876,
    );
    assert.deepEqual(resNormal, { fitTier: "normal", fitScale: 1 });
    assert.equal(normal.preview.getAttribute("data-hover-fit"), null);
    assert.equal(normal.preview.getAttribute("data-hover-scaled"), null);
    assert.equal(normal.stageVars.has("--hover-fit-scale"), false);

    // 2. Mild overflow at 1440x900 (981px > 876px, e.g. Vidolium / Z-ARC): fits cleanly at "tight" without scaling
    const mild = createMockHoverPreviewDom(981, 876);
    const resMild = fitHoverPreviewStageToViewport(
      mild.preview as unknown as HTMLElement,
      876,
    );
    assert.deepEqual(resMild, { fitTier: "tight", fitScale: 1 });
    assert.equal(mild.preview.getAttribute("data-hover-fit"), "tight");
    assert.equal(mild.preview.getAttribute("data-hover-scaled"), null);
    assert.ok(mild.stage.scrollHeight <= mild.stage.clientHeight + 1);

    // 3. Moderate overflow (1140px > 876px): steps to "ultra" without needing custom scale
    const moderate = createMockHoverPreviewDom(1140, 876);
    const resModerate = fitHoverPreviewStageToViewport(
      moderate.preview as unknown as HTMLElement,
      876,
    );
    assert.deepEqual(resModerate, { fitTier: "ultra", fitScale: 1 });
    assert.equal(moderate.preview.getAttribute("data-hover-fit"), "ultra");
    assert.equal(moderate.preview.getAttribute("data-hover-scaled"), null);
    assert.ok(moderate.stage.scrollHeight <= moderate.stage.clientHeight + 1);

    // 4. Extreme narrow-column Pendulum outlier (1743px > 876px, e.g. Lightwurm at 960x900): converges --hover-fit-scale so scrollHeight <= clientHeight + 1
    const extreme = createMockHoverPreviewDom(1743, 876);
    const resExtreme = fitHoverPreviewStageToViewport(
      extreme.preview as unknown as HTMLElement,
      876,
    );
    assert.equal(resExtreme.fitTier, "ultra");
    assert.ok(resExtreme.fitScale >= 0.5 && resExtreme.fitScale < 0.96);
    assert.equal(extreme.preview.getAttribute("data-hover-scaled"), "true");
    assert.ok(
      extreme.stage.scrollHeight <= extreme.stage.clientHeight + 1,
      `expected scrollHeight (${extreme.stage.scrollHeight}) <= clientHeight + 1 (${extreme.stage.clientHeight + 1})`,
    );

    // 5. Resetting back to a short card clears all previous fit attributes and CSS custom properties
    const resetShort = fitHoverPreviewStageToViewport(
      Object.assign(extreme.preview, {
        querySelector: () => ({
          scrollHeight: 340,
          clientHeight: 340,
          style: extreme.stage.style,
        }),
      }) as unknown as HTMLElement,
      876,
    );
    assert.deepEqual(resetShort, { fitTier: "normal", fitScale: 1 });
    assert.equal(extreme.preview.getAttribute("data-hover-fit"), null);
    assert.equal(extreme.preview.getAttribute("data-hover-scaled"), null);
    assert.equal(extreme.stageVars.has("--hover-fit-scale"), false);
  });
});

describe("ensureHoverPreviewResizeObserver target lifecycle", () => {
  it("unobserves detached previous #card-hover-preview element whenever Dioxus replaces the root node", () => {
    const origResizeObserver = globalThis.ResizeObserver;
    const activeTargets = new Set<Element>();
    const observeCalls: Element[] = [];
    const unobserveCalls: Element[] = [];

    class MockResizeObserver {
      observe(target: Element): void {
        observeCalls.push(target);
        activeTargets.add(target);
      }
      unobserve(target: Element): void {
        unobserveCalls.push(target);
        activeTargets.delete(target);
      }
      disconnect(): void {
        activeTargets.clear();
      }
    }

    globalThis.ResizeObserver =
      MockResizeObserver as unknown as typeof ResizeObserver;
    try {
      const preview1 = { id: "card-hover-preview-1" } as unknown as HTMLElement;
      const preview2 = { id: "card-hover-preview-2" } as unknown as HTMLElement;
      const preview3 = { id: "card-hover-preview-3" } as unknown as HTMLElement;

      ensureHoverPreviewResizeObserver(preview1);
      ensureHoverPreviewResizeObserver(preview1);
      assert.equal(observeCalls.length, 1);
      assert.equal(unobserveCalls.length, 0);
      assert.equal(activeTargets.size, 1);
      assert.equal(activeTargets.has(preview1), true);

      ensureHoverPreviewResizeObserver(preview2);
      assert.equal(observeCalls.length, 2);
      assert.deepEqual(unobserveCalls, [preview1]);
      assert.equal(activeTargets.size, 1);
      assert.equal(activeTargets.has(preview2), true);

      ensureHoverPreviewResizeObserver(preview3);
      assert.equal(observeCalls.length, 3);
      assert.deepEqual(unobserveCalls, [preview1, preview2]);
      assert.equal(activeTargets.size, 1);
      assert.equal(activeTargets.has(preview3), true);
    } finally {
      globalThis.ResizeObserver = origResizeObserver;
    }
  });
});

describe("installCardHoverController pointerdown dismissal sync", () => {
  it("invokes onDismiss on pointerdown (e.g., right-click or cancelled drag without click) so re-hovering the same card re-triggers onShow", () => {
    const listeners = new Map<string, Array<(evt: unknown) => void>>();
    const attrs = new Map<string, string>([
      ["data-hover-visible", "false"],
      ["aria-hidden", "true"],
    ]);
    const classSet = new Set<string>(["card-hover-preview"]);

    const mockPreview = {
      classList: {
        contains: (cls: string) => classSet.has(cls),
        add: (cls: string) => {
          classSet.add(cls);
        },
        remove: (cls: string) => {
          classSet.delete(cls);
        },
      },
      getAttribute: (name: string) => attrs.get(name) ?? null,
      setAttribute: (name: string, val: string) => {
        attrs.set(name, val);
      },
    };

    const mockCardTile = {
      closest: (selector: string) =>
        selector === "#card-hover-preview" ? null : mockCardTile,
      getAttribute: (name: string) =>
        name === "data-card-id" ? "59438930" : null,
      contains: (node: unknown) => node === mockCardTile,
    };

    const mockDoc = {
      addEventListener: (type: string, fn: (evt: unknown) => void) => {
        const list = listeners.get(type) ?? [];
        list.push(fn);
        listeners.set(type, list);
      },
      getElementById: (id: string) =>
        id === "card-hover-preview" ? mockPreview : null,
    } as unknown as Document;

    const emit = (type: string, evt: Record<string, unknown>) => {
      for (const fn of listeners.get(type) ?? []) {
        fn(evt);
      }
    };

    const shownCards: number[] = [];
    let dismissCount = 0;
    clearHoverTargetTracking();
    registerHoverCallbacks(
      (cardId) => {
        shownCards.push(cardId);
        mockPreview.classList.add("visible");
        mockPreview.setAttribute("data-hover-visible", "true");
        mockPreview.setAttribute("aria-hidden", "false");
      },
      () => {
        dismissCount += 1;
      },
    );

    installCardHoverController(mockDoc);

    // 1. Initial hover shows preview
    emit("pointerover", {
      pointerType: "mouse",
      clientX: 640,
      clientY: 200,
      target: mockCardTile,
    });
    assert.deepEqual(shownCards, [59438930]);
    assert.equal(dismissCount, 0);
    assert.equal(mockPreview.classList.contains("visible"), true);

    // 2. Right-click / cancelled drag fires pointerdown WITHOUT click ->
    // must hide DOM preview AND call onDismiss so Dioxus signal stays synchronized
    emit("pointerdown", {
      pointerType: "mouse",
      button: 2,
      target: mockCardTile,
    });
    assert.equal(mockPreview.classList.contains("visible"), false);
    assert.equal(mockPreview.getAttribute("data-hover-visible"), "false");
    assert.equal(dismissCount, 1);

    // 3. Re-hovering the exact same card tile immediately re-triggers onShow
    emit("pointerover", {
      pointerType: "mouse",
      clientX: 642,
      clientY: 202,
      target: mockCardTile,
    });
    assert.deepEqual(shownCards, [59438930, 59438930]);
    assert.equal(mockPreview.classList.contains("visible"), true);

    clearHoverTargetTracking();
    registerHoverCallbacks(
      () => {},
      () => {},
    );
  });

  it("keeps #card-hover-preview visible when pointerout (grid gap) and pointerover (adjacent tile) fire in the same Dioxus render batch", () => {
    const listeners = new Map<string, Array<(evt: unknown) => void>>();
    const attrs = new Map<string, string>([
      ["data-hover-visible", "false"],
      ["aria-hidden", "true"],
    ]);
    const classSet = new Set<string>(["card-hover-preview"]);

    const mockPreview = {
      classList: {
        contains: (cls: string) => classSet.has(cls),
        add: (cls: string) => {
          classSet.add(cls);
        },
        remove: (cls: string) => {
          classSet.delete(cls);
        },
      },
      getAttribute: (name: string) => attrs.get(name) ?? null,
      setAttribute: (name: string, val: string) => {
        attrs.set(name, val);
      },
      removeAttribute: (name: string) => {
        attrs.delete(name);
      },
      querySelector: () => null,
    };

    const makeTile = (cardId: string) => {
      const tile = {
        closest: (selector: string) =>
          selector === "#card-hover-preview" ? null : tile,
        getAttribute: (name: string) =>
          name === "data-card-id" ? cardId : null,
        contains: (node: unknown) => node === tile,
      };
      return tile;
    };

    const gridGap = {
      closest: () => null,
      getAttribute: () => null,
      contains: (node: unknown) => node === gridGap,
    };

    const tileA = makeTile("59438930");
    const tileB = makeTile("14558127");
    const tileC = makeTile("24224830");

    const mockDoc = {
      addEventListener: (type: string, fn: (evt: unknown) => void) => {
        const list = listeners.get(type) ?? [];
        list.push(fn);
        listeners.set(type, list);
      },
      getElementById: (id: string) =>
        id === "card-hover-preview" ? mockPreview : null,
    } as unknown as Document;

    const emit = (type: string, evt: Record<string, unknown>) => {
      for (const fn of listeners.get(type) ?? []) {
        fn(evt);
      }
    };

    // Simulate Dioxus batched VirtualDom diff:
    // `flushedCardId === null -> number` mounts `key: "hover-active"` (sets static `visible`, `data-hover-visible`, `aria-hidden`),
    // whereas `Some(cardA) -> None -> Some(cardB)` in the same render batch diffs `hover-active` -> `hover-active`
    // and only updates dynamic `data-hover-card-id` without re-applying static template attributes.
    let flushedCardId: number | null = null;
    let pendingCardId: number | null = null;
    const flushDioxusBatch = () => {
      if (pendingCardId === flushedCardId) {
        return;
      }
      if (pendingCardId === null) {
        classSet.clear();
        classSet.add("card-hover-preview");
        attrs.set("data-hover-visible", "false");
        attrs.set("aria-hidden", "true");
        attrs.delete("data-hover-card-id");
      } else if (flushedCardId === null) {
        classSet.add("visible");
        attrs.set("data-hover-visible", "true");
        attrs.set("aria-hidden", "false");
        attrs.set("data-hover-card-id", String(pendingCardId));
      } else {
        // Same-batch `Some(prev) -> Some(next)`: Dioxus only mutates dynamic attributes!
        attrs.set("data-hover-card-id", String(pendingCardId));
      }
      flushedCardId = pendingCardId;
    };

    clearHoverTargetTracking();
    registerHoverCallbacks(
      (cardId) => {
        pendingCardId = cardId;
      },
      () => {
        pendingCardId = null;
      },
    );

    installCardHoverController(mockDoc);

    // Frame 1: Hover tile A and flush Dioxus
    emit("pointerover", {
      pointerType: "mouse",
      clientX: 120,
      clientY: 220,
      target: tileA,
    });
    flushDioxusBatch();
    assert.equal(mockPreview.classList.contains("visible"), true);
    assert.equal(mockPreview.getAttribute("data-hover-visible"), "true");
    assert.equal(mockPreview.getAttribute("data-hover-card-id"), "59438930");

    // Frame 2: Sweep pointer from tile A across 14px grid gap onto tile B BEFORE Dioxus flushes `None`
    emit("pointerout", {
      pointerType: "mouse",
      clientX: 205,
      clientY: 220,
      target: tileA,
      relatedTarget: gridGap,
    });
    assert.equal(mockPreview.classList.contains("visible"), false);
    assert.equal(mockPreview.getAttribute("data-hover-visible"), "false");

    emit("pointerover", {
      pointerType: "mouse",
      clientX: 220,
      clientY: 220,
      target: tileB,
    });
    flushDioxusBatch();

    assert.equal(mockPreview.classList.contains("visible"), true);
    assert.equal(mockPreview.getAttribute("data-hover-visible"), "true");
    assert.equal(mockPreview.getAttribute("aria-hidden"), "false");
    assert.equal(mockPreview.getAttribute("data-hover-card-id"), "14558127");

    // Frame 3: Sweep again across gap from tile B onto tile C in one render batch
    emit("pointerout", {
      pointerType: "mouse",
      clientX: 395,
      clientY: 220,
      target: tileB,
      relatedTarget: gridGap,
    });
    emit("pointerover", {
      pointerType: "mouse",
      clientX: 410,
      clientY: 220,
      target: tileC,
    });
    flushDioxusBatch();

    assert.equal(mockPreview.classList.contains("visible"), true);
    assert.equal(mockPreview.getAttribute("data-hover-visible"), "true");
    assert.equal(mockPreview.getAttribute("aria-hidden"), "false");
    assert.equal(mockPreview.getAttribute("data-hover-card-id"), "24224830");

    clearHoverTargetTracking();
    registerHoverCallbacks(
      () => {},
      () => {},
    );
  });

  it("propagates initial isDenseHint and viewport height vh on first render before #card-hover-preview is visible", () => {
    const origWin = globalThis.window;
    const origDoc = globalThis.document;
    try {
      const anchorRect = makeRect(43, 108, 158, 185);
      const mockAnchor = {
        classList: { contains: () => false },
        closest: () => null,
        getAttribute: (k: string) => (k === "data-card-id" ? "13331639" : null),
        getBoundingClientRect: () => anchorRect,
        contains: (n: unknown) => n === mockAnchor,
      };
      const hiddenPreview = {
        getAttribute: (k: string) =>
          k === "data-hover-visible" ? "false" : null,
      };
      globalThis.window = {
        innerWidth: 1280,
        innerHeight: 720,
        matchMedia: () => ({ matches: false }),
      } as unknown as Window & typeof globalThis;
      globalThis.document = {
        getElementById: (id: string) =>
          id === "card-hover-preview" ? hiddenPreview : null,
        elementFromPoint: () => mockAnchor,
        querySelectorAll: () => [mockAnchor],
      } as unknown as Document;

      clearHoverTargetTracking();
      const nonDense = computeHoverPlacement(13331639, 122, 200, false);
      assert.ok(nonDense !== null);
      assert.equal(nonDense.length, 7);
      assert.equal(nonDense[2], 762);
      assert.equal(nonDense[6], 720);

      const denseFirstRender = computeHoverPlacement(13331639, 122, 200, true);
      assert.ok(denseFirstRender !== null);
      assert.equal(denseFirstRender.length, 7);
      assert.equal(denseFirstRender[2], 980);
      assert.equal(denseFirstRender[6], 720);
    } finally {
      clearHoverTargetTracking();
      globalThis.window = origWin;
      globalThis.document = origDoc;
    }
  });

  it("allows wide dense-card expansion inside #expanded-section-overlay-modal even when mounted within .right-stage-container", () => {
    const origWin = globalThis.window;
    const origDoc = globalThis.document;
    try {
      const anchorRect = makeRect(43, 108, 158, 185);
      const makeScopedAnchor = (inExpandedModal: boolean) => {
        const anchor = {
          classList: { contains: () => false },
          closest: (selector: string) => {
            if (selector === ".right-stage-container") return {};
            if (selector === "#expanded-section-overlay-modal") {
              return inExpandedModal ? {} : null;
            }
            return null;
          },
          getAttribute: (k: string) => (k === "data-card-id" ? "3611830" : null),
          getBoundingClientRect: () => anchorRect,
          contains: (n: unknown) => n === anchor,
        };
        return anchor;
      };
      const hiddenPreview = {
        getAttribute: (k: string) =>
          k === "data-hover-visible" ? "false" : null,
      };
      globalThis.window = {
        innerWidth: 1280,
        innerHeight: 720,
        matchMedia: () => ({ matches: false }),
      } as unknown as Window & typeof globalThis;

      // 1. Inline tile inside .right-stage-container (not inside expanded modal) stays at standard 762px width
      const inlineAnchor = makeScopedAnchor(false);
      globalThis.document = {
        getElementById: (id: string) =>
          id === "card-hover-preview" ? hiddenPreview : null,
        elementFromPoint: () => inlineAnchor,
        querySelectorAll: () => [inlineAnchor],
      } as unknown as Document;
      clearHoverTargetTracking();
      const inlineDense = computeHoverPlacement(3611830, 122, 200, true);
      assert.ok(inlineDense !== null);
      assert.equal(inlineDense[2], 762);

      // 2. Expanded section modal tile mounted inside .right-stage-container expands to 980px like #view-corpus
      const expandedModalAnchor = makeScopedAnchor(true);
      globalThis.document = {
        getElementById: (id: string) =>
          id === "card-hover-preview" ? hiddenPreview : null,
        elementFromPoint: () => expandedModalAnchor,
        querySelectorAll: () => [expandedModalAnchor],
      } as unknown as Document;
      clearHoverTargetTracking();
      const modalDense = computeHoverPlacement(3611830, 122, 200, true);
      assert.ok(modalDense !== null);
      assert.equal(modalDense[2], 980);
    } finally {
      clearHoverTargetTracking();
      globalThis.window = origWin;
      globalThis.document = origDoc;
    }
  });

  it("handles PageUp/PageDown pagination fallback when focus drops outside #expanded-section-dialog and ignores ArrowLeft/ArrowRight", () => {
    const makeHarness = (opts: {
      modalOpen?: boolean;
      prevDisabled?: boolean;
      nextDisabled?: boolean;
      activeElement?: Record<string, unknown> | null;
      activeInsideDialog?: boolean;
    }) => {
      let prevClicks = 0;
      let nextClicks = 0;
      let dialogFocusCalls = 0;
      let currentActive: unknown = opts.activeElement ?? { tagName: "BODY" };
      let insideDialog = opts.activeInsideDialog ?? false;

      const modal = {
        classList: {
          contains: (cls: string) =>
            cls === "open" && (opts.modalOpen ?? true),
        },
      };
      const dialog = {
        id: "expanded-section-dialog",
        contains: (node: unknown) =>
          node === dialog || (insideDialog && node === currentActive),
        focus: () => {
          dialogFocusCalls += 1;
          currentActive = dialog;
          insideDialog = true;
        },
      };
      const prevBtn = {
        disabled: opts.prevDisabled ?? false,
        hasAttribute: (attr: string) =>
          attr === "disabled" && Boolean(opts.prevDisabled),
        click: () => {
          prevClicks += 1;
        },
      };
      const nextBtn = {
        disabled: opts.nextDisabled ?? false,
        hasAttribute: (attr: string) =>
          attr === "disabled" && Boolean(opts.nextDisabled),
        click: () => {
          nextClicks += 1;
        },
      };

      const mockDoc = {
        get activeElement() {
          return currentActive;
        },
        getElementById: (id: string) => {
          if (id === "expanded-section-overlay-modal") return modal;
          if (id === "expanded-section-dialog") return dialog;
          if (id === "expanded-section-page-prev") return prevBtn;
          if (id === "expanded-section-page-next") return nextBtn;
          return null;
        },
      } as unknown as Document;

      const dispatchKey = (
        key: string,
        mods: Partial<{
          ctrlKey: boolean;
          metaKey: boolean;
          altKey: boolean;
          shiftKey: boolean;
          defaultPrevented: boolean;
        }> = {},
      ) => {
        let prevented = mods.defaultPrevented ?? false;
        const evt = {
          key,
          ctrlKey: mods.ctrlKey ?? false,
          metaKey: mods.metaKey ?? false,
          altKey: mods.altKey ?? false,
          shiftKey: mods.shiftKey ?? false,
          get defaultPrevented() {
            return prevented;
          },
          preventDefault: () => {
            prevented = true;
          },
        } as unknown as KeyboardEvent;
        const handled = handleExpandedSectionPageFallback(evt, mockDoc);
        return { handled, prevented };
      };

      return {
        dispatchKey,
        getStats: () => ({
          prevClicks,
          nextClicks,
          dialogFocusCalls,
          activeIsDialog: currentActive === dialog,
        }),
      };
    };

    // 0. ArrowLeft / ArrowRight MUST NOT paginate anymore
    const arrowsIgnored = makeHarness({
      prevDisabled: false,
      nextDisabled: false,
    });
    assert.deepEqual(arrowsIgnored.dispatchKey("ArrowLeft"), {
      handled: false,
      prevented: false,
    });
    assert.deepEqual(arrowsIgnored.dispatchKey("ArrowRight"), {
      handled: false,
      prevented: false,
    });
    assert.deepEqual(arrowsIgnored.getStats(), {
      prevClicks: 0,
      nextClicks: 0,
      dialogFocusCalls: 0,
      activeIsDialog: false,
    });

    // 1. Focus dropped to BODY on Page 1 -> PageDown clicks Next, prevents default scroll, and restores dialog focus
    const onBody = makeHarness({ prevDisabled: true, nextDisabled: false });
    const nextRes = onBody.dispatchKey("PageDown");
    assert.equal(nextRes.handled, true);
    assert.equal(nextRes.prevented, true);
    assert.deepEqual(onBody.getStats(), {
      prevClicks: 0,
      nextClicks: 1,
      dialogFocusCalls: 1,
      activeIsDialog: true,
    });

    // 2. Focus dropped to BODY on Page 2 -> PageUp clicks Prev, prevents default scroll, and restores dialog focus
    const onPage2Body = makeHarness({
      prevDisabled: false,
      nextDisabled: true,
    });
    const prevRes = onPage2Body.dispatchKey("PageUp");
    assert.equal(prevRes.handled, true);
    assert.equal(prevRes.prevented, true);
    assert.deepEqual(onPage2Body.getStats(), {
      prevClicks: 1,
      nextClicks: 0,
      dialogFocusCalls: 1,
      activeIsDialog: true,
    });

    // 3. Disabled boundary button (PageUp on Page 1) does not click, but still recaptures dialog focus
    const boundaryDisabled = makeHarness({
      prevDisabled: true,
      nextDisabled: false,
    });
    const disabledRes = boundaryDisabled.dispatchKey("PageUp");
    assert.equal(disabledRes.handled, false);
    assert.equal(disabledRes.prevented, false);
    assert.deepEqual(boundaryDisabled.getStats(), {
      prevClicks: 0,
      nextClicks: 0,
      dialogFocusCalls: 1,
      activeIsDialog: true,
    });

    // 4. Focus already inside #expanded-section-dialog defers to Dioxus dialog onkeydown (no double-click)
    const insideDialog = makeHarness({ activeInsideDialog: true });
    const insideRes = insideDialog.dispatchKey("PageDown");
    assert.equal(insideRes.handled, false);
    assert.equal(insideRes.prevented, false);
    assert.equal(insideDialog.getStats().nextClicks, 0);

    // 5. Editable active elements (INPUT/TEXTAREA/SELECT/contentEditable) are ignored
    for (const activeElement of [
      { tagName: "INPUT" },
      { tagName: "TEXTAREA" },
      { tagName: "SELECT" },
      { tagName: "DIV", isContentEditable: true },
    ]) {
      const editable = makeHarness({ activeElement });
      const res = editable.dispatchKey("PageDown");
      assert.equal(res.handled, false);
      assert.equal(res.prevented, false);
      assert.equal(editable.getStats().nextClicks, 0);
      assert.equal(editable.getStats().dialogFocusCalls, 0);
    }

    // 6. Modifier keys (Ctrl/Meta/Alt/Shift) and closed modal are ignored
    const modified = makeHarness({});
    assert.equal(
      modified.dispatchKey("PageDown", { metaKey: true }).handled,
      false,
    );
    assert.equal(
      modified.dispatchKey("PageUp", { ctrlKey: true }).handled,
      false,
    );
    assert.equal(
      modified.dispatchKey("PageUp", { altKey: true }).handled,
      false,
    );
    assert.equal(
      modified.dispatchKey("PageDown", { shiftKey: true }).handled,
      false,
    );
    assert.equal(modified.getStats().nextClicks, 0);
    assert.equal(modified.getStats().prevClicks, 0);

    const closedModal = makeHarness({ modalOpen: false });
    assert.equal(closedModal.dispatchKey("PageDown").handled, false);
    assert.equal(closedModal.getStats().nextClicks, 0);

    // 7. Home/End when focus dropped to BODY refocuses dialog without breaking editable inputs
    const homeBody = makeHarness({ prevDisabled: false, nextDisabled: false });
    assert.equal(homeBody.dispatchKey("Home").handled, false);
    assert.equal(homeBody.getStats().dialogFocusCalls, 1);
    assert.equal(homeBody.getStats().activeIsDialog, true);

    const endEditable = makeHarness({ activeElement: { tagName: "INPUT" } });
    assert.equal(endEditable.dispatchKey("End").handled, false);
    assert.equal(endEditable.getStats().dialogFocusCalls, 0);
  });

  it("packs keyboard shortcut DOM flags, reads live grid focus state, and enforces static-home/workspace guards", () => {
    // 1. Static-home boot shortcuts: /, Cmd/Ctrl+K, ?, editable suppression, and browser modifier guards
    assert.equal(resolveStaticHomeShortcut({ key: "/" }, null), "open-browse");
    assert.equal(
      resolveStaticHomeShortcut({ key: "k", metaKey: true }, { tagName: "INPUT" }),
      "open-browse",
    );
    assert.equal(
      resolveStaticHomeShortcut({ key: "K", ctrlKey: true }, { tagName: "TEXTAREA" }),
      "open-browse",
    );
    assert.equal(
      resolveStaticHomeShortcut({ key: "?", shiftKey: true }, null),
      "open-shortcuts",
    );
    for (const active of [
      { tagName: "INPUT" },
      { tagName: "TEXTAREA" },
      { tagName: "SELECT" },
      { tagName: "DIV", isContentEditable: true },
    ]) {
      assert.equal(resolveStaticHomeShortcut({ key: "/" }, active), null);
      assert.equal(resolveStaticHomeShortcut({ key: "?" }, active), null);
    }
    for (const blocked of [
      { key: "f", metaKey: true },
      { key: "r", ctrlKey: true },
      { key: "k", ctrlKey: true, shiftKey: true },
      { key: "k", altKey: true },
      { key: "/", altKey: true },
      { key: "?", ctrlKey: true },
      { key: "/", defaultPrevented: true },
    ]) {
      assert.equal(resolveStaticHomeShortcut(blocked, null), null);
    }

    // 2. Modifier bitmask packing
    assert.equal(packShortcutModifierBits({}), 0);
    assert.equal(
      packShortcutModifierBits({
        ctrlKey: true,
        metaKey: true,
        altKey: true,
        shiftKey: true,
      }),
      0b1111,
    );

    // 3. readShortcutDomFlags & readModalGridFocusState
    const tile0 = {
      id: "",
      tagName: "A",
      closest: (sel: string) =>
        sel.includes("mdm-card-tile") || sel.includes("#card-list")
          ? tile0
          : null,
      getAttribute: () => null,
      contains: (n: unknown) => n === tile0,
    };
    const tile1 = {
      id: "",
      tagName: "A",
      closest: (sel: string) =>
        sel.includes("mdm-card-tile") || sel.includes("#card-list")
          ? tile1
          : null,
      getAttribute: () => null,
      contains: (n: unknown) => n === tile1,
    };
    const grid = {
      getAttribute: (name: string) => (name === "data-grid-cols" ? "5" : null),
      querySelectorAll: () => [tile0, tile1],
    };
    const openExpanded = {
      classList: { contains: (c: string) => c === "open" },
    };
    const visibleHover = {
      classList: { contains: (c: string) => c === "visible" },
    };
    let currentActive: unknown = tile1;
    const mockDoc = {
      get activeElement() {
        return currentActive;
      },
      getElementById: (id: string) => {
        if (id === "card-list") return grid;
        if (id === "expanded-section-overlay-modal") return openExpanded;
        if (id === "card-hover-preview") return visibleHover;
        return null;
      },
    } as unknown as Document;

    const flagsTile = readShortcutDomFlags(mockDoc);
    assert.equal(Boolean(flagsTile & (1 << 0)), false); // not editable
    assert.equal(Boolean(flagsTile & (1 << 2)), true); // card tile
    assert.equal(Boolean(flagsTile & (1 << 3)), true); // expanded modal open
    assert.equal(Boolean(flagsTile & (1 << 4)), true); // hover preview visible

    const gridState = readModalGridFocusState("card-list", mockDoc);
    assert.deepEqual(gridState, new Uint32Array([1, 2, 5]));

    currentActive = { id: "explorer-search-input", tagName: "INPUT" };
    const flagsSearch = readShortcutDomFlags(mockDoc);
    assert.equal(Boolean(flagsSearch & (1 << 0)), true); // editable
    assert.equal(Boolean(flagsSearch & (1 << 1)), true); // modal search input
    assert.equal(Boolean(flagsSearch & (1 << 2)), false); // not card tile

    // Hidden editable input inside closed #search-overlay-modal or .workspace-pane-hidden
    // MUST NOT block workspace shortcuts (`1`–`4`, `t`, `m`, `x`, `?`, `/`)
    currentActive = {
      id: "explorer-search-input",
      tagName: "INPUT",
      closest: (sel: string) =>
        sel.includes("#search-overlay-modal:not(.open)") ? {} : null,
      getAttribute: () => null,
    };
    const flagsHiddenBrowseInput = readShortcutDomFlags(mockDoc);
    assert.equal(Boolean(flagsHiddenBrowseInput & (1 << 0)), false);
    assert.equal(Boolean(flagsHiddenBrowseInput & (1 << 1)), false);

    currentActive = {
      id: "custom-card-desc",
      tagName: "TEXTAREA",
      closest: (sel: string) =>
        sel.includes(".workspace-pane-hidden") ? {} : null,
      getAttribute: () => null,
    };
    const flagsHiddenStudioInput = readShortcutDomFlags(mockDoc);
    assert.equal(Boolean(flagsHiddenStudioInput & (1 << 0)), false);

    // Interactive controls (<button>, <summary>, <a>, [role="button"], [role="tab"]) set bit 5
    // so global Space -> BoardTogglePlayPause never hijacks native/ARIA button or disclosure activation.
    for (const interactiveEl of [
      { tagName: "BUTTON", getAttribute: () => null, closest: () => null },
      { tagName: "SUMMARY", getAttribute: () => null, closest: () => null },
      { tagName: "A", getAttribute: () => null, closest: () => null },
      {
        tagName: "SPAN",
        getAttribute: (k: string) => (k === "role" ? "button" : null),
        closest: () => null,
      },
      {
        tagName: "DIV",
        getAttribute: (k: string) => (k === "role" ? "tab" : null),
        closest: () => null,
      },
    ]) {
      currentActive = interactiveEl;
      assert.equal(
        Boolean(readShortcutDomFlags(mockDoc) & (1 << 5)),
        true,
        `expected DOM_FLAG_ACTIVE_INTERACTIVE_CONTROL for ${interactiveEl.tagName}`,
      );
    }

    // Plain non-interactive containers and hidden buttons must NOT set bit 5.
    currentActive = {
      tagName: "DIV",
      getAttribute: () => null,
      closest: () => null,
    };
    assert.equal(Boolean(readShortcutDomFlags(mockDoc) & (1 << 5)), false);
    currentActive = {
      tagName: "BUTTON",
      getAttribute: () => null,
      closest: (sel: string) =>
        sel.includes(".workspace-pane-hidden") ? {} : null,
    };
    assert.equal(Boolean(readShortcutDomFlags(mockDoc) & (1 << 5)), false);

    // 4. Workspace DOM action helpers (mentions span vs button, board scrubber, branch tabs, expand btn)
    let mentionsClicks = 0;
    let firstFrameClicks = 0;
    let lastFrameClicks = 0;
    let branch1Clicks = 0;
    let expandClicks = 0;
    const mentionsSpan = { tagName: "SPAN", click: () => (mentionsClicks += 1) };
    const mentionsBtn = {
      tagName: "BUTTON",
      disabled: false,
      hasAttribute: () => false,
      click: () => (mentionsClicks += 1),
    };
    let useMentionsBtn = false;
    const wsDoc = {
      activeElement: null,
      getElementById: (id: string) =>
        id === "dossier-mentions-pill"
          ? useMentionsBtn
            ? mentionsBtn
            : mentionsSpan
          : null,
      querySelector: (sel: string) => {
        if (sel === ".workspace-pane:not(.workspace-pane-hidden)") {
          return {
            querySelector: () => ({
              click: () => {
                expandClicks += 1;
              },
            }),
          };
        }
        return null;
      },
      querySelectorAll: (sel: string) => {
        if (sel.includes("data-branch-entry")) {
          return [
            { click: () => {} },
            { click: () => (branch1Clicks += 1) },
          ];
        }
        if (sel.includes("visual-steps-list")) {
          return [
            { click: () => (firstFrameClicks += 1) },
            { click: () => (lastFrameClicks += 1) },
          ];
        }
        return [];
      },
    } as unknown as Document;

    assert.equal(clickElementById("dossier-mentions-pill", wsDoc), false);
    assert.equal(mentionsClicks, 0);
    useMentionsBtn = true;
    assert.equal(clickElementById("dossier-mentions-pill", wsDoc), true);
    assert.equal(mentionsClicks, 1);

    assert.equal(clickBoardScrubberEndpoint(false, wsDoc), true);
    assert.equal(clickBoardScrubberEndpoint(true, wsDoc), true);
    assert.equal(firstFrameClicks, 1);
    assert.equal(lastFrameClicks, 1);

    assert.equal(clickModalBranchTab(1, wsDoc), true);
    assert.equal(clickModalBranchTab(5, wsDoc), false);
    assert.equal(clickModalBranchTab(-1, wsDoc), false);
    assert.equal(branch1Clicks, 1);

    // When laid-out branch entries are present (2+ entries), Shift+1..9 jumps directly to them
    // without hiding any sibling branches, and out-of-range indices never leak into #effect-accordion.
    let effectTab0Clicks = 0;
    let effectTab2Clicks = 0;
    let branchEntriesForDoc: Array<Record<string, unknown>> = [
      { click: () => {} },
      { click: () => {} },
    ];
    let effectTabsForDoc: Array<Record<string, unknown>> = [
      { click: () => (effectTab0Clicks += 1) },
      { click: () => {} },
      { click: () => (effectTab2Clicks += 1) },
    ];
    const branchAccordionDoc = {
      querySelectorAll: (sel: string) => {
        if (sel.includes("data-branch-entry")) {
          return branchEntriesForDoc;
        }
        if (sel.includes("effect-accordion")) {
          return effectTabsForDoc;
        }
        return [];
      },
    } as unknown as Document;

    // Out-of-range branch index does NOT fall through to effect tab 2
    assert.equal(clickModalBranchTab(2, branchAccordionDoc), false);
    assert.equal(effectTab2Clicks, 0);

    // When no laid-out modal branches are mounted (0 or 1 branch entries), Shift+1..9 switches #effect-accordion headers
    branchEntriesForDoc = [];
    assert.equal(clickModalBranchTab(2, branchAccordionDoc), true);
    assert.equal(clickModalBranchTab(0, branchAccordionDoc), true);
    assert.equal(clickModalBranchTab(3, branchAccordionDoc), false);
    assert.equal(effectTab2Clicks, 1);
    assert.equal(effectTab0Clicks, 1);

    // Single-effect (<=1 tab) and hidden/disabled tabs are safe no-ops
    effectTabsForDoc = [{ click: () => (effectTab0Clicks += 1) }];
    assert.equal(clickModalBranchTab(0, branchAccordionDoc), false);
    assert.equal(effectTab0Clicks, 1);

    effectTabsForDoc = [
      { disabled: true, click: () => (effectTab0Clicks += 1) },
      {
        tagName: "BUTTON",
        getAttribute: () => null,
        closest: (sel: string) =>
          sel.includes(".workspace-pane-hidden") ? {} : null,
        click: () => (effectTab2Clicks += 1),
      },
    ];
    assert.equal(clickModalBranchTab(0, branchAccordionDoc), false);
    assert.equal(clickModalBranchTab(1, branchAccordionDoc), false);
    assert.equal(effectTab0Clicks, 1);
    assert.equal(effectTab2Clicks, 1);

    assert.equal(clickActiveExpandSectionBtn(wsDoc), true);
    assert.equal(expandClicks, 1);

    // Focusing inside a specific `.requirement-set-box` (e.g., on its inline Expand button)
    // dispatches `X` strictly to that section's Full View trigger (`button[data-expand-section]`),
    // never to an inline expand button (`button[data-inline-expand-section]`).
    let scopedFullViewClicks = 0;
    let scopedInlineExpandClicks = 0;
    const sectionBox = {
      querySelector: (sel: string) => {
        if (sel.includes("data-expand-section") && !sel.includes("inline")) {
          return {
            click: () => {
              scopedFullViewClicks += 1;
            },
          };
        }
        return {
          click: () => {
            scopedInlineExpandClicks += 1;
          },
        };
      },
    };
    const focusedInlineBtn = {
      tagName: "BUTTON",
      getAttribute: () => null,
      closest: (sel: string) =>
        sel.includes(".requirement-set-box") ? sectionBox : null,
    };
    const scopedWsDoc = {
      activeElement: focusedInlineBtn,
      querySelector: () => null,
    } as unknown as Document;
    assert.equal(clickActiveExpandSectionBtn(scopedWsDoc), true);
    assert.equal(scopedFullViewClicks, 1);
    assert.equal(scopedInlineExpandClicks, 0);
  });

  it("hands off focus across microtask/rAF on binary Expand and Collapse toggle so X stays scoped to the active section", async () => {
    interface MockControl {
      tagName: string;
      isConnected: boolean;
      disabled: boolean;
      attrs: Record<string, string>;
      focusCalls: Array<FocusOptions | undefined>;
      clicks: number;
      getAttribute: (name: string) => string | null;
      hasAttribute: (name: string) => boolean;
      closest: (sel: string) => unknown;
      focus: (opts?: FocusOptions) => void;
      click: () => void;
    }

    const createMultiSectionHarness = () => {
      const body = { tagName: "BODY", isConnected: true };
      const docEl = { tagName: "HTML", isConnected: true };
      let activeEl: unknown = body;
      const mounted = new Map<string, MockControl>();
      const sectionBoxes = new Map<
        number,
        { querySelector: (sel: string) => MockControl | null }
      >();
      let nextRafId = 1;
      const rafCallbacks = new Map<number, FrameRequestCallback>();

      const makeBtn = (
        sectionIdx: number,
        attrName: string,
      ): MockControl => {
        const key = `button[${attrName}="${sectionIdx}"]`;
        const btn: MockControl = {
          tagName: "BUTTON",
          isConnected: true,
          disabled: false,
          attrs: { [attrName]: String(sectionIdx) },
          focusCalls: [],
          clicks: 0,
          getAttribute: (name: string) => btn.attrs[name] ?? null,
          hasAttribute: (name: string) => name in btn.attrs,
          closest: (sel: string) =>
            sel.includes(".requirement-set-box")
              ? (sectionBoxes.get(sectionIdx) ?? null)
              : null,
          focus: (opts?: FocusOptions) => {
            btn.focusCalls.push(opts);
            activeEl = btn;
          },
          click: () => {
            btn.clicks += 1;
          },
        };
        mounted.set(key, btn);
        return btn;
      };

      const unmountBtn = (sectionIdx: number, attrName: string): void => {
        const key = `button[${attrName}="${sectionIdx}"]`;
        const prev = mounted.get(key);
        if (prev) {
          prev.isConnected = false;
          mounted.delete(key);
          if (activeEl === prev) {
            activeEl = body;
          }
        }
      };

      for (const idx of [0, 2, 3]) {
        sectionBoxes.set(idx, {
          querySelector: (sel: string) => {
            if (sel.includes("data-expand-archetype")) {
              const arch = mounted.get(`button[data-expand-archetype="${idx}"]`);
              if (arch) return arch;
            }
            if (sel.includes("data-expand-section")) {
              const sec = mounted.get(`button[data-expand-section="${idx}"]`);
              if (sec) return sec;
            }
            return null;
          },
        });
      }

      const visiblePane = {
        querySelector: (sel: string) => {
          if (sel.includes("data-expand-archetype")) {
            const arch0 = mounted.get('button[data-expand-archetype="0"]');
            if (arch0) return arch0;
          }
          if (sel.includes("data-expand-section")) {
            const sec0 = mounted.get('button[data-expand-section="0"]');
            if (sec0) return sec0;
          }
          return null;
        },
      };

      const mockDoc = {
        body,
        documentElement: docEl,
        get activeElement() {
          return activeEl;
        },
        set activeElement(v: unknown) {
          activeEl = v;
        },
        querySelector: (sel: string) => {
          if (sel.includes(".workspace-pane")) return visiblePane;
          return mounted.get(sel) ?? null;
        },
      } as unknown as Document;

      const mockWin = {
        requestAnimationFrame: (cb: FrameRequestCallback) => {
          const id = nextRafId++;
          rafCallbacks.set(id, cb);
          return id;
        },
        cancelAnimationFrame: (id: number) => {
          rafCallbacks.delete(id);
        },
      };

      const flushMicrotasks = async () => {
        await Promise.resolve();
        await Promise.resolve();
        await Promise.resolve();
      };

      const flushRafs = () => {
        const pending = [...rafCallbacks.values()];
        rafCallbacks.clear();
        for (const cb of pending) cb(0);
      };

      return {
        body,
        mockDoc,
        mockWin,
        makeBtn,
        unmountBtn,
        flushMicrotasks,
        flushRafs,
      };
    };

    // 1. Binary Expand on Archetype Section 3 unmounts Expand and mounts Collapse:
    //    focus transfers with preventScroll: true to Section 3's Collapse button and X opens Section 3.
    const h1 = createMultiSectionHarness();
    const arch0FullView = h1.makeBtn(0, "data-expand-archetype");
    const arch3FullView = h1.makeBtn(3, "data-expand-archetype");
    const arch3Expand = h1.makeBtn(3, "data-inline-expand-archetype");
    arch3Expand.focus();
    focusInlineSectionControl(
      "data-inline-collapse-archetype",
      3,
      "data-expand-archetype",
      h1.mockDoc,
      h1.mockWin,
    );
    // Simulate Dioxus DOM commit: Expand unmounts (dropping activeElement to BODY), Collapse mounts
    h1.unmountBtn(3, "data-inline-expand-archetype");
    const arch3Collapse = h1.makeBtn(3, "data-inline-collapse-archetype");
    assert.equal(h1.mockDoc.activeElement, h1.body);
    await h1.flushMicrotasks();
    h1.flushRafs();
    assert.equal(h1.mockDoc.activeElement, arch3Collapse);
    assert.deepEqual(arch3Collapse.focusCalls, [{ preventScroll: true }]);
    assert.equal(clickActiveExpandSectionBtn(h1.mockDoc), true);
    assert.equal(arch3FullView.clicks, 1);
    assert.equal(arch0FullView.clicks, 0);

    // 2. Collapse on Related Cards Section 2 unmounts Collapse and re-mounts Expand:
    //    focus transfers to Section 2's Expand button and X opens Section 2.
    const h2 = createMultiSectionHarness();
    const sec0FullView = h2.makeBtn(0, "data-expand-section");
    const sec2FullView = h2.makeBtn(2, "data-expand-section");
    const sec2Collapse = h2.makeBtn(2, "data-inline-collapse-section");
    sec2Collapse.focus();
    focusInlineSectionControl(
      "data-inline-expand-section",
      2,
      "data-expand-section",
      h2.mockDoc,
      h2.mockWin,
    );
    h2.unmountBtn(2, "data-inline-collapse-section");
    const sec2Expand = h2.makeBtn(2, "data-inline-expand-section");
    await h2.flushMicrotasks();
    h2.flushRafs();
    assert.equal(h2.mockDoc.activeElement, sec2Expand);
    assert.deepEqual(sec2Expand.focusCalls, [{ preventScroll: true }]);
    assert.equal(clickActiveExpandSectionBtn(h2.mockDoc), true);
    assert.equal(sec2FullView.clicks, 1);
    assert.equal(sec0FullView.clicks, 0);

    // 3. Collapse on Section 2 when Expand does not mount (e.g., filtered down <= base per_page):
    //    falls back in rAF to Section 2's Full View trigger and keeps X scoped to Section 2.
    const h3 = createMultiSectionHarness();
    const sec0FullView3 = h3.makeBtn(0, "data-expand-section");
    const sec2FullView3 = h3.makeBtn(2, "data-expand-section");
    const sec2Collapse3 = h3.makeBtn(2, "data-inline-collapse-section");
    sec2Collapse3.focus();
    focusInlineSectionControl(
      "data-inline-expand-section",
      2,
      "data-expand-section",
      h3.mockDoc,
      h3.mockWin,
    );
    h3.unmountBtn(2, "data-inline-collapse-section");
    await h3.flushMicrotasks();
    h3.flushRafs();
    assert.equal(h3.mockDoc.activeElement, sec2FullView3);
    assert.deepEqual(sec2FullView3.focusCalls, [{ preventScroll: true }]);
    assert.equal(clickActiveExpandSectionBtn(h3.mockDoc), true);
    assert.equal(sec2FullView3.clicks, 1);
    assert.equal(sec0FullView3.clicks, 0);

    // 4. Does not steal focus if the user moved focus to another control before rAF runs
    const h4 = createMultiSectionHarness();
    const sec2FullView4 = h4.makeBtn(2, "data-expand-section");
    const sec2Collapse4 = h4.makeBtn(2, "data-inline-collapse-section");
    const searchInput = { tagName: "INPUT", isConnected: true };
    sec2Collapse4.focus();
    focusInlineSectionControl(
      "data-inline-expand-section",
      2,
      "data-expand-section",
      h4.mockDoc,
      h4.mockWin,
    );
    h4.unmountBtn(2, "data-inline-collapse-section");
    (h4.mockDoc as unknown as { activeElement: unknown }).activeElement =
      searchInput;
    await h4.flushMicrotasks();
    h4.flushRafs();
    assert.equal(h4.mockDoc.activeElement, searchInput);
    assert.equal(sec2FullView4.focusCalls.length, 0);
  });
});

describe("lore box DOM observer invariants", () => {
  it("observes data-base-font-px, data-max-font-px, class, and foreignObject height without watching style/data-fitted-sig", () => {
    for (const required of [
      "data-artwork-url",
      "data-card-id",
      "data-base-font-px",
      "data-max-font-px",
      "class",
      "height",
    ] as const) {
      assert.equal(
        LORE_OBSERVER_ATTRIBUTE_FILTER.includes(required),
        true,
        `attributeFilter must include ${required}`,
      );
    }
    // Reentrancy guard: fitSingleLoreBoxDom mutates style and dataset caches, which must not re-trigger observer
    const filterSet = new Set<string>(LORE_OBSERVER_ATTRIBUTE_FILTER);
    assert.equal(filterSet.has("style"), false);
    assert.equal(filterSet.has("data-fitted-sig"), false);
    assert.equal(filterSet.has("data-unclamped-px"), false);
    assert.equal(filterSet.has("data-applied-px"), false);
  });

  it("couples dual Pendulum and Monster lore boxes within <= 1.5px across asymmetric and balanced cards", () => {
    // Performapal Camelump: dense Pendulum (16.75px) above short Monster (22.50px)
    const [camPend, camMon] = coupleDualLoreBoxFontSizes(16.75, 22.5);
    assert.equal(camPend, 16.75);
    assert.equal(camMon, 16.75 + MAX_PENDULUM_LORE_FONT_DELTA_PX);
    assert.ok(Math.abs(camPend - camMon) <= MAX_PENDULUM_LORE_FONT_DELTA_PX);

    // Chaos Emperor, the Dragon of Armageddon: short Pendulum (19.25px) above dense Monster (15.25px)
    const [chaosPend, chaosMon] = coupleDualLoreBoxFontSizes(19.25, 15.25);
    assert.equal(chaosPend, 15.25 + MAX_PENDULUM_LORE_FONT_DELTA_PX);
    assert.equal(chaosMon, 15.25);
    assert.ok(
      Math.abs(chaosPend - chaosMon) <= MAX_PENDULUM_LORE_FONT_DELTA_PX,
    );

    // Endymion, the Mighty Master of Magic: matched boxes (16.75px / 16.75px) remain untouched
    const [endyPend, endyMon] = coupleDualLoreBoxFontSizes(16.75, 16.75);
    assert.equal(endyPend, 16.75);
    assert.equal(endyMon, 16.75);
  });

  it("invalidates fit signature across Studio frame/height and font-class transitions on the same card_id", () => {
    const spellSig = computeLoreFitSignature(
      "99999999",
      "ygo-lore-box",
      412,
      18.0,
      218,
    );
    const effectMonsterSig = computeLoreFitSignature(
      "99999999",
      "ygo-lore-box",
      412,
      18.0,
      158,
    );
    const normalMonsterSig = computeLoreFitSignature(
      "99999999",
      "ygo-lore-box ygo-normal-flavor-lore",
      412,
      18.0,
      158,
    );

    assert.notEqual(spellSig, effectMonsterSig);
    assert.notEqual(effectMonsterSig, normalMonsterSig);
    assert.notEqual(spellSig, normalMonsterSig);
  });

  it("classifies lore-box and foreignObject attribute mutations accurately without matching unrelated UI nodes", () => {
    // Direct .ygo-lore-box base/max font-size or flavor-class updates
    assert.equal(
      isLoreBoxAttributeMutationTarget("data-base-font-px", "DIV", true, true),
      true,
    );
    assert.equal(
      isLoreBoxAttributeMutationTarget("data-max-font-px", "DIV", true, true),
      true,
    );
    assert.equal(
      isLoreBoxAttributeMutationTarget("class", "DIV", true, true),
      true,
    );
    // Parent <foreignObject height="158"> resize in /studio (SVG mixed-case and HTML uppercase)
    assert.equal(
      isLoreBoxAttributeMutationTarget("height", "foreignObject", false, false),
      true,
    );
    assert.equal(
      isLoreBoxAttributeMutationTarget("height", "FOREIGNOBJECT", false, false),
      true,
    );
    // Child PSCT token class toggle inside .ygo-lore-box
    assert.equal(
      isLoreBoxAttributeMutationTarget("class", "SPAN", false, true),
      true,
    );
    // Unrelated UI hover/tab class changes outside .ygo-lore-box must be ignored
    assert.equal(
      isLoreBoxAttributeMutationTarget("class", "A", false, false),
      false,
    );
    assert.equal(
      isLoreBoxAttributeMutationTarget("data-artwork-url", "DIV", true, true),
      false,
    );
  });
});

describe("duel board unified Step Panel card-pill hover preview delegation", () => {
  it("keeps .visual-steps-list .psct-entity-card[data-card-id] active in HOVER_TARGET_SELECTOR (without stale .duel-board-wrapper selector) and anchors placement cleanly", () => {
    assert.ok(
      HOVER_TARGET_SELECTOR.includes(
        ".visual-steps-list .psct-entity-card[data-card-id]",
      ),
      "HOVER_TARGET_SELECTOR must match .psct-entity-card[data-card-id] inside .visual-steps-list",
    );
    assert.ok(
      !HOVER_TARGET_SELECTOR.includes(".duel-board-wrapper"),
      "HOVER_TARGET_SELECTOR must not retain stale .duel-board-wrapper selector once HUD is removed",
    );

    const listeners = new Map<string, Array<(evt: unknown) => void>>();
    const attrs = new Map<string, string>([
      ["data-hover-visible", "false"],
      ["aria-hidden", "true"],
    ]);
    const classSet = new Set<string>(["card-hover-preview"]);

    const mockPreview = {
      classList: {
        add: (c: string) => classSet.add(c),
        remove: (c: string) => classSet.delete(c),
        contains: (c: string) => classSet.has(c),
      },
      getAttribute: (k: string) => attrs.get(k) ?? null,
      setAttribute: (k: string, v: string) => attrs.set(k, v),
      removeAttribute: (k: string) => attrs.delete(k),
      style: {
        setProperty: () => {},
        removeProperty: () => {},
      },
      querySelector: () => null,
      getBoundingClientRect: () => makeRect(0, 0, 0, 0),
    };

    const listRect = makeRect(1040, 320, 120, 22);

    const makeCardPill = (
      cardId: string,
      containerSel: string,
      rect: RectBounds,
    ) => {
      const el = {
        isConnected: true,
        classList: {
          contains: (c: string) => c === "psct-entity-card",
        },
        getAttribute: (k: string) => (k === "data-card-id" ? cardId : null),
        closest: (sel: string) => {
          if (sel === "#card-hover-preview") return null;
          if (sel === "#svg-card-container") return null;
          if (sel === "#expanded-section-overlay-modal") return null;
          if (sel === ".right-stage-container") return {};
          if (sel.includes(containerSel)) return el;
          return null;
        },
        contains: (other: unknown) => other === el,
        getBoundingClientRect: () => rect,
        getClientRects: () => [rect],
      };
      return el;
    };

    const listPill = makeCardPill(
      "68468459",
      ".visual-steps-list .psct-entity-card[data-card-id]",
      listRect,
    );

    const mockDoc = {
      addEventListener: (type: string, cb: (evt: unknown) => void) => {
        const list = listeners.get(type) ?? [];
        list.push(cb);
        listeners.set(type, list);
      },
      getElementById: (id: string) =>
        id === "card-hover-preview" ? mockPreview : null,
      elementFromPoint: (x: number, y: number) => {
        if (
          x >= listRect.left &&
          x <= listRect.right &&
          y >= listRect.top &&
          y <= listRect.bottom
        ) {
          return listPill;
        }
        return null;
      },
      querySelectorAll: (sel: string) =>
        sel === HOVER_TARGET_SELECTOR ? [listPill] : [],
    } as unknown as Document;

    const prevDocument = (globalThis as { document?: Document }).document;
    const prevWindow = (globalThis as { window?: Window }).window;
    (globalThis as { document?: Document }).document = mockDoc;
    (globalThis as { window?: unknown }).window = {
      innerWidth: 1440,
      innerHeight: 900,
      matchMedia: () => ({ matches: false }),
    };

    try {
      clearHoverTargetTracking();
      const showCalls: Array<[number, number, number]> = [];
      let dismissCalls = 0;
      registerHoverCallbacks(
        (cardId, x, y) => showCalls.push([cardId, x, y]),
        () => {
          dismissCalls += 1;
        },
      );
      installCardHoverController(mockDoc);

      const emit = (type: string, evt: unknown) => {
        for (const cb of listeners.get(type) ?? []) cb(evt);
      };

      // Hover the Fallen of Albaz pill inside the unified #visual-steps-list
      emit("pointerover", {
        pointerType: "mouse",
        clientX: 1090,
        clientY: 330,
        target: listPill,
      });
      assert.deepEqual(showCalls, [[68468459, 1090, 330]]);

      const placement = computeHoverPlacement(68468459, 1090, 330, false);
      assert.ok(
        placement !== null,
        "computeHoverPlacement must resolve unified .visual-steps-list pill",
      );
      const top = placement[1];
      const height = placement[3];
      assert.ok(
        top >= 0 && top + height <= 900,
        `Hover preview must stay inside viewport bounds; got top=${top}, height=${height}`,
      );

      // Moving pointer off the step-list pill dismisses cleanly
      emit("pointerout", {
        pointerType: "mouse",
        target: listPill,
        relatedTarget: null,
      });
      assert.equal(dismissCalls, 1);
    } finally {
      clearHoverTargetTracking();
      (globalThis as { document?: Document }).document = prevDocument;
      (globalThis as { window?: Window }).window = prevWindow;
    }
  });
});

describe("PSCT card-effect & SVG lore box CSS hover/active cascade invariants", () => {
  interface ParsedCssRule {
    selector: string;
    body: string;
    index: number;
  }

  function parseFlatRules(cssText: string): ParsedCssRule[] {
    const stripped = cssText.replace(/\/\*[\s\S]*?\*\//g, "");
    const rules: ParsedCssRule[] = [];
    const stack: Array<{ prelude: string; isAtRule: boolean }> = [];
    let cursor = 0;
    let i = 0;
    while (i < stripped.length) {
      const ch = stripped[i];
      if (ch === "{") {
        const prelude = stripped.slice(cursor, i).trim();
        const isAtRule = prelude.startsWith("@");
        stack.push({ prelude, isAtRule });
        cursor = i + 1;
      } else if (ch === "}") {
        const top = stack.pop();
        const content = stripped.slice(cursor, i).trim();
        if (top && !top.isAtRule && content.length > 0) {
          for (const rawSel of top.prelude.split(",")) {
            const selector = rawSel
              .replace(/\s+/g, " ")
              .replace(/\(\s+/g, "(")
              .replace(/\s+\)/g, ")")
              .trim();
            if (selector.length > 0) {
              rules.push({ selector, body: content, index: rules.length });
            }
          }
        }
        cursor = i + 1;
      }
      i += 1;
    }
    return rules;
  }

  function declarationValue(body: string, prop: string): string | null {
    for (const part of body.split(";")) {
      const colonIdx = part.indexOf(":");
      if (colonIdx === -1) continue;
      if (part.slice(0, colonIdx).trim().toLowerCase() === prop) {
        return part.slice(colonIdx + 1).trim();
      }
    }
    return null;
  }

  it("preserves SVG lore hover tint, block-only active amber highlight without double-stacking, and inspector active bullet hover contrast", () => {
    const cssPath = fileURLToPath(new URL("../styles.css", import.meta.url));
    const rules = parseFlatRules(fs.readFileSync(cssPath, "utf8"));

    // 1. Base .ygo-lore-box block/bullet resets must NOT lock background with !important
    for (const baseSel of [
      ".ygo-lore-box .psct-block",
      ".ygo-lore-box .psct-material",
      ".ygo-lore-box .psct-summon-cond",
      ".ygo-lore-box .psct-bullet-item",
    ]) {
      const matching = rules.filter((r) => r.selector === baseSel);
      assert.ok(matching.length > 0, `expected base rule for ${baseSel}`);
      for (const rule of matching) {
        const bg = declarationValue(rule.body, "background");
        assert.ok(
          !bg?.includes("!important"),
          `${baseSel} must not set !important on background (got: ${bg})`,
        );
      }
    }

    // 2. Step-bearing active block/bullet containers in .ygo-lore-box stay transparent
    //    so inner active clause spans are not double-stacked with amber or inspector blue.
    for (const activeContainerSel of [
      ".ygo-lore-box .psct-block.clause-step-active",
      ".ygo-lore-box .psct-bullet-item.clause-step-active",
    ]) {
      const rule = rules.find((r) => r.selector === activeContainerSel);
      assert.ok(rule, `expected transparent container rule for ${activeContainerSel}`);
      assert.equal(declarationValue(rule.body, "background"), "transparent");
    }

    // 3. .ygo-lore-box hover rules visibly tint only inactive selectable targets without stacking
    //    on active blocks/bullets or parent blocks whose inner bullet is hovered.
    const hoverBlock = rules.find(
      (r) =>
        r.selector ===
        ".ygo-lore-box .psct-block.psct-block-selectable:not(.clause-step-active):not(:has(.psct-bullet-selectable:hover)):hover",
    );
    const hoverBullet = rules.find(
      (r) =>
        r.selector ===
        ".ygo-lore-box .psct-bullet-item.psct-bullet-selectable:not(.clause-step-active):hover",
    );
    assert.ok(
      hoverBlock,
      "expected guarded .ygo-lore-box block hover rule excluding active blocks and hovered child bullets",
    );
    assert.ok(
      hoverBullet,
      "expected guarded .ygo-lore-box bullet hover rule excluding active bullets",
    );
    assert.equal(
      declarationValue(hoverBlock.body, "background"),
      "rgba(245, 158, 11, 0.14)",
    );
    assert.equal(
      declarationValue(hoverBullet.body, "background"),
      "rgba(245, 158, 11, 0.14)",
    );
    assert.equal(
      rules.some(
        (r) =>
          r.selector === ".ygo-lore-box .psct-block.psct-block-selectable:hover" ||
          r.selector ===
            ".ygo-lore-box .psct-bullet-item.psct-bullet-selectable:hover",
      ),
      false,
      "unguarded .ygo-lore-box hover rules double-stack amber highlights on active effects and modal bullets",
    );

    // 4. Active clauses inside .ygo-lore-box clear inspector cyan box-shadows and preserve warm
    //    parchment underlines at (0,3,0) specificity; pinned conjunctions keep dark ink contrast.
    const loreActiveClause = rules.find(
      (r) => r.selector === ".ygo-lore-box .clause-step-active",
    );
    assert.ok(loreActiveClause, "expected .ygo-lore-box .clause-step-active rule");
    assert.equal(declarationValue(loreActiveClause.body, "box-shadow"), "none");

    const loreActiveCond = rules.find(
      (r) => r.selector === ".ygo-lore-box .psct-condition.clause-step-active",
    );
    const loreActiveCost = rules.find(
      (r) => r.selector === ".ygo-lore-box .psct-cost.clause-step-active",
    );
    assert.ok(
      loreActiveCond,
      "expected (0,3,0) .ygo-lore-box .psct-condition.clause-step-active override",
    );
    assert.ok(
      loreActiveCost,
      "expected (0,3,0) .ygo-lore-box .psct-cost.clause-step-active override",
    );
    assert.equal(
      declarationValue(loreActiveCond.body, "box-shadow"),
      "inset 0 -1.2px 0 rgba(180, 83, 9, 0.65)",
    );
    assert.equal(
      declarationValue(loreActiveCost.body, "box-shadow"),
      "inset 0 -1.2px 0 rgba(190, 18, 60, 0.65)",
    );

    const loreActiveConj = rules.find(
      (r) => r.selector === ".ygo-lore-box .psct-conjunction.conj-active",
    );
    assert.ok(
      loreActiveConj,
      "expected .ygo-lore-box .psct-conjunction.conj-active rule",
    );
    assert.equal(
      declarationValue(loreActiveConj.body, "color"),
      "#1e1b4b",
      ".ygo-lore-box .psct-conjunction.conj-active must declare dark ink contrast to override dark-mode #f8fafc",
    );

    // 5. Block-only active selections in .ygo-lore-box apply full amber AFTER hover
    for (const blockOnlySel of [
      '.ygo-lore-box .psct-block.clause-step-active[data-step-count="0"]',
      ".ygo-lore-box .psct-block.psct-inherent-summon.clause-step-active",
      ".ygo-lore-box .psct-block.psct-summon-cond.clause-step-active",
      ".ygo-lore-box .psct-block.psct-restriction.clause-step-active",
    ]) {
      const rule = rules.find((r) => r.selector === blockOnlySel);
      assert.ok(rule, `expected block-only active highlight rule for ${blockOnlySel}`);
      assert.equal(
        declarationValue(rule.body, "background"),
        "rgba(245, 158, 11, 0.3)",
      );
      assert.equal(declarationValue(rule.body, "border-radius"), "2px");
      assert.ok(
        rule.index > hoverBlock.index,
        `${blockOnlySel} must appear after .ygo-lore-box hover rule so active blocks keep full amber on hover`,
      );
    }

    // 6. Dark-mode inspector hover and focus-visible rules must be scoped strictly to
    //    .psct-inspector-body so cyan tints never bleed into .ygo-lore-box, and must exclude
    //    .clause-step-active (plus hovered inner bullets on selectable blocks).
    const inspectorBlockRoleHover = rules.find(
      (r) =>
        r.selector ===
        '.psct-inspector-body .psct-block[role="button"]:not(.clause-step-active):hover',
    );
    const inspectorBlockHover = rules.find(
      (r) =>
        r.selector ===
        ".psct-inspector-body .psct-block-selectable:not(.clause-step-active):not(:has(.psct-bullet-selectable:hover)):hover",
    );
    const inspectorBlockEffectNumFocus = rules.find(
      (r) =>
        r.selector ===
        ".psct-inspector-body .psct-block-selectable:has(> .psct-effect-num:focus-visible)",
    );
    const inspectorBlockBadgeFocus = rules.find(
      (r) =>
        r.selector ===
        ".psct-inspector-body .psct-block-selectable:has(> .psct-badge:focus-visible)",
    );
    const inspectorBulletRoleHover = rules.find(
      (r) =>
        r.selector ===
        '.psct-inspector-body .psct-bullet-item[role="button"]:not(.clause-step-active):hover',
    );
    const inspectorBulletHover = rules.find(
      (r) =>
        r.selector ===
        ".psct-inspector-body .psct-bullet-selectable:not(.clause-step-active):hover",
    );
    const inspectorBulletFocus = rules.find(
      (r) =>
        r.selector ===
        ".psct-inspector-body .psct-bullet-selectable:not(.clause-step-active):has(> .psct-bullet-marker:focus-visible)",
    );
    assert.ok(
      inspectorBlockRoleHover,
      'inspector .psct-block[role="button"] hover rule must be scoped to .psct-inspector-body and exclude .clause-step-active',
    );
    assert.ok(
      inspectorBlockHover,
      "inspector .psct-block-selectable hover rule must be scoped to .psct-inspector-body, exclude .clause-step-active, and skip hovered child bullets",
    );
    assert.ok(
      inspectorBlockEffectNumFocus && inspectorBlockBadgeFocus,
      "inspector .psct-block-selectable focus-visible border rules must be scoped to .psct-inspector-body",
    );
    assert.ok(
      inspectorBulletRoleHover,
      'inspector .psct-bullet-item[role="button"] hover rule must be scoped to .psct-inspector-body and exclude .clause-step-active',
    );
    assert.ok(
      inspectorBulletHover,
      "inspector .psct-bullet-selectable hover rule must be scoped to .psct-inspector-body and exclude .clause-step-active",
    );
    assert.ok(
      inspectorBulletFocus,
      "inspector .psct-bullet-selectable focus-visible rule must be scoped to .psct-inspector-body",
    );

    // No unscoped dark-mode hover/focus rules on selectable blocks or bullets may exist,
    // otherwise they bleed cyan-blue into .ygo-lore-box parchment cards.
    const leakedUnscopedRules = rules.filter((r) => {
      if (
        r.selector.startsWith(".psct-inspector-body ") ||
        r.selector.startsWith(".ygo-lore-box ")
      ) {
        return false;
      }
      return (
        /(?:\.psct-block(?:\[role="button"\]|-selectable)|\.psct-bullet-(?:item\[role="button"\]|selectable))/.test(
          r.selector,
        ) &&
        (r.selector.includes(":hover") || r.selector.includes(":focus-visible")) &&
        (declarationValue(r.body, "background") !== null ||
          declarationValue(r.body, "border-color") !== null)
      );
    });
    assert.deepEqual(
      leakedUnscopedRules.map((r) => r.selector),
      [],
      "unscoped dark-mode hover/focus-visible background or border rules on PSCT blocks/bullets bleed into .ygo-lore-box",
    );

    // 7. .ygo-lore-box inactive block/bullet focus-visible uses warm parchment amber highlight
    //    (never cyan), and all .ygo-lore-box interactive controls override dark-mode sky-blue
    //    focus outlines with high-contrast indigo ink and tight offset inside the foreignObject.
    const loreBlockFocus = rules.find(
      (r) =>
        r.selector ===
        ".ygo-lore-box .psct-block.psct-block-selectable:not(.clause-step-active):has(> .psct-effect-num:focus-visible)",
    );
    const loreBulletFocus = rules.find(
      (r) =>
        r.selector ===
        ".ygo-lore-box .psct-bullet-item.psct-bullet-selectable:not(.clause-step-active):has(> .psct-bullet-marker:focus-visible)",
    );
    assert.ok(
      loreBlockFocus,
      "expected warm-parchment focus-visible rule for inactive effect blocks in .ygo-lore-box",
    );
    assert.equal(
      declarationValue(loreBlockFocus.body, "background"),
      "rgba(245, 158, 11, 0.16)",
    );
    assert.equal(declarationValue(loreBlockFocus.body, "border-radius"), "2px");
    assert.ok(
      loreBulletFocus,
      "expected warm-parchment focus-visible rule for inactive bullets in .ygo-lore-box",
    );
    assert.equal(
      declarationValue(loreBulletFocus.body, "background"),
      "rgba(245, 158, 11, 0.16)",
    );
    assert.equal(declarationValue(loreBulletFocus.body, "border-radius"), "2px");

    for (const loreFocusSel of [
      '.ygo-lore-box .psct-block[role="button"]:focus-visible',
      '.ygo-lore-box .psct-badge[role="button"]:focus-visible',
      ".ygo-lore-box .psct-effect-num:focus-visible",
      '.ygo-lore-box .psct-bullet-marker[role="button"]:focus-visible',
      ".ygo-lore-box .psct-conjunction:focus-visible",
      '.ygo-lore-box .psct-entity[role="button"]:focus-visible',
    ]) {
      const rule = rules.find((r) => r.selector === loreFocusSel);
      assert.ok(
        rule,
        `expected high-contrast .ygo-lore-box :focus-visible override for ${loreFocusSel}`,
      );
      assert.equal(
        declarationValue(rule.body, "outline"),
        "1.5px solid #4338ca",
      );
      assert.equal(declarationValue(rule.body, "outline-offset"), "0.5px");
    }

    // 8. Timing Words Guide hover rule must be guarded to inactive rows so hovering an active
    //    or pinned row (.timing-guide-item.conj-row-active) never dims its highlight.
    const timingGuideHover = rules.find(
      (r) => r.selector === ".timing-guide-item:not(.conj-row-active):hover",
    );
    assert.ok(
      timingGuideHover,
      "expected guarded .timing-guide-item:not(.conj-row-active):hover rule",
    );
    assert.equal(
      declarationValue(timingGuideHover.body, "background"),
      "rgba(56, 189, 248, 0.12)",
    );
    assert.equal(
      declarationValue(timingGuideHover.body, "border-color"),
      "rgba(56, 189, 248, 0.42)",
    );
    assert.equal(
      rules.some((r) => r.selector === ".timing-guide-item:hover"),
      false,
      "unguarded .timing-guide-item:hover overrides and dims active .conj-row-active rows",
    );
    const timingGuideActive = rules.find(
      (r) => r.selector === ".timing-guide-item.conj-row-active",
    );
    assert.ok(
      timingGuideActive,
      "expected qualified .timing-guide-item.conj-row-active rule",
    );
    assert.equal(
      declarationValue(timingGuideActive.body, "background"),
      "rgba(56, 189, 248, 0.22)",
    );
    assert.equal(
      declarationValue(timingGuideActive.body, "border-color"),
      "rgba(56, 189, 248, 0.55)",
    );
    assert.ok(
      timingGuideActive.index > timingGuideHover.index,
      ".timing-guide-item.conj-row-active must appear after the hover rule",
    );
  });
});

describe("Series-10 static card frame & orb preload and Service Worker cache invariants", () => {
  it("lists every existing /s10/ frame, orb, star, bracket, and property icon asset without broken paths and caches /s10/ in sw.js", () => {
    const publicDir = fileURLToPath(new URL("../public", import.meta.url));
    const swText = fs.readFileSync(
      fileURLToPath(
        new URL("../src/sw/service-worker.template.js", import.meta.url),
      ),
      "utf8",
    );

    assert.ok(S10_PRELOAD_ASSETS.length >= 37);
    const seen = new Set<string>();
    for (const assetPath of S10_PRELOAD_ASSETS) {
      assert.equal(
        assetPath.startsWith("/s10/"),
        true,
        `expected /s10/ prefix on ${assetPath}`,
      );
      assert.equal(
        seen.has(assetPath),
        false,
        `duplicate asset in S10_PRELOAD_ASSETS: ${assetPath}`,
      );
      seen.add(assetPath);
      const diskPath = `${publicDir}${assetPath}`;
      assert.equal(
        fs.existsSync(diskPath),
        true,
        `missing Series-10 asset on disk: ${diskPath}`,
      );
    }

    assert.equal(
      swText.includes("ygo-s10-assets-v1") &&
        swText.includes('parsedUrl.pathname.startsWith("/s10/")'),
      true,
      "sw.js must cache same-origin /s10/ static card assets",
    );
  });
});
