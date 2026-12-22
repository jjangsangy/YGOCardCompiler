use crate::components::duel_board::{
    board_zone_spec, compute_floating_badge_width, emz_slot_for_side,
    resolve_collision_free_badge_pos, smil_begin, smil_repeat_count, BadgeRect, BoardZoneSpec,
    CenterStageOverlay, EmzSlotSpec, CARD_SLOT_H, CARD_SLOT_W, CHAIN_LINK_NODE_CX,
    CHAIN_LINK_NODE_CY, EMZ_SLOTS, FLANK_CARD_H, FLANK_CARD_W, PLAYER_5SLOT_X, PLAYMAT_CENTER_X,
    PLAYMAT_CENTER_Y, PLAYMAT_HEIGHT, PLAYMAT_WIDTH,
};
use dioxus::prelude::*;
use std::borrow::Cow;
use ygo_psct_core::visualizer::{
    DuelPhase, DuelZone, DurationExpirySpec, PhaseTurnOwner, TurnOffset,
};

// Re-export pure domain types & semantic extractors from `ygo-psct-core` so callers stay clean.
pub use ygo_psct_core::board_aura::{
    extract_board_aura_state, extract_board_aura_state_for_effect,
    extract_board_aura_state_for_effect_with_bullet, extract_board_aura_state_with_link_markers,
    extract_modal_branch_group, extract_modal_branch_groups, protection_bit, AuraFloodgateKind,
    AuraLockSpec, AuraProtectionKind, AuraRedirectDest, AuraRedirectSpec, AuraRuleModifierKind,
    AuraScope, AuraShieldSpec, AuraShieldTarget, BoardAuraState, BoardSide, ModalBranchGroup,
    ModalBranchMode, ModalBranchOption, SelfOriginKind,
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
    pub title: std::borrow::Cow<'static, str>,
    pub detail: std::borrow::Cow<'static, str>,
    pub zone_tag: String,
    /// Concise scope-aware chip copy rendered in `#board-aura-status-bar` (e.g.
    /// `"Can't Target • Destroy"`, `"+1 Normal Summon"`, `"0 Damage (Your LP)"`).
    pub chip_label: String,
}

/// Laid-out SVG geometry for a single protection shield dome (or compact single-card shield frame).
#[derive(Debug, Clone, PartialEq)]
pub struct AuraShieldOverlay {
    pub key: String,
    pub kind: AuraProtectionKind,
    pub side: BoardSide,
    pub zone: DuelZone,
    pub scope: AuraScope,
    pub on_emz: bool,
    pub is_temporary: bool,
    pub accent_color: &'static str,
    pub badge_x: i32,
    pub badge_y: i32,
    pub badge_w: i32,
    pub badge_text: &'static str,
    pub show_badge: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuraLockOverlay {
    pub key: String,
    pub kind: AuraFloodgateKind,
    pub side: BoardSide,
    pub zone: DuelZone,
    pub scope: AuraScope,
    pub on_emz: bool,
    pub is_self_lock: bool,
    pub is_temporary: bool,
    pub show_clock_pip: bool,
    pub emblem_slot_idx: u8,
    pub locked_slots: Vec<i32>,
    pub accent_color: &'static str,
    pub badge_x: i32,
    pub badge_y: i32,
    pub badge_w: i32,
    pub badge_text: &'static str,
    pub show_badge: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuraRedirectOverlay {
    pub key: String,
    pub dest: AuraRedirectDest,
    pub is_temporary: bool,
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuraRuleModifierOverlay {
    pub key: String,
    pub kind: AuraRuleModifierKind,
    pub is_temporary: bool,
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
    /// `[player_lp_shielded, opp_lp_shielded]` for `AuraShieldTarget::PlayerLp` damage prevention.
    pub lp_shields: [bool; 2],
}

impl BoardAuraGeometry {
    #[inline]
    pub fn has_any(&self) -> bool {
        !self.shields.is_empty()
            || !self.locks.is_empty()
            || !self.redirects.is_empty()
            || !self.rule_modifiers.is_empty()
            || !self.origin_beacons.is_empty()
            || self.lp_shields[0]
            || self.lp_shields[1]
    }
}

#[inline]
const fn protection_short_badge(kind: AuraProtectionKind) -> &'static str {
    match kind {
        AuraProtectionKind::Unaffected => "UNAFFECTED",
        AuraProtectionKind::TargetImmune => "NO TARGET",
        AuraProtectionKind::DestructionImmune => "NO EFFECT DESTROY",
        AuraProtectionKind::BattleIndestructible => "NO BATTLE DESTROY",
        AuraProtectionKind::AttackTargetImmune => "NO ATK TARGET",
        AuraProtectionKind::BanishImmune => "NO BANISH",
        AuraProtectionKind::TributeImmune => "NO TRIBUTE",
        AuraProtectionKind::ControlSwitchImmune => "NO CTRL SWITCH",
        AuraProtectionKind::DestructionReplacement => "DESTROY REPLACE",
        AuraProtectionKind::DamagePrevention => "0 DMG",
    }
}

#[inline]
const fn protection_accent_color(kind: AuraProtectionKind) -> &'static str {
    match kind {
        AuraProtectionKind::Unaffected => "#C084FC",
        AuraProtectionKind::TargetImmune => "#38BDF8",
        AuraProtectionKind::DestructionImmune => "#10B981",
        AuraProtectionKind::BattleIndestructible => "#60A5FA",
        AuraProtectionKind::AttackTargetImmune => "#22D3EE",
        AuraProtectionKind::BanishImmune => "#A78BFA",
        AuraProtectionKind::TributeImmune => "#F59E0B",
        AuraProtectionKind::ControlSwitchImmune => "#E879F9",
        AuraProtectionKind::DestructionReplacement => "#FBBF24",
        AuraProtectionKind::DamagePrevention => "#2DD4BF",
    }
}

#[inline]
const fn combined_protection_badge(primary: AuraProtectionKind, mask: u16) -> &'static str {
    let has_target = (mask & protection_bit(AuraProtectionKind::TargetImmune)) != 0;
    let has_destroy = (mask & protection_bit(AuraProtectionKind::DestructionImmune)) != 0;
    let has_battle = (mask & protection_bit(AuraProtectionKind::BattleIndestructible)) != 0;
    let has_atk_target = (mask & protection_bit(AuraProtectionKind::AttackTargetImmune)) != 0;
    let has_banish = (mask & protection_bit(AuraProtectionKind::BanishImmune)) != 0;
    let has_tribute = (mask & protection_bit(AuraProtectionKind::TributeImmune)) != 0;
    let has_ctrl = (mask & protection_bit(AuraProtectionKind::ControlSwitchImmune)) != 0;
    let has_unaffected = (mask & protection_bit(AuraProtectionKind::Unaffected)) != 0;
    let has_replace = (mask & protection_bit(AuraProtectionKind::DestructionReplacement)) != 0;

    if has_unaffected {
        "UNAFFECTED"
    } else if has_target && has_destroy && has_battle {
        "NO TARGET • DESTROY • BATTLE"
    } else if has_target && has_destroy && has_atk_target {
        "NO TARGET • DESTROY • ATK"
    } else if has_target && has_destroy {
        "NO TARGET • DESTROY"
    } else if has_target && has_tribute {
        "NO TARGET • TRIBUTE"
    } else if has_destroy && has_tribute {
        "NO DESTROY • TRIBUTE"
    } else if has_destroy && has_banish {
        "NO DESTROY • BANISH"
    } else if has_target && has_banish {
        "NO TARGET • BANISH"
    } else if has_target && has_atk_target {
        "NO TARGET • ATK"
    } else if has_destroy && has_atk_target {
        "NO DESTROY • ATK"
    } else if has_battle && has_atk_target {
        "NO BATTLE • ATK"
    } else if has_target && has_battle {
        "NO TARGET • BATTLE"
    } else if has_destroy && has_battle {
        "NO BATTLE • EFFECT"
    } else if has_battle && has_tribute {
        "NO BATTLE • TRIBUTE"
    } else if has_tribute && has_banish {
        "NO TRIBUTE • BANISH"
    } else if has_battle && has_banish {
        "NO BATTLE • BANISH"
    } else if has_target && has_ctrl {
        "NO TARGET • CTRL"
    } else if has_destroy && has_ctrl {
        "NO DESTROY • CTRL"
    } else if has_battle && has_ctrl {
        "NO BATTLE • CTRL"
    } else if has_tribute && has_ctrl {
        "NO TRIBUTE • CTRL"
    } else if has_banish && has_ctrl {
        "NO BANISH • CTRL"
    } else if has_atk_target && has_ctrl {
        "NO ATK • CTRL"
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
        AuraFloodgateKind::EffectNegate => "EFFECTS NEGATED",
        AuraFloodgateKind::BanishLock => "NO BANISH",
        AuraFloodgateKind::AttackLock => "NO ATTACK",
        AuraFloodgateKind::MaterialLock => "NO MATERIAL",
        AuraFloodgateKind::GenericFloodgate => "FLOODGATE",
    }
}

#[inline]
pub const fn lock_badge_label(lk: &AuraLockSpec) -> &'static str {
    if lk.is_self_lock {
        if matches!(lk.scope, AuraScope::SingleCard) {
            match lk.kind {
                AuraFloodgateKind::AttackLock => "NO ATTACK",
                AuraFloodgateKind::MaterialLock => "NO MATERIAL",
                AuraFloodgateKind::SummonLock => "NO SUMMON",
                AuraFloodgateKind::ActivationLock => "NO ACTIVATE",
                AuraFloodgateKind::EffectNegate => "NEGATED",
                AuraFloodgateKind::BanishLock => "NO BANISH",
                AuraFloodgateKind::ZoneLock | AuraFloodgateKind::GenericFloodgate => "LOCKED",
            }
        } else {
            match lk.kind {
                AuraFloodgateKind::SummonLock => "SELF: NO SUMMON",
                AuraFloodgateKind::AttackLock => "SELF: NO ATTACK",
                AuraFloodgateKind::ActivationLock => "SELF: NO ACTIVATE",
                AuraFloodgateKind::EffectNegate => "SELF: NEGATED",
                AuraFloodgateKind::BanishLock => "SELF: NO BANISH",
                AuraFloodgateKind::MaterialLock => "SELF: NO MATERIAL",
                AuraFloodgateKind::ZoneLock | AuraFloodgateKind::GenericFloodgate => "SELF LOCK",
            }
        }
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
        SelfOriginKind::Hand => "FROM HAND",
        SelfOriginKind::Gy => "FROM GY",
        SelfOriginKind::Banished => "FROM BANISH",
        SelfOriginKind::Deck => "FROM DECK",
        SelfOriginKind::ExtraDeck => "FROM EXTRA",
        SelfOriginKind::Field => "FROM FIELD",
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
        if zone == DuelZone::Banished {
            "Both Banished Zones".to_string()
        } else {
            format!("Both {z}s")
        }
    } else if sides.first() == Some(&BoardSide::Opponent) {
        format!("Opp {z}")
    } else {
        format!("Your {z}")
    }
}

fn format_chip_zone_tag_for_sides(sides: &[BoardSide], zone: DuelZone) -> String {
    let z = match zone {
        DuelZone::MonsterZone | DuelZone::XyzMaterial => "Monster Zone",
        DuelZone::SpellTrapZone => "S/T Zone",
        DuelZone::Field => "Field Zone",
        DuelZone::Hand => "Hand",
        DuelZone::Deck => "Deck",
        DuelZone::ExtraDeck => "Extra Deck",
        DuelZone::GY => "GY",
        DuelZone::Banished => "Banished",
    };
    if sides.len() == 2 {
        if zone == DuelZone::Banished {
            "Both Banished Zones".to_string()
        } else {
            format!("Both {z}s")
        }
    } else if sides.first() == Some(&BoardSide::Opponent) {
        format!("Opp {z}")
    } else {
        format!("Your {z}")
    }
}

fn protection_chip_kind(primary: AuraProtectionKind, mask: u16) -> Cow<'static, str> {
    if mask.count_ones() > 1 {
        let has_unaffected = (mask & protection_bit(AuraProtectionKind::Unaffected)) != 0;
        if has_unaffected {
            return Cow::Borrowed("Unaffected");
        }
        let target_destroy_mask = protection_bit(AuraProtectionKind::TargetImmune)
            | protection_bit(AuraProtectionKind::DestructionImmune);
        if mask == target_destroy_mask {
            return Cow::Borrowed("Can't Target • Destroy");
        }
        let has_fx_destroy = (mask & protection_bit(AuraProtectionKind::DestructionImmune)) != 0;
        let has_btl_destroy =
            (mask & protection_bit(AuraProtectionKind::BattleIndestructible)) != 0;
        let mut names: Vec<&'static str> = Vec::with_capacity(4);
        let ordered = [
            (
                AuraProtectionKind::DestructionReplacement,
                "Destroy Replace",
            ),
            (AuraProtectionKind::TargetImmune, "Can't Target"),
            (AuraProtectionKind::DestructionImmune, "No Effect Destroy"),
            (
                AuraProtectionKind::BattleIndestructible,
                "No Battle Destroy",
            ),
            (AuraProtectionKind::AttackTargetImmune, "Can't Be Attacked"),
            (AuraProtectionKind::BanishImmune, "No Banish"),
            (AuraProtectionKind::TributeImmune, "No Tribute"),
            (AuraProtectionKind::ControlSwitchImmune, "No Ctrl Switch"),
            (AuraProtectionKind::DamagePrevention, "0 Damage"),
        ];
        for (kind, name) in ordered {
            if (mask & protection_bit(kind)) != 0 {
                if kind == AuraProtectionKind::DestructionImmune && has_btl_destroy {
                    names.push("No Effect/Battle Destroy");
                    continue;
                }
                if kind == AuraProtectionKind::BattleIndestructible && has_fx_destroy {
                    continue;
                }
                names.push(name);
            }
        }
        return Cow::Owned(names.join(" • "));
    }
    Cow::Borrowed(match primary {
        AuraProtectionKind::Unaffected => "Unaffected",
        AuraProtectionKind::TargetImmune => "Can't Target",
        AuraProtectionKind::DestructionImmune => "No Effect Destroy",
        AuraProtectionKind::BattleIndestructible => "No Battle Destroy",
        AuraProtectionKind::AttackTargetImmune => "Can't Be Attacked",
        AuraProtectionKind::BanishImmune => "No Banish",
        AuraProtectionKind::TributeImmune => "No Tribute",
        AuraProtectionKind::ControlSwitchImmune => "No Ctrl Switch",
        AuraProtectionKind::DestructionReplacement => "Destroy Replace",
        AuraProtectionKind::DamagePrevention => "0 Damage",
    })
}

fn format_lp_tag_for_sides(sides: &[BoardSide]) -> String {
    if sides.len() == 2 {
        "Both LPs".to_string()
    } else if sides.first() == Some(&BoardSide::Opponent) {
        "Opp LP".to_string()
    } else {
        "Your LP".to_string()
    }
}

