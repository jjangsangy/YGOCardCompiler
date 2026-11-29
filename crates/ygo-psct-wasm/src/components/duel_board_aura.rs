use crate::components::duel_board::{
    board_zone_spec, compute_floating_badge_width, resolve_collision_free_badge_pos, BadgeRect,
    BoardZoneSpec, CenterStageOverlay, CARD_SLOT_H, CARD_SLOT_W, CHAIN_LINK_NODE_CX,
    CHAIN_LINK_NODE_CY, PLAYER_5SLOT_X, PLAYMAT_CENTER_X, PLAYMAT_CENTER_Y, PLAYMAT_HEIGHT,
    PLAYMAT_WIDTH,
};
use dioxus::prelude::*;
use ygo_psct_core::visualizer::DuelZone;

// Re-export pure domain types & semantic extractors from `ygo-psct-core` so callers stay clean.
pub use ygo_psct_core::board_aura::{
    extract_board_aura_state, extract_modal_branch_group, protection_bit, AuraFloodgateKind,
    AuraLockSpec, AuraProtectionKind, AuraRedirectDest, AuraRedirectSpec, AuraRuleModifierKind,
    AuraShieldSpec, BoardAuraState, BoardSide, ModalBranchGroup, ModalBranchMode,
    ModalBranchOption, SelfOriginKind,
};

/// Visual accent state projected onto a playmat zone box when continuous auras are active.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AuraZoneMood {
    #[default]
    None,
    Protected,
    Locked,
    SelfLocked,
    Origin,
    Redirect,
}

/// Structured summary card rendered in `#visual-steps-list` on 0-step cards (and as ambient pills).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuraSummaryItem {
    pub badge_label: &'static str,
    pub badge_class: &'static str,
    pub title: &'static str,
    pub detail: &'static str,
    pub zone_tag: String,
}

/// Laid-out SVG geometry for a single protection shield dome.
#[derive(Debug, Clone, PartialEq)]
pub struct AuraShieldOverlay {
    pub key: String,
    pub kind: AuraProtectionKind,
    pub side: BoardSide,
    pub zone: DuelZone,
    pub accent_color: &'static str,
    pub badge_x: i32,
    pub badge_y: i32,
    pub badge_w: i32,
    pub badge_text: &'static str,
    pub show_badge: bool,
}

/// Laid-out SVG geometry for a floodgate barrier, physical zone lock, or self-lock.
#[derive(Debug, Clone, PartialEq)]
pub struct AuraLockOverlay {
    pub key: String,
    pub kind: AuraFloodgateKind,
    pub side: BoardSide,
    pub zone: DuelZone,
    pub is_self_lock: bool,
    pub locked_slots: Vec<i32>,
    pub accent_color: &'static str,
    pub badge_x: i32,
    pub badge_y: i32,
    pub badge_w: i32,
    pub badge_text: &'static str,
    pub show_badge: bool,
}

/// Laid-out SVG geometry for a GY-to-Banished or GY-to-Deck detour stream.
#[derive(Debug, Clone, PartialEq)]
pub struct AuraRedirectOverlay {
    pub key: String,
    pub dest: AuraRedirectDest,
    pub intercept_x: i32,
    pub intercept_y: i32,
    pub d_approach: String,
    pub d_detour: String,
    pub accent_color: &'static str,
    pub badge_x: i32,
    pub badge_y: i32,
    pub badge_w: i32,
    pub badge_text: &'static str,
    pub show_badge: bool,
}

/// Laid-out SVG geometry for a chain or rule modifier (Unrespondable, Extra NS, Fast-Track Trap).
#[derive(Debug, Clone, PartialEq)]
pub struct AuraRuleModifierOverlay {
    pub key: String,
    pub kind: AuraRuleModifierKind,
    pub cx: i32,
    pub cy: i32,
    pub rect: BadgeRect,
    pub badge_x: i32,
    pub badge_y: i32,
    pub badge_w: i32,
    pub badge_text: &'static str,
    pub subtitle: &'static str,
    pub accent_color: &'static str,
}

/// Laid-out SVG geometry for a Self-Activation Origin beacon.
#[derive(Debug, Clone, PartialEq)]
pub struct SelfOriginBeaconOverlay {
    pub key: String,
    pub zone: DuelZone,
    pub cx: i32,
    pub cy: i32,
    pub accent_color: &'static str,
    pub badge_x: i32,
    pub badge_y: i32,
    pub badge_w: i32,
    pub badge_text: &'static str,
    pub show_badge: bool,
}

/// Complete laid-out SVG geometry for all Ticket 4 ambient / passive overlays.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BoardAuraGeometry {
    pub shields: Vec<AuraShieldOverlay>,
    pub locks: Vec<AuraLockOverlay>,
    pub redirects: Vec<AuraRedirectOverlay>,
    pub rule_modifiers: Vec<AuraRuleModifierOverlay>,
    pub origin_beacons: Vec<SelfOriginBeaconOverlay>,
    pub zone_moods: [AuraZoneMood; 16],
}

impl BoardAuraGeometry {
    #[inline]
    pub fn has_any(&self) -> bool {
        !self.shields.is_empty()
            || !self.locks.is_empty()
            || !self.redirects.is_empty()
            || !self.rule_modifiers.is_empty()
            || !self.origin_beacons.is_empty()
    }
}

#[inline]
const fn protection_short_badge(kind: AuraProtectionKind) -> &'static str {
    match kind {
        AuraProtectionKind::Unaffected => "UNAFFECTED",
        AuraProtectionKind::TargetImmune => "UNTARGETABLE",
        AuraProtectionKind::DestructionImmune => "INDESTRUCTIBLE",
        AuraProtectionKind::BattleIndestructible => "BATTLE SHIELD",
        AuraProtectionKind::DestructionReplacement => "DESTROY REPLACE",
        AuraProtectionKind::DamagePrevention => "DMG SHIELD",
    }
}

#[inline]
const fn protection_accent_color(kind: AuraProtectionKind) -> &'static str {
    match kind {
        AuraProtectionKind::Unaffected => "#C084FC",
        AuraProtectionKind::TargetImmune => "#38BDF8",
        AuraProtectionKind::DestructionImmune => "#10B981",
        AuraProtectionKind::BattleIndestructible => "#60A5FA",
        AuraProtectionKind::DestructionReplacement => "#FBBF24",
        AuraProtectionKind::DamagePrevention => "#2DD4BF",
    }
}

#[inline]
const fn combined_protection_badge(primary: AuraProtectionKind, mask: u8) -> &'static str {
    let has_target = (mask & protection_bit(AuraProtectionKind::TargetImmune)) != 0;
    let has_destroy = (mask & protection_bit(AuraProtectionKind::DestructionImmune)) != 0;
    let has_battle = (mask & protection_bit(AuraProtectionKind::BattleIndestructible)) != 0;
    let has_unaffected = (mask & protection_bit(AuraProtectionKind::Unaffected)) != 0;
    let has_replace = (mask & protection_bit(AuraProtectionKind::DestructionReplacement)) != 0;

    if has_unaffected {
        "UNAFFECTED"
    } else if has_target && has_destroy && has_battle {
        "FULL AEGIS"
    } else if has_target && has_destroy {
        "NO TARGET • DESTROY"
    } else if has_target && has_battle {
        "NO TARGET • BATTLE"
    } else if has_destroy && has_battle {
        "NO BATTLE • EFFECT"
    } else if has_replace {
        "DESTROY REPLACE"
    } else {
        protection_short_badge(primary)
    }
}

#[inline]
pub const fn shield_badge_label(sh: &AuraShieldSpec) -> &'static str {
    combined_protection_badge(sh.primary_kind, sh.flags_mask)
}

#[inline]
const fn floodgate_short_badge(kind: AuraFloodgateKind) -> &'static str {
    match kind {
        AuraFloodgateKind::ZoneLock => "ZONE LOCKED",
        AuraFloodgateKind::SummonLock => "NO SUMMON",
        AuraFloodgateKind::ActivationLock => "NO ACTIVATE",
        AuraFloodgateKind::BanishLock => "NO BANISH",
        AuraFloodgateKind::AttackLock => "NO ATTACK",
        AuraFloodgateKind::GenericFloodgate => "FLOODGATE",
    }
}

#[inline]
pub const fn lock_badge_label(lk: &AuraLockSpec) -> &'static str {
    if lk.is_self_lock {
        "SELF LOCK"
    } else if matches!(lk.kind, AuraFloodgateKind::ZoneLock) {
        match lk.locked_slot_count {
            3 => "LOCK ×3",
            2 => "LOCK ×2",
            _ => "ZONE LOCKED",
        }
    } else {
        floodgate_short_badge(lk.kind)
    }
}

#[inline]
const fn redirect_badge_label(dest: AuraRedirectDest) -> &'static str {
    match dest {
        AuraRedirectDest::Banished => "GY → BANISH",
        AuraRedirectDest::Deck => "GY → DECK",
    }
}

#[inline]
const fn redirect_accent_color(dest: AuraRedirectDest) -> &'static str {
    match dest {
        AuraRedirectDest::Banished => "#C084FC",
        AuraRedirectDest::Deck => "#38BDF8",
    }
}

#[inline]
const fn origin_badge_label(origin: SelfOriginKind) -> &'static str {
    match origin {
        SelfOriginKind::Hand => "ORIGIN: HAND",
        SelfOriginKind::Gy => "ORIGIN: GY",
        SelfOriginKind::Banished => "ORIGIN: BANISH",
        SelfOriginKind::Deck => "ORIGIN: DECK",
        SelfOriginKind::ExtraDeck => "ORIGIN: EXTRA",
        SelfOriginKind::Field => "ORIGIN: FIELD",
    }
}

#[inline]
const fn origin_accent_color(origin: SelfOriginKind) -> &'static str {
    match origin {
        SelfOriginKind::Hand => "#38BDF8",
        SelfOriginKind::Gy => "#A78BFA",
        SelfOriginKind::Banished => "#E879F9",
        SelfOriginKind::Deck => "#818CF8",
        SelfOriginKind::ExtraDeck => "#C084FC",
        SelfOriginKind::Field => "#FBBF24",
    }
}

fn format_zone_tag_for_sides(sides: &[BoardSide], zone: DuelZone) -> String {
    let z = match zone {
        DuelZone::MonsterZone | DuelZone::XyzMaterial => "Monster Zone",
        DuelZone::SpellTrapZone => "Spell & Trap Zone",
        DuelZone::Field => "Field Zone",
        DuelZone::Hand => "Hand",
        DuelZone::Deck => "Deck",
        DuelZone::ExtraDeck => "Extra Deck",
        DuelZone::GY => "GY",
        DuelZone::Banished => "Banished",
    };
    if sides.len() == 2 {
        format!("Both {z}s")
    } else if sides.first() == Some(&BoardSide::Opponent) {
        format!("Opp {z}")
    } else {
        format!("Your {z}")
    }
}

/// Counts summary items for `state` without allocating summary `String`s.
pub fn count_aura_summary_items(state: &BoardAuraState) -> usize {
    let mut count = 0usize;
    for dest in [AuraRedirectDest::Banished, AuraRedirectDest::Deck] {
        if state.redirects.iter().any(|r| r.dest == dest) {
            count += 1;
        }
    }
    for (idx, lock) in state.locks.iter().enumerate() {
        let already_counted = state.locks[..idx].iter().any(|prev| {
            prev.kind == lock.kind
                && prev.zone == lock.zone
                && prev.is_self_lock == lock.is_self_lock
        });
        if !already_counted {
            count += 1;
        }
    }
    for (idx, shield) in state.shields.iter().enumerate() {
        let already_counted = state.shields[..idx]
            .iter()
            .any(|prev| prev.flags_mask == shield.flags_mask && prev.zone == shield.zone);
        if !already_counted {
            count += 1;
        }
    }
    count += state.rule_modifiers.len();
    count += state.origin_beacons.len();
    count
}

