// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;
use std::f32::consts::TAU;

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
};
use wdt_core::SeatId;
use wdt_model::{EffectAtom, School, SpellDef};

use super::{
    camera3d::{Camera3D, ProjectedPoint, Vec3, project_with_basis},
    halfblock,
    subpixel::{SubpixelCanvas, color_to_rgb},
};
use crate::theme::school_color;

#[derive(Clone, Debug)]
pub enum VfxKind {
    /// Parabolic glowing spell projectile with trailing sparks and radial impact ring.
    Projectile {
        from: Vec3,
        to: Vec3,
        color: [u8; 3],
    },
    /// Multi-target AOE sky-strike pillars + expanding golden ground shockwave.
    AoeStorm { targets: Vec<Vec3>, color: [u8; 3] },
    /// Death Drain beam: forward dark-emerald bolt then returning soul-heal orb to caster!
    DrainBeam {
        from: Vec3,
        to: Vec3,
        color: [u8; 3],
    },
    /// Rising/spinning 3D rune ring for Blade / Trap / Shield / Prism / StunBlock.
    RuneRing {
        pos: Vec3,
        color: [u8; 3],
        rising: bool,
    },
    /// Ascending emerald healing light column.
    HealPillar { pos: Vec3, color: [u8; 3] },
    /// Full-circle Global Field energy wave.
    GlobalWave { color: [u8; 3] },
    /// Grey-crimson smoke puff for Fizzle or Dispel.
    FizzlePuff { pos: Vec3, dispelled: bool },
}

#[derive(Clone, Debug)]
pub struct ActiveVfx {
    pub kind: VfxKind,
    /// Normalized animation progress `0.0..=1.0` synced to the active `ResolutionStep`.
    pub progress: f32,
}

#[derive(Clone, Debug)]
pub struct FloatingText3D {
    pub world_pos: Vec3,
    pub text: String,
    pub color: Color,
    pub age: f32,
    pub lifetime: f32,
}

/// Manages 3D spell trajectories, impact bursts, hit flashes, and floating combat numbers.
#[derive(Clone, Debug, Default)]
pub struct VfxSystem {
    pub active: Option<ActiveVfx>,
    pub floaters: Vec<FloatingText3D>,
    pub hit_flashes: BTreeMap<SeatId, f32>,
    pub cast_glow: Option<(SeatId, [u8; 3], f32)>,
}

impl VfxSystem {
    pub fn clear_step(&mut self) {
        self.active = None;
        self.cast_glow = None;
    }

    pub fn trigger_hit_flash(&mut self, seat: SeatId) {
        self.hit_flashes.insert(seat, 1.0);
    }

    pub fn spawn_floater(&mut self, world_pos: Vec3, text: String, color: Color) {
        self.floaters.push(FloatingText3D {
            world_pos,
            text,
            color,
            age: 0.0,
            lifetime: 1.45,
        });
    }

    pub fn start_spell_vfx(
        &mut self,
        actor: SeatId,
        actor_pos: Vec3,
        target_positions: &[Vec3],
        spell: Option<&SpellDef>,
        fizzled: bool,
        dispelled: bool,
    ) {
        let school = spell.map_or(School::Balance, |s| s.school);
        let color = color_to_rgb(school_color(school));
        self.cast_glow = Some((actor, color, 1.0));

        if fizzled || dispelled {
            self.active = Some(ActiveVfx {
                kind: VfxKind::FizzlePuff {
                    pos: actor_pos + Vec3::new(0.0, 1.7, 0.0),
                    dispelled,
                },
                progress: 0.0,
            });
            return;
        }

        let Some(sp) = spell else {
            self.active = None;
            return;
        };

        let first_target = target_positions
            .first()
            .copied()
            .unwrap_or_else(|| actor_pos + Vec3::new(0.0, 0.0, -4.5));

        let kind = if sp
            .effects
            .iter()
            .any(|e| matches!(e, EffectAtom::SetGlobal { .. }))
        {
            VfxKind::GlobalWave { color }
        } else if sp
            .effects
            .iter()
            .any(|e| matches!(e, EffectAtom::Drain { .. }))
        {
            VfxKind::DrainBeam {
                from: actor_pos + Vec3::new(0.0, 1.6, 0.0),
                to: first_target + Vec3::new(0.0, 1.4, 0.0),
                color,
            }
        } else if sp
            .effects
            .iter()
            .any(|e| matches!(e, EffectAtom::Heal { .. } | EffectAtom::Hot { .. }))
        {
            VfxKind::HealPillar {
                pos: first_target,
                color: [110, 238, 148],
            }
        } else if matches!(sp.target_kind, wdt_model::TargetKind::AllEnemies)
            && !target_positions.is_empty()
        {
            VfxKind::AoeStorm {
                targets: target_positions.to_vec(),
                color,
            }
        } else if sp.effects.iter().any(|e| {
            matches!(
                e,
                EffectAtom::Damage { .. }
                    | EffectAtom::Dot { .. }
                    | EffectAtom::MultiHit { .. }
                    | EffectAtom::RandomSchoolDamage { .. }
            )
        }) {
            VfxKind::Projectile {
                from: actor_pos + Vec3::new(0.0, 1.65, 0.0),
                to: first_target + Vec3::new(0.0, 1.35, 0.0),
                color,
            }
        } else {
            let rising = sp.effects.iter().any(|e| {
                matches!(
                    e,
                    EffectAtom::AddCharm { .. }
                        | EffectAtom::AddAbsorb { .. }
                        | EffectAtom::AddStunBlock { .. }
                )
            });
            VfxKind::RuneRing {
                pos: first_target,
                color,
                rising,
            }
        };

        self.active = Some(ActiveVfx {
            kind,
            progress: 0.0,
        });
    }