#[inline]
fn format_aura_duration_label(expiry: DurationExpirySpec) -> Cow<'static, str> {
    match expiry {
        DurationExpirySpec::EndOfCurrentTurn => Cow::Borrowed("This Turn"),
        DurationExpirySpec::EndOfNextTurn => Cow::Borrowed("Until Next Turn"),
        DurationExpirySpec::Phase(spec) => match (spec.turn_owner, spec.turn_offset, spec.phase) {
            (PhaseTurnOwner::Opponent, TurnOffset::NextTurn, DuelPhase::End) => {
                Cow::Borrowed("Until Opp Next End Phase")
            }
            (_, TurnOffset::NextTurn, DuelPhase::End) => Cow::Borrowed("Until Next End Phase"),
            (_, TurnOffset::CurrentTurn | TurnOffset::Unspecified, DuelPhase::End) => {
                Cow::Borrowed("Until End Phase")
            }
            _ => Cow::Owned(format!("Until {}", spec.short_tag())),
        },
        DurationExpirySpec::DamageStep => Cow::Borrowed("Damage Step"),
        DurationExpirySpec::SingleBattle => Cow::Borrowed("This Battle"),
        DurationExpirySpec::RestOfDuel => Cow::Borrowed("Rest of Duel"),
    }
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
        let mut temp_expiry: Option<DurationExpirySpec> = None;
        for r in &state.redirects {
            if r.dest == dest && sides_len < 2 {
                sides_buf[sides_len] = r.side;
                sides_len += 1;
                if temp_expiry.is_none() {
                    temp_expiry = r.duration_expiry.filter(|d| d.is_temporary());
                }
            }
        }
        let sides = &sides_buf[..sides_len];
        if !sides.is_empty() {
            let (title, detail, chip_target) = match dest {
                AuraRedirectDest::Banished => (
                    "GY → Banish",
                    "Sent to GY → banished instead.",
                    "GY → Banish",
                ),
                AuraRedirectDest::Deck => (
                    "GY → Deck",
                    "Sent to GY → shuffled into Deck instead.",
                    "GY → Deck",
                ),
            };
            let side_prefix = if sides.len() == 2 {
                "Both"
            } else if sides[0] == BoardSide::Opponent {
                "Opp"
            } else {
                "Your"
            };
            let base_zone_tag = if sides.len() == 2 {
                "Both GYs".to_string()
            } else {
                format!("{side_prefix} GY")
            };
            let base_chip = format!("{side_prefix} {chip_target}");
            let (zone_tag, chip_label) = match temp_expiry {
                Some(exp) => {
                    let dur = format_aura_duration_label(exp);
                    (
                        format!("{base_zone_tag} • {dur}"),
                        format!("{base_chip} • {dur}"),
                    )
                }
                None => (base_zone_tag, base_chip),
            };
            items.push(AuraSummaryItem {
                badge_label: "Redirect",
                badge_class: "step-badge-aura-redirect",
                title: std::borrow::Cow::Borrowed(title),
                detail: std::borrow::Cow::Borrowed(detail),
                zone_tag,
                chip_label,
            });
        }
    }

    // 2. Floodgates & Zone Locks (group by (kind, zone, is_self_lock, scope, on_emz))
    for (idx, lock) in state.locks.iter().enumerate() {
        let already_emitted = state.locks[..idx].iter().any(|prev| {
            prev.kind == lock.kind
                && prev.zone == lock.zone
                && prev.is_self_lock == lock.is_self_lock
                && prev.scope == lock.scope
                && prev.on_emz == lock.on_emz
        });
        if already_emitted {
            continue;
        }
        let mut sides_buf = [BoardSide::Player; 2];
        let mut sides_len = 0usize;
        let mut total_locked_slots: u8 = 0;
        for l in &state.locks {
            if l.kind == lock.kind
                && l.zone == lock.zone
                && l.is_self_lock == lock.is_self_lock
                && l.scope == lock.scope
                && l.on_emz == lock.on_emz
                && sides_len < 2
            {
                sides_buf[sides_len] = l.side;
                sides_len += 1;
                total_locked_slots = total_locked_slots.saturating_add(l.locked_slot_count);
            }
        }
        let mut zone_tag = if lock.scope == AuraScope::SingleCard
            && lock.on_emz
            && lock.zone == DuelZone::MonsterZone
        {
            "Your EMZ".to_string()
        } else {
            format_zone_tag_for_sides(&sides_buf[..sides_len], lock.zone)
        };
        if lock.kind == AuraFloodgateKind::ZoneLock && total_locked_slots > 0 {
            zone_tag.push_str(" (×");
            zone_tag.push(char::from(b'0' + total_locked_slots.min(5)));
            zone_tag.push(')');
        }
        let chip_zone_base = if lock.scope == AuraScope::SingleCard
            && lock.on_emz
            && lock.zone == DuelZone::MonsterZone
        {
            "Your EMZ".to_string()
        } else {
            format_chip_zone_tag_for_sides(&sides_buf[..sides_len], lock.zone)
        };
        let (badge_label, badge_class, title, detail, mut chip_label) = if lock.is_self_lock {
            let (t, d) = if lock.scope == AuraScope::SingleCard {
                match lock.kind {
                    AuraFloodgateKind::AttackLock => {
                        ("Can't Attack", "Cannot attack (or attack directly).")
                    }
                    AuraFloodgateKind::MaterialLock => {
                        ("Can't Be Material", "Cannot be used as Summon Material.")
                    }
                    AuraFloodgateKind::SummonLock => ("Can't Summon", "Restricts your Summons."),
                    AuraFloodgateKind::ActivationLock => {
                        ("Can't Activate", "Cannot activate here.")
                    }
                    _ => ("Self-Lock", "Restricts this card's actions."),
                }
            } else {
                match lock.kind {
                    AuraFloodgateKind::SummonLock => ("Summon Lock", "Restricts your Summons."),
                    AuraFloodgateKind::ActivationLock => {
                        ("Activation Lock", "Blocks your activations here.")
                    }
                    AuraFloodgateKind::AttackLock => ("Attack Lock", "Your monsters can't attack."),
                    AuraFloodgateKind::MaterialLock => {
                        ("Material Lock", "Can't be used as Summon Material.")
                    }
                    _ => ("Self-Lock", "Restricts your actions."),
                }
            };
            let chip = if lock.scope == AuraScope::SingleCard {
                match lock.kind {
                    AuraFloodgateKind::AttackLock => "Self: Can't Attack".to_string(),
                    AuraFloodgateKind::MaterialLock => "Self: No Material".to_string(),
                    AuraFloodgateKind::SummonLock => "Self: Can't Summon".to_string(),
                    AuraFloodgateKind::ActivationLock => "Self: Can't Activate".to_string(),
                    AuraFloodgateKind::EffectNegate => "Self: Effects Negated".to_string(),
                    AuraFloodgateKind::BanishLock => "Self: Can't Banish".to_string(),
                    AuraFloodgateKind::ZoneLock | AuraFloodgateKind::GenericFloodgate => {
                        "Self: Locked".to_string()
                    }
                }
            } else {
                let kind_label = match lock.kind {
                    AuraFloodgateKind::SummonLock => "Summon Lock",
                    AuraFloodgateKind::AttackLock => "Attack Lock",
                    AuraFloodgateKind::ActivationLock => "Activation Lock",
                    AuraFloodgateKind::EffectNegate => "Effects Negated",
                    AuraFloodgateKind::BanishLock => "Banish Lock",
                    AuraFloodgateKind::MaterialLock => "Material Lock",
                    AuraFloodgateKind::ZoneLock | AuraFloodgateKind::GenericFloodgate => "Lock",
                };
                format!("Self: {kind_label} ({chip_zone_base})")
            };
            ("Self-Lock", "step-badge-aura-selflock", t, d, chip)
        } else {
            let (bl, t, d) = match lock.kind {
                AuraFloodgateKind::ZoneLock => {
                    ("Zone Lock", "Zones Locked", "Locked slots can't be used.")
                }
                AuraFloodgateKind::SummonLock => ("Floodgate", "Summon Lock", "Restricts Summons."),
                AuraFloodgateKind::ActivationLock => (
                    "Floodgate",
                    "Activation Lock",
                    "Cards/effects here can't activate.",
                ),
                AuraFloodgateKind::EffectNegate => (
                    "Floodgate",
                    "Effects Negated",
                    "Face-up effects negated (can still activate).",
                ),
                AuraFloodgateKind::BanishLock => {
                    ("Floodgate", "Banish Lock", "Cards can't be banished.")
                }
                AuraFloodgateKind::AttackLock => {
                    ("Floodgate", "Attack Lock", "Monsters can't attack.")
                }
                AuraFloodgateKind::MaterialLock => (
                    "Floodgate",
                    "Material Lock",
                    "Can't be used as Summon Material.",
                ),
                AuraFloodgateKind::GenericFloodgate => (
                    "Floodgate",
                    "Floodgate",
                    "Active restriction while face-up.",
                ),
            };
            let chip = if lock.kind == AuraFloodgateKind::ZoneLock {
                if total_locked_slots > 0 {
                    let count = total_locked_slots.min(5);
                    format!("Zone Lock ({chip_zone_base} ×{count})")
                } else {
                    format!("Zone Lock ({chip_zone_base})")
                }
            } else {
                format!("{t} ({chip_zone_base})")
            };
            (bl, "step-badge-aura-lock", t, d, chip)
        };
        if let Some(exp) = lock.duration_expiry.filter(|d| d.is_temporary()) {
            let dur = format_aura_duration_label(exp);
            zone_tag.push_str(" • ");
            zone_tag.push_str(&dur);
            chip_label.push_str(" • ");
            chip_label.push_str(&dur);
        }
        items.push(AuraSummaryItem {
            badge_label,
            badge_class,
            title: std::borrow::Cow::Borrowed(title),
            detail: std::borrow::Cow::Borrowed(detail),
            zone_tag,
            chip_label,
        });
    }

    // 3. Protections (group by (flags_mask, target, scope))
    for (idx, shield) in state.shields.iter().enumerate() {
        let already_emitted = state.shields[..idx].iter().any(|prev| {
            prev.flags_mask == shield.flags_mask
                && prev.target == shield.target
                && prev.scope == shield.scope
        });
        if already_emitted {
            continue;
        }
        let mut sides_buf = [BoardSide::Player; 2];
        let mut sides_len = 0usize;
        for s in &state.shields {
            if s.flags_mask == shield.flags_mask
                && s.target == shield.target
                && s.scope == shield.scope
                && sides_len < 2
            {
                sides_buf[sides_len] = s.side;
                sides_len += 1;
            }
        }
        let is_single = shield.scope == AuraScope::SingleCard;
        let is_linked = matches!(shield.scope, AuraScope::LinkedSlots(_));
        let mut zone_tag = match shield.target {
            AuraShieldTarget::PlayerLp => format_lp_tag_for_sides(&sides_buf[..sides_len]),
            AuraShieldTarget::Zone(z) => {
                if is_linked {
                    let linked_sides = &sides_buf[..sides_len];
                    if linked_sides.len() == 2 {
                        "Both Linked Zones".to_string()
                    } else if linked_sides.first() == Some(&BoardSide::Opponent) {
                        "Opp Linked Zones".to_string()
                    } else {
                        "Your Linked Zones".to_string()
                    }
                } else if is_single && shield.on_emz && z == DuelZone::MonsterZone {
                    "Your EMZ".to_string()
                } else {
                    format_zone_tag_for_sides(&sides_buf[..sides_len], z)
                }
            }
        };
        let (title, detail): (
            std::borrow::Cow<'static, str>,
            std::borrow::Cow<'static, str>,
        ) = if shield.flags_mask.count_ones() > 1 {
            let mut names: Vec<&'static str> = Vec::with_capacity(4);
            let mut clauses: Vec<&'static str> = Vec::with_capacity(4);
            let has_fx_destroy =
                (shield.flags_mask & protection_bit(AuraProtectionKind::DestructionImmune)) != 0;
            let has_btl_destroy =
                (shield.flags_mask & protection_bit(AuraProtectionKind::BattleIndestructible)) != 0;
            let ordered = [
                (
                    AuraProtectionKind::Unaffected,
                    "Unaffected",
                    "unaffected by other effects",
                ),
                (
                    AuraProtectionKind::DestructionReplacement,
                    "Destroy Replace",
                    "replaces destruction",
                ),
                (
                    AuraProtectionKind::TargetImmune,
                    "Untargetable",
                    "can't be targeted",
                ),
                (
                    AuraProtectionKind::DestructionImmune,
                    "No Effect Destroy",
                    "can't be destroyed by effects",
                ),
                (
                    AuraProtectionKind::BattleIndestructible,
                    "No Battle Destroy",
                    "can't be destroyed by battle",
                ),
                (
                    AuraProtectionKind::AttackTargetImmune,
                    "Can't Be Attacked",
                    "can't be attacked",
                ),
                (
                    AuraProtectionKind::BanishImmune,
                    "No Banish",
                    "can't be banished",
                ),
                (
                    AuraProtectionKind::TributeImmune,
                    "No Tribute",
                    "can't be Tributed",
                ),
                (
                    AuraProtectionKind::ControlSwitchImmune,
                    "No Ctrl Switch",
                    "control can't switch",
                ),
                (
                    AuraProtectionKind::DamagePrevention,
                    "0 Damage",
                    "prevents LP damage",
                ),
            ];
            for (kind, name, clause) in ordered {
                if (shield.flags_mask & protection_bit(kind)) != 0 {
                    if kind == AuraProtectionKind::DestructionImmune && has_btl_destroy {
                        names.push("No Effect/Battle Destroy");
                        clauses.push("can't be destroyed by battle/effects");
                        continue;
                    }
                    if kind == AuraProtectionKind::BattleIndestructible && has_fx_destroy {
                        continue;
                    }
                    names.push(name);
                    clauses.push(clause);
                }
            }
            let title = names.join(" • ");
            let mut joined_clauses = clauses.join("; ");
            if let Some(first_byte) = joined_clauses.as_bytes().first().copied() {
                if first_byte.is_ascii_lowercase() {
                    // Safe because we checked ASCII lowercase on byte 0.
                    unsafe {
                        joined_clauses.as_bytes_mut()[0] = first_byte.to_ascii_uppercase();
                    }
                }
                joined_clauses.push('.');
            }
            (
                std::borrow::Cow::Owned(title),
                std::borrow::Cow::Owned(joined_clauses),
            )
        } else {
            let (t, d) = match shield.primary_kind {
                AuraProtectionKind::Unaffected => {
                    ("Unaffected", "Unaffected by other card effects.")
                }
                AuraProtectionKind::DestructionReplacement => (
                    "Destruction Replacement",
                    "Replaces destruction with another action.",
                ),
                AuraProtectionKind::TargetImmune => {
                    ("Can't Be Targeted", "Can't be targeted by card effects.")
                }
                AuraProtectionKind::DestructionImmune => (
                    "Can't Be Destroyed (Effects)",
                    "Can't be destroyed by card effects.",
                ),
                AuraProtectionKind::BattleIndestructible => (
                    "Can't Be Destroyed (Battle)",
                    "Can't be destroyed by battle.",
                ),
                AuraProtectionKind::AttackTargetImmune => {
                    ("Can't Be Attacked", "Can't be targeted for attacks.")
                }
                AuraProtectionKind::BanishImmune => {
                    ("Can't Be Banished", "Can't be banished by card effects.")
                }
                AuraProtectionKind::TributeImmune => ("Can't Be Tributed", "Can't be Tributed."),
                AuraProtectionKind::ControlSwitchImmune => {
                    ("Can't Switch Control", "Control can't switch.")
                }
                AuraProtectionKind::DamagePrevention => {
                    ("0 Damage", "Prevents battle/effect LP damage.")
                }
            };
            (std::borrow::Cow::Borrowed(t), std::borrow::Cow::Borrowed(d))
        };
        let chip_kind = protection_chip_kind(shield.primary_kind, shield.flags_mask);
        let mut chip_label = match shield.target {
            AuraShieldTarget::PlayerLp => format!("0 Damage ({zone_tag})"),
            AuraShieldTarget::Zone(z) => {
                if is_single {
                    chip_kind.into_owned()
                } else if is_linked {
                    format!("Linked: {chip_kind}")
                } else {
                    let chip_zone = format_chip_zone_tag_for_sides(&sides_buf[..sides_len], z);
                    format!("{chip_kind} ({chip_zone})")
                }
            }
        };
        if let Some(exp) = shield.duration_expiry.filter(|d| d.is_temporary()) {
            let dur = format_aura_duration_label(exp);
            zone_tag.push_str(" • ");
            zone_tag.push_str(&dur);
            chip_label.push_str(" • ");
            chip_label.push_str(&dur);
        }
        items.push(AuraSummaryItem {
            badge_label: if shield.target == AuraShieldTarget::PlayerLp {
                "LP Shield"
            } else if is_linked {
                "Linked"
            } else {
                "Protection"
            },
            badge_class: "step-badge-aura-shield",
            title,
            detail,
            zone_tag,
            chip_label,
        });
    }

    // 4. Chain & Rule Modifiers
    for &rule in &state.rule_modifiers {
        let (title, detail, zone_tag, chip_label) = match rule {
            AuraRuleModifierKind::Unrespondable => (
                "Unrespondable",
                "Opponent can't chain in response.",
                "Chain",
                "Unrespondable",
            ),
            AuraRuleModifierKind::NegationImmune => (
                "Can't Be Negated",
                "Activation/effect can't be negated.",
                "Chain",
                "Can't Be Negated",
            ),
            AuraRuleModifierKind::ExtraNormalSummon => (
                "+1 Normal Summon",
                "Extra Normal Summon/Set.",
                "Your Monster Zone",
                "+1 Normal Summon",
            ),
            AuraRuleModifierKind::TrapFromHand => (
                "Trap from Hand",
                "Activate from hand.",
                "Hand → S/T",
                "Trap from Hand",
            ),
            AuraRuleModifierKind::SpellFromHand => (
                "Spell from Hand",
                "Activate Spells from hand.",
                "Hand → S/T",
                "Spell from Hand",
            ),
            AuraRuleModifierKind::TrapSetTurn => (
                "Set-Turn Trap",
                "Activate Trap the turn it's Set.",
                "Your S/T Zone",
                "Set-Turn Trap",
            ),
            AuraRuleModifierKind::HandReveal(BoardSide::Opponent) => (
                "Opp Hand Revealed",
                "Plays with hand revealed.",
                "Opp Hand",
                "Opp Hand Revealed",
            ),
            AuraRuleModifierKind::HandReveal(BoardSide::Player) => (
                "Your Hand Revealed",
                "Plays with hand revealed.",
                "Your Hand",
                "Your Hand Revealed",
            ),
            AuraRuleModifierKind::CostExemption => (
                "No Activation Cost",
                "No cost required to activate.",
                "Your S/T Zone",
                "No Cost",
            ),
        };
        let (zone_tag, chip_label) = match state
            .rule_modifier_expiry(rule)
            .filter(|d| d.is_temporary())
        {
            Some(exp) => {
                let dur = format_aura_duration_label(exp);
                (
                    format!("{zone_tag} • {dur}"),
                    format!("{chip_label} • {dur}"),
                )
            }
            None => (zone_tag.to_string(), chip_label.to_string()),
        };
        items.push(AuraSummaryItem {
            badge_label: if matches!(rule, AuraRuleModifierKind::HandReveal(_)) {
                "Hand Reveal"
            } else {
                "Rule"
            },
            badge_class: "step-badge-aura-rule",
            title: std::borrow::Cow::Borrowed(title),
            detail: std::borrow::Cow::Borrowed(detail),
            zone_tag,
            chip_label,
        });
    }

    // 5. Self-Activation Origin Beacons
    for &origin in &state.origin_beacons {
        let (title, chip_label) = match origin {
            SelfOriginKind::Hand => ("Activates from Hand", "From Hand"),
            SelfOriginKind::Gy => ("Activates from GY", "From GY"),
            SelfOriginKind::Banished => ("Activates from Banished", "From Banished"),
            SelfOriginKind::Deck => ("Activates from Deck", "From Deck"),
            SelfOriginKind::ExtraDeck => ("Activates from Extra", "From Extra"),
            SelfOriginKind::Field => ("Activates from Field", "From Field"),
        };
        let zone_tag = format_zone_tag_for_sides(&[BoardSide::Player], origin.duel_zone());
        items.push(AuraSummaryItem {
            badge_label: "Origin",
            badge_class: "step-badge-aura-origin",
            title: std::borrow::Cow::Borrowed(title),
            detail: std::borrow::Cow::Borrowed("Triggers or activates here."),
            zone_tag,
            chip_label: chip_label.to_string(),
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

/// Computes exact 180° point-symmetric Main Monster Zone slot X centers for a `LinkedSlots(mask)` bitmask.
pub fn linked_slot_xs(side: BoardSide, mask: u8) -> Vec<i32> {
    let mut xs = Vec::with_capacity(3);
    for (idx, &slot_x) in PLAYER_5SLOT_X.iter().enumerate() {
        if (mask & (1 << idx)) != 0 {
            let x = match side {
                BoardSide::Player => slot_x,
                BoardSide::Opponent => PLAYMAT_WIDTH - slot_x,
            };
            xs.push(x);
        }
    }
    xs
}

#[inline]
const fn is_single_card_on_multislot(scope: AuraScope, zone: DuelZone) -> bool {
    matches!(scope, AuraScope::SingleCard)
        && matches!(zone, DuelZone::MonsterZone | DuelZone::SpellTrapZone)
}

#[inline]
const fn is_single_card_on_flank(scope: AuraScope, zone: DuelZone) -> bool {
    matches!(scope, AuraScope::SingleCard)
        && matches!(
            zone,
            DuelZone::Field
                | DuelZone::GY
                | DuelZone::Banished
                | DuelZone::Deck
                | DuelZone::ExtraDeck
        )
}

#[inline]
const fn is_sub_zone_scope_on_multislot(scope: AuraScope, zone: DuelZone) -> bool {
    matches!(scope, AuraScope::SingleCard | AuraScope::LinkedSlots(_))
        && matches!(zone, DuelZone::MonsterZone | DuelZone::SpellTrapZone)
}

#[inline]
const fn zone_mood_priority(mood: AuraZoneMood) -> u8 {
    match mood {
        AuraZoneMood::None => 0,
        AuraZoneMood::Origin => 1,
        AuraZoneMood::SelfLocked => 2,
        AuraZoneMood::Protected => 3,
        AuraZoneMood::Redirect => 4,
        AuraZoneMood::Locked => 5,
    }
}

#[inline]
fn set_zone_mood_with_priority(
    moods: &mut [AuraZoneMood; 16],
    side: BoardSide,
    zone: DuelZone,
    mood: AuraZoneMood,
) {
    let slot = &mut moods[zone_mood_index(side, zone)];
    if zone_mood_priority(mood) >= zone_mood_priority(*slot) {
        *slot = mood;
    }
}

/// Returns the center `(mid_x, crest_y)` of a protection shield's Aegis crest polygon so both
/// `pre_reserve_aura_vfx_obstacles` and `render_protection_shield_svg` share the exact same geometry.
#[inline]
pub(crate) const fn shield_crest_center(
    side: BoardSide,
    zone: DuelZone,
    scope: AuraScope,
    on_emz: bool,
) -> (i32, i32) {
    if on_emz && matches!(zone, DuelZone::MonsterZone) && matches!(scope, AuraScope::SingleCard) {
        let emz = EMZ_SLOTS[emz_slot_for_side(side)];
        let crest_y = match side {
            BoardSide::Player => emz.cy - CARD_SLOT_H / 2 + 8,
            BoardSide::Opponent => emz.cy + CARD_SLOT_H / 2 - 8,
        };
        return (emz.cx, crest_y);
    }
    let spec = board_zone_spec(side, zone);
    let mid_x = spec.x + spec.w / 2;
    let crest_y = if is_sub_zone_scope_on_multislot(scope, zone) {
        match side {
            BoardSide::Player => spec.slot_cy - CARD_SLOT_H / 2 + 8,
            BoardSide::Opponent => spec.slot_cy + CARD_SLOT_H / 2 - 8,
        }
    } else if is_single_card_on_flank(scope, zone) {
        match side {
            BoardSide::Player => spec.slot_cy - FLANK_CARD_H / 2 + 8,
            BoardSide::Opponent => spec.slot_cy + FLANK_CARD_H / 2 - 8,
        }
    } else {
        match side {
            BoardSide::Player => spec.slot_body_y + 20,
            BoardSide::Opponent => spec.slot_body_y + spec.slot_body_h - 20,
        }
    };
    (mid_x, crest_y)
}

/// Returns the center `(padlock_x, padlock_y)` of a non-`ZoneLock` floodgate/self-lock corner
/// padlock medallion so both `pre_reserve_aura_vfx_obstacles` and `render_lock_barrier_svg` share
/// the exact same geometry.
#[inline]
pub(crate) const fn lock_padlock_center(
    side: BoardSide,
    zone: DuelZone,
    scope: AuraScope,
    on_emz: bool,
) -> (i32, i32) {
    if on_emz && matches!(zone, DuelZone::MonsterZone) && matches!(scope, AuraScope::SingleCard) {
        let emz = EMZ_SLOTS[emz_slot_for_side(side)];
        let half_w = CARD_SLOT_W / 2 + 3;
        let half_h = CARD_SLOT_H / 2 + 3;
        return match side {
            BoardSide::Player => (emz.cx + half_w - 6, emz.cy - half_h + 6),
            BoardSide::Opponent => (emz.cx - half_w + 6, emz.cy + half_h - 6),
        };
    }
    let spec = board_zone_spec(side, zone);
    if is_single_card_on_multislot(scope, zone) {
        let cx = spec.x + spec.w / 2;
        let half_w = CARD_SLOT_W / 2 + 3;
        let half_h = CARD_SLOT_H / 2 + 3;
        match side {
            BoardSide::Player => (cx + half_w - 6, spec.slot_cy - half_h + 6),
            BoardSide::Opponent => (cx - half_w + 6, spec.slot_cy + half_h - 6),
        }
    } else if is_single_card_on_flank(scope, zone) {
        let cx = spec.x + spec.w / 2;
        let half_w = FLANK_CARD_W / 2 + 3;
        let half_h = FLANK_CARD_H / 2 + 3;
        match side {
            BoardSide::Player => (cx + half_w - 6, spec.slot_cy - half_h + 6),
            BoardSide::Opponent => (cx - half_w + 6, spec.slot_cy + half_h - 6),
        }
    } else {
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
}

/// Returns the center `(padlock_x, padlock_y)` of a non-`ZoneLock` floodgate/self-lock corner
/// padlock medallion offset by `emblem_slot_idx` so coexisting locks on the same zone
/// (e.g. `Mimighoul Dungeon` `NO ATTACK` + `NO SUMMON`) never overlap.
#[inline]
pub(crate) const fn lock_padlock_center_slot(
    side: BoardSide,
    zone: DuelZone,
    scope: AuraScope,
    on_emz: bool,
    emblem_slot_idx: u8,
) -> (i32, i32) {
    let (base_x, base_y) = lock_padlock_center(side, zone, scope, on_emz);
    let step = emblem_slot_idx as i32 * 24;
    if step == 0 {
        return (base_x, base_y);
    }
    match side {
        BoardSide::Player => (base_x - step, base_y),
        BoardSide::Opponent => (base_x + step, base_y),
    }
}

/// Returns the bounding box `(box_x, box_y, box_w, box_h)` of a non-`ZoneLock` lock barrier.
#[inline]
pub(crate) const fn lock_bounding_box(
    side: BoardSide,
    zone: DuelZone,
    scope: AuraScope,
    on_emz: bool,
) -> (i32, i32, i32, i32) {
    let single_card_multislot = is_single_card_on_multislot(scope, zone);
    let single_card_flank = is_single_card_on_flank(scope, zone);
    let spec = board_zone_spec(side, zone);
    if on_emz && single_card_multislot && matches!(zone, DuelZone::MonsterZone) {
        let emz = EMZ_SLOTS[emz_slot_for_side(side)];
        let w = CARD_SLOT_W + 6;
        let h = CARD_SLOT_H + 6;
        (emz.cx - w / 2, emz.cy - h / 2, w, h)
    } else if single_card_multislot {
        let w = CARD_SLOT_W + 6;
        let h = CARD_SLOT_H + 6;
        (spec.x + spec.w / 2 - w / 2, spec.slot_cy - h / 2, w, h)
    } else if single_card_flank {
        let w = FLANK_CARD_W + 6;
        let h = FLANK_CARD_H + 6;
        (spec.x + spec.w / 2 - w / 2, spec.slot_cy - h / 2, w, h)
    } else {
        (
            spec.x + 2,
            spec.slot_body_y + 2,
            spec.w - 4,
            spec.slot_body_h - 4,
        )
    }
}

/// Returns the center `(pip_x, pip_y)` of a temporary protection shield's clock pip,
/// mirroring `lock_clock_pip_center`'s side-aware corner convention (top-left on Player,
/// top-right on Opponent) so Player-side shield clock pips clear Player-side lock medallions
/// and share exact coordinates with coexisting lock clock pips for deduplication.
#[inline]
pub(crate) const fn shield_clock_pip_center(
    side: BoardSide,
    zone: DuelZone,
    scope: AuraScope,
    on_emz: bool,
) -> (i32, i32) {
    if on_emz && matches!(zone, DuelZone::MonsterZone) && matches!(scope, AuraScope::SingleCard) {
        let emz = EMZ_SLOTS[emz_slot_for_side(side)];
        let w = CARD_SLOT_W + 6;
        let h = CARD_SLOT_H + 6;
        let box_x = emz.cx - w / 2;
        let box_y = emz.cy - h / 2;
        return match side {
            BoardSide::Player => (box_x + 6, box_y + 6),
            BoardSide::Opponent => (box_x + w - 4, box_y + 4),
        };
    }
    let spec = board_zone_spec(side, zone);
    let single_card_multislot = is_single_card_on_multislot(scope, zone);
    let single_card_flank = is_single_card_on_flank(scope, zone);
    if single_card_multislot || single_card_flank {
        let mid_x = spec.x + spec.w / 2;
        let (slot_w, slot_h) = if single_card_flank {
            (FLANK_CARD_W, FLANK_CARD_H)
        } else {
            (CARD_SLOT_W, CARD_SLOT_H)
        };
        let w = slot_w + 6;
        let h = slot_h + 6;
        let box_x = mid_x - w / 2;
        let box_y = spec.slot_cy - h / 2;
        return match side {
            BoardSide::Player => (box_x + 6, box_y + 6),
            BoardSide::Opponent => (box_x + w - 4, box_y + 4),
        };
    }
    let box_x = spec.x + 3;
    let box_y = spec.slot_body_y + 3;
    let box_w = spec.w - 6;
    match side {
        BoardSide::Player => (box_x + 8, box_y + 8),
        BoardSide::Opponent => (box_x + box_w - 8, box_y + 8),
    }
}

/// Returns the center `(pip_x, pip_y)` of a temporary lock barrier's clock pip in a corner
/// guaranteed not to collide with `lock_padlock_center`.
#[inline]
pub(crate) const fn lock_clock_pip_center(
    side: BoardSide,
    zone: DuelZone,
    scope: AuraScope,
    on_emz: bool,
) -> (i32, i32) {
    let (box_x, box_y, box_w, _box_h) = lock_bounding_box(side, zone, scope, on_emz);
    let single_card =
        is_single_card_on_multislot(scope, zone) || is_single_card_on_flank(scope, zone);
    match side {
        BoardSide::Player => {
            if single_card {
                (box_x + 6, box_y + 6)
            } else {
                (box_x + 8, box_y + 8)
            }
        }
        BoardSide::Opponent => (box_x + box_w - 8, box_y + 8),
    }
}

/// Computes the Center-Stage or corridor obstacle rect for a rule modifier so `build_board_overlays`
/// can pre-reserve it BEFORE placing floating arc/pulse/LP badges.
pub fn pre_reserve_aura_vfx_obstacles(
    aura: &BoardAuraState,
    chain_link_active: bool,
    center_stage: Option<&CenterStageOverlay>,
    placed_badges: &mut Vec<BadgeRect>,
) {
    let emz_aura_active = has_active_emz_aura(aura);
    let has_unrespondable = aura
        .rule_modifiers
        .contains(&AuraRuleModifierKind::Unrespondable);
    let has_dual_hand_fast_track = aura
        .rule_modifiers
        .contains(&AuraRuleModifierKind::SpellFromHand)
        && aura
            .rule_modifiers
            .contains(&AuraRuleModifierKind::TrapFromHand);
    for &rule in &aura.rule_modifiers {
        match rule {
            AuraRuleModifierKind::Unrespondable => {
                let (_, _, rect) =
                    unrespondable_layout(chain_link_active, center_stage, emz_aura_active);
                placed_badges.push(rect);
            }
            AuraRuleModifierKind::NegationImmune => {
                let (_, _, rect) = negation_immune_layout(
                    chain_link_active,
                    center_stage,
                    emz_aura_active,
                    has_unrespondable,
                );
                placed_badges.push(rect);
            }
            AuraRuleModifierKind::ExtraNormalSummon => {
                let mz = board_zone_spec(BoardSide::Player, DuelZone::MonsterZone);
                placed_badges.push(BadgeRect::from_center(PLAYMAT_CENTER_X, mz.slot_cy, 62, 54));
            }
            AuraRuleModifierKind::TrapFromHand | AuraRuleModifierKind::SpellFromHand => {
                let hand = board_zone_spec(BoardSide::Player, DuelZone::Hand);
                let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
                let bolt_cy = (hand.y + 8 + st.slot_cy + 16) / 2;
                let bolt_cx = if has_dual_hand_fast_track {
                    if rule == AuraRuleModifierKind::SpellFromHand {
                        PLAYMAT_CENTER_X - 58
                    } else {
                        PLAYMAT_CENTER_X + 58
                    }
                } else {
                    PLAYMAT_CENTER_X
                };
                placed_badges.push(BadgeRect::from_center(bolt_cx, bolt_cy, 26, 42));
            }
            AuraRuleModifierKind::TrapSetTurn => {
                let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
                placed_badges.push(BadgeRect::from_center(PLAYMAT_CENTER_X, st.slot_cy, 60, 72));
            }
            AuraRuleModifierKind::HandReveal(side) => {
                let hand = board_zone_spec(side, DuelZone::Hand);
                placed_badges.push(BadgeRect::from_center(
                    PLAYMAT_CENTER_X,
                    hand.slot_cy,
                    44,
                    30,
                ));
            }
            AuraRuleModifierKind::CostExemption => {
                let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
                placed_badges.push(BadgeRect::from_center(PLAYMAT_CENTER_X, st.slot_cy, 44, 34));
            }
        }
    }
    for redir in &aura.redirects {
        let (ix, iy) = redirect_intercept_point(redir.side);
        placed_badges.push(BadgeRect::from_center(ix, iy, 28, 36));
    }
    for sh in &aura.shields {
        if let AuraShieldTarget::Zone(zone) = sh.target {
            if let AuraScope::LinkedSlots(mask) = sh.scope {
                let (_, crest_y) = shield_crest_center(sh.side, zone, sh.scope, false);
                for sx in linked_slot_xs(sh.side, mask) {
                    placed_badges.push(BadgeRect::from_center(sx, crest_y, 26, 26));
                }
            } else {
                let (mid_x, crest_y) = shield_crest_center(sh.side, zone, sh.scope, sh.on_emz);
                placed_badges.push(BadgeRect::from_center(mid_x, crest_y, 26, 26));
            }
        }
    }
    for (idx, lk) in aura.locks.iter().enumerate() {
        if lk.kind == AuraFloodgateKind::ZoneLock {
            let spec = board_zone_spec(lk.side, lk.zone);
            for sx in locked_slot_xs(lk.side, lk.locked_slot_count.max(1)) {
                placed_badges.push(BadgeRect::from_center(sx, spec.slot_cy, 22, 22));
            }
        } else {
            let emblem_slot_idx = aura.locks[..idx]
                .iter()
                .filter(|prev| {
                    prev.kind != AuraFloodgateKind::ZoneLock
                        && prev.side == lk.side
                        && prev.zone == lk.zone
                        && prev.scope == lk.scope
                        && prev.on_emz == lk.on_emz
                })
                .count() as u8;
            let (px, py) =
                lock_padlock_center_slot(lk.side, lk.zone, lk.scope, lk.on_emz, emblem_slot_idx);
            placed_badges.push(BadgeRect::from_center(px, py, 22, 22));
            if lk.is_temporary() {
                let (cx, cy) = lock_clock_pip_center(lk.side, lk.zone, lk.scope, lk.on_emz);
                placed_badges.push(BadgeRect::from_center(cx, cy, 14, 14));
            }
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
fn has_active_emz_aura(aura: &BoardAuraState) -> bool {
    aura.shields.iter().any(|s| {
        s.on_emz
            && s.target == AuraShieldTarget::Zone(DuelZone::MonsterZone)
            && matches!(s.scope, AuraScope::SingleCard)
    }) || aura.locks.iter().any(|l| {
        l.on_emz && l.zone == DuelZone::MonsterZone && matches!(l.scope, AuraScope::SingleCard)
    })
}

#[inline]
const fn unrespondable_layout(
    chain_link_active: bool,
    center_stage: Option<&CenterStageOverlay>,
    emz_aura_active: bool,
) -> (i32, i32, BadgeRect) {
    if !chain_link_active && center_stage.is_none() && !emz_aura_active {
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
        // Shift into the open right corridor (`x=486..594`, outer glow `481..599`), cleanly
        // clearing EMZ Left (`..301`), EMZ Right (`..480`), and Player Banished (`602..`).
        let cx = 540;
        let cy = PLAYMAT_CENTER_Y;
        (cx, cy, BadgeRect::from_center(cx, cy, 108, 40))
    }
}

#[inline]
const fn negation_immune_layout(
    chain_link_active: bool,
    center_stage: Option<&CenterStageOverlay>,
    emz_aura_active: bool,
    has_unrespondable: bool,
) -> (i32, i32, BadgeRect) {
    if !has_unrespondable {
        return unrespondable_layout(chain_link_active, center_stage, emz_aura_active);
    }
    if !chain_link_active && center_stage.is_none() && !emz_aura_active {
        // Center slot is held by `Unrespondable`; sit horizontally in the open right corridor
        // (`x=486..594, y=320..360`), clearing `Unrespondable`, `EMZ Right`, `Player Banished`,
        // and `MAIN MONSTER ZONES (1-5)`.
        let cx = 540;
        let cy = PLAYMAT_CENTER_Y;
        (cx, cy, BadgeRect::from_center(cx, cy, 108, 40))
    } else if !(chain_link_active && center_stage.is_some()) {
        // `Unrespondable` holds the right corridor; sit in the open left corridor above Battle-Line.
        let cx = 179;
        let cy = 304;
        (cx, cy, BadgeRect::from_center(cx, cy, 114, 32))
    } else {
        // Both center and right corridor are occupied and `Unrespondable` holds top-left; sit
        // below the Battle-Line badge while still clearing `MAIN MONSTER ZONES (1-5)` (`y=394..`).
        let cx = 179;
        let cy = 372;
        (cx, cy, BadgeRect::from_center(cx, cy, 114, 32))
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

/// Searches for a collision-free badge center strictly inside the owning zone's slot body,
/// then along the owning-side MMZ / EMZ border corridor, and finally within a strictly
/// owning-side half-board fallback band so zone-attached aura pills never cross `PLAYMAT_CENTER_Y`
/// into the opponent's half or drop into a non-owning Hand / HUD band.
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
    } else if spec.slot_count == 1 && bw > spec.w - 12 && min_cy <= max_cy {
        // Narrow single-slot flank zones (e.g., `FIELD` with width 96px vs `THIS CARD: INDESTRUCTIBLE`
        // width 158px): keep the pill anchored vertically to the zone's body or bottom/top edge
        // (`y = 478..496` on Player FIELD clears Slot 1's `422..476` pulse AND the `496..` S/T rim)
        // and horizontally clamped to the playmat margin (`[14 + bw/2 .. PLAYMAT_WIDTH - 14 - bw/2]`)
        // so it stays visually attached to `FIELD` instead of escaping into `SPELL / TRAP ZONES`.
        let playmat_min_cx = 14 + bw / 2;
        let playmat_max_cx = PLAYMAT_WIDTH - 14 - bw / 2;
        let base_cx = ideal_cx.clamp(playmat_min_cx, playmat_max_cx);
        let edge_cy = if spec.y >= PLAYMAT_CENTER_Y {
            (spec.y + spec.h - 1).min(PLAYMAT_HEIGHT - 14 - bh / 2)
        } else {
            (spec.y + 1).max(14 + bh / 2)
        };
        let is_valid_anchored = |cx: i32, cy: i32, obs_pad: i32, pl_pad: i32| -> bool {
            if cx < playmat_min_cx
                || cx > playmat_max_cx
                || cy < 14 + bh / 2
                || cy > PLAYMAT_HEIGHT - 14 - bh / 2
            {
                return false;
            }
            let rect = BadgeRect::from_center(cx, cy, bw, bh);
            // Must still overlap the owning zone horizontally so the badge stays visually anchored.
            if rect.x + rect.w <= spec.x + 12 || rect.x >= spec.x + spec.w - 12 {
                return false;
            }
            for obs in obstacles {
                if rect.intersects(obs, obs_pad) {
                    return false;
                }
            }
            for pl in placed {
                if rect.intersects(pl, pl_pad) {
                    return false;
                }
            }
            true
        };
        let y_candidates = [
            (max_cy, 1, 3),
            (ideal_cy.clamp(min_cy, max_cy), 1, 3),
            (min_cy, 1, 3),
            (spec.slot_cy.clamp(min_cy, max_cy), 1, 3),
            (edge_cy, 0, 1),
            ((max_cy - 10).clamp(min_cy, max_cy), 1, 2),
            ((min_cy + 10).clamp(min_cy, max_cy), 1, 2),
        ];
        const ANCHOR_DX: [i32; 5] = [0, 12, -12, 24, -24];
        for &(cy, obs_pad, pl_pad) in &y_candidates {
            for &dx in &ANCHOR_DX {
                let cx = (base_cx + dx).clamp(playmat_min_cx, playmat_max_cx);
                if is_valid_anchored(cx, cy, obs_pad, pl_pad) {
                    return (cx, cy);
                }
            }
        }
    }

    // 2. Owning-side MMZ / EMZ border corridor (`y = 384` directly above Player MMZ,
    //    `y = 296` directly below Opp MMZ), keeping crowded Monster Zone aura pills visually
    //    attached to their owning Monster Zone instead of drifting across the board.
    let side = spec.key.side;
    let is_hand_zone = spec.key.zone == DuelZone::Hand;
    let playmat_min_cx = 14 + bw / 2;
    let playmat_max_cx = PLAYMAT_WIDTH - 14 - bw / 2;

    if spec.key.zone == DuelZone::MonsterZone {
        let corr_min_cx = (122 + bw / 2).max(playmat_min_cx);
        let corr_max_cx = (598 - bw / 2).min(playmat_max_cx);
        let corr_y = match side {
            BoardSide::Player => EMZ_SLOTS[0].y + EMZ_SLOTS[0].h + bh / 2,
            BoardSide::Opponent => EMZ_SLOTS[0].y - bh / 2,
        };
        if corr_min_cx <= corr_max_cx {
            let is_valid_corridor = |cx: i32| -> bool {
                if cx < corr_min_cx || cx > corr_max_cx {
                    return false;
                }
                let rect = BadgeRect::from_center(cx, corr_y, bw, bh);
                for obs in obstacles {
                    // On Player side, there is no "EMZ" label below the EMZ slots (`y = 375..377`),
                    // so clip the EMZ obstacle bottom padding to the physical slot (`305..375`)
                    // matching `resolve_emz_attached_badge_pos`. On Opponent side, preserve the
                    // top `"EMZ"` label area (`293..305`) so badges never obscure `"EMZ"` text.
                    let effective_obs = if side == BoardSide::Player
                        && EMZ_SLOTS
                            .iter()
                            .any(|s| BadgeRect::new(s.x, s.y - 12, s.w, s.h + 14) == *obs)
                    {
                        BadgeRect::new(obs.x, EMZ_SLOTS[0].y, obs.w, EMZ_SLOTS[0].h)
                    } else {
                        *obs
                    };
                    if rect.intersects(&effective_obs, 0) {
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
            const CORR_DX_STEPS: [i32; 25] = [
                0, -24, 24, -48, 48, -72, 72, -96, 96, -120, 120, -144, 144, -160, 160, -176, 176,
                -196, 196, -216, 216, -236, 236, -256, 256,
            ];
            let mut best_corr: Option<(i32, i32)> = None;
            let mut best_corr_cost = i64::MAX;
            for &dx in &CORR_DX_STEPS {
                let cx = (ideal_cx + dx).clamp(corr_min_cx, corr_max_cx);
                if is_valid_corridor(cx) {
                    let ddx = (cx - ideal_cx) as i64;
                    let out_of_mz =
                        i64::from(cx - bw / 2 < spec.x || cx + bw / 2 > spec.x + spec.w);
                    let cost = ddx * ddx + out_of_mz * 100_000;
                    if cost < best_corr_cost {
                        best_corr_cost = cost;
                        best_corr = Some((cx, corr_y));
                    }
                }
            }
            if let Some(pos) = best_corr {
                return pos;
            }
        }
    }

    // 3. Strictly owning-side half-board fallback: NEVER cross `PLAYMAT_CENTER_Y` into the
    //    opponent's half and (for non-Hand zones) NEVER invade the owning player's Hand / LP /
    //    Phase HUD band (`y >= 598` on Player, `y <= 82` on Opponent).
    let (band_min_cy, band_max_cy, safe_bands_y): (i32, i32, [i32; 9]) = match (side, is_hand_zone)
    {
        (BoardSide::Player, false) => {
            let hand_top = board_zone_spec(BoardSide::Player, DuelZone::Hand).y;
            (
                PLAYMAT_CENTER_Y + bh / 2,
                hand_top - 2 - bh / 2,
                [384, 364, 349, 424, 449, 474, 524, 551, 574],
            )
        }
        (BoardSide::Opponent, false) => {
            let opp_hand = board_zone_spec(BoardSide::Opponent, DuelZone::Hand);
            let opp_hand_bottom = opp_hand.y + opp_hand.h;
            (
                opp_hand_bottom + 2 + bh / 2,
                PLAYMAT_CENTER_Y - bh / 2,
                [296, 316, 331, 256, 231, 206, 156, 129, 106],
            )
        }
        (BoardSide::Player, true) => (
            PLAYMAT_CENTER_Y + bh / 2,
            PLAYMAT_HEIGHT - 14 - bh / 2,
            [643, 625, 657, 574, 551, 524, 474, 449, 424],
        ),
        (BoardSide::Opponent, true) => (
            14 + bh / 2,
            PLAYMAT_CENTER_Y - bh / 2,
            [37, 55, 23, 106, 129, 156, 206, 231, 256],
        ),
    };

    let is_valid_half = |cx: i32, cy: i32| -> bool {
        if cx < playmat_min_cx || cx > playmat_max_cx || cy < band_min_cy || cy > band_max_cy {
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

    let clamped_cx = ideal_cx.clamp(playmat_min_cx, playmat_max_cx);
    let clamped_cy = ideal_cy.clamp(band_min_cy, band_max_cy);
    if is_valid_half(clamped_cx, clamped_cy) {
        return (clamped_cx, clamped_cy);
    }

    const HALF_DX_STEPS: [i32; 19] = [
        0, -24, 24, -48, 48, -72, 72, -96, 96, -128, 128, -160, 160, -196, 196, -230, 230, -260,
        260,
    ];
    const HALF_DY_STEPS: [i32; 13] = [0, -10, 10, -20, 20, -30, 30, -42, 42, -52, 52, -64, 64];

    let mut best_pos: Option<(i32, i32)> = None;
    let mut best_cost = i64::MAX;

    let mut consider = |cx: i32, cy: i32| {
        if is_valid_half(cx, cy) {
            let ddx = (cx - ideal_cx) as i64;
            let ddy = (cy - ideal_cy) as i64;
            let out_of_zone_x = if spec.slot_count == 5 {
                i64::from(cx - bw / 2 < spec.x || cx + bw / 2 > spec.x + spec.w)
            } else {
                0
            };
            let cost = ddx * ddx + ddy * ddy * 2 + out_of_zone_x * 25_000;
            if cost < best_cost {
                best_cost = cost;
                best_pos = Some((cx, cy));
            }
        }
    };

    for &dy in &HALF_DY_STEPS {
        let cy = (clamped_cy + dy).clamp(band_min_cy, band_max_cy);
        for &dx in &HALF_DX_STEPS {
            let cx = (clamped_cx + dx).clamp(playmat_min_cx, playmat_max_cx);
            consider(cx, cy);
        }
    }
    for &band_y in &safe_bands_y {
        let cy = band_y.clamp(band_min_cy, band_max_cy);
        for &dx in &HALF_DX_STEPS {
            let cx = (clamped_cx + dx).clamp(playmat_min_cx, playmat_max_cx);
            consider(cx, cy);
        }
    }

    best_pos.unwrap_or((clamped_cx, clamped_cy))
}

/// Resolves a collision-free badge position hugging an Extra Monster Zone slot (`EMZ_SLOTS[0]`
/// for Player, `EMZ_SLOTS[1]` for Opponent) strictly inside the 18px horizontal corridors
/// immediately below/above EMZ (`y = 385` -> `376..394`, `y = 295` -> `286..304`) or the open
/// flanking EMZ-row side corridors before falling back within the owning player's own half.
fn resolve_emz_attached_badge_pos(
    emz: EmzSlotSpec,
    side: BoardSide,
    bw: i32,
    bh: i32,
    obstacles: &[BadgeRect],
    placed: &[BadgeRect],
) -> (i32, i32) {
    // Keep EMZ corridor pills strictly between `OPP_BANISHED` (`..118`) and `PLAYER_BANISHED` (`602..`)
    // so they never straddle `FIELD`, `BANISHED`, or `GY`.
    let min_cx = (122 + bw / 2).max(14 + bw / 2);
    let max_cx = (598 - bw / 2).min(PLAYMAT_WIDTH - 14 - bw / 2);
    let emz_own_rect = BadgeRect::new(emz.x, emz.y - 12, emz.w, emz.h + 14);
    let emz_own_visual = BadgeRect::new(emz.x - 4, emz.y - 4, emz.w + 8, emz.h + 8);
    // Exact 18px corridors: below EMZ (`376..394`, cy=385) and above EMZ (`286..304`, cy=295).
    let primary_y = match side {
        BoardSide::Player => emz.y + emz.h + bh / 2,
        BoardSide::Opponent => emz.y - bh / 2,
    };
    let opposite_y = match side {
        BoardSide::Player => emz.y - bh / 2,
        BoardSide::Opponent => emz.y + emz.h + bh / 2,
    };
    let is_clear_corridor = |cx: i32, cy: i32, check_own_visual: bool| -> bool {
        if cx < min_cx || cx > max_cx || cy < 286 + bh / 2 || cy > 394 - bh / 2 {
            return false;
        }
        let rect = BadgeRect::from_center(cx, cy, bw, bh);
        if check_own_visual && rect.intersects(&emz_own_visual, 0) {
            return false;
        }
        for obs in obstacles {
            if *obs == emz_own_rect {
                continue;
            }
            // Clip sibling EMZ obstacle's vertical padding to the physical slot (`304..376`) so a
            // wide pill in the 18px corridor (`376..394` or `286..304`) is not falsely blocked.
            let effective_obs = if EMZ_SLOTS
                .iter()
                .any(|s| BadgeRect::new(s.x, s.y - 12, s.w, s.h + 14) == *obs)
            {
                BadgeRect::new(obs.x, emz.y, obs.w, emz.h)
            } else {
                *obs
            };
            if rect.intersects(&effective_obs, 0) {
                return false;
            }
        }
        for pl in placed {
            if rect.intersects(pl, 2) {
                return false;
            }
        }
        true
    };
    // 1. Primary & opposite 18px horizontal corridors directly bordering EMZ.
    let y_candidates = [primary_y, opposite_y];
    const DX_STEPS: [i32; 15] = [
        0, 24, -24, 48, -48, 76, -76, 108, -108, 144, -144, 184, -184, 224, -224,
    ];
    for &cy in &y_candidates {
        for &dx in &DX_STEPS {
            let cx = (emz.cx + dx).clamp(min_cx, max_cx);
            if is_clear_corridor(cx, cy, false) {
                return (cx, cy);
            }
        }
    }
    // 2. Flanking EMZ-row side corridors (center corridor `x=298..422`, outer corridors beside EMZ)
    //    without covering the EMZ card frame itself.
    let side_x_candidates = [
        PLAYMAT_CENTER_X,
        emz.x + emz.w + 6 + bw / 2,
        emz.x - 6 - bw / 2,
        540,
        180,
    ];
    let side_y_candidates = [emz.cy, emz.cy + 20, emz.cy - 20];
    for &cy in &side_y_candidates {
        for &raw_cx in &side_x_candidates {
            let cx = raw_cx.clamp(min_cx, max_cx);
            if is_clear_corridor(cx, cy, true) {
                return (cx, cy);
            }
        }
    }
    // 3. Same-side bounded fallback inside the owning player's Monster Zone width (`x=130..590`),
    //    guaranteeing an EMZ badge NEVER jumps onto the opposite player's half or straddles FIELD/S&T.
    let own_mz = board_zone_spec(side, DuelZone::MonsterZone);
    let mz_min_cx = (own_mz.x + 6 + bw / 2).max(min_cx);
    let mz_max_cx = (own_mz.x + own_mz.w - 6 - bw / 2).min(max_cx);
    let fallback_ys = match side {
        BoardSide::Player => [
            own_mz.slot_body_y + 10,
            own_mz.slot_cy,
            own_mz.slot_body_y + own_mz.slot_body_h - 10,
        ],
        BoardSide::Opponent => [
            own_mz.slot_body_y + own_mz.slot_body_h - 10,
            own_mz.slot_cy,
            own_mz.slot_body_y + 10,
        ],
    };
    if mz_min_cx <= mz_max_cx {
        for &cy in &fallback_ys {
            for &dx in &DX_STEPS {
                let cx = (emz.cx + dx).clamp(mz_min_cx, mz_max_cx);
                let rect = BadgeRect::from_center(cx, cy, bw, bh);
                let hits_obs = obstacles.iter().any(|obs| rect.intersects(obs, 1));
                let hits_pl = placed.iter().any(|pl| rect.intersects(pl, 3));
                if !hits_obs && !hits_pl {
                    return (cx, cy);
                }
            }
        }
    }
    (emz.cx.clamp(min_cx, max_cx), primary_y)
}

fn resolve_unoccupied_5slot_x(
    side: BoardSide,
    zone: DuelZone,
    preferred_x: i32,
    occupied_pulses: &[(BoardSide, DuelZone, i32, i32)],
) -> i32 {
    if !matches!(zone, DuelZone::MonsterZone | DuelZone::SpellTrapZone)
        || occupied_pulses.is_empty()
    {
        return preferred_x;
    }
    let preferred_collides = occupied_pulses
        .iter()
        .any(|&(ps, pz, px, _)| ps == side && pz == zone && (px - preferred_x).abs() < 48);
    if !preferred_collides {
        return preferred_x;
    }
    for &idx in &[2usize, 3, 1, 4, 0] {
        let candidate_x = match side {
            BoardSide::Player => PLAYER_5SLOT_X[idx],
            BoardSide::Opponent => PLAYMAT_WIDTH - PLAYER_5SLOT_X[idx],
        };
        let collides = occupied_pulses
            .iter()
            .any(|&(ps, pz, px, _)| ps == side && pz == zone && (px - candidate_x).abs() < 48);
        if !collides {
            return candidate_x;
        }
    }
    preferred_x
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
    layout_board_aura_overlays_with_pulses(
        aura,
        chain_link_active,
        center_stage,
        obstacles,
        &[],
        placed_badges,
    )
}

/// Same as `layout_board_aura_overlays`, while also steering center-slot aura rule icons
/// (such as `ExtraNormalSummon`'s `NS +1`) onto an adjacent unoccupied 5-slot card column
/// whenever Slot 3 is already occupied by an active `PulseIndicator`.
pub fn layout_board_aura_overlays_with_pulses(
    aura: &BoardAuraState,
    chain_link_active: bool,
    center_stage: Option<&CenterStageOverlay>,
    obstacles: &[BadgeRect],
    occupied_pulses: &[(BoardSide, DuelZone, i32, i32)],
    placed_badges: &mut Vec<BadgeRect>,
) -> BoardAuraGeometry {
    let mut geom = BoardAuraGeometry::default();
    if aura.is_empty() {
        return geom;
    }

    // 1. Protections & Immunities (Zone Aegis Domes, Single-Card/EMZ/Linked Shield Frames, and LP Shields)
    let mut shield_badge_emitted_for_zone: Vec<(DuelZone, AuraScope, &'static str)> = Vec::new();
    for (idx, sh) in aura.shields.iter().enumerate() {
        let zone = match sh.target {
            AuraShieldTarget::PlayerLp => {
                let side_idx = usize::from(sh.side == BoardSide::Opponent);
                geom.lp_shields[side_idx] = true;
                continue;
            }
            AuraShieldTarget::Zone(z) => z,
        };
        let spec = board_zone_spec(sh.side, zone);
        let on_emz =
            sh.on_emz && zone == DuelZone::MonsterZone && matches!(sh.scope, AuraScope::SingleCard);
        // Single-card & LinkedSlots protections on 5-slot Monster/S&T zones MUST NOT tint the entire 5-slot zone.
        if !on_emz && !is_sub_zone_scope_on_multislot(sh.scope, zone) {
            set_zone_mood_with_priority(
                &mut geom.zone_moods,
                sh.side,
                zone,
                AuraZoneMood::Protected,
            );
        }

        let badge_text = shield_badge_label(sh);
        let badge_w = compute_floating_badge_width(badge_text);
        let badge_key = (zone, sh.scope, badge_text);
        // Suppress redundant floating badges on narrow single-slot Field Zones symmetrically on
        // BOTH Player and Opponent sides whenever the exact same multi-card shield exists on any
        // non-Field zone for that side (e.g. Hugin, Dingirsu, Lord of the Heavenly Prison).
        let is_redundant_field_badge = zone == DuelZone::Field
            && !matches!(sh.scope, AuraScope::SingleCard)
            && aura.shields.iter().any(|other| {
                other.side == sh.side
                    && other.scope == sh.scope
                    && matches!(other.target, AuraShieldTarget::Zone(oz) if oz != DuelZone::Field)
                    && shield_badge_label(other) == badge_text
            });
        let show_badge = !is_redundant_field_badge
            && (!shield_badge_emitted_for_zone.contains(&badge_key)
                || sh.side == BoardSide::Player);
        if show_badge && !shield_badge_emitted_for_zone.contains(&badge_key) {
            shield_badge_emitted_for_zone.push(badge_key);
        }
        let (bx, by) = if on_emz {
            let emz = EMZ_SLOTS[emz_slot_for_side(sh.side)];
            if show_badge {
                let pos = resolve_emz_attached_badge_pos(
                    emz,
                    sh.side,
                    badge_w,
                    18,
                    obstacles,
                    placed_badges,
                );
                placed_badges.push(BadgeRect::from_center(pos.0, pos.1, badge_w, 18));
                pos
            } else {
                (emz.cx, emz.y + emz.h + 10)
            }
        } else {
            let ideal_x = if let AuraScope::LinkedSlots(mask) = sh.scope {
                let xs = linked_slot_xs(sh.side, mask);
                if xs.is_empty() {
                    spec.x + spec.w / 2
                } else {
                    xs.iter().copied().sum::<i32>() / xs.len() as i32
                }
            } else {
                spec.x + spec.w / 2
            };
            let ideal_y = if is_sub_zone_scope_on_multislot(sh.scope, zone) {
                match sh.side {
                    BoardSide::Player => spec.slot_body_y + spec.slot_body_h - 11,
                    BoardSide::Opponent => spec.slot_body_y + 11,
                }
            } else {
                match sh.side {
                    BoardSide::Player => spec.slot_body_y + 12,
                    BoardSide::Opponent => spec.slot_body_y + spec.slot_body_h - 12,
                }
            };
            if show_badge {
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
            }
        };
        geom.shields.push(AuraShieldOverlay {
            key: format!("aura-shield-{idx}"),
            kind: sh.primary_kind,
            side: sh.side,
            zone,
            scope: sh.scope,
            on_emz,
            is_temporary: sh.is_temporary(),
            accent_color: protection_accent_color(sh.primary_kind),
            badge_x: bx,
            badge_y: by,
            badge_w,
            badge_text,
            show_badge,
        });
    }

    // 2. Floodgates, Zone Locks & Self-Locks
    let mut lock_badge_emitted: Vec<(AuraFloodgateKind, DuelZone, bool, AuraScope)> = Vec::new();
    for (idx, lk) in aura.locks.iter().enumerate() {
        let spec = board_zone_spec(lk.side, lk.zone);
        let on_emz = lk.on_emz
            && lk.zone == DuelZone::MonsterZone
            && matches!(lk.scope, AuraScope::SingleCard);
        // Single-card self-locks on 5-slot zones MUST NOT tint the entire 5-slot zone.
        if !on_emz && !is_single_card_on_multislot(lk.scope, lk.zone) {
            let mood = if lk.is_self_lock {
                AuraZoneMood::SelfLocked
            } else {
                AuraZoneMood::Locked
            };
            set_zone_mood_with_priority(&mut geom.zone_moods, lk.side, lk.zone, mood);
        }

        let locked_slots = if lk.kind == AuraFloodgateKind::ZoneLock {
            locked_slot_xs(lk.side, lk.locked_slot_count.max(1))
        } else {
            Vec::new()
        };

        let key_tuple = (lk.kind, lk.zone, lk.is_self_lock, lk.scope);
        let show_badge = !lock_badge_emitted.contains(&key_tuple);
        if show_badge {
            lock_badge_emitted.push(key_tuple);
        }
        let badge_text = lock_badge_label(lk);
        let badge_w = compute_floating_badge_width(badge_text);
        let (bx, by) = if on_emz {
            let emz = EMZ_SLOTS[emz_slot_for_side(lk.side)];
            if show_badge {
                let pos = resolve_emz_attached_badge_pos(
                    emz,
                    lk.side,
                    badge_w,
                    18,
                    obstacles,
                    placed_badges,
                );
                placed_badges.push(BadgeRect::from_center(pos.0, pos.1, badge_w, 18));
                pos
            } else {
                (emz.cx, emz.y + emz.h + 10)
            }
        } else {
            let ideal_x = spec.x + spec.w / 2;
            let ideal_y = match lk.side {
                BoardSide::Player => spec.slot_body_y + spec.slot_body_h - 12,
                BoardSide::Opponent => spec.slot_body_y + 12,
            };
            if show_badge {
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
            }
        };

        let emblem_slot_idx = if lk.kind == AuraFloodgateKind::ZoneLock {
            0
        } else {
            geom.locks
                .iter()
                .filter(|prev| {
                    prev.kind != AuraFloodgateKind::ZoneLock
                        && prev.side == lk.side
                        && prev.zone == lk.zone
                        && prev.scope == lk.scope
                        && prev.on_emz == on_emz
                })
                .count() as u8
        };

        let show_clock_pip = if lk.is_temporary() && lk.kind != AuraFloodgateKind::ZoneLock {
            let (lx, ly) = lock_clock_pip_center(lk.side, lk.zone, lk.scope, on_emz);
            let collides_with_shield = geom.shields.iter().any(|sh| {
                if !sh.is_temporary {
                    return false;
                }
                if let AuraScope::LinkedSlots(mask) = sh.scope {
                    let spec = board_zone_spec(sh.side, sh.zone);
                    let w = CARD_SLOT_W + 6;
                    let h = CARD_SLOT_H + 6;
                    linked_slot_xs(sh.side, mask).iter().any(|&sx| {
                        let (px, py) = match sh.side {
                            BoardSide::Player => (sx - w / 2 + 6, spec.slot_cy - h / 2 + 6),
                            BoardSide::Opponent => (sx - w / 2 + w - 4, spec.slot_cy - h / 2 + 4),
                        };
                        let dx = lx - px;
                        let dy = ly - py;
                        dx * dx + dy * dy < 14 * 14
                    })
                } else {
                    let (px, py) = shield_clock_pip_center(sh.side, sh.zone, sh.scope, sh.on_emz);
                    let dx = lx - px;
                    let dy = ly - py;
                    dx * dx + dy * dy < 14 * 14
                }
            });
            let collides_with_prior_lock = geom.locks.iter().any(|prev| {
                if !prev.show_clock_pip {
                    return false;
                }
                let (px, py) = lock_clock_pip_center(prev.side, prev.zone, prev.scope, prev.on_emz);
                let dx = lx - px;
                let dy = ly - py;
                dx * dx + dy * dy < 14 * 14
            });
            !collides_with_shield && !collides_with_prior_lock
        } else {
            false
        };

        geom.locks.push(AuraLockOverlay {
            key: format!("aura-lock-{idx}"),
            kind: lk.kind,
            side: lk.side,
            zone: lk.zone,
            scope: lk.scope,
            on_emz,
            is_self_lock: lk.is_self_lock,
            is_temporary: lk.is_temporary(),
            show_clock_pip,
            emblem_slot_idx,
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
        set_zone_mood_with_priority(
            &mut geom.zone_moods,
            redir.side,
            DuelZone::GY,
            AuraZoneMood::Redirect,
        );
        set_zone_mood_with_priority(
            &mut geom.zone_moods,
            redir.side,
            dest_zone,
            AuraZoneMood::Redirect,
        );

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
            is_temporary: redir.is_temporary(),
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
    let emz_aura_active = has_active_emz_aura(aura);
    let has_unrespondable = aura
        .rule_modifiers
        .contains(&AuraRuleModifierKind::Unrespondable);
    let has_dual_hand_fast_track = aura
        .rule_modifiers
        .contains(&AuraRuleModifierKind::SpellFromHand)
        && aura
            .rule_modifiers
            .contains(&AuraRuleModifierKind::TrapFromHand);
    for (idx, &rule) in aura.rule_modifiers.iter().enumerate() {
        let (cx, cy, rect, badge_text, subtitle, accent_color) = match rule {
            AuraRuleModifierKind::Unrespondable => {
                let (ux, uy, r) =
                    unrespondable_layout(chain_link_active, center_stage, emz_aura_active);
                (ux, uy, r, "UNRESPONDABLE", "NO RESPONSE", "#FB7185")
            }
            AuraRuleModifierKind::NegationImmune => {
                let (ux, uy, r) = negation_immune_layout(
                    chain_link_active,
                    center_stage,
                    emz_aura_active,
                    has_unrespondable,
                );
                (ux, uy, r, "NO NEGATE", "ACTIVATION / EFFECT", "#38BDF8")
            }
            AuraRuleModifierKind::ExtraNormalSummon => {
                let mz = board_zone_spec(BoardSide::Player, DuelZone::MonsterZone);
                let ux = resolve_unoccupied_5slot_x(
                    BoardSide::Player,
                    DuelZone::MonsterZone,
                    PLAYMAT_CENTER_X,
                    occupied_pulses,
                );
                let uy = mz.slot_cy;
                let r = BadgeRect::from_center(ux, uy, 62, 54);
                (ux, uy, r, "+1 NORMAL SUMMON", "EXTRA SUMMON/SET", "#FBBF24")
            }
            AuraRuleModifierKind::TrapFromHand => {
                let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
                let preferred_x = if has_dual_hand_fast_track {
                    PLAYMAT_CENTER_X + 58
                } else {
                    PLAYMAT_CENTER_X
                };
                let ux = resolve_unoccupied_5slot_x(
                    BoardSide::Player,
                    DuelZone::SpellTrapZone,
                    preferred_x,
                    occupied_pulses,
                );
                let uy = st.slot_cy;
                let r = BadgeRect::from_center(ux, uy, 58, 52);
                (ux, uy, r, "TRAP FROM HAND", "ACTIVATE FROM HAND", "#EC4899")
            }
            AuraRuleModifierKind::SpellFromHand => {
                let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
                let preferred_x = if has_dual_hand_fast_track {
                    PLAYMAT_CENTER_X - 58
                } else {
                    PLAYMAT_CENTER_X
                };
                let ux = resolve_unoccupied_5slot_x(
                    BoardSide::Player,
                    DuelZone::SpellTrapZone,
                    preferred_x,
                    occupied_pulses,
                );
                let uy = st.slot_cy;
                let r = BadgeRect::from_center(ux, uy, 58, 52);
                (
                    ux,
                    uy,
                    r,
                    "SPELL FROM HAND",
                    "ACTIVATE FROM HAND",
                    "#10B981",
                )
            }
            AuraRuleModifierKind::TrapSetTurn => {
                let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
                let ux = resolve_unoccupied_5slot_x(
                    BoardSide::Player,
                    DuelZone::SpellTrapZone,
                    PLAYMAT_CENTER_X,
                    occupied_pulses,
                );
                let uy = st.slot_cy;
                let r = BadgeRect::from_center(ux, uy, 60, 72);
                (ux, uy, r, "SET-TURN TRAP", "NO 1-TURN WAIT", "#F59E0B")
            }
            AuraRuleModifierKind::HandReveal(side) => {
                let hand = board_zone_spec(side, DuelZone::Hand);
                let ux = PLAYMAT_CENTER_X;
                let uy = hand.slot_cy;
                let r = BadgeRect::from_center(ux, uy, 44, 30);
                let badge = match side {
                    BoardSide::Opponent => "OPP HAND REVEALED",
                    BoardSide::Player => "YOUR HAND REVEALED",
                };
                (ux, uy, r, badge, "KEEP REVEALED", "#38BDF8")
            }
            AuraRuleModifierKind::CostExemption => {
                let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
                let ux = resolve_unoccupied_5slot_x(
                    BoardSide::Player,
                    DuelZone::SpellTrapZone,
                    PLAYMAT_CENTER_X,
                    occupied_pulses,
                );
                let uy = st.slot_cy;
                let r = BadgeRect::from_center(ux, uy, 44, 34);
                (ux, uy, r, "NO COST", "COST EXEMPT", "#34D399")
            }
        };

        if matches!(
            rule,
            AuraRuleModifierKind::TrapSetTurn | AuraRuleModifierKind::CostExemption
        ) {
            placed_badges.push(rect);
        }
        let badge_w = compute_floating_badge_width(badge_text);
        let (bx, by) = if matches!(
            rule,
            AuraRuleModifierKind::Unrespondable | AuraRuleModifierKind::NegationImmune
        ) {
            (cx, cy)
        } else if matches!(
            rule,
            AuraRuleModifierKind::TrapSetTurn | AuraRuleModifierKind::CostExemption
        ) {
            let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
            let half_medallion = if rule == AuraRuleModifierKind::CostExemption {
                26
            } else {
                34
            };
            let max_cx = st.x + st.w - 6 - badge_w / 2;
            let right_x = cx + badge_w / 2 + half_medallion;
            let ideal_x = if right_x <= max_cx {
                right_x
            } else {
                cx - badge_w / 2 - half_medallion
            };
            let pos = resolve_zone_attached_badge_pos(
                st,
                ideal_x,
                cy,
                badge_w,
                18,
                obstacles,
                placed_badges,
            );
            placed_badges.push(BadgeRect::from_center(pos.0, pos.1, badge_w, 18));
            pos
        } else {
            let (ideal_x, ideal_y) = match rule {
                AuraRuleModifierKind::SpellFromHand if has_dual_hand_fast_track => {
                    let hand = board_zone_spec(BoardSide::Player, DuelZone::Hand);
                    let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
                    (cx - badge_w / 2 - 22, (hand.y + st.slot_cy) / 2 - 2)
                }
                AuraRuleModifierKind::TrapFromHand | AuraRuleModifierKind::SpellFromHand => {
                    let hand = board_zone_spec(BoardSide::Player, DuelZone::Hand);
                    let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
                    (cx + badge_w / 2 + 22, (hand.y + st.slot_cy) / 2 - 2)
                }
                AuraRuleModifierKind::HandReveal(BoardSide::Opponent) => (cx, cy + 26),
                AuraRuleModifierKind::HandReveal(BoardSide::Player) => (cx, cy - 26),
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

        let is_temporary = aura
            .rule_modifier_expiry(rule)
            .is_some_and(DurationExpirySpec::is_temporary);
        geom.rule_modifiers.push(AuraRuleModifierOverlay {
            key: format!("aura-rule-{idx}"),
            kind: rule,
            is_temporary,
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
        set_zone_mood_with_priority(
            &mut geom.zone_moods,
            BoardSide::Player,
            zone,
            AuraZoneMood::Origin,
        );
        let cx = spec.x + spec.w / 2;
        let cy = spec.slot_cy;
        let badge_text = origin_badge_label(origin);
        let badge_w = compute_floating_badge_width(badge_text);
        let ideal_y = spec.slot_body_y + spec.slot_body_h - 10;
        let pos = if zone == DuelZone::Hand {
            resolve_zone_attached_badge_pos(
                spec,
                cx,
                ideal_y,
                badge_w,
                18,
                obstacles,
                placed_badges,
            )
        } else {
            resolve_collision_free_badge_pos(cx, ideal_y, badge_w, 18, obstacles, placed_badges)
        };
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
                if !matches!(
                    rule.kind,
                    AuraRuleModifierKind::Unrespondable | AuraRuleModifierKind::NegationImmune
                ) {
                    {render_rule_modifier_vfx_svg(rule)}
                }
            }
        }
    }
}

/// Renders floating aura badges and Center-Stage Unrespondable / Negation-Immunity medallions above transitions.
pub fn render_aura_foreground_svg(geom: &BoardAuraGeometry) -> Element {
    rsx! {
        g { id: "board-aura-badge-layer", class: "board-aura-badge-layer",
            // Center-Stage Unrespondable & Negation-Immunity medallions
            for rule in &geom.rule_modifiers {
                if rule.kind == AuraRuleModifierKind::Unrespondable {
                    {render_unrespondable_medallion_svg(rule)}
                } else if rule.kind == AuraRuleModifierKind::NegationImmune {
                    {render_negation_immune_medallion_svg(rule)}
                }
            }

            // Collision-free floating badges for Shields, Locks, Redirects, Rule Modifiers & Origin Beacons
            for shield in &geom.shields {
                if shield.show_badge {
                    if shield.on_emz {
                        {render_emz_badge_leader_svg(
                            &format!("{}-leader", shield.key),
                            EMZ_SLOTS[emz_slot_for_side(shield.side)],
                            shield.badge_x,
                            shield.badge_y,
                            shield.badge_w,
                            shield.accent_color,
                        )}
                    }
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
                    if lock.on_emz {
                        {render_emz_badge_leader_svg(
                            &format!("{}-leader", lock.key),
                            EMZ_SLOTS[emz_slot_for_side(lock.side)],
                            lock.badge_x,
                            lock.badge_y,
                            lock.badge_w,
                            lock.accent_color,
                        )}
                    }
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
                if !matches!(
                    rule.kind,
                    AuraRuleModifierKind::Unrespondable | AuraRuleModifierKind::NegationImmune
                ) {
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

#[inline]
pub(crate) fn emz_badge_leader_segment(
    emz: EmzSlotSpec,
    bx: i32,
    by: i32,
    bw: i32,
) -> Option<(i32, i32, i32, i32)> {
    let emz_left = emz.x - 3;
    let emz_right = emz.x + emz.w + 3;
    let emz_top = emz.y - 3;
    let emz_bottom = emz.y + emz.h + 3;
    let ex = bx.clamp(emz_left, emz_right);
    let ey = by.clamp(emz_top, emz_bottom);
    let px = ex.clamp(bx - bw / 2, bx + bw / 2);
    let py = ey.clamp(by - 9, by + 9);
    let dx = px - ex;
    let dy = py - ey;
    if dx * dx + dy * dy > 36 {
        Some((ex, ey, px, py))
    } else {
        None
    }
}

fn render_emz_badge_leader_svg(
    key_id: &str,
    emz: EmzSlotSpec,
    bx: i32,
    by: i32,
    bw: i32,
    accent: &str,
) -> Element {
    let Some((ex, ey, px, py)) = emz_badge_leader_segment(emz, bx, by, bw) else {
        return rsx! {};
    };
    rsx! {
        g { key: "{key_id}", class: "board-aura-emz-leader",
            line {
                x1: "{ex}",
                y1: "{ey}",
                x2: "{px}",
                y2: "{py}",
                stroke: "{accent}",
                "stroke-width": "1.2",
                "stroke-dasharray": "3 3",
                "stroke-linecap": "round",
                opacity: "0.78",
            }
            circle {
                cx: "{ex}",
                cy: "{ey}",
                r: "2.2",
                fill: "{accent}",
                opacity: "0.9",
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
                    repeat_count: smil_repeat_count(),
                    begin: smil_begin("0s"),
                    fill: "freeze",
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

fn render_shield_crest_svg(
    kind: AuraProtectionKind,
    accent: &'static str,
    mid_x: i32,
    crest_y: i32,
) -> Element {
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
        polygon {
            points: "{crest_pts}",
            fill: "rgba(9, 13, 24, 0.85)",
            stroke: "{accent}",
            "stroke-width": "1.6",
        }
        if kind == AuraProtectionKind::Unaffected {
            circle {
                cx: "{mid_x}",
                cy: "{crest_y}",
                r: "4.2",
                fill: "#F0ABFC",
                stroke: "#38BDF8",
                "stroke-width": "1.1",
            }
        } else if kind == AuraProtectionKind::TargetImmune {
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
        } else if kind == AuraProtectionKind::DestructionReplacement {
            polyline {
                points: "{mid_x - 5},{crest_y} {mid_x - 1},{crest_y + 4} {mid_x + 6},{crest_y - 4}",
                fill: "none",
                stroke: "#FBBF24",
                "stroke-width": "1.8",
                "stroke-linecap": "round",
                "stroke-linejoin": "round",
            }
        } else if kind == AuraProtectionKind::DestructionImmune {
            // Reinforced inner bastion / pillar chevron
            polygon {
                points: "{mid_x},{crest_y - 6} {mid_x + 5},{crest_y - 2} {mid_x + 4},{crest_y + 4} {mid_x},{crest_y + 7} {mid_x - 4},{crest_y + 4} {mid_x - 5},{crest_y - 2}",
                fill: "rgba(16, 185, 129, 0.28)",
                stroke: "{accent}",
                "stroke-width": "1.3",
            }
            line {
                x1: "{mid_x}",
                y1: "{crest_y - 4}",
                x2: "{mid_x}",
                y2: "{crest_y + 5}",
                stroke: "#D1FAE5",
                "stroke-width": "1.4",
                "stroke-linecap": "round",
            }
        } else if kind == AuraProtectionKind::BattleIndestructible {
            // Crossed battle blades inside the shield
            line {
                x1: "{mid_x - 4}",
                y1: "{crest_y - 4}",
                x2: "{mid_x + 4}",
                y2: "{crest_y + 4}",
                stroke: "#DBEAFE",
                "stroke-width": "1.5",
                "stroke-linecap": "round",
            }
            line {
                x1: "{mid_x + 4}",
                y1: "{crest_y - 4}",
                x2: "{mid_x - 4}",
                y2: "{crest_y + 4}",
                stroke: "{accent}",
                "stroke-width": "1.5",
                "stroke-linecap": "round",
            }
            circle {
                cx: "{mid_x}",
                cy: "{crest_y}",
                r: "1.6",
                fill: "#EFF6FF",
            }
        } else if kind == AuraProtectionKind::AttackTargetImmune {
            // Deflected upward attack arrow with diagonal bar
            polyline {
                points: "{mid_x - 3},{crest_y - 1} {mid_x},{crest_y - 5} {mid_x + 3},{crest_y - 1}",
                fill: "none",
                stroke: "#CFFAFE",
                "stroke-width": "1.4",
                "stroke-linecap": "round",
                "stroke-linejoin": "round",
            }
            line {
                x1: "{mid_x}",
                y1: "{crest_y - 4}",
                x2: "{mid_x}",
                y2: "{crest_y + 5}",
                stroke: "#CFFAFE",
                "stroke-width": "1.3",
                "stroke-linecap": "round",
            }
            line {
                x1: "{mid_x - 5}",
                y1: "{crest_y + 4}",
                x2: "{mid_x + 5}",
                y2: "{crest_y - 4}",
                stroke: "{accent}",
                "stroke-width": "1.7",
                "stroke-linecap": "round",
            }
        } else if kind == AuraProtectionKind::BanishImmune {
            // Barred dimensional rift ring
            circle {
                cx: "{mid_x}",
                cy: "{crest_y}",
                r: "4.6",
                fill: "none",
                stroke: "{accent}",
                "stroke-width": "1.3",
                "stroke-dasharray": "3 2",
            }
            line {
                x1: "{mid_x - 5}",
                y1: "{crest_y + 4}",
                x2: "{mid_x + 5}",
                y2: "{crest_y - 4}",
                stroke: "#EDE9FE",
                "stroke-width": "1.6",
                "stroke-linecap": "round",
            }
        } else if kind == AuraProtectionKind::TributeImmune {
            // Barred tribute altar pyramid
            polygon {
                points: "{mid_x},{crest_y - 5} {mid_x + 5},{crest_y + 4} {mid_x - 5},{crest_y + 4}",
                fill: "none",
                stroke: "#FEF3C7",
                "stroke-width": "1.3",
                "stroke-linejoin": "round",
            }
            line {
                x1: "{mid_x - 5}",
                y1: "{crest_y + 5}",
                x2: "{mid_x + 5}",
                y2: "{crest_y - 4}",
                stroke: "{accent}",
                "stroke-width": "1.7",
                "stroke-linecap": "round",
            }
        } else if kind == AuraProtectionKind::ControlSwitchImmune {
            // Barred control-swap double arrows (control cannot switch)
            path {
                d: "M {mid_x - 5} {crest_y - 2} L {mid_x + 5} {crest_y - 2} M {mid_x + 2} {crest_y - 5} L {mid_x + 5} {crest_y - 2} L {mid_x + 2} {crest_y + 1}",
                fill: "none",
                stroke: "#FAE8FF",
                "stroke-width": "1.2",
                "stroke-linecap": "round",
                "stroke-linejoin": "round",
            }
            path {
                d: "M {mid_x + 5} {crest_y + 3} L {mid_x - 5} {crest_y + 3} M {mid_x - 2} {crest_y} L {mid_x - 5} {crest_y + 3} L {mid_x - 2} {crest_y + 6}",
                fill: "none",
                stroke: "#FAE8FF",
                "stroke-width": "1.2",
                "stroke-linecap": "round",
                "stroke-linejoin": "round",
            }
            line {
                x1: "{mid_x - 5}",
                y1: "{crest_y + 5}",
                x2: "{mid_x + 5}",
                y2: "{crest_y - 5}",
                stroke: "{accent}",
                "stroke-width": "1.8",
                "stroke-linecap": "round",
            }
        } else {
            // DamagePrevention ("0" barrier glyph)
            text {
                x: "{mid_x}",
                y: "{crest_y + 3}",
                "text-anchor": "middle",
                fill: "#CCFBF1",
                "font-size": "9",
                "font-weight": "900",
                "0"
            }
        }
    }
}

/// Compact corner clock pip visually distinguishing temporary (turn/phase/battle-scoped) aura
/// overlays from permanent continuous auras and Rest-of-Duel self-locks (`B2-10`, `B2-12`).
fn render_temp_aura_clock_pip_svg(cx: i32, cy: i32, accent: &'static str) -> Element {
    rsx! {
        g { class: "board-aura-temp-clock-pip",
            circle {
                cx: "{cx}",
                cy: "{cy}",
                r: "5.5",
                fill: "rgba(9, 13, 24, 0.94)",
                stroke: "{accent}",
                "stroke-width": "1.25",
            }
            line {
                x1: "{cx}",
                y1: "{cy}",
                x2: "{cx}",
                y2: "{cy - 3}",
                stroke: "#E0F2FE",
                "stroke-width": "1.1",
                "stroke-linecap": "round",
            }
            line {
                x1: "{cx}",
                y1: "{cy}",
                x2: "{cx + 2}",
                y2: "{cy}",
                stroke: "#E0F2FE",
                "stroke-width": "1.1",
                "stroke-linecap": "round",
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_single_slot_shield_frame_svg(
    side: BoardSide,
    kind: AuraProtectionKind,
    accent: &'static str,
    slot_cx: i32,
    slot_cy: i32,
    slot_w: i32,
    slot_h: i32,
    is_temporary: bool,
) -> Element {
    let w = slot_w + 6;
    let h = slot_h + 6;
    let box_x = slot_cx - w / 2;
    let box_y = slot_cy - h / 2;
    let dx1 = box_x - 2;
    let dx2 = box_x + w + 2;
    let (dome_path, dome_fill_path, crest_y) = match side {
        BoardSide::Player => {
            let base_y = box_y + h - 4;
            let arch_y = box_y - 10;
            (
                format!("M {dx1} {base_y} Q {slot_cx} {arch_y} {dx2} {base_y}"),
                format!("M {dx1} {base_y} Q {slot_cx} {arch_y} {dx2} {base_y} L {dx2} {base_y} Z"),
                slot_cy - slot_h / 2 + 8,
            )
        }
        BoardSide::Opponent => {
            let base_y = box_y + 4;
            let arch_y = box_y + h + 10;
            (
                format!("M {dx1} {base_y} Q {slot_cx} {arch_y} {dx2} {base_y}"),
                format!("M {dx1} {base_y} Q {slot_cx} {arch_y} {dx2} {base_y} L {dx2} {base_y} Z"),
                slot_cy + slot_h / 2 - 8,
            )
        }
    };
    let anim_cls = match kind {
        AuraProtectionKind::Unaffected => "duel-anim-aegis-prism",
        AuraProtectionKind::DestructionReplacement => "duel-anim-intercept-flash",
        _ => "duel-anim-aegis-shimmer",
    };
    let fill_grad = if kind == AuraProtectionKind::Unaffected {
        "url(#aegis-prism-grad)"
    } else {
        "url(#aegis-dome-grad)"
    };
    let stroke_dash = if is_temporary { "5 3" } else { "none" };
    rsx! {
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
                "stroke-width": "2.2",
                "stroke-dasharray": "{stroke_dash}",
                "stroke-linecap": "round",
            }
            rect {
                x: "{box_x}",
                y: "{box_y}",
                width: "{w}",
                height: "{h}",
                rx: "6",
                fill: "{accent}",
                "fill-opacity": "0.13",
                stroke: "{accent}",
                "stroke-width": "1.65",
                "stroke-dasharray": "{stroke_dash}",
            }
        }
        {render_shield_crest_svg(kind, accent, slot_cx, crest_y)}
        if is_temporary {
            {
                let (pip_x, pip_y) = match side {
                    BoardSide::Player => (box_x + 6, box_y + 6),
                    BoardSide::Opponent => (box_x + w - 4, box_y + 4),
                };
                render_temp_aura_clock_pip_svg(pip_x, pip_y, accent)
            }
        }
    }
}

fn render_protection_shield_svg(shield: &AuraShieldOverlay) -> Element {
    let spec = board_zone_spec(shield.side, shield.zone);
    let accent = shield.accent_color;

    if let AuraScope::LinkedSlots(mask) = shield.scope {
        let xs = linked_slot_xs(shield.side, mask);
        if !xs.is_empty() && matches!(shield.zone, DuelZone::MonsterZone | DuelZone::SpellTrapZone)
        {
            return rsx! {
                g {
                    key: "{shield.key}",
                    id: "{shield.key}",
                    class: "board-aura-shield board-aura-shield-linked",
                    "data-protection-kind": "{shield.badge_text}",
                    "data-aura-scope": "linked-slots",
                    "data-linked-mask": "{mask}",
                    "data-temporary": if shield.is_temporary { "true" } else { "false" },
                    for (s_idx , &sx) in xs.iter().enumerate() {
                        g {
                            key: "{shield.key}-linked-{s_idx}",
                            {render_single_slot_shield_frame_svg(
                                shield.side,
                                shield.kind,
                                accent,
                                sx,
                                spec.slot_cy,
                                CARD_SLOT_W,
                                CARD_SLOT_H,
                                shield.is_temporary,
                            )}
                        }
                    }
                }
            };
        }
    }

    if shield.on_emz
        && shield.zone == DuelZone::MonsterZone
        && matches!(shield.scope, AuraScope::SingleCard)
    {
        let emz = EMZ_SLOTS[emz_slot_for_side(shield.side)];
        return rsx! {
            g {
                key: "{shield.key}",
                id: "{shield.key}",
                class: "board-aura-shield board-aura-shield-single board-aura-shield-emz",
                "data-protection-kind": "{shield.badge_text}",
                "data-aura-scope": "single-card",
                "data-on-emz": "true",
                "data-temporary": if shield.is_temporary { "true" } else { "false" },
                {render_single_slot_shield_frame_svg(
                    shield.side,
                    shield.kind,
                    accent,
                    emz.cx,
                    emz.cy,
                    CARD_SLOT_W,
                    CARD_SLOT_H,
                    shield.is_temporary,
                )}
            }
        };
    }

    let single_card_multislot = is_single_card_on_multislot(shield.scope, shield.zone);
    let single_card_flank = is_single_card_on_flank(shield.scope, shield.zone);
    if single_card_multislot || single_card_flank {
        let mid_x = spec.x + spec.w / 2;
        let (slot_w, slot_h) = if single_card_flank {
            (FLANK_CARD_W, FLANK_CARD_H)
        } else {
            (CARD_SLOT_W, CARD_SLOT_H)
        };
        return rsx! {
            g {
                key: "{shield.key}",
                id: "{shield.key}",
                class: "board-aura-shield board-aura-shield-single",
                "data-protection-kind": "{shield.badge_text}",
                "data-aura-scope": "single-card",
                "data-temporary": if shield.is_temporary { "true" } else { "false" },
                {render_single_slot_shield_frame_svg(
                    shield.side,
                    shield.kind,
                    accent,
                    mid_x,
                    spec.slot_cy,
                    slot_w,
                    slot_h,
                    shield.is_temporary,
                )}
            }
        };
    }

    let (mid_x, crest_y) = shield_crest_center(shield.side, shield.zone, shield.scope, false);
    let dx1 = spec.x + 6;
    let dx2 = spec.x + spec.w - 6;
    let (dome_path, dome_fill_path) = match shield.side {
        BoardSide::Player => {
            let base_y = spec.slot_body_y + spec.slot_body_h - 6;
            let arch_y = spec.slot_body_y - 10;
            (
                format!("M {dx1} {base_y} Q {mid_x} {arch_y} {dx2} {base_y}"),
                format!("M {dx1} {base_y} Q {mid_x} {arch_y} {dx2} {base_y} L {dx2} {base_y} Z"),
            )
        }
        BoardSide::Opponent => {
            let base_y = spec.slot_body_y + 6;
            let arch_y = spec.slot_body_y + spec.slot_body_h + 10;
            (
                format!("M {dx1} {base_y} Q {mid_x} {arch_y} {dx2} {base_y}"),
                format!("M {dx1} {base_y} Q {mid_x} {arch_y} {dx2} {base_y} L {dx2} {base_y} Z"),
            )
        }
    };
    let box_x = spec.x + 3;
    let box_y = spec.slot_body_y + 3;
    let box_w = spec.w - 6;
    let box_h = spec.slot_body_h - 6;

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

    rsx! {
        g {
            key: "{shield.key}",
            id: "{shield.key}",
            class: "board-aura-shield",
            "data-protection-kind": "{shield.badge_text}",
            "data-aura-scope": "zone",
            "data-temporary": if shield.is_temporary { "true" } else { "false" },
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
                    "stroke-dasharray": if shield.is_temporary { "6 3" } else { "none" },
                    "stroke-linecap": "round",
                }
                rect {
                    x: "{box_x}",
                    y: "{box_y}",
                    width: "{box_w}",
                    height: "{box_h}",
                    rx: "6",
                    fill: "{accent}",
                    "fill-opacity": "0.07",
                    stroke: "{accent}",
                    "stroke-width": "1.35",
                    "stroke-dasharray": if shield.is_temporary { "4 3" } else { "none" },
                }
            }
            {render_shield_crest_svg(shield.kind, accent, mid_x, crest_y)}
            if shield.is_temporary {
                {
                    let (pip_x, pip_y) = match shield.side {
                        BoardSide::Player => (box_x + 8, box_y + 8),
                        BoardSide::Opponent => (box_x + box_w - 8, box_y + 8),
                    };
                    render_temp_aura_clock_pip_svg(pip_x, pip_y, accent)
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
        "rgba(245, 158, 11, 0.11)"
    } else {
        "rgba(244, 63, 94, 0.09)"
    };
    let single_card_multislot = is_single_card_on_multislot(lock.scope, lock.zone);
    let single_card_flank = is_single_card_on_flank(lock.scope, lock.zone);
    let single_card = single_card_multislot || single_card_flank;
    let on_emz = lock.on_emz && single_card_multislot && lock.zone == DuelZone::MonsterZone;
    let (padlock_x, padlock_y) = lock_padlock_center_slot(
        lock.side,
        lock.zone,
        lock.scope,
        on_emz,
        lock.emblem_slot_idx,
    );
    let (box_x, box_y, box_w, box_h) = lock_bounding_box(lock.side, lock.zone, lock.scope, on_emz);
    let (clock_x, clock_y) = lock_clock_pip_center(lock.side, lock.zone, lock.scope, on_emz);
    let scope_attr = if single_card { "single-card" } else { "zone" };

    rsx! {
        g {
            key: "{lock.key}",
            id: "{lock.key}",
            class: if lock.is_self_lock { "board-aura-self-lock" } else { "board-aura-floodgate" },
            "data-aura-scope": "{scope_attr}",
            "data-on-emz": if on_emz { "true" } else { "false" },
            "data-temporary": if lock.is_temporary { "true" } else { "false" },
            rect {
                x: "{box_x}",
                y: "{box_y}",
                width: "{box_w}",
                height: "{box_h}",
                rx: "6",
                fill: "{fill_tint}",
                stroke: "{accent}",
                "stroke-width": if lock.is_self_lock { "1.7" } else { "2.1" },
                "stroke-dasharray": if lock.is_temporary { "4 4" } else { "none" },
                class: "{anim_cls}",
            }
            if lock.show_clock_pip {
                {render_temp_aura_clock_pip_svg(clock_x, clock_y, accent)}
            }
            circle {
                cx: "{padlock_x}",
                cy: "{padlock_y}",
                r: "9.5",
                fill: "rgba(9, 13, 24, 0.94)",
                stroke: "{accent}",
                "stroke-width": "1.5",
            }
            {render_lock_emblem_svg(lock.kind, accent, padlock_x, padlock_y)}
        }
    }
}

/// Renders a distinct, readable SVG glyph inside the `r=9.5` lock medallion for each
/// compiler-emitted `AuraFloodgateKind` so Summon, Activation, Effect Negate, Banish,
/// Attack, Material, and Generic floodgate/restriction locks are immediately distinguishable.
fn render_lock_emblem_svg(
    kind: AuraFloodgateKind,
    accent: &'static str,
    cx: i32,
    cy: i32,
) -> Element {
    match kind {
        AuraFloodgateKind::SummonLock => rsx! {
            // Slashed summon star / portal
            polygon {
                points: "{cx},{cy - 5} {cx + 2},{cy - 2} {cx + 5},{cy} {cx + 2},{cy + 2} {cx},{cy + 5} {cx - 2},{cy + 2} {cx - 5},{cy} {cx - 2},{cy - 2}",
                fill: "none",
                stroke: "#F8FAFC",
                "stroke-width": "1.15",
                "stroke-linejoin": "round",
            }
            line {
                x1: "{cx - 5}",
                y1: "{cy + 5}",
                x2: "{cx + 5}",
                y2: "{cy - 5}",
                stroke: "{accent}",
                "stroke-width": "1.7",
                "stroke-linecap": "round",
            }
        },
        AuraFloodgateKind::ActivationLock => rsx! {
            // Slashed activation lightning bolt
            polyline {
                points: "{cx + 1},{cy - 5} {cx - 3},{cy} {cx + 1},{cy} {cx - 1},{cy + 5}",
                fill: "none",
                stroke: "#F8FAFC",
                "stroke-width": "1.35",
                "stroke-linecap": "round",
                "stroke-linejoin": "round",
            }
            line {
                x1: "{cx - 5}",
                y1: "{cy + 5}",
                x2: "{cx + 5}",
                y2: "{cy - 5}",
                stroke: "{accent}",
                "stroke-width": "1.7",
                "stroke-linecap": "round",
            }
        },
        AuraFloodgateKind::EffectNegate => rsx! {
            // Negation cross-slash emblem
            circle {
                cx: "{cx}",
                cy: "{cy}",
                r: "5.2",
                fill: "none",
                stroke: "#F8FAFC",
                "stroke-width": "1.2",
            }
            line {
                x1: "{cx - 3}",
                y1: "{cy - 3}",
                x2: "{cx + 3}",
                y2: "{cy + 3}",
                stroke: "{accent}",
                "stroke-width": "1.7",
                "stroke-linecap": "round",
            }
            line {
                x1: "{cx + 3}",
                y1: "{cy - 3}",
                x2: "{cx - 3}",
                y2: "{cy + 3}",
                stroke: "{accent}",
                "stroke-width": "1.7",
                "stroke-linecap": "round",
            }
        },
        AuraFloodgateKind::BanishLock => rsx! {
            // Sealed dimensional banish vortex ring with diagonal bar
            circle {
                cx: "{cx}",
                cy: "{cy}",
                r: "5",
                fill: "none",
                stroke: "#F8FAFC",
                "stroke-width": "1.25",
                "stroke-dasharray": "3 2",
            }
            circle {
                cx: "{cx}",
                cy: "{cy}",
                r: "2",
                fill: "none",
                stroke: "{accent}",
                "stroke-width": "1.1",
            }
            line {
                x1: "{cx - 5}",
                y1: "{cy + 5}",
                x2: "{cx + 5}",
                y2: "{cy - 5}",
                stroke: "{accent}",
                "stroke-width": "1.7",
                "stroke-linecap": "round",
            }
        },
        AuraFloodgateKind::AttackLock => rsx! {
            // Slashed attack blade / chevron
            polyline {
                points: "{cx - 3},{cy - 2} {cx},{cy - 5} {cx + 3},{cy - 2}",
                fill: "none",
                stroke: "#F8FAFC",
                "stroke-width": "1.35",
                "stroke-linecap": "round",
                "stroke-linejoin": "round",
            }
            line {
                x1: "{cx}",
                y1: "{cy - 4}",
                x2: "{cx}",
                y2: "{cy + 5}",
                stroke: "#F8FAFC",
                "stroke-width": "1.3",
                "stroke-linecap": "round",
            }
            line {
                x1: "{cx - 5}",
                y1: "{cy + 4}",
                x2: "{cx + 5}",
                y2: "{cy - 4}",
                stroke: "{accent}",
                "stroke-width": "1.75",
                "stroke-linecap": "round",
            }
        },
        AuraFloodgateKind::MaterialLock => rsx! {
            // Slashed linked material nodes
            circle {
                cx: "{cx - 3}",
                cy: "{cy - 2}",
                r: "2.1",
                fill: "none",
                stroke: "#F8FAFC",
                "stroke-width": "1.2",
            }
            circle {
                cx: "{cx + 3}",
                cy: "{cy + 2}",
                r: "2.1",
                fill: "none",
                stroke: "#F8FAFC",
                "stroke-width": "1.2",
            }
            line {
                x1: "{cx - 1}",
                y1: "{cy - 1}",
                x2: "{cx + 1}",
                y2: "{cy + 1}",
                stroke: "#F8FAFC",
                "stroke-width": "1.1",
            }
            line {
                x1: "{cx - 5}",
                y1: "{cy + 5}",
                x2: "{cx + 5}",
                y2: "{cy - 5}",
                stroke: "{accent}",
                "stroke-width": "1.7",
                "stroke-linecap": "round",
            }
        },
        AuraFloodgateKind::ZoneLock | AuraFloodgateKind::GenericFloodgate => rsx! {
            // Classic padlock emblem
            path {
                d: "M {cx - 3} {cy - 1} V {cy - 4} A 3 3 0 0 1 {cx + 3} {cy - 4} V {cy - 1}",
                fill: "none",
                stroke: "#F8FAFC",
                "stroke-width": "1.3",
            }
            rect {
                x: "{cx - 5}",
                y: "{cy - 1}",
                width: "10",
                height: "7",
                rx: "1.5",
                fill: "{accent}",
            }
        },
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
            "data-temporary": if redir.is_temporary { "true" } else { "false" },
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
                "stroke-dasharray": if redir.is_temporary { "7 5" } else { "none" },
                "stroke-linecap": "round",
                "marker-end": "{marker}",
                class: "duel-anim-redirect-stream",
            }
            if redir.is_temporary {
                {render_temp_aura_clock_pip_svg(ix + 12, iy - 12, accent)}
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
                        begin: smil_begin(begin_s.to_string()),
                        repeat_count: smil_repeat_count(),
                        fill: "freeze",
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
            let temp_attr = if rule.is_temporary { "true" } else { "false" };
            rsx! {
                g {
                    key: "{rule.key}",
                    id: "{rule.key}",
                    class: "board-aura-extra-ns",
                    "data-temporary": "{temp_attr}",
                    g { class: "duel-anim-extra-ns-halo",
                        circle {
                            cx: "{cx}",
                            cy: "{cy}",
                            r: "24",
                            fill: "rgba(251, 191, 36, 0.12)",
                            stroke: "#FBBF24",
                            "stroke-width": "2",
                            "stroke-dasharray": if rule.is_temporary { "4 4" } else { "7 4" },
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
                    if rule.is_temporary {
                        {render_temp_aura_clock_pip_svg(cx + 18, cy - 18, "#FBBF24")}
                    }
                }
            }
        }
        AuraRuleModifierKind::TrapFromHand | AuraRuleModifierKind::SpellFromHand => {
            let is_spell = rule.kind == AuraRuleModifierKind::SpellFromHand;
            let (glow_col, core_col, dot_fill) = if is_spell {
                ("#10B981", "#34D399", "#D1FAE5")
            } else {
                ("#EC4899", "#F472B6", "#FCE7F3")
            };
            let hand = board_zone_spec(BoardSide::Player, DuelZone::Hand);
            let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
            let cx = rule.cx.clamp(hand.x + 24, hand.x + hand.w - 24);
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
            let temp_attr = if rule.is_temporary { "true" } else { "false" };
            rsx! {
                g {
                    key: "{rule.key}",
                    id: "{rule.key}",
                    class: "board-aura-fasttrack",
                    "data-temporary": "{temp_attr}",
                    path {
                        d: "{bolt_d}",
                        fill: "none",
                        stroke: "{glow_col}",
                        "stroke-width": "5",
                        "stroke-linecap": "round",
                        "stroke-linejoin": "round",
                        opacity: "0.28",
                    }
                    path {
                        d: "{bolt_d}",
                        fill: "none",
                        stroke: "{core_col}",
                        "stroke-width": "2.2",
                        "stroke-dasharray": if rule.is_temporary { "5 4" } else { "none" },
                        "stroke-linecap": "round",
                        "stroke-linejoin": "round",
                        class: "duel-anim-fasttrack-bolt",
                    }
                    circle {
                        r: "3.6",
                        fill: "{dot_fill}",
                        stroke: "{glow_col}",
                        "stroke-width": "1.3",
                        class: "duel-kinetic-only",
                        animateMotion {
                            path: "{bolt_d}",
                            dur: "1.1s",
                            repeat_count: smil_repeat_count(),
                            begin: smil_begin("0s"),
                            fill: "freeze",
                        }
                    }
                    if rule.is_temporary {
                        {render_temp_aura_clock_pip_svg(cx + 12, mid_y - 14, core_col)}
                    }
                }
            }
        }
        AuraRuleModifierKind::TrapSetTurn => {
            let cx = rule.cx;
            let cy = rule.cy;
            let w = CARD_SLOT_W - 4;
            let h = CARD_SLOT_H - 4;
            let bolt_d = format!(
                "M {} {} L {} {} L {} {} L {} {}",
                cx - 21,
                cy + 10,
                cx - 5,
                cy - 10,
                cx + 5,
                cy + 8,
                cx + 21,
                cy - 10
            );
            let temp_attr = if rule.is_temporary { "true" } else { "false" };
            rsx! {
                g {
                    key: "{rule.key}",
                    id: "{rule.key}",
                    class: "board-aura-fasttrack",
                    "data-temporary": "{temp_attr}",
                    rect {
                        x: "{cx - w / 2}",
                        y: "{cy - h / 2}",
                        width: "{w}",
                        height: "{h}",
                        rx: "5",
                        fill: "rgba(245, 158, 11, 0.14)",
                        stroke: "#F59E0B",
                        "stroke-width": "1.7",
                        "stroke-dasharray": if rule.is_temporary { "3 3" } else { "5 3" },
                        class: "duel-anim-self-lock-pulse",
                    }
                    path {
                        d: "{bolt_d}",
                        fill: "none",
                        stroke: "#F59E0B",
                        "stroke-width": "4.2",
                        "stroke-linecap": "round",
                        "stroke-linejoin": "round",
                        opacity: "0.28",
                    }
                    path {
                        d: "{bolt_d}",
                        fill: "none",
                        stroke: "#FDE68A",
                        "stroke-width": "2",
                        "stroke-linecap": "round",
                        "stroke-linejoin": "round",
                        class: "duel-anim-fasttrack-bolt",
                    }
                    if rule.is_temporary {
                        {render_temp_aura_clock_pip_svg(cx + w / 2 - 4, cy - h / 2 + 4, "#F59E0B")}
                    }
                }
            }
        }
        AuraRuleModifierKind::HandReveal(side) => {
            let hand = board_zone_spec(side, DuelZone::Hand);
            let cx = rule.cx;
            let cy = rule.cy;
            let accent = rule.accent_color;
            let temp_attr = if rule.is_temporary { "true" } else { "false" };
            rsx! {
                g {
                    key: "{rule.key}",
                    id: "{rule.key}",
                    class: "board-aura-hand-reveal",
                    "data-temporary": "{temp_attr}",
                    rect {
                        x: "{hand.x + 3}",
                        y: "{hand.slot_body_y + 3}",
                        width: "{hand.w - 6}",
                        height: "{hand.slot_body_h - 6}",
                        rx: "6",
                        fill: "rgba(56, 189, 248, 0.10)",
                        stroke: "{accent}",
                        "stroke-width": "1.6",
                        "stroke-dasharray": if rule.is_temporary { "4 4" } else { "6 3" },
                        class: "duel-anim-aegis-shimmer",
                    }
                    circle {
                        cx: "{cx}",
                        cy: "{cy}",
                        r: "12",
                        fill: "rgba(9, 13, 24, 0.92)",
                        stroke: "{accent}",
                        "stroke-width": "1.5",
                    }
                    // Open eye reveal emblem
                    path {
                        d: "M {cx - 8} {cy} Q {cx} {cy - 7} {cx + 8} {cy} Q {cx} {cy + 7} {cx - 8} {cy} Z",
                        fill: "rgba(56, 189, 248, 0.22)",
                        stroke: "#E0F2FE",
                        "stroke-width": "1.35",
                        "stroke-linejoin": "round",
                    }
                    circle {
                        cx: "{cx}",
                        cy: "{cy}",
                        r: "2.6",
                        fill: "{accent}",
                        stroke: "#F8FAFC",
                        "stroke-width": "0.9",
                    }
                    if rule.is_temporary {
                        {render_temp_aura_clock_pip_svg(cx + 12, cy - 10, accent)}
                    }
                }
            }
        }
        AuraRuleModifierKind::CostExemption => {
            let cx = rule.cx;
            let cy = rule.cy;
            let accent = rule.accent_color;
            let temp_attr = if rule.is_temporary { "true" } else { "false" };
            rsx! {
                g {
                    key: "{rule.key}",
                    id: "{rule.key}",
                    class: "board-aura-cost-exemption",
                    "data-temporary": "{temp_attr}",
                    circle {
                        cx: "{cx}",
                        cy: "{cy}",
                        r: "14",
                        fill: "rgba(9, 18, 20, 0.92)",
                        stroke: "{accent}",
                        "stroke-width": "1.8",
                        "stroke-dasharray": if rule.is_temporary { "4 3" } else { "none" },
                    }
                    text {
                        x: "{cx}",
                        y: "{cy + 3}",
                        "text-anchor": "middle",
                        fill: "#D1FAE5",
                        "font-size": "9",
                        "font-weight": "900",
                        "0$"
                    }
                    line {
                        x1: "{cx - 9}",
                        y1: "{cy + 9}",
                        x2: "{cx + 9}",
                        y2: "{cy - 9}",
                        stroke: "{accent}",
                        "stroke-width": "1.8",
                        "stroke-linecap": "round",
                    }
                    if rule.is_temporary {
                        {render_temp_aura_clock_pip_svg(cx + 12, cy - 11, accent)}
                    }
                }
            }
        }
        AuraRuleModifierKind::Unrespondable | AuraRuleModifierKind::NegationImmune => rsx! {},
    }
}

fn render_negation_immune_medallion_svg(rule: &AuraRuleModifierOverlay) -> Element {
    let cx = rule.cx;
    let cy = rule.cy;
    let w = rule.rect.w;
    let h = rule.rect.h;
    let x = rule.rect.x;
    let y = rule.rect.y;
    let accent = rule.accent_color;
    let temp_attr = if rule.is_temporary { "true" } else { "false" };

    rsx! {
        g {
            key: "{rule.key}",
            id: "aura-negation-immune-wave",
            class: "board-aura-negation-immune",
            "data-temporary": "{temp_attr}",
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
                    "stroke-dasharray": if rule.is_temporary { "4 2.5" } else { "none" },
                    opacity: "0.75",
                }
            }
            rect {
                x: "{x}",
                y: "{y}",
                width: "{w}",
                height: "{h}",
                rx: "10",
                fill: "rgba(9, 17, 30, 0.94)",
                stroke: "{accent}",
                "stroke-width": "1.8",
                "stroke-dasharray": if rule.is_temporary { "4 2.5" } else { "none" },
            }
            // Shield crest emblem with verified check inside (distinct from Unrespondable padlock)
            polygon {
                points: "{x + 12},{cy - 7} {x + 18},{cy - 4} {x + 17},{cy + 3} {x + 12},{cy + 7} {x + 7},{cy + 3} {x + 6},{cy - 4}",
                fill: "rgba(56, 189, 248, 0.22)",
                stroke: "{accent}",
                "stroke-width": "1.4",
            }
            polyline {
                points: "{x + 9},{cy} {x + 11},{cy + 3} {x + 15},{cy - 3}",
                fill: "none",
                stroke: "#E0F2FE",
                "stroke-width": "1.5",
                "stroke-linecap": "round",
                "stroke-linejoin": "round",
            }
            text {
                x: "{cx + 11}",
                y: "{cy - 3}",
                "text-anchor": "middle",
                fill: "#E0F2FE",
                "font-size": "7.4",
                "font-weight": "900",
                "letter-spacing": "0.05em",
                "{rule.badge_text}"
            }
            text {
                x: "{cx + 11}",
                y: "{cy + 9}",
                "text-anchor": "middle",
                fill: "#7DD3FC",
                "font-size": "6.0",
                "font-weight": "700",
                "letter-spacing": "0.04em",
                "{rule.subtitle}"
            }
            if rule.is_temporary {
                {render_temp_aura_clock_pip_svg(x + w - 4, y + 4, accent)}
            }
        }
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
    let temp_attr = if rule.is_temporary { "true" } else { "false" };

    rsx! {
        g {
            key: "{rule.key}",
            id: "aura-unrespondable-wave",
            class: "board-aura-unrespondable",
            "data-temporary": "{temp_attr}",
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
                    "stroke-dasharray": if rule.is_temporary { "4 2.5" } else { "none" },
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
                "stroke-dasharray": if rule.is_temporary { "4 2.5" } else { "none" },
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
            if rule.is_temporary {
                {render_temp_aura_clock_pip_svg(x + w - 4, y + 4, accent)}
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::components::duel_board::{
        BOARD_ZONE_SPECS, EMZ_SLOTS, OPP_LP_HUD, PHASE_STRIP_HUD, PLAYER_LP_HUD,
    };
    use ygo_psct_core::gist::{extract_card_gist, CardGist};
    use ygo_psct_core::types::{Attribute, CardData, CardDocument, CardType, Race};
    use ygo_psct_core::visualizer::VisualStep;

    pub(crate) fn compile_with_gist(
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
            AuraShieldTarget::Zone(DuelZone::MonsterZone),
            AuraScope::EntireZone,
        );
        crowded.upsert_shield(
            AuraProtectionKind::TargetImmune,
            BoardSide::Opponent,
            AuraShieldTarget::Zone(DuelZone::MonsterZone),
            AuraScope::EntireZone,
        );
        crowded.upsert_lock(
            AuraFloodgateKind::ZoneLock,
            BoardSide::Opponent,
            DuelZone::SpellTrapZone,
            false,
            2,
            AuraScope::EntireZone,
        );
        crowded.upsert_lock(
            AuraFloodgateKind::SummonLock,
            BoardSide::Player,
            DuelZone::ExtraDeck,
            true,
            0,
            AuraScope::EntireZone,
        );
        crowded.push_redirect(BoardSide::Player, AuraRedirectDest::Banished);
        crowded.push_redirect(BoardSide::Opponent, AuraRedirectDest::Banished);
        crowded.push_rule_modifier(AuraRuleModifierKind::Unrespondable);
        crowded.push_rule_modifier(AuraRuleModifierKind::ExtraNormalSummon);
        crowded.push_origin_beacon(SelfOriginKind::Hand);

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
            seq_badge: None,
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
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let obstacles = test_playmat_obstacles(false);
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);

            let player_sh = geom
                .shields
                .iter()
                .find(|s| s.side == BoardSide::Player && s.zone == DuelZone::MonsterZone)
                .expect("Number F0 Step 2 must lay out Player MonsterZone SingleCard shield");
            assert_eq!(player_sh.scope, AuraScope::SingleCard);
            assert_eq!(player_sh.badge_text, "DESTROY REPLACE");
            assert!(player_sh.show_badge);
            assert!(
                geom.shields.iter().all(|s| s.side != BoardSide::Opponent),
                "Number F0 must NOT draw an Opponent MonsterZone dome for LP damage prevention"
            );
            assert_eq!(
                geom.lp_shields,
                [true, true],
                "Number F0 must shield both Player and Opponent LP gauges"
            );

            let p_rect =
                BadgeRect::from_center(player_sh.badge_x, player_sh.badge_y, player_sh.badge_w, 18);
            assert!(
                p_rect.x >= 10
                    && p_rect.x + p_rect.w <= PLAYMAT_WIDTH - 10
                    && p_rect.y >= 10
                    && p_rect.y + p_rect.h <= PLAYMAT_HEIGHT - 10,
                "Player SingleCard badge ({p_rect:?}) clipped outside playmat"
            );
            for ob in &obstacles {
                assert!(!p_rect.intersects(ob, 0));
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
                .expect("Dragon Shield must lay out Player MonsterZone SingleCard shield");
            assert_eq!(player_sh.scope, AuraScope::SingleCard);
            assert!(player_sh.show_badge);
            assert!(
                geom.shields.iter().all(|s| s.side != BoardSide::Opponent),
                "Dragon Shield must NOT draw an Opponent MonsterZone dome for LP damage prevention"
            );
            assert_eq!(
                geom.lp_shields,
                [true, true],
                "Dragon Shield must shield both Player and Opponent LP gauges"
            );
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
                range: (0, 0),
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
                range: (0, 0),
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
                    if let AuraShieldTarget::Zone(zone) = sh.target {
                        let (cx, cy) = shield_crest_center(sh.side, zone, sh.scope, sh.on_emz);
                        let (bx, by) = resolve_collision_free_badge_pos(
                            cx, cy, step_bw, 18, &obstacles, &placed,
                        );
                        let r = BadgeRect::from_center(bx, by, step_bw, 18);
                        placed.push(r);
                        step_badge_rects.push((format!("{step_label} ({:?})", sh.side), r));
                    }
                }
            }

            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);

            let crest_rects: Vec<(BoardSide, DuelZone, BadgeRect, BadgeRect)> = geom
                .shields
                .iter()
                .map(|sh| {
                    let (mid_x, crest_y) =
                        shield_crest_center(sh.side, sh.zone, sh.scope, sh.on_emz);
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
                let aura =
                    extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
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
                        let (px, py) = lock_padlock_center(lk.side, lk.zone, lk.scope, lk.on_emz);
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

    #[test]
    fn ticket1_critic1_single_card_scope_lp_shield_hand_origin_and_chip_labels() {
        let obstacles = test_playmat_obstacles(false);

        // 1. Red-Eyes Dark Dragoon: SingleCard shield, NO whole-zone mood, specific chip label
        {
            let ct = CardType::MONSTER | CardType::FUSION | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Red-Eyes Dark Dragoon",
                "\"Dark Magician\" + \"Red-Eyes Black Dragon\" or 1 Dragon Effect Monster\nCannot be destroyed by card effects. Neither player can target this card with card effects. During your Main Phase: You can destroy 1 monster your opponent controls, and if you do, inflict damage to your opponent equal to that monster's original ATK.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);

            assert_eq!(geom.shields.len(), 1);
            assert_eq!(geom.shields[0].scope, AuraScope::SingleCard);
            assert_eq!(geom.shields[0].badge_text, "NO TARGET • DESTROY");
            assert_eq!(
                geom.zone_moods[zone_mood_index(BoardSide::Player, DuelZone::MonsterZone)],
                AuraZoneMood::None,
                "Single-card protection must NOT light up the entire 5-slot Monster Zone perimeter"
            );
            let summaries = build_aura_summary_items(&aura);
            assert!(
                summaries
                    .iter()
                    .any(|it| it.chip_label == "Can't Target • Destroy"),
                "Dragoon status chip must specify target+destroy, got {summaries:?}"
            );
        }

        // 2. Number 85: Crazy Box: SingleCard self-lock preserves AttackLock kind, no zone-wide mood
        {
            let ct = CardType::MONSTER | CardType::XYZ | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Number 85: Crazy Box",
                "2 Level 4 monsters\nThis card cannot attack. Once per turn: You can detach 1 Xyz Material from this card; roll a six-sided die and apply the result.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);

            assert_eq!(geom.locks.len(), 1);
            assert_eq!(geom.locks[0].scope, AuraScope::SingleCard);
            assert_eq!(geom.locks[0].badge_text, "NO ATTACK");
            assert_eq!(
                geom.zone_moods[zone_mood_index(BoardSide::Player, DuelZone::MonsterZone)],
                AuraZoneMood::None,
                "Single-card self-lock must NOT light up the entire 5-slot Monster Zone perimeter"
            );
        }

        // 3. Kuriboh: DamagePrevention shields Player LP (NOT MonsterZone) + ORIGIN: HAND strictly inside Hand
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Kuriboh",
                "During damage calculation, if your opponent's monster attacks (Quick Effect): You can discard this card; you take no battle damage from that battle.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);

            assert!(
                geom.shields.is_empty(),
                "Kuriboh must NOT draw a MonsterZone dome for LP damage prevention"
            );
            assert_eq!(geom.lp_shields, [true, false]);
            let hand_spec = board_zone_spec(BoardSide::Player, DuelZone::Hand);
            let hand_origin = geom
                .origin_beacons
                .iter()
                .find(|b| b.zone == DuelZone::Hand)
                .expect("Kuriboh must emit Hand origin beacon");
            assert!(
                hand_origin.badge_y - 9 >= hand_spec.y
                    && hand_origin.badge_y + 9 <= hand_spec.y + hand_spec.h,
                "ORIGIN: HAND pill (y={}..{}) must stay strictly inside PLAYER HAND (y={}..{})",
                hand_origin.badge_y - 9,
                hand_origin.badge_y + 9,
                hand_spec.y,
                hand_spec.y + hand_spec.h
            );
            let summaries = build_aura_summary_items(&aura);
            assert!(
                summaries
                    .iter()
                    .any(|it| it.chip_label == "0 Damage (Your LP) • This Battle"),
                "Kuriboh LP shield chip must include '• This Battle' duration tag, got {summaries:?}"
            );
        }

        // 4. Ash Blossom / Infinite Impermanence / Dimension Shifter: ORIGIN: HAND stays strictly inside Hand
        let hand_spec = board_zone_spec(BoardSide::Player, DuelZone::Hand);
        for (name, ct, desc) in [
            (
                "Ash Blossom & Joyous Spring",
                CardType::MONSTER | CardType::EFFECT | CardType::TUNER,
                "When a card or effect is activated that includes any of these effects (Quick Effect): You can discard this card; negate that effect.\n● Add a card from the Deck to the hand.\n● Special Summon from the Deck.\n● Send a card from the Deck to the GY.\nYou can only use this effect of \"Ash Blossom & Joyous Spring\" once per turn.",
            ),
            (
                "Infinite Impermanence",
                CardType::TRAP,
                "Target 1 face-up monster your opponent controls; negate its effects (until the end of this turn), then, if this card was Set before activation and is on the field at resolution, for the rest of this turn all other Spell/Trap effects in this column are negated. If you control no cards, you can activate this card from your hand.",
            ),
            (
                "Dimension Shifter",
                CardType::MONSTER | CardType::EFFECT,
                "If you have no cards in your GY (Quick Effect): You can send this card from your hand to the GY; until the end of the next turn, any card sent to the GY is banished instead.",
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);
            let hand_origin = geom
                .origin_beacons
                .iter()
                .find(|b| b.zone == DuelZone::Hand)
                .unwrap_or_else(|| panic!("{name} must emit Hand origin beacon"));
            assert!(
                hand_origin.badge_y - 9 >= hand_spec.y
                    && hand_origin.badge_y + 9 <= hand_spec.y + hand_spec.h,
                "{name}: ORIGIN: HAND pill (y={}..{}) escaped PLAYER HAND (y={}..{})",
                hand_origin.badge_y - 9,
                hand_origin.badge_y + 9,
                hand_spec.y,
                hand_spec.y + hand_spec.h
            );
        }

        // 5. Skill Drain / Imperial Order: EFFECTS NEGATED badge
        for (name, ct, desc, expected_zone) in [
            (
                "Skill Drain",
                CardType::TRAP | CardType::CONTINUOUS,
                "Activate this card by paying 1000 LP. Negate the effects of all face-up monsters while they are face-up on the field (but their effects can still be activated).",
                DuelZone::MonsterZone,
            ),
            (
                "Imperial Order",
                CardType::TRAP | CardType::CONTINUOUS,
                "Negate all Spell effects on the field. Once per turn, during the Standby Phase, you must pay 700 LP (this is not optional), or this card is destroyed.",
                DuelZone::SpellTrapZone,
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);
            assert!(
                geom.locks
                    .iter()
                    .any(|l| l.zone == expected_zone && l.badge_text == "EFFECTS NEGATED"),
                "{name} must display EFFECTS NEGATED on {expected_zone:?}, got {:?}",
                geom.locks
            );
        }

        // 6. Specific Rule chip labels (Double Summon, Temple of the Kings, Super Polymerization)
        for (name, ct, desc, expected_chip) in [
            (
                "Double Summon",
                CardType::SPELL,
                "You can conduct 2 Normal Summons/Sets this turn, not just 1.",
                "+1 Normal Summon • This Turn",
            ),
            (
                "Temple of the Kings",
                CardType::SPELL | CardType::CONTINUOUS,
                "You can activate 1 Trap Card the turn it was Set.",
                "Set-Turn Trap",
            ),
            (
                "Super Polymerization",
                CardType::SPELL | CardType::QUICKPLAY,
                "Discard 1 card; Fusion Summon 1 Fusion Monster from your Extra Deck, using monsters from either field as material. Neither player can activate cards or effects in response to this card's activation.",
                "Unrespondable",
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let summaries = build_aura_summary_items(&aura);
            assert!(
                summaries.iter().any(|it| it.chip_label == expected_chip),
                "{name} must emit chip_label {expected_chip:?}, got {summaries:?}"
            );
        }
    }

    #[test]
    fn pass2_ticket5_emz_overlay_linked_slots_spell_from_hand_and_banished_copy() {
        let obstacles = test_playmat_obstacles(false);

        // 1. Both Banished Zones copy (not "Both Banisheds")
        {
            let ct = CardType::TRAP | CardType::CONTINUOUS;
            let (doc, gist, steps) =
                compile_with_gist("Imperial Iron Wall", "Neither player can banish cards.", ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let summaries = build_aura_summary_items(&aura);
            assert!(
                summaries
                    .iter()
                    .any(|it| it.chip_label == "Banish Lock (Both Banished Zones)"),
                "Symmetric Banish lock must say 'Banish Lock (Both Banished Zones)', got {summaries:?}"
            );
        }

        // 2. Runick Fountain summary & overlay copy
        {
            let ct = CardType::SPELL | CardType::FIELD;
            let (doc, gist, steps) = compile_with_gist(
                "Runick Fountain",
                "You can activate \"Runick\" Quick-Play Spell Cards from your hand during your opponent's turn.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let summaries = build_aura_summary_items(&aura);
            assert!(
                summaries
                    .iter()
                    .any(|it| it.chip_label == "Spell from Hand"),
                "Runick Fountain must render 'Spell from Hand', got {summaries:?}"
            );
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);
            assert!(
                geom.rule_modifiers
                    .iter()
                    .any(|r| r.kind == AuraRuleModifierKind::SpellFromHand
                        && r.badge_text == "SPELL FROM HAND"),
                "Runick Fountain must lay out SPELL FROM HAND rule modifier, got {:?}",
                geom.rule_modifiers
            );
        }

        // 3. Spright Elf: EMZ self-lock + LinkedSlots shield (no whole-zone mood, no S/T shield)
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let markers = ygo_psct_core::types::LinkMarkers::BOTTOM_LEFT
                | ygo_psct_core::types::LinkMarkers::BOTTOM_RIGHT;
            let (doc, gist, steps) = compile_with_gist(
                "Spright Elf",
                "2 monsters, including a Level/Rank/Link 2 monster\nCannot be used as Link Material the turn it is Link Summoned. Your opponent cannot target monsters this card points to with card effects.",
                ct,
            );
            let aura = extract_board_aura_state_with_link_markers(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                Some(markers),
            );
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);
            assert_eq!(
                geom.zone_moods[zone_mood_index(BoardSide::Player, DuelZone::MonsterZone)],
                AuraZoneMood::None
            );
            assert_eq!(
                geom.zone_moods[zone_mood_index(BoardSide::Player, DuelZone::SpellTrapZone)],
                AuraZoneMood::None
            );
            assert!(geom
                .locks
                .iter()
                .any(|l| l.on_emz && l.badge_text == "NO MATERIAL"));
            assert!(geom.shields.iter().any(|s| {
                s.zone == DuelZone::MonsterZone
                    && s.scope == AuraScope::LinkedSlots((1 << 0) | (1 << 2))
            }));
        }

        // 4. Hugin the Runick Wings: shields MonsterZone + SpellTrapZone + Field, deduplicating Field badge
        {
            let ct = CardType::MONSTER | CardType::FUSION | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Hugin the Runick Wings",
                "2 \"Runick\" monsters\nIf another card(s) you control would be destroyed by card effect, you can banish this card you control instead.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);
            let field_sh = geom
                .shields
                .iter()
                .find(|s| s.zone == DuelZone::Field)
                .expect("Hugin must lay out a Field Zone shield");
            assert!(
                !field_sh.show_badge,
                "Hugin's narrow Field Zone shield should suppress duplicate DESTROY REPLACE floating pill"
            );
        }
    }

    #[test]
    fn pass3_ticket9_emz_corridor_subject_dropped_spells_geonator_excode_field_dedup() {
        let obstacles = test_playmat_obstacles(false);

        // 1. Borrelend Dragon Effect ③: EMZ badge strictly inside 18px EMZ corridor (y=286..394)
        //    and UNRESPONDABLE medallion clears EMZ Left's shield frame (x=237..301).
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let markers = ygo_psct_core::types::LinkMarkers::TOP
                | ygo_psct_core::types::LinkMarkers::LEFT
                | ygo_psct_core::types::LinkMarkers::RIGHT
                | ygo_psct_core::types::LinkMarkers::BOTTOM_LEFT
                | ygo_psct_core::types::LinkMarkers::BOTTOM_RIGHT;
            let desc = "3+ Effect Monsters\nCannot be destroyed by battle or card effects, also neither player can target this card with monster effects. This card can attack all monsters your opponent controls, once each. (Quick Effect): You can target 1 Effect Monster on the field and 1 \"Rokket\" monster in your GY; negate the effects of that monster on the field, and if you do, Special Summon that other monster from your GY. Your opponent cannot activate cards or effects in response to this effect's activation. You can only use this effect of \"Borrelend Dragon\" once per turn.";
            let (doc, gist, steps) = compile_with_gist("Borrelend Dragon", desc, ct);
            let aura = extract_board_aura_state_with_link_markers(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                Some(markers),
            );
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);
            let emz_shield = geom
                .shields
                .iter()
                .find(|s| s.on_emz && s.show_badge)
                .expect("Borrelend must emit EMZ single-card shield");
            assert!(
                emz_shield.badge_y - 9 >= 286 && emz_shield.badge_y + 9 <= 394,
                "Borrelend EMZ badge escaped EMZ corridor: cy={} (y={}..{})",
                emz_shield.badge_y,
                emz_shield.badge_y - 9,
                emz_shield.badge_y + 9
            );
            let unresp = geom
                .rule_modifiers
                .iter()
                .find(|r| r.kind == AuraRuleModifierKind::Unrespondable)
                .expect("Borrelend must emit UNRESPONDABLE medallion");
            let emz_left = EMZ_SLOTS[0];
            let emz_shield_right = emz_left.x + emz_left.w + 3;
            let unresp_outer_left = unresp.rect.x - 5;
            assert!(
                unresp_outer_left > emz_shield_right,
                "UNRESPONDABLE outer glow ({unresp_outer_left}) must clear EMZ Left shield frame ({emz_shield_right})"
            );
            // Leader line helper emits None when touching EMZ and Some when shifted away.
            assert!(emz_badge_leader_segment(emz_left, emz_left.cx, 385, 130).is_none());
            assert!(emz_badge_leader_segment(emz_left, 420, 385, 130).is_some());
        }

        // 2. Subject-dropped Field/Continuous Spell self-protection + zero regression on group Spells
        {
            let field_ct = CardType::SPELL | CardType::FIELD;
            let (doc, gist, steps) = compile_with_gist(
                "Stand Up Centur-Ion!",
                "Cannot be destroyed by your opponent's card effects while you control a \"Centur-Ion\" Monster Card. You can only activate 1 \"Stand Up Centur-Ion!\" per turn.",
                field_ct,
            );
            let aura =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(field_ct), (0, 0));
            assert!(
                aura.shields
                    .iter()
                    .any(|s| s.target == AuraShieldTarget::Zone(DuelZone::Field)
                        && s.scope == AuraScope::SingleCard),
                "Stand Up Centur-Ion! must shield Field as SingleCard, got {:?}",
                aura.shields
            );
            assert!(
                !aura
                    .shields
                    .iter()
                    .any(|s| s.target == AuraShieldTarget::Zone(DuelZone::MonsterZone)),
                "Stand Up Centur-Ion! must NOT shield MonsterZone, got {:?}",
                aura.shields
            );

            let cont_ct = CardType::SPELL | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Shining Sarcophagus",
                "Cannot be destroyed by monster effects. During your Main Phase: You can add 1 card that mentions \"Shining Sarcophagus\" from your Deck to your hand, except \"Shining Sarcophagus\".",
                cont_ct,
            );
            let aura =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(cont_ct), (0, 0));
            assert!(
                aura.shields.iter().any(|s| s.target
                    == AuraShieldTarget::Zone(DuelZone::SpellTrapZone)
                    && s.scope == AuraScope::SingleCard),
                "Shining Sarcophagus must shield SpellTrapZone as SingleCard, got {:?}",
                aura.shields
            );
            assert!(
                !aura
                    .shields
                    .iter()
                    .any(|s| s.target == AuraShieldTarget::Zone(DuelZone::MonsterZone)),
                "Shining Sarcophagus must NOT shield MonsterZone, got {:?}",
                aura.shields
            );

            // Regression check: Sangen Summoning stays on Your Monster Zone (no Field self-shield)
            let (doc, gist, steps) = compile_with_gist(
                "Sangen Summoning",
                "During your Main Phase 1, FIRE Dragon monsters you control are unaffected by your opponent's activated effects.",
                field_ct,
            );
            let aura =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(field_ct), (0, 0));
            assert!(
                aura.shields
                    .iter()
                    .any(|s| s.target == AuraShieldTarget::Zone(DuelZone::MonsterZone)),
                "Sangen Summoning must shield MonsterZone"
            );
            assert!(
                !aura
                    .shields
                    .iter()
                    .any(|s| s.target == AuraShieldTarget::Zone(DuelZone::Field)),
                "Sangen Summoning must NOT shield Field Zone"
            );
        }

        // 3. Geonator Transverser: coexisting EMZ SingleCard + MMZ LinkedSlots(1), zero S/T or Field bleed
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let markers = ygo_psct_core::types::LinkMarkers::BOTTOM_LEFT
                | ygo_psct_core::types::LinkMarkers::TOP_RIGHT;
            let (doc, gist, steps) = compile_with_gist(
                "Geonator Transverser",
                "2 Effect Monsters\nThis linked card and monsters it points to cannot be destroyed by your opponent's card effects.",
                ct,
            );
            let aura = extract_board_aura_state_with_link_markers(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                Some(markers),
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.target == AuraShieldTarget::Zone(DuelZone::MonsterZone)
                        && s.scope == AuraScope::LinkedSlots(1)
                        && !s.on_emz
                }),
                "Geonator Transverser must emit LinkedSlots(1) on MonsterZone, got {:?}",
                aura.shields
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.target == AuraShieldTarget::Zone(DuelZone::MonsterZone)
                        && s.scope == AuraScope::SingleCard
                        && s.on_emz
                }),
                "Geonator Transverser must emit coexisting SingleCard EMZ shield, got {:?}",
                aura.shields
            );
            assert!(
                !aura.shields.iter().any(|s| matches!(
                    s.target,
                    AuraShieldTarget::Zone(DuelZone::SpellTrapZone | DuelZone::Field)
                )),
                "Geonator Transverser must NOT bleed into SpellTrapZone or Field, got {:?}",
                aura.shields
            );
            let linked_chips = build_aura_summary_items(&aura)
                .into_iter()
                .filter(|it| it.chip_label == "Linked: No Effect Destroy")
                .count();
            assert_eq!(
                linked_chips, 1,
                "Must emit exactly 1 Linked: No Effect Destroy chip"
            );
        }

        // 4. Excode Talker: anaphoric "also they cannot be destroyed" inherits LinkedSlots((1<<1)|(1<<3))
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let markers = ygo_psct_core::types::LinkMarkers::LEFT
                | ygo_psct_core::types::LinkMarkers::RIGHT
                | ygo_psct_core::types::LinkMarkers::TOP;
            let (doc, gist, steps) = compile_with_gist(
                "Excode Talker",
                "2+ Cyberse monsters\nMonsters this card points to gain 500 ATK, also they cannot be destroyed by card effects.",
                ct,
            );
            let aura = extract_board_aura_state_with_link_markers(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                Some(markers),
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.target == AuraShieldTarget::Zone(DuelZone::MonsterZone)
                        && s.scope == AuraScope::LinkedSlots((1 << 1) | (1 << 3))
                        && !s.on_emz
                }),
                "Excode Talker must protect LinkedSlots(10) on MonsterZone, got {:?}",
                aura.shields
            );
            assert!(
                !aura.shields.iter().any(|s| s.on_emz),
                "Excode Talker must NOT misclassify anaphoric 'they' as EMZ self-shield, got {:?}",
                aura.shields
            );
        }

        // 5. Lord of the Heavenly Prison symmetric Field dedup & The Seal of Orichalcos narrow FIELD anchor
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Lord of the Heavenly Prison",
                "During your Main Phase: You can activate this effect; this card in your hand becomes revealed until the end of your opponent's turn. While this card is revealed by this effect, Set cards on the field cannot be destroyed by card effects.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);
            let field_shields: Vec<_> = geom
                .shields
                .iter()
                .filter(|s| s.zone == DuelZone::Field)
                .collect();
            assert_eq!(
                field_shields.len(),
                2,
                "Lord of the Heavenly Prison must shield both Field Zones"
            );
            for fs in field_shields {
                assert!(
                    !fs.show_badge,
                    "Field Zone on {:?} must suppress duplicate INDESTRUCTIBLE badge",
                    fs.side
                );
            }

            let field_ct = CardType::SPELL | CardType::FIELD;
            let (doc, gist, steps) = compile_with_gist(
                "The Seal of Orichalcos",
                "All monsters you control gain 500 ATK. Once per turn, this card cannot be destroyed by card effects. While you control 2 or more face-up Attack Position monsters, your opponent cannot target your monster(s) with the lowest ATK for an attack.",
                field_ct,
            );
            let aura =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(field_ct), (0, 0));
            let mut placed = Vec::new();
            // Simulate all 5 MMZ `ATK ▲` pulses active alongside The Seal of Orichalcos (live state).
            let mz_spec = board_zone_spec(BoardSide::Player, DuelZone::MonsterZone);
            for &sx in &PLAYER_5SLOT_X {
                placed.push(BadgeRect::from_center(sx, mz_spec.slot_cy, 46, 54));
            }
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);
            let field_spec = board_zone_spec(BoardSide::Player, DuelZone::Field);
            let st_spec = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
            let seal_field = geom
                .shields
                .iter()
                .find(|s| s.zone == DuelZone::Field && s.show_badge)
                .expect("The Seal of Orichalcos must show THIS CARD: INDESTRUCTIBLE badge");
            assert!(
                seal_field.badge_y - 9 >= field_spec.y && seal_field.badge_y + 9 <= st_spec.rim_y,
                "The Seal of Orichalcos FIELD badge (y={}..{}) escaped FIELD into S/T (rim_y={})",
                seal_field.badge_y - 9,
                seal_field.badge_y + 9,
                st_spec.rim_y
            );
        }
    }

    #[test]
    fn pass5_ticket15_trap_set_turn_and_field_single_card_sizing() {
        let obstacles = test_playmat_obstacles(false);

        // 1. TrapSetTurn portrait obstacle sizing & unoccupied slot routing (Solemn Accusation)
        {
            let st_spec = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
            let mut aura = BoardAuraState::default();
            aura.rule_modifiers.push(AuraRuleModifierKind::TrapSetTurn);

            // Unoccupied: centered at Slot 3 (PLAYMAT_CENTER_X = 360), portrait 60x72 obstacle
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays_with_pulses(
                &aura,
                false,
                None,
                &obstacles,
                &[],
                &mut placed,
            );
            let rule = geom
                .rule_modifiers
                .iter()
                .find(|r| r.kind == AuraRuleModifierKind::TrapSetTurn)
                .expect("TrapSetTurn overlay");
            assert_eq!(rule.cx, PLAYMAT_CENTER_X);
            assert_eq!(rule.cy, st_spec.slot_cy);
            assert_eq!(rule.rect.w, 60);
            assert_eq!(rule.rect.h, 72);
            assert!(
                rule.rect.w < rule.rect.h,
                "TrapSetTurn obstacle must be portrait"
            );

            // Slot 3 occupied (e.g. Solemn Accusation Reveal Cards pulse at x=360):
            // rule.cx MUST shift to Slot 4 (451), and badge MUST NOT overlap shifted rect.
            let mut placed_occ = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed_occ);
            let occupied = vec![(
                BoardSide::Player,
                DuelZone::SpellTrapZone,
                PLAYMAT_CENTER_X,
                st_spec.slot_cy,
            )];
            let geom_occ = layout_board_aura_overlays_with_pulses(
                &aura,
                false,
                None,
                &obstacles,
                &occupied,
                &mut placed_occ,
            );
            let rule_occ = geom_occ
                .rule_modifiers
                .iter()
                .find(|r| r.kind == AuraRuleModifierKind::TrapSetTurn)
                .expect("Shifted TrapSetTurn overlay");
            assert_eq!(
                rule_occ.cx, PLAYER_5SLOT_X[3],
                "TrapSetTurn must shift to Slot 4 when Slot 3 is occupied"
            );
            assert_eq!(rule_occ.cy, st_spec.slot_cy);
            let badge_rect =
                BadgeRect::from_center(rule_occ.badge_x, rule_occ.badge_y, rule_occ.badge_w, 18);
            let overlaps = badge_rect.x < rule_occ.rect.x + rule_occ.rect.w
                && badge_rect.x + badge_rect.w > rule_occ.rect.x
                && badge_rect.y < rule_occ.rect.y + rule_occ.rect.h
                && badge_rect.y + badge_rect.h > rule_occ.rect.y;
            assert!(
                !overlaps,
                "TrapSetTurn badge {:?} must not overlap shifted portrait frame {:?}",
                badge_rect, rule_occ.rect
            );
        }

        // 2. SingleCard on Field Zone uses FLANK_CARD_W x FLANK_CARD_H portrait frame geometry
        {
            assert!(is_single_card_on_flank(
                AuraScope::SingleCard,
                DuelZone::Field
            ));
            assert!(!is_single_card_on_flank(
                AuraScope::EntireZone,
                DuelZone::Field
            ));
            assert!(!is_single_card_on_flank(
                AuraScope::SingleCard,
                DuelZone::MonsterZone
            ));
            let field_p = board_zone_spec(BoardSide::Player, DuelZone::Field);
            let field_o = board_zone_spec(BoardSide::Opponent, DuelZone::Field);
            assert_eq!(
                shield_crest_center(
                    BoardSide::Player,
                    DuelZone::Field,
                    AuraScope::SingleCard,
                    false
                ),
                (
                    field_p.x + field_p.w / 2,
                    field_p.slot_cy - FLANK_CARD_H / 2 + 8
                )
            );
            assert_eq!(
                shield_crest_center(
                    BoardSide::Opponent,
                    DuelZone::Field,
                    AuraScope::SingleCard,
                    false
                ),
                (
                    field_o.x + field_o.w / 2,
                    field_o.slot_cy + FLANK_CARD_H / 2 - 8
                )
            );
            assert_eq!(
                lock_padlock_center(
                    BoardSide::Player,
                    DuelZone::Field,
                    AuraScope::SingleCard,
                    false
                ),
                (
                    field_p.x + field_p.w / 2 + (FLANK_CARD_W / 2 + 3) - 6,
                    field_p.slot_cy - (FLANK_CARD_H / 2 + 3) + 6,
                )
            );
        }
    }

    #[test]
    fn pass6_zone_attached_aura_badge_half_board_clamping_invariants() {
        let obstacles = test_playmat_obstacles(false);
        let p_mz = board_zone_spec(BoardSide::Player, DuelZone::MonsterZone);
        let p_st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
        let p_hand = board_zone_spec(BoardSide::Player, DuelZone::Hand);
        let o_mz = board_zone_spec(BoardSide::Opponent, DuelZone::MonsterZone);
        let o_st = board_zone_spec(BoardSide::Opponent, DuelZone::SpellTrapZone);
        let o_hand = board_zone_spec(BoardSide::Opponent, DuelZone::Hand);

        // 1. Crowded Player MMZ (Dracossack Eff 1 Step 2 geometry: Slots 2 & 4 Tokens, Slot 3
        //    XyzStackVisual, plus centered S/T Token badge) — both Player THIS CARD badges must
        //    stay strictly inside Player's half (`y >= PLAYMAT_CENTER_Y`, `bottom <= p_hand.y - 2`)
        //    with zero overlap against cards, obstacles, or each other.
        {
            let mut placed = vec![
                BadgeRect::from_center(PLAYER_5SLOT_X[1], p_mz.slot_cy, 52, 64),
                BadgeRect::from_center(PLAYER_5SLOT_X[2], p_mz.slot_cy, 56, 72),
                BadgeRect::from_center(PLAYER_5SLOT_X[3], p_mz.slot_cy, 52, 64),
                BadgeRect::from_center(PLAYMAT_CENTER_X, p_st.slot_cy, 228, 18),
            ];
            let bw_shield = compute_floating_badge_width("THIS CARD: NO BATTLE • EFFECT");
            let (sx, sy) = resolve_zone_attached_badge_pos(
                p_mz,
                PLAYMAT_CENTER_X,
                p_mz.slot_body_y + p_mz.slot_body_h - 11,
                bw_shield,
                18,
                &obstacles,
                &placed,
            );
            let shield_rect = BadgeRect::from_center(sx, sy, bw_shield, 18);
            placed.push(shield_rect);

            let bw_lock = compute_floating_badge_width("THIS CARD: NO ATTACK");
            let (lx, ly) = resolve_zone_attached_badge_pos(
                p_mz,
                PLAYMAT_CENTER_X,
                p_mz.slot_body_y + p_mz.slot_body_h - 12,
                bw_lock,
                18,
                &obstacles,
                &placed,
            );
            let lock_rect = BadgeRect::from_center(lx, ly, bw_lock, 18);

            for (name, r) in [
                ("THIS CARD: NO BATTLE • EFFECT", shield_rect),
                ("THIS CARD: NO ATTACK", lock_rect),
            ] {
                assert!(
                    r.y >= PLAYMAT_CENTER_Y,
                    "Player badge {name} ({r:?}) crossed center line into Opponent half"
                );
                assert!(
                    r.y + r.h <= p_hand.y - 2,
                    "Player badge {name} ({r:?}) invaded Player Hand (y>={})",
                    p_hand.y
                );
                for prev in &placed[..4] {
                    assert!(
                        !r.intersects(prev, 0),
                        "Player badge {name} ({r:?}) overlapped card/step rect {prev:?}"
                    );
                }
            }
            assert!(
                !shield_rect.intersects(&lock_rect, 0),
                "Player Dracossack badges must not overlap: {shield_rect:?} vs {lock_rect:?}"
            );
        }

        // 2. Symmetrically crowded Opponent MMZ — Opponent badges must stay strictly in Opponent's
        //    half (`top >= o_hand.y + o_hand.h + 2`, `bottom <= PLAYMAT_CENTER_Y`) and never enter
        //    Player MMZ or Opponent Hand.
        {
            let mut placed = vec![
                BadgeRect::from_center(PLAYMAT_WIDTH - PLAYER_5SLOT_X[1], o_mz.slot_cy, 52, 64),
                BadgeRect::from_center(PLAYMAT_WIDTH - PLAYER_5SLOT_X[2], o_mz.slot_cy, 56, 72),
                BadgeRect::from_center(PLAYMAT_WIDTH - PLAYER_5SLOT_X[3], o_mz.slot_cy, 52, 64),
                BadgeRect::from_center(PLAYMAT_CENTER_X, o_st.slot_cy, 228, 18),
            ];
            let bw_shield = compute_floating_badge_width("THIS CARD: NO BATTLE • EFFECT");
            let (sx, sy) = resolve_zone_attached_badge_pos(
                o_mz,
                PLAYMAT_CENTER_X,
                o_mz.slot_body_y + 11,
                bw_shield,
                18,
                &obstacles,
                &placed,
            );
            let shield_rect = BadgeRect::from_center(sx, sy, bw_shield, 18);
            placed.push(shield_rect);

            let bw_lock = compute_floating_badge_width("THIS CARD: NO ATTACK");
            let (lx, ly) = resolve_zone_attached_badge_pos(
                o_mz,
                PLAYMAT_CENTER_X,
                o_mz.slot_body_y + 12,
                bw_lock,
                18,
                &obstacles,
                &placed,
            );
            let lock_rect = BadgeRect::from_center(lx, ly, bw_lock, 18);

            for (name, r) in [
                ("OPP THIS CARD: NO BATTLE • EFFECT", shield_rect),
                ("OPP THIS CARD: NO ATTACK", lock_rect),
            ] {
                assert!(
                    r.y >= o_hand.y + o_hand.h + 2,
                    "Opponent badge {name} ({r:?}) invaded Opponent Hand (y<={})",
                    o_hand.y + o_hand.h
                );
                assert!(
                    r.y + r.h <= PLAYMAT_CENTER_Y,
                    "Opponent badge {name} ({r:?}) crossed center line into Player half"
                );
                for prev in &placed[..4] {
                    assert!(
                        !r.intersects(prev, 0),
                        "Opponent badge {name} ({r:?}) overlapped card/step rect {prev:?}"
                    );
                }
            }
            assert!(
                !shield_rect.intersects(&lock_rect, 0),
                "Opponent badges must not overlap: {shield_rect:?} vs {lock_rect:?}"
            );
        }

        // 3. Even when both Player MMZ AND the y=384 EMZ/MMZ corridor are completely blocked,
        //    the fallback MUST stay strictly inside Player's half (e.g. Player S/T upper/lower
        //    lanes) and NEVER escape to Opponent MMZ or Player Hand.
        {
            let placed = vec![
                BadgeRect::from_center(PLAYER_5SLOT_X[0], p_mz.slot_cy, 52, 64),
                BadgeRect::from_center(PLAYER_5SLOT_X[1], p_mz.slot_cy, 52, 64),
                BadgeRect::from_center(PLAYER_5SLOT_X[2], p_mz.slot_cy, 56, 72),
                BadgeRect::from_center(PLAYER_5SLOT_X[3], p_mz.slot_cy, 52, 64),
                BadgeRect::from_center(PLAYER_5SLOT_X[4], p_mz.slot_cy, 52, 64),
                BadgeRect::new(122, 375, 476, 18),
                BadgeRect::from_center(PLAYMAT_CENTER_X, p_st.slot_cy, 240, 18),
            ];
            let bw = compute_floating_badge_width("THIS CARD: NO BATTLE • EFFECT");
            let (bx, by) = resolve_zone_attached_badge_pos(
                p_mz,
                PLAYMAT_CENTER_X,
                p_mz.slot_body_y + p_mz.slot_body_h - 11,
                bw,
                18,
                &obstacles,
                &placed,
            );
            let rect = BadgeRect::from_center(bx, by, bw, 18);
            assert!(
                rect.y >= PLAYMAT_CENTER_Y && rect.y + rect.h <= p_hand.y - 2,
                "Fully saturated Player MMZ + corridor fallback ({rect:?}) must remain strictly in Player half (y={}..={})",
                PLAYMAT_CENTER_Y,
                p_hand.y - 2
            );
            for prev in &placed {
                assert!(
                    !rect.intersects(prev, 0),
                    "Saturated fallback badge ({rect:?}) overlapped occupied rect {prev:?}"
                );
            }
        }
    }

    #[test]
    fn pass8_ticket22_trap_set_turn_shifted_badge_contained_in_player_st() {
        let obstacles = test_playmat_obstacles(false);
        let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);

        // 1. Solemn Accusation Step 1: Slot 3 occupied by `Cost: Reveal Cards`,
        //    Player S/T floodgate lock (`NO ACTIVATE` + padlock), and `TrapSetTurn`
        //    shifted right to Slot 4 (`cx = 451`). The TrapSetTurn badge must stay
        //    strictly inside Player S/T `[134, 586]` with zero overlap against the
        //    Slot 4 frame, Slot 3 Reveal fan, `Cost: Reveal Cards`, `NO ACTIVATE`,
        //    padlock, and static playmat obstacles.
        {
            let ct = CardType::TRAP | CardType::COUNTER;
            let (doc, gist, steps) = compile_with_gist(
                "Solemn Accusation",
                "You can activate this card the turn it was Set, by revealing 1 other face-down Trap you control. When a Spell/Trap Card is activated: You can activate 1 of these effects;\r\n● Pay 1500 LP; negate the activation, and if you do, destroy it, and if you do that, neither player can activate cards, or the effects of cards, with the same original name as that destroyed card for the rest of this turn.\r\n● Pay 3000 LP; negate the activation, and if you do, banish it, then your opponent banishes all cards from their hand and Deck with the same original name as that banished card.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.rule_modifiers
                    .contains(&AuraRuleModifierKind::TrapSetTurn),
                "Solemn Accusation Step 1 must emit TrapSetTurn rule modifier"
            );

            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);

            let reveal_fan_rect = BadgeRect::from_center(PLAYMAT_CENTER_X, st.slot_cy, 60, 72);
            let reveal_badge_w = compute_floating_badge_width("Cost: Reveal Cards");
            let reveal_badge_rect = BadgeRect::from_center(255, 548, reveal_badge_w, 18);
            placed.push(reveal_badge_rect);

            let occupied_pulses = vec![(
                BoardSide::Player,
                DuelZone::SpellTrapZone,
                PLAYMAT_CENTER_X,
                st.slot_cy,
            )];
            let geom = layout_board_aura_overlays_with_pulses(
                &aura,
                false,
                None,
                &obstacles,
                &occupied_pulses,
                &mut placed,
            );

            let rule = geom
                .rule_modifiers
                .iter()
                .find(|r| r.kind == AuraRuleModifierKind::TrapSetTurn)
                .expect("Solemn Accusation Step 1 must lay out TrapSetTurn overlay");
            assert_eq!(
                rule.cx, PLAYER_5SLOT_X[3],
                "TrapSetTurn must shift to Slot 4 (cx=451) when Slot 3 is occupied"
            );

            let badge_rect = BadgeRect::from_center(rule.badge_x, rule.badge_y, rule.badge_w, 18);
            assert!(
                badge_rect.x >= st.x + 4 && badge_rect.x + badge_rect.w <= st.x + st.w - 4,
                "Shifted TrapSetTurn badge ({badge_rect:?}) must stay strictly inside Player S/T [{}..={}]",
                st.x + 4,
                st.x + st.w - 4
            );
            assert!(
                badge_rect.y >= st.slot_body_y && badge_rect.y + badge_rect.h <= st.y + st.h,
                "Shifted TrapSetTurn badge ({badge_rect:?}) must stay vertically inside Player S/T body [{}..={}]",
                st.slot_body_y,
                st.y + st.h
            );
            assert!(
                !badge_rect.intersects(&rule.rect, 0),
                "TrapSetTurn badge ({badge_rect:?}) overlapped Slot 4 frame ({:?})",
                rule.rect
            );
            assert!(
                !badge_rect.intersects(&reveal_fan_rect, 0),
                "TrapSetTurn badge ({badge_rect:?}) overlapped Slot 3 Reveal fan ({reveal_fan_rect:?})"
            );
            assert!(
                !badge_rect.intersects(&reveal_badge_rect, 0),
                "TrapSetTurn badge ({badge_rect:?}) overlapped Cost: Reveal Cards ({reveal_badge_rect:?})"
            );

            for lock in geom
                .locks
                .iter()
                .filter(|lk| lk.side == BoardSide::Player && lk.zone == DuelZone::SpellTrapZone)
            {
                let (px, py) = lock_padlock_center(lock.side, lock.zone, lock.scope, lock.on_emz);
                let padlock_rect = BadgeRect::from_center(px, py, 22, 22);
                assert!(
                    !badge_rect.intersects(&padlock_rect, 0),
                    "TrapSetTurn badge ({badge_rect:?}) overlapped Player S/T padlock ({padlock_rect:?})"
                );
                if lock.show_badge {
                    let lock_badge_rect =
                        BadgeRect::from_center(lock.badge_x, lock.badge_y, lock.badge_w, 18);
                    assert!(
                        !badge_rect.intersects(&lock_badge_rect, 0),
                        "TrapSetTurn badge ({badge_rect:?}) overlapped lock badge ({lock_badge_rect:?})"
                    );
                }
            }
            for ob in &obstacles {
                assert!(
                    !badge_rect.intersects(ob, 0),
                    "TrapSetTurn badge ({badge_rect:?}) overlapped playmat obstacle ({ob:?})"
                );
            }
        }

        // 2. Rightmost Slot 5 shift (Slots 2, 3, 4 occupied -> TrapSetTurn lands on Slot 5 cx=543):
        //    right-side placement would overflow x=590, so badge flips left strictly inside [134, 586].
        {
            let mut aura = BoardAuraState::default();
            aura.rule_modifiers.push(AuraRuleModifierKind::TrapSetTurn);
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let occupied_pulses = vec![
                (
                    BoardSide::Player,
                    DuelZone::SpellTrapZone,
                    PLAYER_5SLOT_X[2],
                    st.slot_cy,
                ),
                (
                    BoardSide::Player,
                    DuelZone::SpellTrapZone,
                    PLAYER_5SLOT_X[3],
                    st.slot_cy,
                ),
                (
                    BoardSide::Player,
                    DuelZone::SpellTrapZone,
                    PLAYER_5SLOT_X[1],
                    st.slot_cy,
                ),
            ];
            let geom = layout_board_aura_overlays_with_pulses(
                &aura,
                false,
                None,
                &obstacles,
                &occupied_pulses,
                &mut placed,
            );
            let rule = geom
                .rule_modifiers
                .iter()
                .find(|r| r.kind == AuraRuleModifierKind::TrapSetTurn)
                .expect("Slot 5 shifted TrapSetTurn overlay");
            assert_eq!(rule.cx, PLAYER_5SLOT_X[4]);
            let badge_rect = BadgeRect::from_center(rule.badge_x, rule.badge_y, rule.badge_w, 18);
            assert!(
                badge_rect.x >= st.x + 4 && badge_rect.x + badge_rect.w <= st.x + st.w - 4,
                "Slot 5 TrapSetTurn badge ({badge_rect:?}) must stay strictly inside Player S/T [{}..={}]",
                st.x + 4,
                st.x + st.w - 4
            );
            assert!(
                !badge_rect.intersects(&rule.rect, 0),
                "Slot 5 TrapSetTurn badge ({badge_rect:?}) overlapped Slot 5 frame ({:?})",
                rule.rect
            );
        }
    }

    #[test]
    fn epic_5ao_visualizer_new_icons_chips_durations_and_scoping() {
        let obstacles = test_playmat_obstacles(false);

        // 1. Ticket 1: BanishImmune, TributeImmune, and NegationImmune distinct badges & chips
        {
            let (doc, gist, steps) = compile_with_gist(
                "Minerva, the Athenian Lightsworn",
                "1 Tuner + 1+ non-Tuner monsters\n\"Lightsworn\" monsters you control cannot be banished by card effects.",
                CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
            );
            let aura = extract_board_aura_state(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT),
                (0, 0),
            );
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);
            assert!(
                geom.shields.iter().any(|s| s.badge_text == "NO BANISH"),
                "BanishImmune shield must label 'NO BANISH', got {:?}",
                geom.shields
            );
            let summaries = build_aura_summary_items(&aura);
            assert!(
                summaries
                    .iter()
                    .any(|s| s.chip_label == "No Banish (Your Monster Zone)"),
                "BanishImmune summary must emit 'No Banish (Your Monster Zone)', got {summaries:?}"
            );
        }

        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Darkest Diabolos, Lord of the Lair",
                "Your opponent cannot Tribute this face-up card on the field, and cannot target it with card effects.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);
            assert!(
                geom.shields
                    .iter()
                    .any(|s| s.badge_text == "NO TARGET • TRIBUTE"),
                "Darkest Diabolos must combine Target+Tribute badge, got {:?}",
                geom.shields
            );
        }

        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Avida, Rebuilder of Worlds",
                "This card's Special Summon cannot be negated.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);
            assert!(
                geom.rule_modifiers.iter().any(|r| {
                    r.kind == AuraRuleModifierKind::NegationImmune
                        && r.badge_text == "NO NEGATE"
                        && r.subtitle == "ACTIVATION / EFFECT"
                }),
                "Avida must lay out NO NEGATE / ACTIVATION / EFFECT medallion, got {:?}",
                geom.rule_modifiers
            );
            assert!(
                !geom
                    .rule_modifiers
                    .iter()
                    .any(|r| r.kind == AuraRuleModifierKind::Unrespondable),
                "Avida pure negation immunity must NOT also emit Unrespondable medallion, got {:?}",
                geom.rule_modifiers
            );
            let summaries = build_aura_summary_items(&aura);
            assert!(
                summaries.iter().any(|s| s.chip_label == "Can't Be Negated"),
                "Avida summary must emit 'Can't Be Negated', got {summaries:?}"
            );
        }

        // 2. Ticket 3: HandReveal(Opponent) layout & summary + temporary rule duration expiry flag
        {
            let ct = CardType::TRAP | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "The Eye of Truth",
                "Your opponent must keep their hand revealed.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);
            let opp_hand = board_zone_spec(BoardSide::Opponent, DuelZone::Hand);
            let hr = geom
                .rule_modifiers
                .iter()
                .find(|r| r.kind == AuraRuleModifierKind::HandReveal(BoardSide::Opponent))
                .expect("The Eye of Truth must lay out HandReveal(Opponent) overlay");
            assert_eq!(hr.badge_text, "OPP HAND REVEALED");
            assert!(!hr.is_temporary);
            assert!(
                hr.cy >= opp_hand.y && hr.cy <= opp_hand.y + opp_hand.h,
                "HandReveal(Opponent) must anchor inside Opponent Hand ({opp_hand:?}), got cy={}",
                hr.cy
            );
            let summaries = build_aura_summary_items(&aura);
            assert!(
                summaries
                    .iter()
                    .any(|s| s.chip_label == "Opp Hand Revealed"),
                "The Eye of Truth summary must emit 'Rule: Opp Hand Revealed', got {summaries:?}"
            );
        }

        {
            let ct = CardType::SPELL;
            let (doc, gist, steps) = compile_with_gist(
                "Double Summon",
                "You can conduct 2 Normal Summons/Sets this turn, not just 1.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);
            let rule = geom
                .rule_modifiers
                .iter()
                .find(|r| r.kind == AuraRuleModifierKind::ExtraNormalSummon)
                .expect("Double Summon must lay out ExtraNormalSummon overlay");
            assert!(
                rule.is_temporary,
                "Double Summon temporary rule modifier must flag is_temporary = true"
            );
            let summaries = build_aura_summary_items(&aura);
            assert!(
                summaries
                    .iter()
                    .any(|s| s.chip_label == "+1 Normal Summon • This Turn"),
                "Double Summon summary must append '• This Turn', got {summaries:?}"
            );
        }

        // 3. Ticket 4: Dark Magician the Dragon Knight S/T shield renders on Player S/T Zone only
        {
            let ct = CardType::MONSTER | CardType::FUSION | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Dark Magician the Dragon Knight",
                "\"Dark Magician\" + 1 Dragon monster\nThis card's name becomes \"Dark Magician\" while on the field or in the GY. Your opponent cannot target Spells/Traps you control with card effects, also they cannot be destroyed by your opponent's card effects.",
                ct,
            );
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[1].block_span),
            );
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);
            assert_eq!(geom.shields.len(), 1);
            assert_eq!(geom.shields[0].side, BoardSide::Player);
            assert_eq!(geom.shields[0].zone, DuelZone::SpellTrapZone);
            assert_eq!(geom.shields[0].badge_text, "NO TARGET • DESTROY");
        }
    }

    #[test]
    fn epic_5ao_iter2_visualizer_layout_hud_and_tab_filtering_invariants() {
        let obstacles = Vec::new();

        // 1. Branded Lost: Unrespondable + NegationImmune sit horizontally with zero overlap
        //    and zero intersection with MAIN MONSTER ZONES (1-5) (y = 394..488).
        {
            let ct = CardType::SPELL | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Branded Lost",
                "The activation of your cards and effects that include an effect that Fusion Summons a Fusion Monster cannot be negated, also your opponent cannot activate cards or effects when a monster is Fusion Summoned this way. If you Fusion Summon a Fusion Monster: You can add 1 \"Fallen of Albaz\", or 1 monster that mentions it, from your Deck to your hand. You can only use this effect of \"Branded Lost\" once per turn.",
                ct,
            );
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[0].block_span),
            );
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);
            let unresp = geom
                .rule_modifiers
                .iter()
                .find(|r| r.kind == AuraRuleModifierKind::Unrespondable)
                .expect("Branded Lost Unrespondable medallion");
            let neg = geom
                .rule_modifiers
                .iter()
                .find(|r| r.kind == AuraRuleModifierKind::NegationImmune)
                .expect("Branded Lost NegationImmune medallion");
            // Include 5px outer wave padding around both rects
            let u_wave = BadgeRect {
                x: unresp.rect.x - 5,
                y: unresp.rect.y - 5,
                w: unresp.rect.w + 10,
                h: unresp.rect.h + 10,
            };
            let n_wave = BadgeRect {
                x: neg.rect.x - 5,
                y: neg.rect.y - 5,
                w: neg.rect.w + 10,
                h: neg.rect.h + 10,
            };
            assert!(
                !u_wave.intersects(&n_wave, 0),
                "Unrespondable ({u_wave:?}) and NegationImmune ({n_wave:?}) outer waves must NOT overlap"
            );
            let player_mz = board_zone_spec(BoardSide::Player, DuelZone::MonsterZone);
            let mz_rect = BadgeRect {
                x: player_mz.x,
                y: player_mz.y,
                w: player_mz.w,
                h: player_mz.h,
            };
            assert!(
                !n_wave.intersects(&mz_rect, 0) && !u_wave.intersects(&mz_rect, 0),
                "Center-stage medallions must NOT intersect MAIN MONSTER ZONES ({mz_rect:?}): u={u_wave:?}, n={n_wave:?}"
            );
        }

        // 2. Combined protection HUD summary + EMZ zone tag + Mantman badge
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Borrelend Dragon",
                "3+ Effect Monsters\nCannot be destroyed by battle or card effects, also neither player can target this card with monster effects. This card can attack all monsters your opponent controls, once each.",
                ct,
            );
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[0].block_span),
            );
            let items = build_aura_summary_items(&aura);
            assert!(
                items.iter().any(|it| {
                    it.title.contains("Untargetable")
                        && it.title.contains("Effect")
                        && it.title.contains("Battle")
                        && it.zone_tag.contains("EMZ")
                }),
                "Borrelend Dragon HUD summary must list all 3 immunities and EMZ, got {items:?}"
            );
        }
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Mantman the Ultrahuman",
                "Cannot be Tributed, or be destroyed by battle, while face-up on the field.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert_eq!(aura.shields.len(), 1);
            assert_eq!(shield_badge_label(&aura.shields[0]), "NO BATTLE • TRIBUTE");
            let items = build_aura_summary_items(&aura);
            assert!(
                items
                    .iter()
                    .any(|it| it.title.contains("Battle") && it.title.contains("Tribute")),
                "Mantman HUD summary must list Battle and Tribute, got {items:?}"
            );
        }

        // 3. Magical Musketeer Caspar: non-overlapping dual SpellFromHand + TrapFromHand bolts
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Magical Musketeer Caspar",
                "During either player's turn, you can activate \"Magical Musket\" Spell/Trap Cards from your hand.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);
            let sp = geom
                .rule_modifiers
                .iter()
                .find(|r| r.kind == AuraRuleModifierKind::SpellFromHand)
                .expect("Caspar SpellFromHand");
            let tr = geom
                .rule_modifiers
                .iter()
                .find(|r| r.kind == AuraRuleModifierKind::TrapFromHand)
                .expect("Caspar TrapFromHand");
            assert!(
                !sp.rect.intersects(&tr.rect, 0),
                "Dual SpellFromHand ({:?}) and TrapFromHand ({:?}) must not overlap",
                sp.rect,
                tr.rect
            );
        }

        // 4. Blank 0-step/0-aura tab filtering on Snatch Steal & Magical Mid-Breaker Field
        {
            let ct = CardType::SPELL | CardType::EQUIP;
            let (doc, gist, steps) = compile_with_gist(
                "Snatch Steal",
                "Equip only to a monster your opponent controls. Take control of the equipped monster. During each of your opponent's Standby Phases: They gain 1000 Life Points.",
                ct,
            );
            let tabs = crate::components::duel_board::derive_actionable_effect_tabs_with_auras(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                None,
                &[],
            );
            assert_eq!(
                tabs.len(),
                2,
                "Snatch Steal must drop blank 'Equip only to...' Tab 0, keeping 2 step tabs: {tabs:?}"
            );
            assert!(tabs.iter().all(|t| t.step_count > 0));
        }
        {
            let ct = CardType::SPELL | CardType::FIELD;
            let (doc, gist, steps) = compile_with_gist(
                "Magical Mid-Breaker Field",
                "Activate this card at the start of your Main Phase 1 or 2. During each player's Main Phase 1, monsters on the field cannot be destroyed by their opponent's card effects, also neither player can target monsters their opponent controls. You cannot activate or Set Field Spell Cards.",
                ct,
            );
            let tabs = crate::components::duel_board::derive_actionable_effect_tabs_with_auras(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                None,
                &[],
            );
            assert_eq!(
                tabs.len(),
                2,
                "Magical Mid-Breaker Field must drop blank 'Activate at start of MP1/2' Tab 0, keeping 2 aura tabs: {tabs:?}"
            );
        }
    }

    #[test]
    fn epic_5ao_iter4_visualizer_badges_medallions_and_clock_pip_invariants() {
        let obstacles = test_playmat_obstacles(false);

        // 1. ControlSwitchImmune combined badges (Armed Dragon Thunder LV10 cumulative shield + other pairs)
        {
            let battle_ctrl = protection_bit(AuraProtectionKind::BattleIndestructible)
                | protection_bit(AuraProtectionKind::ControlSwitchImmune);
            assert_eq!(
                combined_protection_badge(AuraProtectionKind::BattleIndestructible, battle_ctrl),
                "NO BATTLE • CTRL"
            );
            let trib_ctrl = protection_bit(AuraProtectionKind::TributeImmune)
                | protection_bit(AuraProtectionKind::ControlSwitchImmune);
            assert_eq!(
                combined_protection_badge(AuraProtectionKind::TributeImmune, trib_ctrl),
                "NO TRIBUTE • CTRL"
            );
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Armed Dragon Thunder LV10",
                "If this card was Special Summoned by the effect of an \"Armed Dragon\" monster, it gains the following effects based on its ATK.\n● 1+: Its name becomes \"Armed Dragon LV10\".\n● 10+: Control of it cannot switch.\n● 100+: Cannot be destroyed by battle.",
                ct,
            );
            let aura = extract_board_aura_state_for_effect_with_bullet(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 1),
                None,
                Some(gist.recipes[0].block_span),
                None,
            );
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);
            assert!(
                geom.shields
                    .iter()
                    .any(|s| s.badge_text == "NO BATTLE • CTRL"),
                "Armed Dragon Thunder LV10 cumulative shield must label 'NO BATTLE • CTRL', got {:?}",
                geom.shields
            );
        }

        // 2. CostExemption 'NO COST' badge + '0$' medallion stay strictly inside Player Spell & Trap Zone
        {
            let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
            let mz = board_zone_spec(BoardSide::Player, DuelZone::MonsterZone);
            let ct = CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Guiding Ariadne",
                "[ Pendulum Effect ]\nApply these effects.\n● You do not pay LP to activate Counter Trap Cards.\n● You do not discard to activate Counter Trap Cards.\n----------------------------------------\n[ Monster Effect ]\nIf this card is destroyed by battle or card effect: You can reveal 3 Counter Traps from your Deck, your opponent chooses 1 for you to add to your hand, and you shuffle the rest back into your Deck.",
                ct,
            );
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[0].block_span),
            );
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);
            let rule = geom
                .rule_modifiers
                .iter()
                .find(|r| r.kind == AuraRuleModifierKind::CostExemption)
                .expect("Guiding Ariadne must lay out CostExemption overlay");
            let badge_rect = BadgeRect::from_center(rule.badge_x, rule.badge_y, rule.badge_w, 18);
            assert!(
                badge_rect.x >= st.x
                    && badge_rect.x + badge_rect.w <= st.x + st.w
                    && badge_rect.y >= st.slot_body_y
                    && badge_rect.y + badge_rect.h <= st.slot_body_y + st.slot_body_h,
                "CostExemption NO COST badge ({badge_rect:?}) must stay strictly inside Player S/T ({st:?})"
            );
            assert!(
                badge_rect.y >= mz.slot_body_y + mz.slot_body_h,
                "CostExemption NO COST badge ({badge_rect:?}) must never intrude into Player MMZ ({mz:?})"
            );
            assert!(
                !badge_rect.intersects(&rule.rect, 0),
                "CostExemption NO COST badge ({badge_rect:?}) must not overlap its 0$ medallion ({:?})",
                rule.rect
            );
        }

        // 3. Mimighoul Dungeon multi-lock medallion horizontal offset (zero overlap between NO ATTACK + NO SUMMON)
        {
            let ct = CardType::SPELL | CardType::FIELD;
            let (doc, gist, steps) = compile_with_gist(
                "Mimighoul Dungeon",
                "\"Mimighoul\" monsters you control that were not Normal or Special Summoned this turn gain ATK equal to their original DEF. Any player who controls a face-down monster cannot Normal Summon monsters, nor declare an attack with monsters that were Special Summoned this turn. During your Main Phase: You can add 1 \"Mimighoul\" monster from your Deck or GY to your hand. You can only use this effect of \"Mimighoul Dungeon\" once per turn.",
                ct,
            );
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[1].block_span),
            );
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);
            for side in [BoardSide::Player, BoardSide::Opponent] {
                let side_locks: Vec<_> = geom
                    .locks
                    .iter()
                    .filter(|l| l.side == side && l.zone == DuelZone::MonsterZone)
                    .collect();
                assert!(
                    side_locks.len() >= 2,
                    "Mimighoul Dungeon must emit >= 2 coexisting locks on {side:?} MonsterZone, got {side_locks:?}"
                );
                let c0 = lock_padlock_center_slot(
                    side_locks[0].side,
                    side_locks[0].zone,
                    side_locks[0].scope,
                    side_locks[0].on_emz,
                    side_locks[0].emblem_slot_idx,
                );
                let c1 = lock_padlock_center_slot(
                    side_locks[1].side,
                    side_locks[1].zone,
                    side_locks[1].scope,
                    side_locks[1].on_emz,
                    side_locks[1].emblem_slot_idx,
                );
                assert!(
                    (c0.0 - c1.0).abs() >= 24,
                    "Coexisting lock medallions on {side:?} MonsterZone must be separated by >=24px, got {c0:?} vs {c1:?}"
                );
            }
        }

        // 4. Temporary lock clock-pip reservation on narrow flank zone (Go! - D/D/D Divine Zero King Rage OPP GY)
        {
            let mut aura = BoardAuraState::default();
            aura.locks.push(AuraLockSpec {
                kind: AuraFloodgateKind::ActivationLock,
                side: BoardSide::Opponent,
                zone: DuelZone::GY,
                is_self_lock: false,
                locked_slot_count: 0,
                scope: AuraScope::EntireZone,
                on_emz: false,
                duration_expiry: Some(DurationExpirySpec::EndOfCurrentTurn),
            });
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);
            let lk = geom
                .locks
                .iter()
                .find(|l| l.side == BoardSide::Opponent && l.zone == DuelZone::GY)
                .expect("OPP GY temporary lock");
            let badge_rect = BadgeRect::from_center(lk.badge_x, lk.badge_y, lk.badge_w, 18);
            let (cx, cy) = lock_clock_pip_center(lk.side, lk.zone, lk.scope, lk.on_emz);
            let clock_rect = BadgeRect::from_center(cx, cy, 14, 14);
            assert!(
                !badge_rect.intersects(&clock_rect, 0),
                "Temporary OPP GY lock badge ({badge_rect:?}) must NOT cover clock pip ({clock_rect:?})"
            );
        }

        // 5. Iter 7 Ticket 5ao.25: Zero clock-pip collisions when temporary shield & lock coexist
        // on the same Opponent zone or slot (Spellbound & Gnomaterial)
        for (name, scope) in [
            ("Spellbound", AuraScope::MultiCardGroup),
            ("Gnomaterial", AuraScope::SingleCard),
        ] {
            let mut aura = BoardAuraState::default();
            aura.shields.push(AuraShieldSpec {
                side: BoardSide::Opponent,
                target: AuraShieldTarget::Zone(DuelZone::MonsterZone),
                primary_kind: AuraProtectionKind::TributeImmune,
                flags_mask: protection_bit(AuraProtectionKind::TributeImmune),
                scope,
                on_emz: false,
                duration_expiry: Some(DurationExpirySpec::EndOfCurrentTurn),
            });
            aura.locks.push(AuraLockSpec {
                kind: AuraFloodgateKind::MaterialLock,
                side: BoardSide::Opponent,
                zone: DuelZone::MonsterZone,
                is_self_lock: false,
                locked_slot_count: 0,
                scope,
                on_emz: false,
                duration_expiry: Some(DurationExpirySpec::EndOfCurrentTurn),
            });
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);
            let mut pip_centers: Vec<(i32, i32)> = Vec::new();
            for sh in &geom.shields {
                if sh.is_temporary {
                    pip_centers.push(shield_clock_pip_center(
                        sh.side, sh.zone, sh.scope, sh.on_emz,
                    ));
                }
            }
            for lk in &geom.locks {
                if lk.show_clock_pip {
                    pip_centers.push(lock_clock_pip_center(lk.side, lk.zone, lk.scope, lk.on_emz));
                }
            }
            assert_eq!(
                pip_centers.len(),
                1,
                "{name} must render exactly 1 deduplicated temporary clock pip on shared Opponent corner, got {pip_centers:?}"
            );
            for i in 0..pip_centers.len() {
                for j in (i + 1)..pip_centers.len() {
                    let dx = pip_centers[i].0 - pip_centers[j].0;
                    let dy = pip_centers[i].1 - pip_centers[j].1;
                    assert!(
                        dx * dx + dy * dy >= 14 * 14,
                        "{name} clock pips {:?} and {:?} collide",
                        pip_centers[i],
                        pip_centers[j]
                    );
                }
            }
        }
    }

    #[test]
    fn epic_5ao_iter8_ticket_30_visualizer_invariants() {
        let obstacles = test_playmat_obstacles(false);

        // 30.1 Mind Control: Player temporary shield clock pip sits at top-left, clears Player
        // lock medallions at top-right with zero overlap, and deduplicates to exactly 1 clock pip.
        {
            let ct = CardType::SPELL;
            let (doc, gist, steps) = compile_with_gist(
                "Mind Control",
                "Target 1 monster your opponent controls; until the End Phase, take control of that target, but it cannot declare an attack or be Tributed.",
                ct,
            );
            let r0 = &gist.recipes[0];
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r0.step_start, r0.step_count),
                None,
                Some(r0.block_span),
            );
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);

            let mut pip_centers: Vec<(i32, i32)> = Vec::new();
            for sh in &geom.shields {
                if sh.is_temporary {
                    pip_centers.push(shield_clock_pip_center(
                        sh.side, sh.zone, sh.scope, sh.on_emz,
                    ));
                }
            }
            for lk in &geom.locks {
                if lk.show_clock_pip {
                    pip_centers.push(lock_clock_pip_center(lk.side, lk.zone, lk.scope, lk.on_emz));
                }
            }
            assert_eq!(
                pip_centers.len(),
                1,
                "Mind Control must render exactly 1 deduplicated temporary clock pip, got {pip_centers:?}"
            );

            // Verify zero overlap between every rendered clock pip (r=5.5 -> 14x14) and every lock medallion (r=9.5 -> 22x22)
            for &(px, py) in &pip_centers {
                let pip_rect = BadgeRect::from_center(px, py, 14, 14);
                for lk in &geom.locks {
                    let (mx, my) = lock_padlock_center_slot(
                        lk.side,
                        lk.zone,
                        lk.scope,
                        lk.on_emz,
                        lk.emblem_slot_idx,
                    );
                    let med_rect = BadgeRect::from_center(mx, my, 22, 22);
                    assert!(
                        !pip_rect.intersects(&med_rect, 2),
                        "Mind Control clock pip ({px},{py}) must NOT overlap lock medallion ({mx},{my})"
                    );
                }
            }
        }

        // 30.2 EMZ lock summary zone_tag: Bujinki Ahashima, Platinum Gadget, Gravity Controller
        // emit `1 Card (Extra Monster Zone)`, whereas MMZ summoned-monster locks (Raidraptor - Wise Strix,
        // Dragunity Knight - Romulus) keep `1 Card (Your Monster Zone)`.
        let link_ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
        for (name, desc, recipe_idx, expected_zone_tag) in [
            (
                "Bujinki Ahashima",
                "2 monsters with the same Level\nCannot be used as Link Material. You can only use each of the following effects of \"Bujinki Ahashima\" once per turn.\n● If this card is Link Summoned: You can Special Summon 2 monsters with the same Level, 1 from your hand and 1 from your GY, but negate their effects, and immediately after this effect resolves, Xyz Summon 1 Xyz Monster using those 2 monsters only.\n● If an Xyz Monster this card points to activates an effect by detaching material(s) (except during the Damage Step): You can target 1 Spell/Trap your opponent controls; destroy it.",
                0,
                "Your EMZ",
            ),
            (
                "Platinum Gadget",
                "2 Machine monsters\nCannot be used as Link Material the turn it is Link Summoned. During your Main Phase: You can Special Summon 1 Level 4 or lower Machine monster from your hand to your zone this card points to. If this card is destroyed by battle or card effect: You can Special Summon 1 Level 4 \"Gadget\" monster from your Deck. You can only use each effect of \"Platinum Gadget\" once per turn.",
                0,
                "Your EMZ • This Turn",
            ),
            (
                "Gravity Controller",
                "1 non-Link Monster in an Extra Monster Zone\nCannot be used as Link Material the turn it is Link Summoned. This card in the Extra Monster Zone cannot be destroyed by battle with a monster in the Main Monster Zone. At the start of the Damage Step, if this card battles an opponent's monster in the Extra Monster Zone: You can return both that opponent's monster and this card to the Deck.",
                0,
                "Your EMZ • This Turn",
            ),
            (
                "Raidraptor - Wise Strix",
                "2 DARK Winged Beast monsters\nIf this card is Link Summoned: You can Special Summon 1 Level 4 DARK Winged Beast monster from your Deck in Defense Position, but negate its effects, also it cannot be used as Link Material. If your \"Raidraptor\" Xyz Monster's effect is activated: Set 1 \"Rank-Up-Magic\" Spell directly from your Deck, and if it is a Quick-Play Spell, it can be activated this turn. You can only use each effect of \"Raidraptor - Wise Strix\" once per turn.",
                0,
                "Your Monster Zone",
            ),
            (
                "Dragunity Knight - Romulus",
                "2 Dragon and/or Winged Beast monsters, except Tokens\nIf this card is Link Summoned: You can add 1 \"Dragunity\" Spell/Trap or 1 \"Dragon Ravine\" from your Deck to your hand. If a Dragon monster(s) is Special Summoned from the Extra Deck to a zone this card points to (except during the Damage Step): You can Special Summon 1 Dragon or Winged Beast monster from your hand in Defense Position, but for the rest of this turn, its effects (if any) are negated and it cannot be used as Link Material. You can only use each effect of \"Dragunity Knight - Romulus\" once per turn.",
                1,
                "Your Monster Zone • This Turn",
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, link_ct);
            let r = &gist.recipes[recipe_idx];
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(link_ct),
                (r.step_start, r.step_count),
                None,
                Some(r.block_span),
            );
            let items = build_aura_summary_items(&aura);
            let mat_item = items
                .iter()
                .find(|it| it.badge_class == "step-badge-aura-selflock")
                .unwrap_or_else(|| {
                    panic!("{name} recipe {recipe_idx} must emit a self-lock summary item, got {items:?}")
                });
            assert_eq!(
                mat_item.zone_tag, expected_zone_tag,
                "{name} lock summary zone_tag mismatch, got {:?}",
                mat_item.zone_tag
            );
        }
    }

    #[test]
    fn bucket1_concise_aura_summaries_and_semantics_invariants() {
        const BANNED: &[&str] = &[
            "Single-Card",
            "Aegis",
            "AEGIS",
            "Fast-Track",
            "FAST-TRACK",
            "Lockdown",
            "Restriction Barrier",
            "Immunity Aura",
            "Chain Lock",
            "Life Points",
            "shunted",
            "1 Card (",
            "THIS CARD: ",
        ];
        let obstacles = test_playmat_obstacles(false);

        let check_no_banned = |ctx: &str, text: &str| {
            for term in BANNED {
                assert!(
                    !text.contains(term),
                    "Bucket 1 banned term {term:?} found in {ctx}: {text:?}"
                );
            }
        };
        const BANNED_CHIP_ALLCAPS: &[&str] = &[
            "SELF:",
            "NO TARGET",
            "NO SUMMON",
            "NO BANISH",
            "NO ATTACK",
            "NO MATERIAL",
            "NO ACTIVATE",
            "NO TRIBUTE",
            "NO EFFECT",
            "NO BATTLE",
            "NO ATK",
            "NO CTRL",
            "EFFECTS NEGATED",
            "DESTROY REPLACE",
            "ZONE LOCKED",
            "FLOODGATE",
            "UNAFFECTED",
            "LOCKED",
            "NEGATED",
        ];
        let check_chip_style = |ctx: &str, chip: &str| {
            assert!(
                chip.matches(':').count() <= 1,
                "HTML chip_label in {ctx} must never contain double colons: {chip:?}"
            );
            for term in BANNED_CHIP_ALLCAPS {
                assert!(
                    !chip.contains(term),
                    "HTML chip_label in {ctx} must not leak ALL-CAPS SVG badge {term:?}: {chip:?}"
                );
            }
        };

        // 1. Exhaustive sweep over all 10 Protection, 8 Floodgate/Self-Lock, 2 Redirect, 9 RuleModifier, 6 Origin variants × all AuraScope variants
        let scopes = [
            AuraScope::SingleCard,
            AuraScope::EntireZone,
            AuraScope::LinkedSlots((1 << 0) | (1 << 2)),
        ];
        let all_protections = [
            AuraProtectionKind::Unaffected,
            AuraProtectionKind::TargetImmune,
            AuraProtectionKind::DestructionImmune,
            AuraProtectionKind::BattleIndestructible,
            AuraProtectionKind::AttackTargetImmune,
            AuraProtectionKind::BanishImmune,
            AuraProtectionKind::TributeImmune,
            AuraProtectionKind::ControlSwitchImmune,
            AuraProtectionKind::DestructionReplacement,
            AuraProtectionKind::DamagePrevention,
        ];
        for &kind in &all_protections {
            for &scope in &scopes {
                let mut st = BoardAuraState::default();
                let target = if kind == AuraProtectionKind::DamagePrevention {
                    AuraShieldTarget::PlayerLp
                } else {
                    AuraShieldTarget::Zone(DuelZone::MonsterZone)
                };
                st.upsert_shield(kind, BoardSide::Player, target, scope);
                let items = build_aura_summary_items(&st);
                assert_eq!(items.len(), 1);
                let it = &items[0];
                check_no_banned("protection badge_label", it.badge_label);
                check_no_banned("protection title", &it.title);
                check_no_banned("protection detail", &it.detail);
                check_no_banned("protection zone_tag", &it.zone_tag);
                check_no_banned("protection chip_label", &it.chip_label);
                check_chip_style("protection", &it.chip_label);
                assert!(
                    it.title.chars().count() <= 28,
                    "Single-kind protection title too long ({}): {:?}",
                    it.title.chars().count(),
                    it.title
                );
                let mut placed = Vec::new();
                pre_reserve_aura_vfx_obstacles(&st, false, None, &mut placed);
                let geom = layout_board_aura_overlays(&st, false, None, &obstacles, &mut placed);
                for s in &geom.shields {
                    check_no_banned("shield svg badge", s.badge_text);
                    assert!(
                        s.badge_text.chars().count() <= 24,
                        "Single-kind shield SVG badge too wide: {:?}",
                        s.badge_text
                    );
                }
            }
        }

        let all_locks = [
            AuraFloodgateKind::ZoneLock,
            AuraFloodgateKind::SummonLock,
            AuraFloodgateKind::ActivationLock,
            AuraFloodgateKind::EffectNegate,
            AuraFloodgateKind::BanishLock,
            AuraFloodgateKind::AttackLock,
            AuraFloodgateKind::MaterialLock,
            AuraFloodgateKind::GenericFloodgate,
        ];
        for &kind in &all_locks {
            for is_self_lock in [false, true] {
                for &scope in &scopes {
                    let mut st = BoardAuraState::default();
                    st.upsert_lock(
                        kind,
                        BoardSide::Player,
                        DuelZone::MonsterZone,
                        is_self_lock,
                        if kind == AuraFloodgateKind::ZoneLock {
                            2
                        } else {
                            0
                        },
                        scope,
                    );
                    let items = build_aura_summary_items(&st);
                    assert_eq!(items.len(), 1);
                    let it = &items[0];
                    check_no_banned("lock badge_label", it.badge_label);
                    check_no_banned("lock title", &it.title);
                    check_no_banned("lock detail", &it.detail);
                    check_no_banned("lock zone_tag", &it.zone_tag);
                    check_no_banned("lock chip_label", &it.chip_label);
                    check_chip_style("lock", &it.chip_label);
                    assert!(it.title.chars().count() <= 28);
                    if is_self_lock {
                        assert_eq!(it.badge_label, "Self-Lock");
                    } else {
                        assert!(matches!(it.badge_label, "Floodgate" | "Zone Lock"));
                    }
                    let mut placed = Vec::new();
                    pre_reserve_aura_vfx_obstacles(&st, false, None, &mut placed);
                    let geom =
                        layout_board_aura_overlays(&st, false, None, &obstacles, &mut placed);
                    for l in &geom.locks {
                        check_no_banned("lock svg badge", l.badge_text);
                        assert!(l.badge_text.chars().count() <= 24);
                    }
                }
            }
        }

        for dest in [AuraRedirectDest::Banished, AuraRedirectDest::Deck] {
            let mut st = BoardAuraState::default();
            st.push_redirect(BoardSide::Player, dest);
            st.push_redirect(BoardSide::Opponent, dest);
            let items = build_aura_summary_items(&st);
            assert_eq!(items.len(), 1);
            let it = &items[0];
            check_no_banned("redirect title", &it.title);
            check_no_banned("redirect detail", &it.detail);
            check_no_banned("redirect zone_tag", &it.zone_tag);
            check_no_banned("redirect chip_label", &it.chip_label);
            check_chip_style("redirect", &it.chip_label);
            assert!(it.title.chars().count() <= 28);
            match dest {
                AuraRedirectDest::Banished => {
                    assert!(it.title.contains("Banish") && it.chip_label.contains("Banish"));
                }
                AuraRedirectDest::Deck => {
                    assert!(it.title.contains("Deck") && it.chip_label.contains("Deck"));
                }
            }
        }

        let all_rules = [
            AuraRuleModifierKind::Unrespondable,
            AuraRuleModifierKind::NegationImmune,
            AuraRuleModifierKind::ExtraNormalSummon,
            AuraRuleModifierKind::TrapFromHand,
            AuraRuleModifierKind::SpellFromHand,
            AuraRuleModifierKind::TrapSetTurn,
            AuraRuleModifierKind::HandReveal(BoardSide::Opponent),
            AuraRuleModifierKind::HandReveal(BoardSide::Player),
            AuraRuleModifierKind::CostExemption,
        ];
        for rule in all_rules {
            let mut st = BoardAuraState::default();
            st.push_rule_modifier(rule);
            let items = build_aura_summary_items(&st);
            assert_eq!(items.len(), 1);
            let it = &items[0];
            check_no_banned("rule title", &it.title);
            check_no_banned("rule detail", &it.detail);
            check_no_banned("rule zone_tag", &it.zone_tag);
            check_no_banned("rule chip_label", &it.chip_label);
            check_chip_style("rule", &it.chip_label);
            assert!(it.title.chars().count() <= 28);
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&st, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&st, false, None, &obstacles, &mut placed);
            for r in &geom.rule_modifiers {
                check_no_banned("rule svg badge", r.badge_text);
                check_no_banned("rule svg subtitle", r.subtitle);
                assert!(r.badge_text.chars().count() <= 24);
            }
        }

        let all_origins = [
            SelfOriginKind::Hand,
            SelfOriginKind::Gy,
            SelfOriginKind::Banished,
            SelfOriginKind::Deck,
            SelfOriginKind::ExtraDeck,
            SelfOriginKind::Field,
        ];
        for origin in all_origins {
            let mut st = BoardAuraState::default();
            st.push_origin_beacon(origin);
            let items = build_aura_summary_items(&st);
            assert_eq!(items.len(), 1);
            let it = &items[0];
            check_no_banned("origin title", &it.title);
            check_no_banned("origin detail", &it.detail);
            check_no_banned("origin zone_tag", &it.zone_tag);
            check_no_banned("origin chip_label", &it.chip_label);
            check_chip_style("origin", &it.chip_label);
            assert!(it.title.chars().count() <= 28);
        }

        // 2. Conciseness budget against real Modern PSCT short clauses
        for (name, ct, clause) in [
            (
                "Red-Eyes Dark Dragoon (Effect 1)",
                CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
                "Cannot be destroyed by card effects.",
            ),
            (
                "Red-Eyes Dark Dragoon (Effect 2)",
                CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
                "Neither player can target this card with card effects.",
            ),
            (
                "The Arrival Cyberse @Ignister",
                CardType::MONSTER | CardType::LINK | CardType::EFFECT,
                "Unaffected by other cards' effects.",
            ),
            (
                "Imperial Iron Wall",
                CardType::TRAP | CardType::CONTINUOUS,
                "Neither player can banish cards.",
            ),
            (
                "Summon Limit",
                CardType::TRAP | CardType::CONTINUOUS,
                "Neither player can Summon more than two times per turn.",
            ),
            (
                "Dimensional Fissure",
                CardType::SPELL | CardType::CONTINUOUS,
                "Any monster sent to the GY is banished instead.",
            ),
            (
                "Temple of the Kings",
                CardType::SPELL | CardType::CONTINUOUS,
                "You can activate 1 Trap Card the turn it was Set.",
            ),
            (
                "Darkest Diabolos (Tribute)",
                CardType::MONSTER | CardType::EFFECT,
                "Cannot be Tributed.",
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, clause, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let items = build_aura_summary_items(&aura);
            assert!(!items.is_empty(), "{name} should emit aura summary");
            for it in &items {
                assert!(
                    it.title.chars().count() <= clause.chars().count(),
                    "{name}: title {:?} ({}) exceeds clause {:?} ({})",
                    it.title,
                    it.title.chars().count(),
                    clause,
                    clause.chars().count()
                );
                assert!(
                    it.detail.chars().count() <= clause.chars().count() + 8,
                    "{name}: detail {:?} ({}) bloats past clause {:?} ({})",
                    it.detail,
                    it.detail.chars().count(),
                    clause,
                    clause.chars().count()
                );
            }
            for r in &gist.recipes {
                assert!(
                    r.summary.chars().count() <= clause.chars().count(),
                    "{name}: gist summary {:?} ({}) exceeds clause {:?} ({})",
                    r.summary,
                    r.summary.chars().count(),
                    clause,
                    clause.chars().count()
                );
            }
        }

        // Chaos MAX combined title budget <= 42 chars
        {
            let ct = CardType::MONSTER | CardType::RITUAL | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Blue-Eyes Chaos MAX Dragon",
                "Your opponent cannot target this card with card effects, also it cannot be destroyed by your opponent's card effects.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let items = build_aura_summary_items(&aura);
            assert_eq!(items.len(), 1);
            assert!(
                items[0].title.chars().count() <= 42,
                "Chaos MAX combined title too long: {:?}",
                items[0].title
            );
        }

        // 3 & 4. Semantic preservation invariants
        {
            let mut fx = BoardAuraState::default();
            fx.upsert_shield(
                AuraProtectionKind::DestructionImmune,
                BoardSide::Player,
                AuraShieldTarget::Zone(DuelZone::MonsterZone),
                AuraScope::SingleCard,
            );
            let mut btl = BoardAuraState::default();
            btl.upsert_shield(
                AuraProtectionKind::BattleIndestructible,
                BoardSide::Player,
                AuraShieldTarget::Zone(DuelZone::MonsterZone),
                AuraScope::SingleCard,
            );
            let fx_it = &build_aura_summary_items(&fx)[0];
            let btl_it = &build_aura_summary_items(&btl)[0];
            assert_ne!(fx_it.title, btl_it.title);
            assert_ne!(fx_it.detail, btl_it.detail);
            assert_ne!(
                shield_badge_label(&fx.shields[0]),
                shield_badge_label(&btl.shields[0])
            );

            let mut tgt = BoardAuraState::default();
            tgt.upsert_shield(
                AuraProtectionKind::TargetImmune,
                BoardSide::Player,
                AuraShieldTarget::Zone(DuelZone::MonsterZone),
                AuraScope::SingleCard,
            );
            let mut atk = BoardAuraState::default();
            atk.upsert_shield(
                AuraProtectionKind::AttackTargetImmune,
                BoardSide::Player,
                AuraShieldTarget::Zone(DuelZone::MonsterZone),
                AuraScope::SingleCard,
            );
            let tgt_it = &build_aura_summary_items(&tgt)[0];
            let atk_it = &build_aura_summary_items(&atk)[0];
            assert_ne!(tgt_it.title, atk_it.title);
            assert_ne!(tgt_it.detail, atk_it.detail);
            assert_ne!(
                shield_badge_label(&tgt.shields[0]),
                shield_badge_label(&atk.shields[0])
            );

            let mut linked = BoardAuraState::default();
            linked.upsert_shield(
                AuraProtectionKind::TargetImmune,
                BoardSide::Player,
                AuraShieldTarget::Zone(DuelZone::MonsterZone),
                AuraScope::LinkedSlots(1 << 0),
            );
            let linked_it = &build_aura_summary_items(&linked)[0];
            assert!(linked_it.zone_tag.contains("Linked"));
            assert!(linked_it.chip_label.contains("Linked"));

            let mut unresp = BoardAuraState::default();
            unresp.push_rule_modifier(AuraRuleModifierKind::Unrespondable);
            let mut no_neg = BoardAuraState::default();
            no_neg.push_rule_modifier(AuraRuleModifierKind::NegationImmune);
            assert_ne!(
                build_aura_summary_items(&unresp)[0].title,
                build_aura_summary_items(&no_neg)[0].title
            );

            // Dimensional Fissure vs Grave Protector in gist.rs preserve destination
            let (_, df_gist, _) = compile_with_gist(
                "Dimensional Fissure",
                "Any monster sent to the GY is banished instead.",
                CardType::SPELL | CardType::CONTINUOUS,
            );
            assert_eq!(df_gist.recipes[0].summary, "GY → Banish");

            let (_, gp_gist, _) = compile_with_gist(
                "Grave Protector",
                "Any monster destroyed by battle is shuffled into the Deck instead of going to the GY.",
                CardType::MONSTER | CardType::EFFECT,
            );
            assert_eq!(gp_gist.recipes[0].summary, "GY → Deck");

            // Herald of the Arc Light Effect ①: restricted-source GY redirect must emit "GY → Banish"
            let (_, herald_gist, _) = compile_with_gist(
                "Herald of the Arc Light",
                "1 Tuner + 1+ non-Tuner monsters\nAny monster sent from the hand or Main Deck to the GY is banished instead. When a Spell/Trap Card, or monster effect, is activated (Quick Effect): You can Tribute this card; negate the activation, and if you do, destroy that card.",
                CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
            );
            assert_eq!(
                herald_gist.recipes[0].summary, "GY → Banish",
                "Herald of the Arc Light Effect ① must emit GY → Banish, got {:?}",
                herald_gist.recipes
            );

            // Multi-flag passive protections must preserve every protection flag without silent loss
            let (_, beelze_gist, _) = compile_with_gist(
                "Beelze of the Diabolic Dragons",
                "1 DARK Tuner + 1+ non-Tuner monsters\nCannot be destroyed by battle or card effects. If you take damage from an attack involving this card, or from an opponent's card effect: This card gains ATK equal to the damage you took.",
                CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
            );
            assert_eq!(
                beelze_gist.recipes[0].summary, "Can't be destroyed by battle/effects",
                "Beelze must preserve both battle & effect destruction immunity, got {:?}",
                beelze_gist.recipes
            );

            let (_, origin_gist, _) = compile_with_gist(
                "Steelswarm Origin",
                "2 \"lswarm\" monsters\nWhile this card is in the Extra Monster Zone, if a monster would be Special Summoned from the Extra Deck to the Main Monster Zone, it must be Summoned in the zone this card points to. While this card points to a monster, neither player can target it with card effects, also it cannot be destroyed by battle or card effects.",
                CardType::MONSTER | CardType::LINK | CardType::EFFECT,
            );
            assert!(
                origin_gist.recipes.iter().any(|r| {
                    r.summary.contains("targeted") && r.summary.contains("battle/effects")
                }),
                "Steelswarm Origin Effect ② must preserve target + battle/effect immunity, got {:?}",
                origin_gist.recipes
            );

            let (_, diabolos_gist, _) = compile_with_gist(
                "Darkest Diabolos, Lord of the Lair",
                "Your opponent cannot Tribute this face-up card on the field, and cannot target it with card effects.",
                CardType::MONSTER | CardType::EFFECT,
            );
            assert_eq!(
                diabolos_gist.recipes[0].summary, "Can't be targeted or Tributed",
                "Darkest Diabolos Effect ① must preserve both target and Tribute immunity, got {:?}",
                diabolos_gist.recipes
            );

            // Real-card HTML chip_label audit (no double colons, no ALL-CAPS SVG pill leaks)
            for (name, ct, desc) in [
                (
                    "Splash Mage",
                    CardType::MONSTER | CardType::LINK | CardType::EFFECT,
                    "2 Cyberse monsters\nYou can target 1 Cyberse monster in your GY; Special Summon it in Defense Position, but negate its effects, also you cannot Special Summon monsters for the rest of this turn, except Cyberse monsters.",
                ),
                (
                    "Accesscode Talker",
                    CardType::MONSTER | CardType::LINK | CardType::EFFECT,
                    "2+ Effect Monsters\nYour opponent cannot activate cards or effects in response to this card's effect activations. If this card is Link Summoned: You can target 1 Link Monster that was used as material for its Link Summon; this card gains ATK equal to that monster's Link Rating x 1000. You can banish 1 Link Monster from your field or GY; destroy 1 card your opponent controls, also for the rest of this turn, you cannot banish monsters with that same Attribute to activate this effect of \"Accesscode Talker\".",
                ),
                (
                    "Imperial Order",
                    CardType::TRAP | CardType::CONTINUOUS,
                    "Negate all Spell effects on the field.",
                ),
                (
                    "Dingirsu, the Orcust of the Evening Star",
                    CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
                    "2 Level 8 monsters\nIf a card(s) you control would be destroyed by battle or card effect, you can detach 1 material from this card instead.",
                ),
            ] {
                let (doc, gist, steps) = compile_with_gist(name, desc, ct);
                let aura =
                    extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
                let items = build_aura_summary_items(&aura);
                assert!(!items.is_empty(), "{name} should produce aura summary items");
                for it in &items {
                    check_chip_style(name, &it.chip_label);
                }
            }
        }
    }
}