/// Builds presentation-layer summary items for `#visual-steps-list` and `#board-aura-status-bar`.
pub fn build_aura_summary_items(state: &BoardAuraState) -> Vec<AuraSummaryItem> {
    let mut items = Vec::with_capacity(
        state.redirects.len()
            + state.locks.len()
            + state.shields.len()
            + state.rule_modifiers.len()
            + state.origin_beacons.len(),
    );

    // 1. Redirects (group by dest)
    for dest in [AuraRedirectDest::Banished, AuraRedirectDest::Deck] {
        let mut sides_buf = [BoardSide::Player; 2];
        let mut sides_len = 0usize;
        for r in &state.redirects {
            if r.dest == dest && sides_len < 2 {
                sides_buf[sides_len] = r.side;
                sides_len += 1;
            }
        }
        let sides = &sides_buf[..sides_len];
        if !sides.is_empty() {
            let label = redirect_badge_label(dest);
            let zone_tag = if sides.len() == 2 {
                format!("Both {label}")
            } else if sides[0] == BoardSide::Opponent {
                format!("Opp {label}")
            } else {
                format!("Your {label}")
            };
            let (title, detail) = match dest {
                AuraRedirectDest::Banished => (
                    "GY Replacement Redirect",
                    "Cards sent to the GY are intercepted and banished instead.",
                ),
                AuraRedirectDest::Deck => (
                    "GY-to-Deck Redirect",
                    "Cards leaving the field are shunted into the Deck instead of the GY.",
                ),
            };
            items.push(AuraSummaryItem {
                badge_label: "Redirect",
                badge_class: "step-badge-aura-redirect",
                title,
                detail,
                zone_tag,
            });
        }
    }

    // 2. Floodgates & Zone Locks (group by (kind, zone, is_self_lock))
    for (idx, lock) in state.locks.iter().enumerate() {
        let already_emitted = state.locks[..idx].iter().any(|prev| {
            prev.kind == lock.kind
                && prev.zone == lock.zone
                && prev.is_self_lock == lock.is_self_lock
        });
        if already_emitted {
            continue;
        }
        let mut sides_buf = [BoardSide::Player; 2];
        let mut sides_len = 0usize;
        for l in &state.locks {
            if l.kind == lock.kind
                && l.zone == lock.zone
                && l.is_self_lock == lock.is_self_lock
                && sides_len < 2
            {
                sides_buf[sides_len] = l.side;
                sides_len += 1;
            }
        }
        let mut zone_tag = format_zone_tag_for_sides(&sides_buf[..sides_len], lock.zone);
        if lock.kind == AuraFloodgateKind::ZoneLock && lock.locked_slot_count > 0 {
            zone_tag.push_str(" (×");
            zone_tag.push(char::from(b'0' + lock.locked_slot_count.min(5)));
            zone_tag.push(')');
        }
        let (badge_label, badge_class, title, detail) = if lock.is_self_lock {
            (
                "Self-Lock",
                "step-badge-aura-selflock",
                "Self-Imposed Restriction",
                "Restricts your own summons, activations, or attacks while active.",
            )
        } else {
            match lock.kind {
                AuraFloodgateKind::ZoneLock => (
                    "Zone Lock",
                    "step-badge-aura-lock",
                    "Unusable Card Zones",
                    "Selected board slots are sealed and cannot be used.",
                ),
                AuraFloodgateKind::SummonLock => (
                    "Floodgate",
                    "step-badge-aura-lock",
                    "Summon Restriction Barrier",
                    "Restricts Special or Normal Summons across the affected zones.",
                ),
                AuraFloodgateKind::ActivationLock => (
                    "Floodgate",
                    "step-badge-aura-lock",
                    "Activation / Effect Lock",
                    "Blocks or negates card activations and effects across the locked zones.",
                ),
                AuraFloodgateKind::BanishLock => (
                    "Floodgate",
                    "step-badge-aura-lock",
                    "Banish / GY Lockdown",
                    "Prevents banishing or moving cards out of the affected zone.",
                ),
                AuraFloodgateKind::AttackLock => (
                    "Floodgate",
                    "step-badge-aura-lock",
                    "Attack Restriction Barrier",
                    "Prevents monsters in the affected zone from declaring attacks.",
                ),
                AuraFloodgateKind::GenericFloodgate => (
                    "Floodgate",
                    "step-badge-aura-lock",
                    "Continuous Floodgate Lock",
                    "Enforces an active board-wide restriction while face-up.",
                ),
            }
        };
        items.push(AuraSummaryItem {
            badge_label,
            badge_class,
            title,
            detail,
            zone_tag,
        });
    }

    // 3. Protections (group by (flags_mask, zone))
    for (idx, shield) in state.shields.iter().enumerate() {
        let already_emitted = state.shields[..idx]
            .iter()
            .any(|prev| prev.flags_mask == shield.flags_mask && prev.zone == shield.zone);
        if already_emitted {
            continue;
        }
        let mut sides_buf = [BoardSide::Player; 2];
        let mut sides_len = 0usize;
        for s in &state.shields {
            if s.flags_mask == shield.flags_mask && s.zone == shield.zone && sides_len < 2 {
                sides_buf[sides_len] = s.side;
                sides_len += 1;
            }
        }
        let zone_tag = format_zone_tag_for_sides(&sides_buf[..sides_len], shield.zone);
        let (title, detail) = match shield.primary_kind {
            AuraProtectionKind::Unaffected => (
                "Unaffected Immunity Aura",
                "Protected cards are unaffected by other card effects.",
            ),
            AuraProtectionKind::DestructionReplacement => (
                "Destruction Replacement Shield",
                "Intercepts destruction by applying an alternative replacement action.",
            ),
            AuraProtectionKind::TargetImmune => (
                "Targeting Protection Aegis",
                "Protected cards cannot be targeted by card effects.",
            ),
            AuraProtectionKind::DestructionImmune => (
                "Effect Destruction Shield",
                "Protected cards cannot be destroyed by card effects.",
            ),
            AuraProtectionKind::BattleIndestructible => (
                "Battle Immunity Shield",
                "Protected monsters cannot be destroyed by battle or targeted for attacks.",
            ),
            AuraProtectionKind::DamagePrevention => (
                "Damage Prevention Barrier",
                "Prevents incoming battle or effect damage.",
            ),
        };
        items.push(AuraSummaryItem {
            badge_label: "Protection",
            badge_class: "step-badge-aura-shield",
            title,
            detail,
            zone_tag,
        });
    }

    // 4. Chain & Rule Modifiers
    for &rule in &state.rule_modifiers {
        let (title, detail, zone_tag) = match rule {
            AuraRuleModifierKind::Unrespondable => (
                "Unrespondable Chain Lock",
                "Cards or effects cannot be activated in response to this activation.",
                "Center Stage • Chain",
            ),
            AuraRuleModifierKind::ExtraNormalSummon => (
                "Extra Normal Summon (+1 NS)",
                "Grants an additional Normal Summon/Set this turn.",
                "Your Monster Zone",
            ),
            AuraRuleModifierKind::TrapFromHand => (
                "Fast-Track Hand Trap Activation",
                "Can be activated directly from your hand under its condition.",
                "Your Hand → S/T Zone",
            ),
            AuraRuleModifierKind::TrapSetTurn => (
                "Same-Turn Set Trap Activation",
                "Allows activating a Trap Card the same turn it was Set.",
                "Your Spell & Trap Zone",
            ),
        };
        items.push(AuraSummaryItem {
            badge_label: "Rule",
            badge_class: "step-badge-aura-rule",
            title,
            detail,
            zone_tag: zone_tag.to_string(),
        });
    }

    // 5. Self-Activation Origin Beacons
    for &origin in &state.origin_beacons {
        let zone_tag = format_zone_tag_for_sides(&[BoardSide::Player], origin.duel_zone());
        items.push(AuraSummaryItem {
            badge_label: "Origin",
            badge_class: "step-badge-aura-origin",
            title: "Self-Activation Origin Zone",
            detail: "This card activates or triggers directly from this zone.",
            zone_tag,
        });
    }

    items
}

/// Computes exact 180° point-symmetric locked slot X centers for a `ZoneLock` overlay.
pub fn locked_slot_xs(side: BoardSide, count: u8) -> Vec<i32> {
    let base: &[usize] = match count {
        0 => &[],
        1 => &[2],
        2 => &[1, 3],
        3 => &[1, 2, 3],
        4 => &[0, 1, 3, 4],
        _ => &[0, 1, 2, 3, 4],
    };
    base.iter()
        .map(|&idx| match side {
            BoardSide::Player => PLAYER_5SLOT_X[idx],
            BoardSide::Opponent => PLAYMAT_WIDTH - PLAYER_5SLOT_X[idx],
        })
        .collect()
}

/// Returns the center `(mid_x, crest_y)` of a protection shield's Aegis crest polygon so both
/// `pre_reserve_aura_vfx_obstacles` and `render_protection_shield_svg` share the exact same geometry.
#[inline]
pub(crate) const fn shield_crest_center(side: BoardSide, zone: DuelZone) -> (i32, i32) {
    let spec = board_zone_spec(side, zone);
    let mid_x = spec.x + spec.w / 2;
    let crest_y = match side {
        BoardSide::Player => spec.slot_body_y + 20,
        BoardSide::Opponent => spec.slot_body_y + spec.slot_body_h - 20,
    };
    (mid_x, crest_y)
}

/// Returns the center `(padlock_x, padlock_y)` of a non-`ZoneLock` floodgate/self-lock corner
/// padlock medallion so both `pre_reserve_aura_vfx_obstacles` and `render_lock_barrier_svg` share
/// the exact same geometry.
#[inline]
pub(crate) const fn lock_padlock_center(side: BoardSide, zone: DuelZone) -> (i32, i32) {
    let spec = board_zone_spec(side, zone);
    let padlock_x = match side {
        BoardSide::Player => spec.x + spec.w - 16,
        BoardSide::Opponent => spec.x + 16,
    };
    let padlock_y = match side {
        BoardSide::Player => spec.slot_body_y + 15,
        BoardSide::Opponent => spec.slot_body_y + spec.slot_body_h - 15,
    };
    (padlock_x, padlock_y)
}

/// Computes the Center-Stage or corridor obstacle rect for a rule modifier so `build_board_overlays`
/// can pre-reserve it BEFORE placing floating arc/pulse/LP badges.
pub fn pre_reserve_aura_vfx_obstacles(
    aura: &BoardAuraState,
    chain_link_active: bool,
    center_stage: Option<&CenterStageOverlay>,
    placed_badges: &mut Vec<BadgeRect>,
) {
    for &rule in &aura.rule_modifiers {
        match rule {
            AuraRuleModifierKind::Unrespondable => {
                let (_, _, rect) = unrespondable_layout(chain_link_active, center_stage);
                placed_badges.push(rect);
            }
            AuraRuleModifierKind::ExtraNormalSummon => {
                let mz = board_zone_spec(BoardSide::Player, DuelZone::MonsterZone);
                placed_badges.push(BadgeRect::from_center(PLAYMAT_CENTER_X, mz.slot_cy, 62, 54));
            }
            AuraRuleModifierKind::TrapFromHand => {
                let hand = board_zone_spec(BoardSide::Player, DuelZone::Hand);
                let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
                let bolt_cy = (hand.y + 8 + st.slot_cy + 16) / 2;
                placed_badges.push(BadgeRect::from_center(PLAYMAT_CENTER_X, bolt_cy, 26, 42));
            }
            AuraRuleModifierKind::TrapSetTurn => {
                let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
                placed_badges.push(BadgeRect::from_center(PLAYMAT_CENTER_X, st.slot_cy, 58, 52));
            }
        }
    }
    for redir in &aura.redirects {
        let (ix, iy) = redirect_intercept_point(redir.side);
        placed_badges.push(BadgeRect::from_center(ix, iy, 28, 36));
    }
    for sh in &aura.shields {
        let (mid_x, crest_y) = shield_crest_center(sh.side, sh.zone);
        placed_badges.push(BadgeRect::from_center(mid_x, crest_y, 26, 26));
    }
    for lk in &aura.locks {
        if lk.kind == AuraFloodgateKind::ZoneLock {
            let spec = board_zone_spec(lk.side, lk.zone);
            for sx in locked_slot_xs(lk.side, lk.locked_slot_count.max(1)) {
                placed_badges.push(BadgeRect::from_center(sx, spec.slot_cy, 22, 22));
            }
        } else {
            let (px, py) = lock_padlock_center(lk.side, lk.zone);
            placed_badges.push(BadgeRect::from_center(px, py, 22, 22));
        }
    }
    for &origin in &aura.origin_beacons {
        let spec = board_zone_spec(BoardSide::Player, origin.duel_zone());
        let cx = spec.x + spec.w / 2;
        let cy = spec.slot_cy;
        placed_badges.push(BadgeRect::from_center(cx, cy, 18, 18));
    }
}

#[inline]
const fn unrespondable_layout(
    chain_link_active: bool,
    center_stage: Option<&CenterStageOverlay>,
) -> (i32, i32, BadgeRect) {
    if !chain_link_active && center_stage.is_none() {
        let cx = CHAIN_LINK_NODE_CX;
        let cy = CHAIN_LINK_NODE_CY;
        (cx, cy, BadgeRect::from_center(cx, cy, 114, 40))
    } else if chain_link_active && center_stage.is_some() {
        // Both center (360,340) and right corridor (540,340) are occupied; sit cleanly inside the
        // open left corridor above the battle-line badge (x=122..236, y=288..320), clearing
        // OPP_MONSTER_SPEC (..286), Battle-Line (322..358), OPP_BANISHED (..118), and EMZ Left (240..).
        let cx = 179;
        let cy = 304;
        (cx, cy, BadgeRect::from_center(cx, cy, 114, 32))
    } else {
        let cx = 540;
        let cy = PLAYMAT_CENTER_Y;
        (cx, cy, BadgeRect::from_center(cx, cy, 114, 40))
    }
}

#[inline]
const fn redirect_intercept_point(side: BoardSide) -> (i32, i32) {
    let player_gy = board_zone_spec(BoardSide::Player, DuelZone::GY);
    let px = player_gy.x + 2;
    let py = player_gy.slot_cy;
    match side {
        BoardSide::Player => (px, py),
        BoardSide::Opponent => (PLAYMAT_WIDTH - px, PLAYMAT_HEIGHT - py),
    }
}

