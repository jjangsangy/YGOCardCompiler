import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  computeHoverPlacementBox,
  computeLoreFitSignature,
  computeWorkspaceFallbackLayout,
  coupleDualLoreBoxFontSizes,
  isLoreBoxAttributeMutationTarget,
  LORE_OBSERVER_ATTRIBUTE_FILTER,
  MAX_PENDULUM_LORE_FONT_DELTA_PX,
  type RectBounds,
  resolveHoverHorizontalBounds,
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

  it("places right-stage inspector chips within viewport bounds without overlapping #svg-card-container", () => {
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
        vw - rightEdgeChip.right >= resRightChip[2] + 24 ? 0 : 1;
      assert.equal(resRightChip[4], expectedRightEdgePlacement);
      const flipRect = makeRect(
        resRightChip[0],
        resRightChip[1],
        resRightChip[2],
        resRightChip[3],
      );
      assert.equal(rectsOverlap(flipRect, svgContainerRect), false);
      assert.ok(flipRect.left >= 12 && flipRect.right <= vw - 12);
      assert.ok(flipRect.top >= 12 && flipRect.bottom <= vh - 12);
    }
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
