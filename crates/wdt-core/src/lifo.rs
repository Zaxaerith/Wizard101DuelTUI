// SPDX-License-Identifier: GPL-3.0-only

use crate::types::{HangingEffect, HangingEffectKind};
use std::collections::HashSet;
pub use wdt_model::DedupKey;
use wdt_model::{GearStats, GlobalKind, School, SpellId, SpellSourceKind};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EffectStack {
    pub effects: Vec<HangingEffect>,
}

impl EffectStack {
    pub fn push(&mut self, effect: HangingEffect) {
        self.effects.push(effect);
    }
    pub fn iter_lifo(&self) -> impl Iterator<Item = &HangingEffect> {
        self.effects.iter().rev()
    }
    pub fn pop(&mut self) -> Option<HangingEffect> {
        self.effects.pop()
    }
}

pub fn apply_damage_pipeline(base: u16, modifiers_bp: impl IntoIterator<Item = DedupKey>) -> u16 {
    let mut used = HashSet::new();
    modifiers_bp.into_iter().fold(base, |damage, key| {
        if used.insert(key) {
            (i32::from(damage) * (10_000 + key.value_bp) / 10_000).clamp(0, i32::from(u16::MAX))
                as u16
        } else {
            damage
        }
    })
}

pub fn apply_healing_pipeline(base: u16, outgoing_pct: i16, incoming_pct: i16) -> u16 {
    let outgoing = base as i32 * (100 + outgoing_pct as i32) / 100;
    let total = outgoing * (100 + incoming_pct as i32) / 100;
    if total < 0 {
        0
    } else if total > u16::MAX as i32 {
        u16::MAX
    } else {
        total as u16
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HitResult {
    pub damage: u16,
    pub final_school: School,
    pub absorbed: u16,
}

pub struct HitInput<'a> {
    pub base: u16,
    pub initial_school: School,
    pub caster_gear: &'a GearStats,
    pub target_gear: &'a GearStats,
    pub global: Option<(School, GlobalKind, i32)>,
    pub is_drain: bool,
}

/// Stage 1 of the SPEC_CORE §4.2 damage pipeline: caster gear, LIFO deduped charms, and global.
/// Returns `(buffed_damage, consumed_charm_indices_desc)`.
pub fn compute_caster_damage(
    base: u16,
    initial_school: School,
    caster_gear: &GearStats,
    charms: &[HangingEffect],
    global: Option<(School, GlobalKind, i32)>,
) -> (u16, Vec<usize>) {
    let mut damage = scale_bp(
        base,
        i32::from(*caster_gear.damage_pct.get(&initial_school).unwrap_or(&0)) * 100,
    );
    damage = add_flat(
        damage,
        *caster_gear.flat_damage.get(&initial_school).unwrap_or(&0),
    );

    let mut used_charms = HashSet::new();
    let mut consumed = Vec::new();
    let mut index = charms.len();
    while index > 0 {
        index -= 1;
        let effect = &charms[index];
        if effect.kind != HangingEffectKind::Charm
            || (effect.school != initial_school && effect.school != School::Universal)
        {
            continue;
        }
        let key = DedupKey {
            spell_id: effect.spell_id,
            source_kind: effect.source_kind,
            value_bp: effect.value_bp,
        };
        if used_charms.insert(key) {
            damage = scale_bp(damage, effect.value_bp);
            consumed.push(index);
        }
    }
    if let Some((school, GlobalKind::DamageMod, value_bp)) = global
        && (school == initial_school || school == School::Universal)
    {
        damage = scale_bp(damage, value_bp);
    }
    (damage, consumed)
}

/// Stage 2 of the SPEC_CORE §4.2 damage pipeline: target LIFO wards/prisms, resist, and absorb.
pub fn resolve_target_hit(
    pre_buffed_damage: u16,
    initial_school: School,
    target_gear: &GearStats,
    wards: &mut Vec<HangingEffect>,
    is_drain: bool,
) -> HitResult {
    let mut damage = pre_buffed_damage;
    let mut current_school = initial_school;
    let mut used_wards = HashSet::new();
    let mut index = wards.len();
    while index > 0 {
        index -= 1;
        let effect = &wards[index];
        if effect.kind == HangingEffectKind::Prism {
            if effect.school == current_school {
                current_school = effect.prism_to.unwrap_or(School::Universal);
                wards.remove(index);
            }
            continue;
        }
        if !matches!(
            effect.kind,
            HangingEffectKind::Trap | HangingEffectKind::Shield
        ) || (effect.school != current_school && effect.school != School::Universal)
        {
            continue;
        }
        let key = DedupKey {
            spell_id: effect.spell_id,
            source_kind: effect.source_kind,
            value_bp: effect.value_bp,
        };
        if used_wards.insert(key) {
            damage = scale_bp(damage, effect.value_bp);
            wards.remove(index);
        }
    }

    damage = apply_target_resist(damage, current_school, target_gear);

    let mut absorbed = 0;
    if !is_drain {
        let mut index = wards.len();
        while index > 0 && damage > 0 {
            index -= 1;
            if wards[index].kind != HangingEffectKind::Absorb {
                continue;
            }
            let remaining = wards[index].remaining.unwrap_or(0);
            let used = damage.min(remaining);
            damage -= used;
            absorbed += used;
            let after = remaining - used;
            if after == 0 {
                wards.remove(index);
            } else {
                wards[index].remaining = Some(after);
            }
        }
    }
    HitResult {
        damage,
        final_school: current_school,
        absorbed,
    }
}

/// Applies target flat resist and percent resist for a DoT tick (ignores shields/traps/prisms).
pub fn resolve_dot_tick(base_tick: u16, school: School, target_gear: &GearStats) -> u16 {
    apply_target_resist(base_tick, school, target_gear)
}

fn apply_target_resist(damage: u16, school: School, target_gear: &GearStats) -> u16 {
    let flat_resist = *target_gear.flat_resist.get(&school).unwrap_or(&0);
    let after_flat = add_flat(damage, -flat_resist);
    let resist = *target_gear.resist_pct.get(&school).unwrap_or(&0);
    scale_percent(after_flat, 100 - i32::from(resist))
}

pub fn resolve_hit(
    input: HitInput<'_>,
    charms: &mut Vec<HangingEffect>,
    wards: &mut Vec<HangingEffect>,
) -> HitResult {
    let HitInput {
        base,
        initial_school,
        caster_gear,
        target_gear,
        global,
        is_drain,
    } = input;
    let (damage, consumed_charms) =
        compute_caster_damage(base, initial_school, caster_gear, charms, global);
    for index in consumed_charms {
        charms.remove(index);
    }
    resolve_target_hit(damage, initial_school, target_gear, wards, is_drain)
}

pub fn add_hanging_effect(
    stack: &mut Vec<HangingEffect>,
    spell_id: SpellId,
    source_kind: SpellSourceKind,
    school: School,
    value_bp: i32,
    kind: HangingEffectKind,
) {
    stack.push(HangingEffect {
        spell_id,
        source_kind,
        school,
        value_bp,
        kind,
        remaining: None,
        prism_to: None,
        charges: 0,
    });
}

fn scale_bp(value: u16, value_bp: i32) -> u16 {
    ((i64::from(value) * i64::from(10_000 + value_bp) / 10_000).clamp(0, i64::from(u16::MAX)))
        as u16
}

fn scale_percent(value: u16, percent: i32) -> u16 {
    ((i64::from(value) * i64::from(percent) / 100).clamp(0, i64::from(u16::MAX))) as u16
}

fn add_flat(value: u16, flat: i16) -> u16 {
    (i32::from(value) + i32::from(flat)).clamp(0, i32::from(u16::MAX)) as u16
}