    pub fn tick(&mut self, dt: f32) {
        let dt = dt.clamp(0.0, 0.1);
        for val in self.hit_flashes.values_mut() {
            *val = (*val - dt * 2.8).max(0.0);
        }
        self.hit_flashes.retain(|_, v| *v > 0.01);
        if let Some((_, _, glow)) = self.cast_glow.as_mut() {
            *glow = (*glow - dt * 0.7).max(0.15);
        }
        for fl in &mut self.floaters {
            fl.age += dt;
        }
        self.floaters.retain(|f| f.age < f.lifetime);
    }

    pub fn render_3d(&self, canvas: &mut SubpixelCanvas, camera: &Camera3D) {
        let Some(vfx) = &self.active else {
            return;
        };
        let basis = camera.basis(canvas.width, canvas.height, canvas.pixel_aspect());
        let p = vfx.progress.clamp(0.0, 1.0);

        match &vfx.kind {
            VfxKind::Projectile { from, to, color } => {
                // Beat 1-2 (0.18..=0.68): Parabolic flight with spark trail
                if (0.16..=0.72).contains(&p) {
                    let t = ((p - 0.16) / 0.52).clamp(0.0, 1.0);
                    let head = parabola(*from, *to, t, 2.4);
                    let tail = parabola(*from, *to, (t - 0.14).max(0.0), 2.4);
                    if let (Some(a), Some(b)) = (
                        project_with_basis(&basis, tail),
                        project_with_basis(&basis, head),
                    ) {
                        canvas.draw_line_glow(a.sx, a.sy, b.sx, b.sy, *color, 1.2, 3.8, 0.95);
                        canvas.draw_disc(
                            b.sx,
                            b.sy,
                            (b.scale * 0.24).clamp(1.8, 5.5),
                            *color,
                            0.95,
                        );
                        canvas.draw_disc(
                            b.sx,
                            b.sy,
                            (b.scale * 0.11).clamp(1.0, 2.5),
                            [255, 250, 232],
                            0.98,
                        );
                    }
                    // Trailing sparks
                    for i in 1..=5 {
                        let st = (t - i as f32 * 0.045).max(0.0);
                        let jitter = Vec3::new(
                            ((st * 37.0 + i as f32).sin()) * 0.22,
                            ((st * 29.0 + i as f32).cos()) * 0.18,
                            0.0,
                        );
                        let sp = parabola(*from, *to, st, 2.4) + jitter;
                        if let Some(proj) = project_with_basis(&basis, sp) {
                            let fade = 1.0 - i as f32 * 0.16;
                            canvas.draw_disc(proj.sx, proj.sy, 1.4 * fade, *color, 0.75 * fade);
                        }
                    }
                }
                // Beat 3 (0.64..=1.0): Impact radial shockwave burst
                if p >= 0.64 {
                    let bt = ((p - 0.64) / 0.36).clamp(0.0, 1.0);
                    draw_3d_ring(
                        canvas,
                        &basis,
                        Vec3::new(to.x, 0.25, to.z),
                        0.4 + bt * 2.2,
                        *color,
                        (1.0 - bt) * 0.95,
                    );
                    if let Some(center) = project_with_basis(&basis, *to) {
                        let burst_r = (0.3 + bt * 1.1) * center.scale * 0.35;
                        canvas.draw_disc(
                            center.sx,
                            center.sy,
                            burst_r.clamp(1.5, 9.0),
                            *color,
                            (1.0 - bt) * 0.72,
                        );
                    }
                }
            }
            VfxKind::AoeStorm { targets, color } => {
                // Falling arcane sky beams + ground shockwaves across all enemy pads!
                if p >= 0.22 {
                    let t = ((p - 0.22) / 0.50).clamp(0.0, 1.0);
                    for &tgt in targets {
                        let top = Vec3::new(tgt.x, 6.2 * (1.0 - t * 0.45), tgt.z);
                        let bot = Vec3::new(tgt.x, 0.2 + (1.0 - t) * 4.2, tgt.z);
                        if let (Some(a), Some(b)) = (
                            project_with_basis(&basis, top),
                            project_with_basis(&basis, bot),
                        ) {
                            let alpha = if p < 0.72 { 0.88 } else { (1.0 - p) * 3.0 };
                            canvas.draw_line_glow(
                                a.sx,
                                a.sy,
                                b.sx,
                                b.sy,
                                *color,
                                1.4,
                                4.2,
                                alpha.clamp(0.0, 0.95),
                            );
                        }
                    }
                }
                if p >= 0.62 {
                    let wt = ((p - 0.62) / 0.38).clamp(0.0, 1.0);
                    draw_3d_ring(
                        canvas,
                        &basis,
                        Vec3::new(0.0, 0.15, 0.0),
                        1.0 + wt * 5.6,
                        *color,
                        (1.0 - wt) * 0.9,
                    );
                    for &tgt in targets {
                        draw_3d_ring(
                            canvas,
                            &basis,
                            Vec3::new(tgt.x, 0.3, tgt.z),
                            0.35 + wt * 1.8,
                            [255, 224, 128],
                            (1.0 - wt) * 0.9,
                        );
                    }
                }
            }
            VfxKind::DrainBeam { from, to, color } => {
                if p < 0.60 {
                    // Forward drain lance
                    let t = (p / 0.56).clamp(0.0, 1.0);
                    let cur = from.lerp(*to, t);
                    if let (Some(a), Some(b)) = (
                        project_with_basis(&basis, *from),
                        project_with_basis(&basis, cur),
                    ) {
                        canvas.draw_line_glow(a.sx, a.sy, b.sx, b.sy, *color, 1.2, 3.6, 0.9);
                        canvas.draw_disc(b.sx, b.sy, 3.2, [196, 140, 230], 0.9);
                    }
                } else {
                    // Returning emerald-violet soul orb back to caster!
                    let t = ((p - 0.60) / 0.40).clamp(0.0, 1.0);
                    let orb = parabola(*to, *from, t, 2.0);
                    let tail = parabola(*to, *from, (t - 0.15).max(0.0), 2.0);
                    if let (Some(a), Some(b)) = (
                        project_with_basis(&basis, tail),
                        project_with_basis(&basis, orb),
                    ) {
                        canvas.draw_line_glow(
                            a.sx,
                            a.sy,
                            b.sx,
                            b.sy,
                            [112, 238, 152],
                            1.3,
                            3.8,
                            0.92,
                        );
                        canvas.draw_disc(b.sx, b.sy, 3.5, [140, 255, 178], 0.95);
                    }
                }
            }
            VfxKind::RuneRing { pos, color, rising } => {
                let y = if *rising {
                    0.2 + p * 2.2
                } else {
                    2.2 - p * 1.8
                };
                let alpha = (1.0 - (p - 0.5).abs() * 1.7).clamp(0.15, 0.95);
                draw_3d_ring(
                    canvas,
                    &basis,
                    Vec3::new(pos.x, y, pos.z),
                    1.15,
                    *color,
                    alpha,
                );
                draw_3d_ring(
                    canvas,
                    &basis,
                    Vec3::new(pos.x, (y * 0.55).max(0.15), pos.z),
                    0.85 + p * 0.4,
                    [250, 218, 118],
                    alpha * 0.75,
                );
            }
            VfxKind::HealPillar { pos, color } => {
                let alpha = (1.0 - (p - 0.55).abs() * 1.8).clamp(0.1, 0.95);
                if let (Some(bot), Some(top)) = (
                    project_with_basis(&basis, Vec3::new(pos.x, 0.1, pos.z)),
                    project_with_basis(&basis, Vec3::new(pos.x, 3.6, pos.z)),
                ) {
                    canvas.draw_line_glow(bot.sx, bot.sy, top.sx, top.sy, *color, 2.0, 5.5, alpha);
                }
                for ring_i in 0..3 {
                    let ry = ((p * 2.4 + ring_i as f32 * 0.8) % 2.6) + 0.2;
                    draw_3d_ring(
                        canvas,
                        &basis,
                        Vec3::new(pos.x, ry, pos.z),
                        0.95,
                        *color,
                        alpha * 0.85,
                    );
                }
            }
            VfxKind::GlobalWave { color } => {
                let r = 0.8 + p * 5.9;
                let alpha = (1.0 - p * 0.75).clamp(0.15, 0.95);
                draw_3d_ring(canvas, &basis, Vec3::new(0.0, 0.18, 0.0), r, *color, alpha);
                draw_3d_ring(
                    canvas,
                    &basis,
                    Vec3::new(0.0, 0.55, 0.0),
                    (r * 0.72).max(0.5),
                    [255, 232, 148],
                    alpha * 0.75,
                );
            }
            VfxKind::FizzlePuff { pos, dispelled } => {
                let puff_rgb = if *dispelled {
                    [220, 108, 240]
                } else {
                    [198, 116, 102]
                };
                let alpha = (1.0 - p).clamp(0.0, 0.9);
                for i in 0..8 {
                    let ang = i as f32 * (TAU / 8.0) + p * 2.0;
                    let spread = 0.25 + p * 1.15;
                    let pt = *pos
                        + Vec3::new(
                            ang.cos() * spread,
                            p * 0.85 + (ang * 2.0).sin() * 0.2,
                            ang.sin() * spread,
                        );
                    if let Some(proj) = project_with_basis(&basis, pt) {
                        canvas.draw_disc(proj.sx, proj.sy, 2.2 * (1.0 - p * 0.4), puff_rgb, alpha);
                    }
                }
            }
        }
    }