#[inline]
const fn zone_mood_index(side: BoardSide, zone: DuelZone) -> usize {
    let base = match zone {
        DuelZone::MonsterZone | DuelZone::XyzMaterial => 0,
        DuelZone::SpellTrapZone => 1,
        DuelZone::Hand => 2,
        DuelZone::ExtraDeck => 3,
        DuelZone::Field => 4,
        DuelZone::Banished => 5,
        DuelZone::GY => 6,
        DuelZone::Deck => 7,
    };
    match side {
        BoardSide::Player => base,
        BoardSide::Opponent => base + 8,
    }
}

/// Searches for a collision-free badge center strictly inside the owning zone's slot body
/// before falling back to global `resolve_collision_free_badge_pos`.
fn resolve_zone_attached_badge_pos(
    spec: &BoardZoneSpec,
    ideal_cx: i32,
    ideal_cy: i32,
    bw: i32,
    bh: i32,
    obstacles: &[BadgeRect],
    placed: &[BadgeRect],
) -> (i32, i32) {
    let min_cx = (spec.x + 6 + bw / 2).max(14 + bw / 2);
    let max_cx = (spec.x + spec.w - 6 - bw / 2).min(PLAYMAT_WIDTH - 14 - bw / 2);
    let min_cy = (spec.slot_body_y + bh / 2).max(14 + bh / 2);
    let max_cy = (spec.slot_body_y + spec.slot_body_h - bh / 2).min(PLAYMAT_HEIGHT - 14 - bh / 2);

    if min_cx <= max_cx && min_cy <= max_cy {
        let is_valid_interior = |cx: i32, cy: i32| -> bool {
            if cx < min_cx || cx > max_cx || cy < min_cy || cy > max_cy {
                return false;
            }
            let rect = BadgeRect::from_center(cx, cy, bw, bh);
            for obs in obstacles {
                if rect.intersects(obs, 2) {
                    return false;
                }
            }
            for pl in placed {
                if rect.intersects(pl, 4) {
                    return false;
                }
            }
            true
        };

        let clamped_cx = ideal_cx.clamp(min_cx, max_cx);
        let clamped_cy = ideal_cy.clamp(min_cy, max_cy);
        if is_valid_interior(clamped_cx, clamped_cy) {
            return (clamped_cx, clamped_cy);
        }

        let y_candidates = [
            clamped_cy,
            (spec.slot_body_y + 12).clamp(min_cy, max_cy),
            (spec.slot_body_y + spec.slot_body_h - 12).clamp(min_cy, max_cy),
            spec.slot_cy.clamp(min_cy, max_cy),
            (clamped_cy - 10).clamp(min_cy, max_cy),
            (clamped_cy + 10).clamp(min_cy, max_cy),
            min_cy,
            max_cy,
        ];
        const DX_STEPS: [i32; 21] = [
            0, -24, 24, -48, 48, -72, 72, -90, 90, -108, 108, -135, 135, -162, 162, -180, 180,
            -196, 196, -210, 210,
        ];

        let mut best_pos: Option<(i32, i32)> = None;
        let mut best_cost = i64::MAX;

        for &cy in &y_candidates {
            for &dx in &DX_STEPS {
                let cx = (clamped_cx + dx).clamp(min_cx, max_cx);
                if is_valid_interior(cx, cy) {
                    let ddx = (cx - ideal_cx) as i64;
                    let ddy = (cy - ideal_cy) as i64;
                    let cost = ddx * ddx + ddy * ddy * 2;
                    if cost < best_cost {
                        best_cost = cost;
                        best_pos = Some((cx, cy));
                    }
                }
            }
            if spec.slot_count == 5 {
                for &slot_x in &PLAYER_5SLOT_X {
                    let cx = slot_x.clamp(min_cx, max_cx);
                    if is_valid_interior(cx, cy) {
                        let ddx = (cx - ideal_cx) as i64;
                        let ddy = (cy - ideal_cy) as i64;
                        let cost = ddx * ddx + ddy * ddy * 2;
                        if cost < best_cost {
                            best_cost = cost;
                            best_pos = Some((cx, cy));
                        }
                    }
                }
            }
        }

        if let Some(pos) = best_pos {
            return pos;
        }
    }

    resolve_collision_free_badge_pos(ideal_cx, ideal_cy, bw, bh, obstacles, placed)
}