    /// Write floating 3D combat numbers directly onto `Buffer` (zero white-bar Paragraph!).
    pub fn render_floaters(
        &self,
        buffer: &mut Buffer,
        area: Rect,
        camera: &Camera3D,
        canvas_w: usize,
        canvas_h: usize,
        pixel_aspect: f32,
    ) {
        if self.floaters.is_empty() || area.is_empty() || canvas_w == 0 || canvas_h == 0 {
            return;
        }
        let basis = camera.basis(canvas_w, canvas_h, pixel_aspect);
        for fl in &self.floaters {
            let rise = fl.age * 1.55;
            let pos = fl.world_pos + Vec3::new(0.0, 2.3 + rise, 0.0);
            let Some(proj) = project_with_basis(&basis, pos) else {
                continue;
            };
            let cx = area.x as f32 + (proj.sx / canvas_w as f32) * f32::from(area.width);
            let cy = area.y as f32 + (proj.sy / canvas_h as f32) * f32::from(area.height);
            let label = format!(" {} ", fl.text);
            let w = u16::try_from(unicode_width::UnicodeWidthStr::width(label.as_str()))
                .unwrap_or(8)
                .min(area.width);
            let x = (cx.round() as i32 - i32::from(w) / 2).clamp(
                i32::from(area.left()),
                i32::from(area.right().saturating_sub(w)),
            ) as u16;
            let y = (cy.round() as i32).clamp(
                i32::from(area.top()),
                i32::from(area.bottom().saturating_sub(1)),
            ) as u16;
            let bg = Color::Rgb(16, 14, 24);
            let rect = Rect::new(x, y, w, 1);
            halfblock::fill(buffer, rect, bg);
            halfblock::centered(
                buffer,
                rect,
                &label,
                Style::new()
                    .fg(fl.color)
                    .bg(bg)
                    .add_modifier(Modifier::BOLD),
            );
        }
    }
}

#[inline]
fn parabola(from: Vec3, to: Vec3, t: f32, arc_height: f32) -> Vec3 {
    let mut pt = from.lerp(to, t);
    pt.y += 4.0 * arc_height * t * (1.0 - t);
    pt
}

fn draw_3d_ring(
    canvas: &mut SubpixelCanvas,
    basis: &super::camera3d::CameraBasis,
    center: Vec3,
    radius: f32,
    rgb: [u8; 3],
    alpha: f32,
) {
    const SEGMENTS: usize = 28;
    let mut prev: Option<ProjectedPoint> = None;
    for i in 0..=SEGMENTS {
        let ang = (i as f32 / SEGMENTS as f32) * TAU;
        let pt = Vec3::new(
            center.x + ang.cos() * radius,
            center.y,
            center.z + ang.sin() * radius,
        );
        let cur = project_with_basis(basis, pt);
        if let (Some(a), Some(b)) = (prev, cur) {
            canvas.draw_line_glow(a.sx, a.sy, b.sx, b.sy, rgb, 0.85, 2.3, alpha);
        }
        prev = cur;
    }
}