/// Lays out all Ticket 4 ambient/passive aura overlays using the shared `obstacles` and
/// `placed_badges` collision solver so ZERO aura badges collide with step badges, HUD panels,
/// zone rims, or playmat boundaries.
pub fn layout_board_aura_overlays(
    aura: &BoardAuraState,
    chain_link_active: bool,
    center_stage: Option<&CenterStageOverlay>,
    obstacles: &[BadgeRect],
    placed_badges: &mut Vec<BadgeRect>,
) -> BoardAuraGeometry {
    let mut geom = BoardAuraGeometry::default();
    if aura.is_empty() {
        return geom;
    }

    // 1. Protections & Immunities (Aegis Shield Domes)
    let mut shield_badge_emitted_for_zone: Vec<(DuelZone, &'static str)> = Vec::new();
    for (idx, sh) in aura.shields.iter().enumerate() {
        let spec = board_zone_spec(sh.side, sh.zone);
        geom.zone_moods[zone_mood_index(sh.side, sh.zone)] = AuraZoneMood::Protected;

        let badge_text = shield_badge_label(sh);
        let badge_w = compute_floating_badge_width(badge_text);
        let badge_key = (sh.zone, badge_text);
        let show_badge =
            !shield_badge_emitted_for_zone.contains(&badge_key) || sh.side == BoardSide::Player;
        if show_badge && !shield_badge_emitted_for_zone.contains(&badge_key) {
            shield_badge_emitted_for_zone.push(badge_key);
        }
        let ideal_x = spec.x + spec.w / 2;
        let ideal_y = match sh.side {
            BoardSide::Player => spec.slot_body_y + 12,
            BoardSide::Opponent => spec.slot_body_y + spec.slot_body_h - 12,
        };
        let (bx, by) = if show_badge {
            let pos = resolve_zone_attached_badge_pos(
                spec,
                ideal_x,
                ideal_y,
                badge_w,
                18,
                obstacles,
                placed_badges,
            );
            placed_badges.push(BadgeRect::from_center(pos.0, pos.1, badge_w, 18));
            pos
        } else {
            (ideal_x, ideal_y)
        };
        geom.shields.push(AuraShieldOverlay {
            key: format!("aura-shield-{idx}"),
            kind: sh.primary_kind,
            side: sh.side,
            zone: sh.zone,
            accent_color: protection_accent_color(sh.primary_kind),
            badge_x: bx,
            badge_y: by,
            badge_w,
            badge_text,
            show_badge,
        });
    }

    // 2. Floodgates, Zone Locks & Self-Locks
    let mut lock_badge_emitted: Vec<(AuraFloodgateKind, DuelZone, bool)> = Vec::new();
    for (idx, lk) in aura.locks.iter().enumerate() {
        let spec = board_zone_spec(lk.side, lk.zone);
        let mood = if lk.is_self_lock {
            AuraZoneMood::SelfLocked
        } else {
            AuraZoneMood::Locked
        };
        geom.zone_moods[zone_mood_index(lk.side, lk.zone)] = mood;

        let locked_slots = if lk.kind == AuraFloodgateKind::ZoneLock {
            locked_slot_xs(lk.side, lk.locked_slot_count.max(1))
        } else {
            Vec::new()
        };

        let key_tuple = (lk.kind, lk.zone, lk.is_self_lock);
        let show_badge = !lock_badge_emitted.contains(&key_tuple);
        if show_badge {
            lock_badge_emitted.push(key_tuple);
        }
        let badge_text = lock_badge_label(lk);
        let badge_w = compute_floating_badge_width(badge_text);
        let ideal_x = spec.x + spec.w / 2;
        let ideal_y = match lk.side {
            BoardSide::Player => spec.slot_body_y + spec.slot_body_h - 12,
            BoardSide::Opponent => spec.slot_body_y + 12,
        };
        let (bx, by) = if show_badge {
            let pos = resolve_zone_attached_badge_pos(
                spec,
                ideal_x,
                ideal_y,
                badge_w,
                18,
                obstacles,
                placed_badges,
            );
            placed_badges.push(BadgeRect::from_center(pos.0, pos.1, badge_w, 18));
            pos
        } else {
            (ideal_x, ideal_y)
        };

        geom.locks.push(AuraLockOverlay {
            key: format!("aura-lock-{idx}"),
            kind: lk.kind,
            side: lk.side,
            zone: lk.zone,
            is_self_lock: lk.is_self_lock,
            locked_slots,
            accent_color: if lk.is_self_lock {
                "#F59E0B"
            } else {
                "#F43F5E"
            },
            badge_x: bx,
            badge_y: by,
            badge_w,
            badge_text,
            show_badge,
        });
    }

    // 3. GY-Replacement Detour Streams (180° point-symmetric)
    let mut redirect_badge_emitted: Vec<AuraRedirectDest> = Vec::new();
    for (idx, redir) in aura.redirects.iter().enumerate() {
        let dest_zone = match redir.dest {
            AuraRedirectDest::Banished => DuelZone::Banished,
            AuraRedirectDest::Deck => DuelZone::Deck,
        };
        geom.zone_moods[zone_mood_index(redir.side, DuelZone::GY)] = AuraZoneMood::Redirect;
        geom.zone_moods[zone_mood_index(redir.side, dest_zone)] = AuraZoneMood::Redirect;

        let p_gy = board_zone_spec(BoardSide::Player, DuelZone::GY);
        let p_dst = board_zone_spec(BoardSide::Player, dest_zone);
        // Player base geometry (right flank x=602..698):
        let p_src_x = p_gy.x - 22;
        let p_src_y = p_gy.slot_cy;
        let p_int_x = p_gy.x + 2;
        let p_int_y = p_gy.slot_cy;
        let p_ctrl_x = p_gy.x - 24;
        let p_ctrl_y = (p_gy.slot_cy + p_dst.slot_cy) / 2;
        let p_dst_x = p_dst.x + 22;
        let p_dst_y = p_dst.slot_cy;

        let (src_x, src_y, int_x, int_y, ctrl_x, ctrl_y, dst_x, dst_y) = match redir.side {
            BoardSide::Player => (
                p_src_x, p_src_y, p_int_x, p_int_y, p_ctrl_x, p_ctrl_y, p_dst_x, p_dst_y,
            ),
            BoardSide::Opponent => (
                PLAYMAT_WIDTH - p_src_x,
                PLAYMAT_HEIGHT - p_src_y,
                PLAYMAT_WIDTH - p_int_x,
                PLAYMAT_HEIGHT - p_int_y,
                PLAYMAT_WIDTH - p_ctrl_x,
                PLAYMAT_HEIGHT - p_ctrl_y,
                PLAYMAT_WIDTH - p_dst_x,
                PLAYMAT_HEIGHT - p_dst_y,
            ),
        };

        let d_approach = format!("M {src_x} {src_y} L {int_x} {int_y}");
        let d_detour = format!("M {int_x} {int_y} Q {ctrl_x} {ctrl_y} {dst_x} {dst_y}");

        let show_badge = !redirect_badge_emitted.contains(&redir.dest);
        if show_badge {
            redirect_badge_emitted.push(redir.dest);
        }
        let badge_text = redirect_badge_label(redir.dest);
        let badge_w = compute_floating_badge_width(badge_text);
        let ideal_bx = match redir.side {
            BoardSide::Player => p_gy.x - 46,
            BoardSide::Opponent => PLAYMAT_WIDTH - (p_gy.x - 46),
        };
        let ideal_by = ctrl_y;
        let (bx, by) = if show_badge {
            let pos = resolve_collision_free_badge_pos(
                ideal_bx,
                ideal_by,
                badge_w,
                18,
                obstacles,
                placed_badges,
            );
            placed_badges.push(BadgeRect::from_center(pos.0, pos.1, badge_w, 18));
            pos
        } else {
            (ideal_bx, ideal_by)
        };

        geom.redirects.push(AuraRedirectOverlay {
            key: format!("aura-redir-{idx}"),
            dest: redir.dest,
            intercept_x: int_x,
            intercept_y: int_y,
            d_approach,
            d_detour,
            accent_color: redirect_accent_color(redir.dest),
            badge_x: bx,
            badge_y: by,
            badge_w,
            badge_text,
            show_badge,
        });
    }

    // 4. Chain & Rule Modifiers
    for (idx, &rule) in aura.rule_modifiers.iter().enumerate() {
        let (cx, cy, rect, badge_text, subtitle, accent_color) = match rule {
            AuraRuleModifierKind::Unrespondable => {
                let (ux, uy, r) = unrespondable_layout(chain_link_active, center_stage);
                (ux, uy, r, "UNRESPONDABLE", "NO CHAIN RESPONSE", "#FB7185")
            }
            AuraRuleModifierKind::ExtraNormalSummon => {
                let mz = board_zone_spec(BoardSide::Player, DuelZone::MonsterZone);
                let ux = PLAYMAT_CENTER_X;
                let uy = mz.slot_cy;
                let r = BadgeRect::from_center(ux, uy, 62, 54);
                (
                    ux,
                    uy,
                    r,
                    "NS +1 • EXTRA SUMMON",
                    "+1 NORMAL SUMMON",
                    "#FBBF24",
                )
            }
            AuraRuleModifierKind::TrapFromHand => {
                let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
                let ux = PLAYMAT_CENTER_X;
                let uy = st.slot_cy;
                let r = BadgeRect::from_center(ux, uy, 58, 52);
                (
                    ux,
                    uy,
                    r,
                    "ACTIVATE FROM HAND",
                    "FAST-TRACK TRAP",
                    "#EC4899",
                )
            }
            AuraRuleModifierKind::TrapSetTurn => {
                let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
                let ux = PLAYMAT_CENTER_X;
                let uy = st.slot_cy;
                let r = BadgeRect::from_center(ux, uy, 58, 52);
                (ux, uy, r, "SET-TURN TRAP ACT", "NO 1-TURN WAIT", "#F59E0B")
            }
        };

        let badge_w = compute_floating_badge_width(badge_text);
        let (bx, by) = if rule == AuraRuleModifierKind::Unrespondable {
            (cx, cy)
        } else {
            let (ideal_x, ideal_y) = match rule {
                AuraRuleModifierKind::TrapFromHand => {
                    let hand = board_zone_spec(BoardSide::Player, DuelZone::Hand);
                    let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
                    (cx + badge_w / 2 + 22, (hand.y + st.slot_cy) / 2 - 2)
                }
                AuraRuleModifierKind::TrapSetTurn => (cx + badge_w / 2 + 34, cy),
                _ => (cx, cy - 30),
            };
            let pos = resolve_collision_free_badge_pos(
                ideal_x,
                ideal_y,
                badge_w,
                18,
                obstacles,
                placed_badges,
            );
            placed_badges.push(BadgeRect::from_center(pos.0, pos.1, badge_w, 18));
            pos
        };

        geom.rule_modifiers.push(AuraRuleModifierOverlay {
            key: format!("aura-rule-{idx}"),
            kind: rule,
            cx,
            cy,
            rect,
            badge_x: bx,
            badge_y: by,
            badge_w,
            badge_text,
            subtitle,
            accent_color,
        });
    }

    // 5. Self-Activation Origin Beacons (Hand / GY / Banished / Deck / ExtraDeck / Field)
    for (idx, &origin) in aura.origin_beacons.iter().enumerate() {
        let zone = origin.duel_zone();
        let spec = board_zone_spec(BoardSide::Player, zone);
        let mood_slot = &mut geom.zone_moods[zone_mood_index(BoardSide::Player, zone)];
        if *mood_slot == AuraZoneMood::None {
            *mood_slot = AuraZoneMood::Origin;
        }
        let cx = spec.x + spec.w / 2;
        let cy = spec.slot_cy;
        let badge_text = origin_badge_label(origin);
        let badge_w = compute_floating_badge_width(badge_text);
        let ideal_y = if zone == DuelZone::Hand {
            spec.y - 10
        } else {
            spec.slot_body_y + spec.slot_body_h - 10
        };
        let pos =
            resolve_collision_free_badge_pos(cx, ideal_y, badge_w, 18, obstacles, placed_badges);
        placed_badges.push(BadgeRect::from_center(pos.0, pos.1, badge_w, 18));

        geom.origin_beacons.push(SelfOriginBeaconOverlay {
            key: format!("aura-origin-{idx}"),
            zone,
            cx,
            cy,
            accent_color: origin_accent_color(origin),
            badge_x: pos.0,
            badge_y: pos.1,
            badge_w,
            badge_text,
            show_badge: true,
        });
    }

    geom
}

/// Renders the ambient aura underlay layer (Zone Lock X-out laser bars, Floodgate/Self-Lock
/// perimeter barriers, Protection Aegis domes, GY Redirect detour streams, Self-Activation
/// Origin sonar beacons, and in-zone Rule Modifier halos/lightning arcs).
pub fn render_aura_underlay_svg(geom: &BoardAuraGeometry) -> Element {
    rsx! {
        g { id: "board-aura-layer", class: "board-aura-layer",
            // 1. Self-Activation Origin Beacons
            for beacon in &geom.origin_beacons {
                {render_origin_beacon_svg(beacon)}
            }

            // 2. Protection / Immunity Shimmering Aegis Domes
            for shield in &geom.shields {
                {render_protection_shield_svg(shield)}
            }

            // 3. Floodgate Barriers, Self-Lock Perimeters & Physical Zone Lock X-Out Laser Bars
            for lock in &geom.locks {
                {render_lock_barrier_svg(lock)}
            }

            // 4. GY-Replacement Detour Streams (Intercept barrier + flowing detour curve)
            for redir in &geom.redirects {
                {render_redirect_stream_svg(redir)}
            }

            // 5. In-Zone Rule Modifiers (Extra NS +1 halo, Trap-in-Hand / Set-Turn lightning arcs)
            for rule in &geom.rule_modifiers {
                if rule.kind != AuraRuleModifierKind::Unrespondable {
                    {render_rule_modifier_vfx_svg(rule)}
                }
            }
        }
    }
}

/// Renders floating aura badges and Center-Stage Unrespondable padlock shockwave above transitions.
pub fn render_aura_foreground_svg(geom: &BoardAuraGeometry) -> Element {
    rsx! {
        g { id: "board-aura-badge-layer", class: "board-aura-badge-layer",
            // Center-Stage Unrespondable padlock wave
            for rule in &geom.rule_modifiers {
                if rule.kind == AuraRuleModifierKind::Unrespondable {
                    {render_unrespondable_medallion_svg(rule)}
                }
            }

            // Collision-free floating badges for Shields, Locks, Redirects, Rule Modifiers & Origin Beacons
            for shield in &geom.shields {
                if shield.show_badge {
                    {render_aura_pill_svg(
                        &format!("{}-badge", shield.key),
                        shield.badge_x,
                        shield.badge_y,
                        shield.badge_w,
                        shield.accent_color,
                        shield.badge_text,
                    )}
                }
            }
            for lock in &geom.locks {
                if lock.show_badge {
                    {render_aura_pill_svg(
                        &format!("{}-badge", lock.key),
                        lock.badge_x,
                        lock.badge_y,
                        lock.badge_w,
                        lock.accent_color,
                        lock.badge_text,
                    )}
                }
            }
            for redir in &geom.redirects {
                if redir.show_badge {
                    {render_aura_pill_svg(
                        &format!("{}-badge", redir.key),
                        redir.badge_x,
                        redir.badge_y,
                        redir.badge_w,
                        redir.accent_color,
                        redir.badge_text,
                    )}
                }
            }
            for rule in &geom.rule_modifiers {
                if rule.kind != AuraRuleModifierKind::Unrespondable {
                    {render_aura_pill_svg(
                        &format!("{}-badge", rule.key),
                        rule.badge_x,
                        rule.badge_y,
                        rule.badge_w,
                        rule.accent_color,
                        rule.badge_text,
                    )}
                }
            }
            for beacon in &geom.origin_beacons {
                if beacon.show_badge {
                    {render_aura_pill_svg(
                        &format!("{}-badge", beacon.key),
                        beacon.badge_x,
                        beacon.badge_y,
                        beacon.badge_w,
                        beacon.accent_color,
                        beacon.badge_text,
                    )}
                }
            }
        }
    }
}

fn render_aura_pill_svg(
    key_id: &str,
    bx: i32,
    by: i32,
    bw: i32,
    accent: &str,
    label: &str,
) -> Element {
    rsx! {
        g { key: "{key_id}", class: "board-aura-badge",
            rect {
                x: "{bx - bw / 2}",
                y: "{by - 9}",
                width: "{bw}",
                height: "18",
                rx: "9",
                fill: "rgba(9, 13, 24, 0.94)",
                stroke: "{accent}",
                "stroke-width": "1.25",
            }
            text {
                x: "{bx}",
                y: "{by + 3}",
                "text-anchor": "middle",
                fill: "#F8FAFC",
                "font-size": "7.5",
                "font-weight": "800",
                "letter-spacing": "0.04em",
                "{label}"
            }
        }
    }
}

fn render_origin_beacon_svg(beacon: &SelfOriginBeaconOverlay) -> Element {
    let cx = beacon.cx;
    let cy = beacon.cy;
    let accent = beacon.accent_color;
    let r_inner = if beacon.zone == DuelZone::Hand {
        14
    } else {
        18
    };
    let r_outer = if beacon.zone == DuelZone::Hand {
        26
    } else {
        30
    };

    rsx! {
        g {
            key: "{beacon.key}",
            id: "{beacon.key}",
            class: "board-origin-beacon",
            "data-origin-zone": "{beacon.zone.id_str()}",
            g { class: "duel-anim-origin-beacon",
                circle {
                    cx: "{cx}",
                    cy: "{cy}",
                    r: "{r_outer}",
                    fill: "none",
                    stroke: "{accent}",
                    "stroke-width": "1.7",
                    "stroke-dasharray": "5 3",
                    opacity: "0.78",
                }
            }
            circle {
                cx: "{cx}",
                cy: "{cy}",
                r: "{r_inner}",
                fill: "{accent}",
                "fill-opacity": "0.14",
                stroke: "{accent}",
                "stroke-width": "1.4",
                animate {
                    attribute_name: "fill-opacity",
                    values: "0.08;0.24;0.08",
                    dur: "1.8s",
                    repeat_count: "indefinite",
                }
            }
            polygon {
                points: "{cx},{cy - 7} {cx + 7},{cy} {cx},{cy + 7} {cx - 7},{cy}",
                fill: "{accent}",
                "fill-opacity": "0.85",
                stroke: "#F8FAFC",
                "stroke-width": "1",
            }
        }
    }
}

fn render_protection_shield_svg(shield: &AuraShieldOverlay) -> Element {
    let spec = board_zone_spec(shield.side, shield.zone);
    let accent = shield.accent_color;
    let x1 = spec.x + 6;
    let x2 = spec.x + spec.w - 6;
    let (mid_x, crest_y) = shield_crest_center(shield.side, shield.zone);

    let (dome_path, dome_fill_path) = match shield.side {
        BoardSide::Player => {
            let base_y = spec.slot_body_y + spec.slot_body_h - 6;
            let arch_y = spec.slot_body_y - 10;
            (
                format!("M {x1} {base_y} Q {mid_x} {arch_y} {x2} {base_y}"),
                format!("M {x1} {base_y} Q {mid_x} {arch_y} {x2} {base_y} L {x2} {base_y} Z"),
            )
        }
        BoardSide::Opponent => {
            let base_y = spec.slot_body_y + 6;
            let arch_y = spec.slot_body_y + spec.slot_body_h + 10;
            (
                format!("M {x1} {base_y} Q {mid_x} {arch_y} {x2} {base_y}"),
                format!("M {x1} {base_y} Q {mid_x} {arch_y} {x2} {base_y} L {x2} {base_y} Z"),
            )
        }
    };

    let anim_cls = match shield.kind {
        AuraProtectionKind::Unaffected => "duel-anim-aegis-prism",
        AuraProtectionKind::DestructionReplacement => "duel-anim-intercept-flash",
        _ => "duel-anim-aegis-shimmer",
    };

    let fill_grad = if shield.kind == AuraProtectionKind::Unaffected {
        "url(#aegis-prism-grad)"
    } else {
        "url(#aegis-dome-grad)"
    };

    let crest_pts = format!(
        "{},{y0} {},{y1} {},{y2} {},{y3} {},{y2} {},{y1}",
        mid_x,
        mid_x + 11,
        mid_x + 9,
        mid_x,
        mid_x - 9,
        mid_x - 11,
        y0 = crest_y - 12,
        y1 = crest_y - 7,
        y2 = crest_y + 4,
        y3 = crest_y + 12
    );

    rsx! {
        g {
            key: "{shield.key}",
            id: "{shield.key}",
            class: "board-aura-shield",
            "data-protection-kind": "{shield.badge_text}",
            g { class: "{anim_cls}",
                path {
                    d: "{dome_fill_path}",
                    fill: "{fill_grad}",
                    stroke: "none",
                }
                path {
                    d: "{dome_path}",
                    fill: "none",
                    stroke: "{accent}",
                    "stroke-width": "2.4",
                    "stroke-linecap": "round",
                }
                rect {
                    x: "{spec.x + 3}",
                    y: "{spec.slot_body_y + 3}",
                    width: "{spec.w - 6}",
                    height: "{spec.slot_body_h - 6}",
                    rx: "6",
                    fill: "{accent}",
                    "fill-opacity": "0.07",
                    stroke: "{accent}",
                    "stroke-width": "1.35",
                    "stroke-dasharray": if shield.kind == AuraProtectionKind::Unaffected { "none" } else { "6 3" },
                }
            }
            polygon {
                points: "{crest_pts}",
                fill: "rgba(9, 13, 24, 0.85)",
                stroke: "{accent}",
                "stroke-width": "1.6",
            }
            if shield.kind == AuraProtectionKind::Unaffected {
                circle {
                    cx: "{mid_x}",
                    cy: "{crest_y}",
                    r: "4.2",
                    fill: "#F0ABFC",
                    stroke: "#38BDF8",
                    "stroke-width": "1.1",
                }
            } else if shield.kind == AuraProtectionKind::TargetImmune {
                line {
                    x1: "{mid_x - 5}",
                    y1: "{crest_y + 5}",
                    x2: "{mid_x + 5}",
                    y2: "{crest_y - 5}",
                    stroke: "#38BDF8",
                    "stroke-width": "1.6",
                    "stroke-linecap": "round",
                }
                circle {
                    cx: "{mid_x}",
                    cy: "{crest_y}",
                    r: "4.5",
                    fill: "none",
                    stroke: "#F8FAFC",
                    "stroke-width": "1.1",
                }
            } else if shield.kind == AuraProtectionKind::DestructionReplacement {
                polyline {
                    points: "{mid_x - 5},{crest_y} {mid_x - 1},{crest_y + 4} {mid_x + 6},{crest_y - 4}",
                    fill: "none",
                    stroke: "#FBBF24",
                    "stroke-width": "1.8",
                    "stroke-linecap": "round",
                    "stroke-linejoin": "round",
                }
            } else {
                polygon {
                    points: "{mid_x},{crest_y - 4} {mid_x + 4},{crest_y} {mid_x},{crest_y + 4} {mid_x - 4},{crest_y}",
                    fill: "{accent}",
                }
            }
        }
    }
}

fn render_lock_barrier_svg(lock: &AuraLockOverlay) -> Element {
    let spec = board_zone_spec(lock.side, lock.zone);
    let accent = lock.accent_color;

    if lock.kind == AuraFloodgateKind::ZoneLock && !lock.locked_slots.is_empty() {
        let half_w = CARD_SLOT_W / 2 - 2;
        let half_h = CARD_SLOT_H / 2 - 2;
        let cy = spec.slot_cy;
        return rsx! {
            g {
                key: "{lock.key}",
                id: "{lock.key}",
                class: "board-aura-zone-lock",
                "data-locked-slots": "{lock.locked_slots.len()}",
                for (s_idx , &sx) in lock.locked_slots.iter().enumerate() {
                    g {
                        key: "{lock.key}-slot-{s_idx}",
                        class: "board-zone-lock-slot",
                        rect {
                            x: "{sx - half_w}",
                            y: "{cy - half_h}",
                            width: "{half_w * 2}",
                            height: "{half_h * 2}",
                            rx: "5",
                            fill: "rgba(225, 29, 72, 0.22)",
                            stroke: "{accent}",
                            "stroke-width": "1.7",
                            "stroke-dasharray": "5 3",
                            class: "duel-anim-floodgate-barrier",
                        }
                        g { class: "duel-anim-zone-lock-x",
                            line {
                                x1: "{sx - half_w + 5}",
                                y1: "{cy - half_h + 6}",
                                x2: "{sx + half_w - 5}",
                                y2: "{cy + half_h - 6}",
                                stroke: "#FB7185",
                                "stroke-width": "3.4",
                                "stroke-linecap": "round",
                                opacity: "0.45",
                            }
                            line {
                                x1: "{sx - half_w + 5}",
                                y1: "{cy - half_h + 6}",
                                x2: "{sx + half_w - 5}",
                                y2: "{cy + half_h - 6}",
                                stroke: "#FFE4E6",
                                "stroke-width": "1.5",
                                "stroke-linecap": "round",
                            }
                            line {
                                x1: "{sx + half_w - 5}",
                                y1: "{cy - half_h + 6}",
                                x2: "{sx - half_w + 5}",
                                y2: "{cy + half_h - 6}",
                                stroke: "#FB7185",
                                "stroke-width": "3.4",
                                "stroke-linecap": "round",
                                opacity: "0.45",
                            }
                            line {
                                x1: "{sx + half_w - 5}",
                                y1: "{cy - half_h + 6}",
                                x2: "{sx - half_w + 5}",
                                y2: "{cy + half_h - 6}",
                                stroke: "#FFE4E6",
                                "stroke-width": "1.5",
                                "stroke-linecap": "round",
                            }
                        }
                        circle {
                            cx: "{sx}",
                            cy: "{cy}",
                            r: "9.5",
                            fill: "rgba(15, 23, 42, 0.94)",
                            stroke: "{accent}",
                            "stroke-width": "1.5",
                        }
                        path {
                            d: "M {sx - 3} {cy - 1} V {cy - 4} A 3 3 0 0 1 {sx + 3} {cy - 4} V {cy - 1}",
                            fill: "none",
                            stroke: "#FFE4E6",
                            "stroke-width": "1.4",
                        }
                        rect {
                            x: "{sx - 5}",
                            y: "{cy - 1}",
                            width: "10",
                            height: "7",
                            rx: "1.5",
                            fill: "{accent}",
                        }
                    }
                }
            }
        };
    }

    let anim_cls = if lock.is_self_lock {
        "duel-anim-self-lock-pulse"
    } else {
        "duel-anim-floodgate-barrier"
    };
    let fill_tint = if lock.is_self_lock {
        "rgba(245, 158, 11, 0.08)"
    } else {
        "rgba(244, 63, 94, 0.09)"
    };
    let (padlock_x, padlock_y) = lock_padlock_center(lock.side, lock.zone);

    rsx! {
        g {
            key: "{lock.key}",
            id: "{lock.key}",
            class: if lock.is_self_lock { "board-aura-self-lock" } else { "board-aura-floodgate" },
            rect {
                x: "{spec.x + 2}",
                y: "{spec.slot_body_y + 2}",
                width: "{spec.w - 4}",
                height: "{spec.slot_body_h - 4}",
                rx: "6",
                fill: "{fill_tint}",
                stroke: "{accent}",
                "stroke-width": if lock.is_self_lock { "1.6" } else { "2.1" },
                "stroke-dasharray": if lock.is_self_lock { "4 4" } else { "8 4" },
                class: "{anim_cls}",
            }
            circle {
                cx: "{padlock_x}",
                cy: "{padlock_y}",
                r: "9.5",
                fill: "rgba(9, 13, 24, 0.94)",
                stroke: "{accent}",
                "stroke-width": "1.5",
            }
            path {
                d: "M {padlock_x - 3} {padlock_y - 1} V {padlock_y - 4} A 3 3 0 0 1 {padlock_x + 3} {padlock_y - 4} V {padlock_y - 1}",
                fill: "none",
                stroke: "#F8FAFC",
                "stroke-width": "1.3",
            }
            rect {
                x: "{padlock_x - 5}",
                y: "{padlock_y - 1}",
                width: "10",
                height: "7",
                rx: "1.5",
                fill: "{accent}",
            }
        }
    }
}

fn render_redirect_stream_svg(redir: &AuraRedirectOverlay) -> Element {
    let ix = redir.intercept_x;
    let iy = redir.intercept_y;
    let accent = redir.accent_color;
    let marker = match redir.dest {
        AuraRedirectDest::Banished => "url(#arrow-banish)",
        AuraRedirectDest::Deck => "url(#arrow-effect)",
    };

    rsx! {
        g {
            key: "{redir.key}",
            id: "{redir.key}",
            class: "board-aura-redirect",
            "data-redirect-dest": "{redir.badge_text}",
            path {
                d: "{redir.d_approach}",
                fill: "none",
                stroke: "#94A3B8",
                "stroke-width": "2.2",
                "stroke-dasharray": "4 4",
                opacity: "0.75",
            }
            line {
                x1: "{ix}",
                y1: "{iy - 16}",
                x2: "{ix}",
                y2: "{iy + 16}",
                stroke: "#F43F5E",
                "stroke-width": "3.6",
                "stroke-linecap": "round",
                class: "duel-anim-zone-lock-x",
            }
            circle {
                cx: "{ix}",
                cy: "{iy}",
                r: "5.5",
                fill: "#0F172A",
                stroke: "{accent}",
                "stroke-width": "1.8",
            }
            path {
                d: "{redir.d_detour}",
                fill: "none",
                stroke: "{accent}",
                "stroke-width": "4.8",
                "stroke-linecap": "round",
                opacity: "0.24",
            }
            path {
                d: "{redir.d_detour}",
                fill: "none",
                stroke: "{accent}",
                "stroke-width": "2.4",
                "stroke-dasharray": "7 5",
                "stroke-linecap": "round",
                "marker-end": "{marker}",
                class: "duel-anim-redirect-stream",
            }
            for (p_idx , begin_s) in ["0s", "0.6s"].iter().enumerate() {
                circle {
                    key: "{redir.key}-pkt-{p_idx}",
                    r: "3.4",
                    fill: "#F8FAFC",
                    stroke: "{accent}",
                    "stroke-width": "1.4",
                    class: "duel-kinetic-only",
                    animateMotion {
                        path: "{redir.d_detour}",
                        dur: "1.2s",
                        begin: "{begin_s}",
                        repeat_count: "indefinite",
                    }
                }
            }
        }
    }
}

fn render_rule_modifier_vfx_svg(rule: &AuraRuleModifierOverlay) -> Element {
    match rule.kind {
        AuraRuleModifierKind::ExtraNormalSummon => {
            let cx = rule.cx;
            let cy = rule.cy;
            rsx! {
                g {
                    key: "{rule.key}",
                    id: "{rule.key}",
                    class: "board-aura-extra-ns",
                    g { class: "duel-anim-extra-ns-halo",
                        circle {
                            cx: "{cx}",
                            cy: "{cy}",
                            r: "24",
                            fill: "rgba(251, 191, 36, 0.12)",
                            stroke: "#FBBF24",
                            "stroke-width": "2",
                            "stroke-dasharray": "7 4",
                        }
                        circle {
                            cx: "{cx}",
                            cy: "{cy}",
                            r: "18",
                            fill: "none",
                            stroke: "#FEF08A",
                            "stroke-width": "1.2",
                            "stroke-dasharray": "3 5",
                        }
                    }
                    circle {
                        cx: "{cx}",
                        cy: "{cy}",
                        r: "14",
                        fill: "rgba(9, 13, 24, 0.94)",
                        stroke: "#FBBF24",
                        "stroke-width": "1.6",
                    }
                    text {
                        x: "{cx}",
                        y: "{cy + 4}",
                        "text-anchor": "middle",
                        fill: "#FEF08A",
                        "font-size": "9.5",
                        "font-weight": "900",
                        "NS +1"
                    }
                }
            }
        }
        AuraRuleModifierKind::TrapFromHand => {
            let hand = board_zone_spec(BoardSide::Player, DuelZone::Hand);
            let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
            let cx = PLAYMAT_CENTER_X;
            let y1 = hand.y + 8;
            let y2 = st.slot_cy + 16;
            let mid_y = (y1 + y2) / 2;
            let bolt_d = format!(
                "M {cx} {y1} L {} {} L {} {} L {cx} {y2}",
                cx - 9,
                mid_y + 10,
                cx + 9,
                mid_y - 8
            );
            rsx! {
                g {
                    key: "{rule.key}",
                    id: "{rule.key}",
                    class: "board-aura-fasttrack",
                    path {
                        d: "{bolt_d}",
                        fill: "none",
                        stroke: "#EC4899",
                        "stroke-width": "5",
                        "stroke-linecap": "round",
                        "stroke-linejoin": "round",
                        opacity: "0.28",
                    }
                    path {
                        d: "{bolt_d}",
                        fill: "none",
                        stroke: "#F472B6",
                        "stroke-width": "2.2",
                        "stroke-linecap": "round",
                        "stroke-linejoin": "round",
                        class: "duel-anim-fasttrack-bolt",
                    }
                    circle {
                        r: "3.6",
                        fill: "#FCE7F3",
                        stroke: "#EC4899",
                        "stroke-width": "1.3",
                        class: "duel-kinetic-only",
                        animateMotion {
                            path: "{bolt_d}",
                            dur: "1.1s",
                            repeat_count: "indefinite",
                        }
                    }
                }
            }
        }
        AuraRuleModifierKind::TrapSetTurn => {
            let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
            let cx = PLAYMAT_CENTER_X;
            let cy = st.slot_cy;
            let bolt_d = format!(
                "M {} {} L {} {} L {} {} L {} {}",
                cx - 26,
                cy + 8,
                cx - 6,
                cy - 8,
                cx + 4,
                cy + 6,
                cx + 26,
                cy - 8
            );
            rsx! {
                g {
                    key: "{rule.key}",
                    id: "{rule.key}",
                    class: "board-aura-fasttrack",
                    rect {
                        x: "{cx - 22}",
                        y: "{cy - 18}",
                        width: "44",
                        height: "36",
                        rx: "5",
                        fill: "rgba(245, 158, 11, 0.14)",
                        stroke: "#F59E0B",
                        "stroke-width": "1.4",
                        "stroke-dasharray": "4 3",
                    }
                    path {
                        d: "{bolt_d}",
                        fill: "none",
                        stroke: "#FBBF24",
                        "stroke-width": "2.4",
                        "stroke-linecap": "round",
                        "stroke-linejoin": "round",
                        class: "duel-anim-fasttrack-bolt",
                    }
                    circle {
                        r: "3.4",
                        fill: "#FEF9C3",
                        stroke: "#F59E0B",
                        "stroke-width": "1.3",
                        class: "duel-kinetic-only",
                        animateMotion {
                            path: "{bolt_d}",
                            dur: "1.1s",
                            repeat_count: "indefinite",
                        }
                    }
                }
            }
        }
        AuraRuleModifierKind::Unrespondable => rsx! {},
    }
}

fn render_unrespondable_medallion_svg(rule: &AuraRuleModifierOverlay) -> Element {
    let cx = rule.cx;
    let cy = rule.cy;
    let w = rule.rect.w;
    let h = rule.rect.h;
    let x = rule.rect.x;
    let y = rule.rect.y;
    let accent = rule.accent_color;

    rsx! {
        g {
            key: "{rule.key}",
            id: "aura-unrespondable-wave",
            class: "board-aura-unrespondable",
            g { class: "duel-anim-unrespondable-wave",
                rect {
                    x: "{x - 5}",
                    y: "{y - 5}",
                    width: "{w + 10}",
                    height: "{h + 10}",
                    rx: "14",
                    fill: "none",
                    stroke: "{accent}",
                    "stroke-width": "1.8",
                    opacity: "0.75",
                }
            }
            rect {
                x: "{x}",
                y: "{y}",
                width: "{w}",
                height: "{h}",
                rx: "10",
                fill: "rgba(15, 10, 24, 0.94)",
                stroke: "{accent}",
                "stroke-width": "1.8",
            }
            path {
                d: "M {x + 9} {cy - 1} V {cy - 5} A 3.5 3.5 0 0 1 {x + 16} {cy - 5} V {cy - 1}",
                fill: "none",
                stroke: "#FFE4E6",
                "stroke-width": "1.5",
            }
            rect {
                x: "{x + 7}",
                y: "{cy - 1}",
                width: "11",
                height: "8",
                rx: "2",
                fill: "{accent}",
            }
            text {
                x: "{cx + 11}",
                y: "{cy - 3}",
                "text-anchor": "middle",
                fill: "#FFE4E6",
                "font-size": "7.4",
                "font-weight": "900",
                "letter-spacing": "0.05em",
                "{rule.badge_text}"
            }
            text {
                x: "{cx + 11}",
                y: "{cy + 9}",
                "text-anchor": "middle",
                fill: "#FDA4AF",
                "font-size": "6.0",
                "font-weight": "700",
                "letter-spacing": "0.04em",
                "{rule.subtitle}"
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::duel_board::{
        BOARD_ZONE_SPECS, EMZ_SLOTS, OPP_LP_HUD, PHASE_STRIP_HUD, PLAYER_LP_HUD,
    };
    use ygo_psct_core::gist::{extract_card_gist, CardGist};
    use ygo_psct_core::types::{Attribute, CardData, CardDocument, CardType, Race};
    use ygo_psct_core::visualizer::VisualStep;

    fn compile_with_gist(
        name: &str,
        desc: &str,
        card_type: CardType,
    ) -> (CardDocument, CardGist, Vec<VisualStep>) {
        let doc = ygo_psct_core::compile_card_text(desc, Some(card_type), None);
        let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
        let card = CardData {
            id: 10000001,
            alias: 0,
            conditional_alias: None,
            name: name.to_string(),
            card_type,
            atk: 2500,
            def: 2000,
            level: 7,
            race: Race::empty(),
            attribute: Attribute::empty(),
            setcode: 0,
            desc: desc.to_string(),
            art: None,
            release_date: 0,
        };
        let gist = extract_card_gist(&card, &doc, &steps);
        (doc, gist, steps)
    }

    fn test_playmat_obstacles(chain_link_active: bool) -> Vec<BadgeRect> {
        let mut obs = Vec::new();
        obs.push(BadgeRect::new(143, 322, 68, 36));
        for emz in EMZ_SLOTS {
            obs.push(BadgeRect::new(emz.x, emz.y - 12, emz.w, emz.h + 14));
        }
        if chain_link_active {
            obs.push(BadgeRect::new(
                CHAIN_LINK_NODE_CX - 52,
                CHAIN_LINK_NODE_CY - 44,
                104,
                88,
            ));
        }
        for hud in [PLAYER_LP_HUD, OPP_LP_HUD, PHASE_STRIP_HUD] {
            obs.push(BadgeRect::new(hud.x, hud.y, hud.w, hud.h));
        }
        for spec in BOARD_ZONE_SPECS.iter() {
            obs.push(BadgeRect::new(spec.x, spec.rim_y, spec.w, spec.rim_h));
        }
        obs
    }

    #[test]
    fn ticket4_summary_items_match_count_helper() {
        let ct = CardType::TRAP | CardType::CONTINUOUS;
        let (doc, gist, steps) = compile_with_gist(
            "Anti-Spell Fragrance",
            "Both players must Set Spell Cards before activating them. If either player Sets a Spell Card, that Spell Card cannot be activated until their next turn.",
            ct,
        );
        let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
        let items = build_aura_summary_items(&aura);
        assert!(!items.is_empty());
        assert_eq!(items.len(), count_aura_summary_items(&aura));
    }

    #[test]
    fn ticket4_180_symmetry_and_collision_free_badge_invariants() {
        // 1. Exact 180° symmetry of locked slot centers for counts 1..=5
        for count in 1u8..=5 {
            let p_xs = locked_slot_xs(BoardSide::Player, count);
            let o_xs = locked_slot_xs(BoardSide::Opponent, count);
            assert_eq!(p_xs.len(), o_xs.len());
            for (&px, &ox) in p_xs.iter().zip(o_xs.iter()) {
                assert_eq!(
                    px + ox,
                    PLAYMAT_WIDTH,
                    "Locked slot X must be 180° symmetric for count={count}: {px} + {ox} != {PLAYMAT_WIDTH}"
                );
            }
        }

        // 2. Exact 180° symmetry of GY-Redirect intercept points
        let (pix, piy) = redirect_intercept_point(BoardSide::Player);
        let (oix, oiy) = redirect_intercept_point(BoardSide::Opponent);
        assert_eq!(pix + oix, PLAYMAT_WIDTH);
        assert_eq!(piy + oiy, PLAYMAT_HEIGHT);

        // 3. Stress-test simultaneous crowded auras under active Chain Link
        let mut crowded = BoardAuraState::default();
        crowded.upsert_shield(
            AuraProtectionKind::Unaffected,
            BoardSide::Player,
            DuelZone::MonsterZone,
        );
        crowded.upsert_shield(
            AuraProtectionKind::TargetImmune,
            BoardSide::Opponent,
            DuelZone::MonsterZone,
        );
        crowded.upsert_lock(
            AuraFloodgateKind::ZoneLock,
            BoardSide::Opponent,
            DuelZone::SpellTrapZone,
            false,
            2,
        );
        crowded.upsert_lock(
            AuraFloodgateKind::SummonLock,
            BoardSide::Player,
            DuelZone::ExtraDeck,
            true,
            0,
        );
        crowded.push_redirect(BoardSide::Player, AuraRedirectDest::Banished);
        crowded.push_redirect(BoardSide::Opponent, AuraRedirectDest::Banished);
        crowded.push_rule_modifier(AuraRuleModifierKind::Unrespondable);
        crowded.push_rule_modifier(AuraRuleModifierKind::ExtraNormalSummon);
        crowded.push_origin_beacon(SelfOriginKind::Hand);

        assert_eq!(
            build_aura_summary_items(&crowded).len(),
            count_aura_summary_items(&crowded)
        );

        let obstacles = test_playmat_obstacles(true);
        let mut placed = Vec::new();
        pre_reserve_aura_vfx_obstacles(&crowded, true, None, &mut placed);
        let geom = layout_board_aura_overlays(&crowded, true, None, &obstacles, &mut placed);

        let mut badge_rects: Vec<(&str, BadgeRect)> = Vec::new();
        for s in &geom.shields {
            if s.show_badge {
                badge_rects.push((
                    s.badge_text,
                    BadgeRect::from_center(s.badge_x, s.badge_y, s.badge_w, 18),
                ));
            }
        }
        for l in &geom.locks {
            if l.show_badge {
                badge_rects.push((
                    l.badge_text,
                    BadgeRect::from_center(l.badge_x, l.badge_y, l.badge_w, 18),
                ));
            }
        }
        for r in &geom.redirects {
            if r.show_badge {
                badge_rects.push((
                    r.badge_text,
                    BadgeRect::from_center(r.badge_x, r.badge_y, r.badge_w, 18),
                ));
            }
        }
        for m in &geom.rule_modifiers {
            if m.kind != AuraRuleModifierKind::Unrespondable {
                badge_rects.push((
                    m.badge_text,
                    BadgeRect::from_center(m.badge_x, m.badge_y, m.badge_w, 18),
                ));
            } else {
                assert_eq!(m.cx, 540);
                assert_eq!(m.cy, PLAYMAT_CENTER_Y);
            }
        }
        for b in &geom.origin_beacons {
            if b.show_badge {
                badge_rects.push((
                    b.badge_text,
                    BadgeRect::from_center(b.badge_x, b.badge_y, b.badge_w, 18),
                ));
            }
        }

        for (i, (label, r)) in badge_rects.iter().enumerate() {
            assert!(
                r.x >= 10
                    && r.x + r.w <= PLAYMAT_WIDTH - 10
                    && r.y >= 10
                    && r.y + r.h <= PLAYMAT_HEIGHT - 10,
                "Aura badge {label:?} clipped outside playmat: {r:?}"
            );
            for (_j, (other_label, other_r)) in badge_rects.iter().enumerate().skip(i + 1) {
                assert!(
                    !r.intersects(other_r, 0),
                    "Aura badges {label:?} ({r:?}) and {other_label:?} ({other_r:?}) overlapped!"
                );
            }
        }

        // 4. Audit rendered SVG VNode trees: never place both CSS `duel-anim-*` and SMIL `<animateTransform>` on the same element.
        fn audit_no_mixed_css_and_smil_transform(node: &dioxus::dioxus_core::VNode) {
            for root_idx in 0..node.template.roots.len() {
                audit_t_node(node, &node.template.roots[root_idx]);
            }
        }
        fn audit_t_node(
            vnode: &dioxus::dioxus_core::VNode,
            tn: &dioxus::dioxus_core::TemplateNode,
        ) {
            if let dioxus::dioxus_core::TemplateNode::Element {
                attrs, children, ..
            } = tn
            {
                let mut has_css_anim = false;
                for attr in *attrs {
                    if let dioxus::dioxus_core::TemplateAttribute::Static { name, value, .. } = attr
                    {
                        if *name == "class" && value.contains("duel-anim-") {
                            has_css_anim = true;
                        }
                    } else if let dioxus::dioxus_core::TemplateAttribute::Dynamic { id } = attr {
                        for dyn_attr in &*vnode.dynamic_attrs[*id] {
                            if dyn_attr.name == "class" {
                                if let dioxus::dioxus_core::AttributeValue::Text(t) =
                                    &dyn_attr.value
                                {
                                    if t.contains("duel-anim-") {
                                        has_css_anim = true;
                                    }
                                }
                            }
                        }
                    }
                }
                let has_direct_animate_transform = children.iter().any(|c| {
                    matches!(
                        c,
                        dioxus::dioxus_core::TemplateNode::Element {
                            tag: "animateTransform",
                            ..
                        }
                    )
                });
                assert!(
                    !(has_css_anim && has_direct_animate_transform),
                    "SVG element must never combine CSS duel-anim-* and SMIL <animateTransform> on the same node"
                );
                for ch in *children {
                    audit_t_node(vnode, ch);
                }
            } else if let dioxus::dioxus_core::TemplateNode::Dynamic { id } = tn {
                if let dioxus::dioxus_core::DynamicNode::Fragment(list) = &vnode.dynamic_nodes[*id]
                {
                    for child in list {
                        audit_no_mixed_css_and_smil_transform(child);
                    }
                }
            }
        }

        if let Ok(vnode) = render_aura_underlay_svg(&geom) {
            audit_no_mixed_css_and_smil_transform(&vnode);
        }
        if let Ok(vnode) = render_aura_foreground_svg(&geom) {
            audit_no_mixed_css_and_smil_transform(&vnode);
        }
    }

    #[test]
    fn ticket4_unrespondable_dual_crowded_and_trap_from_hand_geometry_invariants() {
        let cs = CenterStageOverlay {
            kind: crate::components::duel_board::CenterStageWidgetKind::CoinToss,
            cx: 540,
            cy: PLAYMAT_CENTER_Y,
            rect: BadgeRect::from_center(
                540,
                PLAYMAT_CENTER_Y,
                crate::components::duel_board::CHAIN_LINK_NODE_W,
                crate::components::duel_board::CHAIN_LINK_NODE_H,
            ),
            title: "COIN TOSS",
            subtitle: "HEADS / TAILS".to_string(),
            accent_color: "#FBBF24",
        };
        let mut unresp_aura = BoardAuraState::default();
        unresp_aura.push_rule_modifier(AuraRuleModifierKind::Unrespondable);
        let mut obstacles = test_playmat_obstacles(true);
        obstacles.push(cs.rect);
        let mut placed = Vec::new();
        pre_reserve_aura_vfx_obstacles(&unresp_aura, true, Some(&cs), &mut placed);
        let geom =
            layout_board_aura_overlays(&unresp_aura, true, Some(&cs), &obstacles, &mut placed);
        let m = geom
            .rule_modifiers
            .iter()
            .find(|r| r.kind == AuraRuleModifierKind::Unrespondable)
            .expect("Unrespondable overlay must be laid out");

        let opp_mz = board_zone_spec(BoardSide::Opponent, DuelZone::MonsterZone);
        let player_mz = board_zone_spec(BoardSide::Player, DuelZone::MonsterZone);
        let opp_ban = board_zone_spec(BoardSide::Opponent, DuelZone::Banished);
        let must_clear: [(&str, BadgeRect); 8] = [
            (
                "OPP_MONSTER_SPEC",
                BadgeRect::new(opp_mz.x, opp_mz.y, opp_mz.w, opp_mz.h),
            ),
            (
                "PLAYER_MONSTER_SPEC",
                BadgeRect::new(player_mz.x, player_mz.y, player_mz.w, player_mz.h),
            ),
            (
                "OPP_BANISHED",
                BadgeRect::new(opp_ban.x, opp_ban.y, opp_ban.w, opp_ban.h),
            ),
            ("BATTLE_LINE", BadgeRect::new(143, 322, 68, 36)),
            (
                "EMZ_LEFT",
                BadgeRect::new(
                    EMZ_SLOTS[0].x,
                    EMZ_SLOTS[0].y - 12,
                    EMZ_SLOTS[0].w,
                    EMZ_SLOTS[0].h + 14,
                ),
            ),
            (
                "EMZ_RIGHT",
                BadgeRect::new(
                    EMZ_SLOTS[1].x,
                    EMZ_SLOTS[1].y - 12,
                    EMZ_SLOTS[1].w,
                    EMZ_SLOTS[1].h + 14,
                ),
            ),
            (
                "CHAIN_LINK_NODE",
                BadgeRect::new(CHAIN_LINK_NODE_CX - 52, CHAIN_LINK_NODE_CY - 44, 104, 88),
            ),
            ("CENTER_STAGE", cs.rect),
        ];
        for (name, obs_rect) in must_clear {
            assert!(
                !m.rect.intersects(&obs_rect, 0),
                "Unrespondable medallion ({:?}) overlapped {name} ({obs_rect:?})!",
                m.rect
            );
        }

        let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
        let hand = board_zone_spec(BoardSide::Player, DuelZone::Hand);
        for (name, desc, ct, expected_kind) in [
            (
                "Red Reboot",
                "When your opponent activates a Trap Card: Negate the activation, and if you do, Set that card face-down, then they can Set 1 other Trap directly from their Deck. For the rest of this turn after this card resolves, your opponent cannot activate Trap Cards. You can activate this card from your hand by paying half your LP.",
                CardType::TRAP | CardType::COUNTER,
                AuraRuleModifierKind::TrapFromHand,
            ),
            (
                "Traptrix Holeutea",
                "You can activate this card the turn it was Set, by discarding 1 Normal Trap. Special Summon this card in Defense Position as a Normal Monster (Plant/EARTH/Level 4/ATK 400/DEF 2400). (This card is NOT treated as a Trap.) You can banish this card from your GY, then target 1 \"Traptrix\" monster in your GY; Special Summon it. You can only use 1 \"Traptrix Holeutea\" effect per turn, and only once that turn.",
                CardType::TRAP,
                AuraRuleModifierKind::TrapSetTurn,
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            let obs = test_playmat_obstacles(false);
            let mut placed_trap = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed_trap);
            let g = layout_board_aura_overlays(&aura, false, None, &obs, &mut placed_trap);
            let rule_ov = g
                .rule_modifiers
                .iter()
                .find(|r| r.kind == expected_kind)
                .unwrap_or_else(|| panic!("{name} must lay out {expected_kind:?}"));
            let badge_rect =
                BadgeRect::from_center(rule_ov.badge_x, rule_ov.badge_y, rule_ov.badge_w, 18);
            assert!(
                badge_rect.y >= st.slot_body_y && badge_rect.y + badge_rect.h <= hand.y,
                "{name} {expected_kind:?} badge ({badge_rect:?}) drifted outside S/T..Hand band"
            );
            for ob in &obs {
                assert!(
                    !badge_rect.intersects(ob, 0),
                    "{name} {expected_kind:?} badge ({badge_rect:?}) collided with obstacle ({ob:?})"
                );
            }
        }
    }

    #[test]
    fn ticket4_asymmetric_shield_badges_render_distinct_labels_without_collision() {
        // 1. Number F0: Utopic Future
        {
            let ct = CardType::MONSTER | CardType::EFFECT | CardType::XYZ;
            let (doc, gist, steps) = compile_with_gist(
                "Number F0: Utopic Future",
                "2 Xyz Monsters with the same Rank, except \"Number\" monsters\n(This card's original Rank is always treated as 1.)\nCannot be destroyed by battle, and neither player takes any battle damage from attacks involving this card. At the end of the Damage Step, if this card battled an opponent's monster: You can take control of that opponent's monster until the end of the Battle Phase. If this face-up card on the field would be destroyed by a card effect, you can detach 1 material from this card instead.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (1, 1));
            let obstacles = test_playmat_obstacles(false);
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);

            let player_sh = geom
                .shields
                .iter()
                .find(|s| s.side == BoardSide::Player && s.zone == DuelZone::MonsterZone)
                .expect("Number F0 Step 2 must lay out Player MonsterZone shield");
            let opp_sh = geom
                .shields
                .iter()
                .find(|s| s.side == BoardSide::Opponent && s.zone == DuelZone::MonsterZone)
                .expect("Number F0 Step 2 must lay out Opponent MonsterZone shield");

            assert_eq!(player_sh.badge_text, "DESTROY REPLACE");
            assert_eq!(opp_sh.badge_text, "DMG SHIELD");
            assert!(player_sh.show_badge);
            assert!(opp_sh.show_badge);

            let p_rect =
                BadgeRect::from_center(player_sh.badge_x, player_sh.badge_y, player_sh.badge_w, 18);
            let o_rect = BadgeRect::from_center(opp_sh.badge_x, opp_sh.badge_y, opp_sh.badge_w, 18);
            assert!(!p_rect.intersects(&o_rect, 0));
            for (label, r) in [("DESTROY REPLACE", p_rect), ("DMG SHIELD", o_rect)] {
                assert!(
                    r.x >= 10
                        && r.x + r.w <= PLAYMAT_WIDTH - 10
                        && r.y >= 10
                        && r.y + r.h <= PLAYMAT_HEIGHT - 10,
                    "{label} badge ({r:?}) clipped outside playmat"
                );
                for ob in &obstacles {
                    assert!(!r.intersects(ob, 0));
                }
            }
        }

        // 2. Dragon Shield
        {
            let ct = CardType::SPELL | CardType::EQUIP;
            let (doc, gist, steps) = compile_with_gist(
                "Dragon Shield",
                "Equip only to a Dragon-Type monster. It cannot be destroyed by battle or by card effects. Neither player takes any battle damage from attacks involving it.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let obstacles = test_playmat_obstacles(false);
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);

            let player_sh = geom
                .shields
                .iter()
                .find(|s| s.side == BoardSide::Player && s.zone == DuelZone::MonsterZone)
                .expect("Dragon Shield must lay out Player MonsterZone shield");
            let opp_sh = geom
                .shields
                .iter()
                .find(|s| s.side == BoardSide::Opponent && s.zone == DuelZone::MonsterZone)
                .expect("Dragon Shield must lay out Opponent MonsterZone shield");
            assert_ne!(player_sh.badge_text, opp_sh.badge_text);
            assert!(player_sh.show_badge);
            assert!(opp_sh.show_badge);
        }

        // 3. Magical Mid-Breaker Field symmetric dedup control
        {
            let ct = CardType::SPELL | CardType::FIELD;
            let (doc, gist, steps) = compile_with_gist(
                "Magical Mid-Breaker Field",
                "Activate this card at the start of your Main Phase 1 or 2. During each player's Main Phase 1, monsters on the field cannot be destroyed by their opponent's card effects, also neither player can target monsters their opponent controls. You cannot activate or Set Field Spell Cards.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let obstacles = test_playmat_obstacles(false);
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);

            let player_sh = geom
                .shields
                .iter()
                .find(|s| s.side == BoardSide::Player && s.zone == DuelZone::MonsterZone)
                .expect("Magical Mid-Breaker Field must lay out Player MonsterZone shield");
            let opp_sh = geom
                .shields
                .iter()
                .find(|s| s.side == BoardSide::Opponent && s.zone == DuelZone::MonsterZone)
                .expect("Magical Mid-Breaker Field must lay out Opponent MonsterZone shield");
            assert_eq!(player_sh.badge_text, opp_sh.badge_text);
            assert!(player_sh.show_badge);
            assert!(!opp_sh.show_badge);
        }
    }

    #[test]
    fn ticket4_shield_crest_obstacles_prevent_shield_and_step_badge_occlusion() {
        struct ShieldCrestCase {
            name: &'static str,
            desc: &'static str,
            ct: CardType,
            range: (usize, usize),
            step_badge_label: Option<&'static str>,
        }
        let cases = [
            ShieldCrestCase {
                name: "Mound of the Bound Creator",
                desc: "Level 10 or higher monsters on the field cannot be targeted or destroyed by card effects. If a Level 10 or higher monster destroys a monster by battle and sends it to the GY: The player who controlled the destroyed monster takes 1000 damage. When this card on the field is destroyed by card effect and sent to the GY: You can add 1 DIVINE monster from your Deck to your hand.",
                ct: CardType::SPELL | CardType::FIELD,
                range: (0, 1),
                step_badge_label: Some("Effect: Burn 1000"),
            },
            ShieldCrestCase {
                name: "March of the Monarchs",
                desc: "Tribute Summoned monsters you control cannot be targeted by, or destroyed by, card effects. You cannot Special Summon monsters from the Extra Deck.",
                ct: CardType::SPELL | CardType::CONTINUOUS,
                range: (0, 0),
                step_badge_label: None,
            },
            ShieldCrestCase {
                name: "Number F0: Utopic Future",
                desc: "2 Xyz Monsters with the same Rank, except \"Number\" monsters\n(This card's original Rank is always treated as 1.)\nCannot be destroyed by battle, and neither player takes any battle damage from attacks involving this card. At the end of the Damage Step, if this card battled an opponent's monster: You can take control of that opponent's monster until the end of the Battle Phase. If this face-up card on the field would be destroyed by a card effect, you can detach 1 material from this card instead.",
                ct: CardType::MONSTER | CardType::EFFECT | CardType::XYZ,
                range: (1, 1),
                step_badge_label: Some("Effect: Take Control"),
            },
            ShieldCrestCase {
                name: "Magical Mid-Breaker Field",
                desc: "Activate this card at the start of your Main Phase 1 or 2. During each player's Main Phase 1, monsters on the field cannot be destroyed by their opponent's card effects, also neither player can target monsters their opponent controls. You cannot activate or Set Field Spell Cards.",
                ct: CardType::SPELL | CardType::FIELD,
                range: (0, 0),
                step_badge_label: None,
            },
            ShieldCrestCase {
                name: "Dragon Shield",
                desc: "Equip only to a Dragon-Type monster. It cannot be destroyed by battle or by card effects. Neither player takes any battle damage from attacks involving it.",
                ct: CardType::SPELL | CardType::EQUIP,
                range: (0, 0),
                step_badge_label: None,
            },
        ];

        for ShieldCrestCase {
            name,
            desc,
            ct,
            range,
            step_badge_label,
        } in cases
        {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
            assert!(!aura.shields.is_empty());

            let obstacles = test_playmat_obstacles(false);
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);

            let mut step_badge_rects: Vec<(String, BadgeRect)> = Vec::new();
            if let Some(step_label) = step_badge_label {
                let step_bw = compute_floating_badge_width(step_label);
                for sh in &aura.shields {
                    let (cx, cy) = shield_crest_center(sh.side, sh.zone);
                    let (bx, by) =
                        resolve_collision_free_badge_pos(cx, cy, step_bw, 18, &obstacles, &placed);
                    let r = BadgeRect::from_center(bx, by, step_bw, 18);
                    placed.push(r);
                    step_badge_rects.push((format!("{step_label} ({:?})", sh.side), r));
                }
            }

            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);

            let crest_rects: Vec<(BoardSide, DuelZone, BadgeRect, BadgeRect)> = geom
                .shields
                .iter()
                .map(|sh| {
                    let (mid_x, crest_y) = shield_crest_center(sh.side, sh.zone);
                    (
                        sh.side,
                        sh.zone,
                        BadgeRect::from_center(mid_x, crest_y, 22, 24),
                        BadgeRect::from_center(mid_x, crest_y, 26, 26),
                    )
                })
                .collect();

            for sh in geom.shields.iter().filter(|s| s.show_badge) {
                let badge_rect = BadgeRect::from_center(sh.badge_x, sh.badge_y, sh.badge_w, 18);
                let spec = board_zone_spec(sh.side, sh.zone);
                if spec.slot_count == 5 {
                    assert!(
                        badge_rect.x >= spec.x
                            && badge_rect.x + badge_rect.w <= spec.x + spec.w
                            && badge_rect.y >= spec.slot_body_y
                            && badge_rect.y + badge_rect.h <= spec.slot_body_y + spec.slot_body_h,
                        "{name} shield badge escaped its 5-slot zone body"
                    );
                }
                for &(c_side, c_zone, poly_rect, reserved_rect) in &crest_rects {
                    assert!(
                        !badge_rect.intersects(&poly_rect, 0)
                            && !badge_rect.intersects(&reserved_rect, 0),
                        "{name} shield badge overlapped {c_side:?} {c_zone:?} crest"
                    );
                }
                for ob in &obstacles {
                    assert!(!badge_rect.intersects(ob, 0));
                }
            }

            for (step_label, step_rect) in &step_badge_rects {
                for &(_, _, poly_rect, reserved_rect) in &crest_rects {
                    assert!(
                        !step_rect.intersects(&poly_rect, 0)
                            && !step_rect.intersects(&reserved_rect, 0),
                        "{name} step badge {step_label:?} overlapped Aegis crest"
                    );
                }
            }

            for lk in geom.locks.iter().filter(|l| l.show_badge) {
                let lock_rect = BadgeRect::from_center(lk.badge_x, lk.badge_y, lk.badge_w, 18);
                for &(_, _, poly_rect, reserved_rect) in &crest_rects {
                    assert!(
                        !lock_rect.intersects(&poly_rect, 0)
                            && !lock_rect.intersects(&reserved_rect, 0),
                        "{name} lock badge overlapped Aegis crest"
                    );
                }
            }
        }
    }

    #[test]
    fn ticket4_lock_padlock_obstacles_prevent_step_and_aura_badge_occlusion() {
        struct LockCase {
            name: &'static str,
            desc: &'static str,
            ct: CardType,
            step_badge_label: &'static str,
        }

        let cases = [
            LockCase {
                name: "Artifact Lancea",
                desc: "You can Set this card from your hand to your Spell & Trap Zone as a Spell. During your opponent's turn, if this Set card in the Spell & Trap Zone is destroyed and sent to your GY: Special Summon it. During your opponent's turn (Quick Effect): You can Tribute this card from your hand or face-up field; neither player can banish cards for the rest of this turn.",
                ct: CardType::MONSTER | CardType::EFFECT,
                step_badge_label: "Effect: Special Summon",
            },
            LockCase {
                name: "S:P Little Knight",
                desc: "2 Effect Monsters\nIf this card is Link Summoned using a Fusion, Synchro, Xyz, or Link Monster as material: You can target 1 card on the field or in either GY; banish it, also your monsters cannot attack directly for the rest of this turn. When your opponent activates a card or effect (Quick Effect): You can target 2 face-up monsters on the field, including a monster you control; banish both until the End Phase. You can only use each effect of \"S:P Little Knight\" once per turn.",
                ct: CardType::MONSTER | CardType::EFFECT | CardType::LINK,
                step_badge_label: "Cost: Target",
            },
            LockCase {
                name: "Mystic Mine",
                desc: "If your opponent controls more monsters than you do, your opponent cannot activate monster effects or declare an attack. If you control more monsters than your opponent does, you cannot activate monster effects or declare an attack. Once per turn, during the End Phase, if both players control the same number of monsters: Destroy this card.",
                ct: CardType::SPELL | CardType::FIELD,
                step_badge_label: "Effect: Destroy (OR)",
            },
            LockCase {
                name: "Vanity's Emptiness",
                desc: "Neither player can Special Summon monsters. If a card is sent from the Deck or the field to your Graveyard: Destroy this card.",
                ct: CardType::TRAP | CardType::CONTINUOUS,
                step_badge_label: "Effect: Destroy (OR)",
            },
            LockCase {
                name: "Kashtira Shangri-Ira",
                desc: "2+ Level 7 monsters\nDuring each Standby Phase: You can Special Summon 1 \"Kashtira\" monster from your Deck. You can only use the previous effect of \"Kashtira Shangri-Ira\" once per turn. Each time a card(s) your opponent owns and possesses is banished face-down (except during the Damage Step): You can choose 1 unused Main Monster Zone or Spell & Trap Zone; it cannot be used while this monster is face-up on the field. If this card on the field would be destroyed by battle or card effect, you can detach 1 material from this card instead.",
                ct: CardType::MONSTER | CardType::EFFECT | CardType::XYZ,
                step_badge_label: "Effect: Special Summon",
            },
        ];

        for LockCase {
            name,
            desc,
            ct,
            step_badge_label,
        } in cases
        {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            assert!(!steps.is_empty());
            let mut saw_lock = false;
            let step_bw = compute_floating_badge_width(step_badge_label);

            for step_idx in 0..steps.len() {
                let aura = extract_board_aura_state(
                    Some(&doc),
                    Some(&gist),
                    &steps,
                    Some(ct),
                    (step_idx, 1),
                );
                if aura.locks.is_empty() {
                    continue;
                }
                saw_lock = true;

                let obstacles = test_playmat_obstacles(false);
                let mut placed = Vec::new();
                pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);

                let mut padlock_rects: Vec<(String, BadgeRect)> = Vec::new();
                for (lk_idx, lk) in aura.locks.iter().enumerate() {
                    if lk.kind == AuraFloodgateKind::ZoneLock {
                        let spec = board_zone_spec(lk.side, lk.zone);
                        for sx in locked_slot_xs(lk.side, lk.locked_slot_count.max(1)) {
                            let r = BadgeRect::from_center(sx, spec.slot_cy, 22, 22);
                            assert!(placed.contains(&r));
                            padlock_rects.push((format!("zone-lock-{lk_idx}@{sx}"), r));
                        }
                    } else {
                        let (px, py) = lock_padlock_center(lk.side, lk.zone);
                        let r = BadgeRect::from_center(px, py, 22, 22);
                        assert!(placed.contains(&r));
                        padlock_rects
                            .push((format!("lock-{lk_idx}({:?},{:?})", lk.side, lk.zone), r));
                    }
                }

                let mut all_badges: Vec<(String, BadgeRect)> = Vec::new();
                for (pad_label, pad_rect) in &padlock_rects {
                    let cx = pad_rect.x + pad_rect.w / 2;
                    let cy = pad_rect.y + pad_rect.h / 2;
                    let (bx, by) =
                        resolve_collision_free_badge_pos(cx, cy, step_bw, 18, &obstacles, &placed);
                    let r = BadgeRect::from_center(bx, by, step_bw, 18);
                    placed.push(r);
                    all_badges.push((format!("step({step_badge_label})@{pad_label}"), r));
                }

                let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);
                for sh in geom.shields.iter().filter(|s| s.show_badge) {
                    all_badges.push((
                        format!("shield({})", sh.badge_text),
                        BadgeRect::from_center(sh.badge_x, sh.badge_y, sh.badge_w, 18),
                    ));
                }
                for lk in geom.locks.iter().filter(|l| l.show_badge) {
                    all_badges.push((
                        format!("lock({})", lk.badge_text),
                        BadgeRect::from_center(lk.badge_x, lk.badge_y, lk.badge_w, 18),
                    ));
                }
                for rd in geom.redirects.iter().filter(|r| r.show_badge) {
                    all_badges.push((
                        format!("redirect({})", rd.badge_text),
                        BadgeRect::from_center(rd.badge_x, rd.badge_y, rd.badge_w, 18),
                    ));
                }
                for rm in &geom.rule_modifiers {
                    if rm.kind != AuraRuleModifierKind::Unrespondable {
                        all_badges.push((
                            format!("rule({})", rm.badge_text),
                            BadgeRect::from_center(rm.badge_x, rm.badge_y, rm.badge_w, 18),
                        ));
                    }
                }
                for ob in geom.origin_beacons.iter().filter(|o| o.show_badge) {
                    all_badges.push((
                        format!("origin({})", ob.badge_text),
                        BadgeRect::from_center(ob.badge_x, ob.badge_y, ob.badge_w, 18),
                    ));
                }

                for (badge_label, badge_rect) in &all_badges {
                    for (pad_label, pad_rect) in &padlock_rects {
                        assert!(
                            !badge_rect.intersects(pad_rect, 0),
                            "{name} step {step_idx}: badge {badge_label:?} overlapped padlock {pad_label:?}"
                        );
                    }
                }
            }

            assert!(saw_lock);
        }
    }

    #[test]
    fn ticket4_origin_beacon_core_obstacles_prevent_origin_and_step_badge_occlusion() {
        // 1. Infinite Impermanence
        {
            let ct = CardType::TRAP;
            let desc = "Target 1 face-up monster your opponent controls; negate its effects (until the end of this turn), then, if this card was Set before activation and is on the field at resolution, for the rest of this turn all other Spell/Trap effects in this column are negated. If you control no cards, you can activate this card from your hand.";
            let (doc, gist, steps) = compile_with_gist("Infinite Impermanence", desc, ct);
            assert!(!steps.is_empty());
            let hand_spec = board_zone_spec(BoardSide::Player, DuelZone::Hand);
            let hand_core_rect =
                BadgeRect::from_center(hand_spec.x + hand_spec.w / 2, hand_spec.slot_cy, 18, 18);
            let mut saw_hand_origin = false;

            for step_idx in 0..steps.len() {
                let aura = extract_board_aura_state(
                    Some(&doc),
                    Some(&gist),
                    &steps,
                    Some(ct),
                    (step_idx, 1),
                );
                let obstacles = test_playmat_obstacles(false);
                let mut placed = Vec::new();
                pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);

                if aura.origin_beacons.contains(&SelfOriginKind::Hand) {
                    saw_hand_origin = true;
                    assert!(placed.contains(&hand_core_rect));
                }

                let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);
                let origin_core_rects: Vec<(DuelZone, BadgeRect)> = geom
                    .origin_beacons
                    .iter()
                    .map(|b| (b.zone, BadgeRect::from_center(b.cx, b.cy, 18, 18)))
                    .collect();

                let mut badges: Vec<(String, BadgeRect)> = Vec::new();
                for ob in geom.origin_beacons.iter().filter(|o| o.show_badge) {
                    badges.push((
                        ob.badge_text.to_string(),
                        BadgeRect::from_center(ob.badge_x, ob.badge_y, ob.badge_w, 18),
                    ));
                }
                for rm in &geom.rule_modifiers {
                    if rm.kind != AuraRuleModifierKind::Unrespondable {
                        badges.push((
                            rm.badge_text.to_string(),
                            BadgeRect::from_center(rm.badge_x, rm.badge_y, rm.badge_w, 18),
                        ));
                    }
                }
                for sh in geom.shields.iter().filter(|s| s.show_badge) {
                    badges.push((
                        sh.badge_text.to_string(),
                        BadgeRect::from_center(sh.badge_x, sh.badge_y, sh.badge_w, 18),
                    ));
                }
                for lk in geom.locks.iter().filter(|l| l.show_badge) {
                    badges.push((
                        lk.badge_text.to_string(),
                        BadgeRect::from_center(lk.badge_x, lk.badge_y, lk.badge_w, 18),
                    ));
                }

                for (badge_label, badge_rect) in &badges {
                    for &(zone, core_rect) in &origin_core_rects {
                        assert!(
                            !badge_rect.intersects(&core_rect, 0),
                            "Infinite Impermanence step {step_idx}: badge {badge_label:?} overlapped {zone:?} core"
                        );
                    }
                    for ob in &obstacles {
                        assert!(!badge_rect.intersects(ob, 0));
                    }
                }
            }

            assert!(saw_hand_origin);
        }

        // 2. GY origin beacon (Labrynth Cooclock Effect 2)
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let desc = "(Quick Effect): You can discard this card; this turn, you can activate 1 Normal Trap Card that was Set this turn, if you control a \"Labrynth\" monster. If a card(s) is sent from your hand to the GY to activate your Normal Trap Card or your \"Labrynth\" card or effect, except \"Labrynth Cooclock\", while this card is in your GY (except during the Damage Step): You can add this card to your hand or Special Summon it. You can only use each effect of \"Labrynth Cooclock\" once per turn.";
            let (doc, gist, steps) = compile_with_gist("Labrynth Cooclock", desc, ct);
            let last_idx = steps.len().saturating_sub(1);
            let aura =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (last_idx, 1));
            assert!(aura.origin_beacons.contains(&SelfOriginKind::Gy));

            let obstacles = test_playmat_obstacles(false);
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);

            let gy_beacon = geom
                .origin_beacons
                .iter()
                .find(|b| b.zone == DuelZone::GY)
                .expect("Labrynth Cooclock GY step must lay out GY origin beacon");
            let gy_core = BadgeRect::from_center(gy_beacon.cx, gy_beacon.cy, 18, 18);
            let gy_pill =
                BadgeRect::from_center(gy_beacon.badge_x, gy_beacon.badge_y, gy_beacon.badge_w, 18);
            assert!(!gy_pill.intersects(&gy_core, 0));
        }
    }
}
