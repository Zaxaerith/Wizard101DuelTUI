// SPDX-License-Identifier: GPL-3.0-only

use std::f32::consts::TAU;

use ratatui::{buffer::Buffer, layout::Rect};
use wdt_core::SeatId;
use wdt_model::School;

use super::{
    camera3d::{CIRCLE_RADIUS, Camera3D, ProjectedPoint, Vec3, project_with_basis, ray_with_basis},
    subpixel::{SpriteTint, SubpixelCanvas, blend_rgb, color_to_rgb},
    vfx3d::VfxSystem,
};
use crate::{
    sprites::Raster,
    theme::{ThemeId, school_color},
};

/// 5 Arc 1 panoramic 360-degree skyboxes that pan seamlessly with camera yaw.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WorldBackdrop {
    #[default]
    WizardCity,
    Krokotopia,
    Marleybone,
    MooShu,
    Dragonspyre,
}

impl WorldBackdrop {
    pub const ALL: [Self; 5] = [
        Self::WizardCity,
        Self::Krokotopia,
        Self::Marleybone,
        Self::MooShu,
        Self::Dragonspyre,
    ];

    pub fn from_world_id(world_id: &str) -> Self {
        match world_id {
            "krokotopia" => Self::Krokotopia,
            "marleybone" => Self::Marleybone,
            "mooshu" => Self::MooShu,
            "dragonspyre" => Self::Dragonspyre,
            _ => Self::WizardCity,
        }
    }

    pub fn from_theme(theme: ThemeId) -> Self {
        match theme {
            ThemeId::KrokotopiaGold => Self::Krokotopia,
            ThemeId::MarleyboneFog => Self::Marleybone,
            ThemeId::MooshuJade => Self::MooShu,
            ThemeId::DragonspyreEmber => Self::Dragonspyre,
            _ => Self::WizardCity,
        }
    }

    fn horizon_rgb(self) -> [u8; 3] {
        match self {
            Self::WizardCity => [32, 38, 76],
            Self::Krokotopia => [186, 102, 42],
            Self::Marleybone => [42, 60, 82],
            Self::MooShu => [146, 62, 82],
            Self::Dragonspyre => [118, 34, 26],
        }
    }

    fn floor_tint(self) -> [u8; 3] {
        match self {
            Self::WizardCity => [40, 38, 66],
            Self::Krokotopia => [88, 64, 34],
            Self::Marleybone => [38, 48, 62],
            Self::MooShu => [34, 60, 52],
            Self::Dragonspyre => [58, 28, 30],
        }
    }

    /// `(pillar_stone_rgb, lantern_flame_rgb)` for the 6 outer 3D Duel Circle landmark pillars.
    fn pillar_colors(self) -> ([u8; 3], [u8; 3]) {
        match self {
            Self::WizardCity => ([64, 62, 92], [118, 212, 255]),
            Self::Krokotopia => ([142, 108, 62], [255, 174, 58]),
            Self::Marleybone => ([54, 64, 78], [252, 222, 124]),
            Self::MooShu => ([122, 34, 38], [255, 134, 96]),
            Self::Dragonspyre => ([48, 34, 42], [255, 108, 44]),
        }
    }
}

/// Pulsing highlight style for legal spell target pads on the 3D Duel Circle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LegalPadHighlight {
    EnemyRedGold,
    AllyEmerald,
    AoeGold,
}

pub struct SceneCombatant<'a> {
    pub seat: SeatId,
    pub school: School,
    pub world_pos: Vec3,
    pub alive: bool,
    pub active: bool,
    pub aimed: bool,
    pub legal_highlight: Option<LegalPadHighlight>,
    pub hit_flash: f32,
    pub cast_glow: f32,
    pub orbit_colors: Vec<[u8; 3]>,
    pub raster: Option<&'a Raster>,
}

/// Screen-space projection output for each living combatant so hitboxes & floating nameplates
/// track the rotated 3D camera with 100% precision.
#[derive(Clone, Copy, Debug)]
pub struct ProjectedSeat {
    pub seat: SeatId,
    pub sprite_rect: Rect,
    pub nameplate_anchor: (u16, u16),
    pub depth_z: f32,
}

pub struct Circle3DScene<'a> {
    pub backdrop: WorldBackdrop,
    pub camera: &'a Camera3D,
    pub global_color: Option<[u8; 3]>,
    pub combatants: Vec<SceneCombatant<'a>>,
    pub aim_arc: Option<(Vec3, Vec3, [u8; 3])>,
    pub aoe_wave_color: Option<[u8; 3]>,
    pub vfx: Option<&'a VfxSystem>,
    pub time: f32,
}

#[derive(Clone, Copy)]
struct FloorPad {
    x: f32,
    z: f32,
    color: [u8; 3],
    active: bool,
    aimed: bool,
    legal: Option<LegalPadHighlight>,
}

/// Render all 3D software layers (360° world skybox with iconic landmarks, ray-plane carved stone
/// Duel Circle + Z-buffer, 6 depth-sorted outer 3D environment pillars/braziers, enlarged depth-sorted
/// combatant sprites with orbiting hanging-effect halos, and 3D spell VFX).
pub fn render_circle3d(
    canvas: &mut SubpixelCanvas,
    area: Rect,
    buffer: &mut Buffer,
    scene: &Circle3DScene<'_>,
) -> Vec<ProjectedSeat> {
    if area.is_empty() || canvas.width == 0 || canvas.height == 0 {
        return Vec::new();
    }
    let w = canvas.width;
    let h = canvas.height;
    let aspect = canvas.pixel_aspect();
    let basis = scene.camera.basis(w, h, aspect);
    let horizon_rgb = scene.backdrop.horizon_rgb();
    let floor_tint = scene.backdrop.floor_tint();
    let global_rgb = scene.global_color.unwrap_or([132, 102, 214]);
    let pulse = 0.5 + 0.5 * (scene.time * 4.4).sin();

    // Collect compact pad list for the ray-plane floor pass.
    let pads: Vec<FloorPad> = scene
        .combatants
        .iter()
        .map(|c| {
            let color = if c.alive {
                color_to_rgb(school_color(c.school))
            } else {
                [66, 62, 82]
            };
            FloorPad {
                x: c.world_pos.x,
                z: c.world_pos.z,
                color,
                active: c.active,
                aimed: c.aimed,
                legal: c.legal_highlight,
            }
        })
        .collect();

    // Layer 1 (360° World Skybox) + Layer 2 (Ray-Plane y=0 Carved Stone Duel Circle & Z-Buffer)
    for py in 0..h {
        let py_f = py as f32 + 0.5;
        for px in 0..w {
            let px_f = px as f32 + 0.5;
            let ray = ray_with_basis(&basis, px_f, py_f);

            if ray.dir.y >= -0.004 {
                let sky = sample_skybox(scene.backdrop, ray.dir, scene.time);
                canvas.set_px(px as i32, py as i32, sky);
                continue;
            }

            // Intersect ray with floor plane y = 0.0
            let t = -ray.origin.y / ray.dir.y;
            if t <= 0.1 || t > 160.0 {
                canvas.set_px(px as i32, py as i32, horizon_rgb);
                continue;
            }
            let wx = ray.origin.x + ray.dir.x * t;
            let wz = ray.origin.z + ray.dir.z * t;
            let rel = Vec3::new(wx - basis.pos.x, -basis.pos.y, wz - basis.pos.z);
            let depth_z = rel.dot(basis.forward);
            let r2 = wx * wx + wz * wz;
            let r = r2.sqrt();

            // Outer stone plaza ground fading smoothly into world horizon mist
            let fog = ((t - 18.0) / 42.0).clamp(0.0, 1.0);
            let mut col = if r > CIRCLE_RADIUS + 0.48 {
                let grid =
                    ((((wx * 0.42).floor() as i32 + (wz * 0.42).floor() as i32) & 1) as f32) * 0.10;
                let outer = [
                    (f32::from(floor_tint[0]) * (0.72 + grid)) as u8,
                    (f32::from(floor_tint[1]) * (0.72 + grid)) as u8,
                    (f32::from(floor_tint[2]) * (0.72 + grid)) as u8,
                ];
                // Soft luminous arcane floor aura extending past the stone ring
                let halo = if r < CIRCLE_RADIUS + 2.2 {
                    let k = 1.0 - (r - CIRCLE_RADIUS - 0.48) / 1.72;
                    blend_rgb(outer, global_rgb, k.clamp(0.0, 1.0).powi(2) * 0.34)
                } else {
                    outer
                };
                blend_rgb(halo, horizon_rgb, fog)
            } else {
                // Inside Wizard101 Ornate Carved Stone Duel Circle!
                let rn = r / CIRCLE_RADIUS;
                let angle = wz.atan2(wx);
                let stone_shade = (0.78 + (1.0 - rn) * 0.28).clamp(0.62, 1.08);
                // Double-tier radial & concentric stone slab carving
                let radial_seam = (angle * 14.0).sin().abs() > 0.982 && rn > 0.20 && rn < 0.88;
                let ring_seam = (rn * 7.0).fract() < 0.048 && rn > 0.16 && rn < 0.88;
                let tile_alt = ((((angle * 7.0 / TAU).floor() as i32 + (rn * 7.0).floor() as i32)
                    & 1) as f32)
                    * 0.07;
                let slab = if radial_seam || ring_seam {
                    0.76
                } else {
                    1.0 + tile_alt
                };
                let mut c = [
                    (f32::from(floor_tint[0]) * stone_shade * slab + 16.0).min(255.0) as u8,
                    (f32::from(floor_tint[1]) * stone_shade * slab + 14.0).min(255.0) as u8,
                    (f32::from(floor_tint[2]) * stone_shade * slab + 24.0).min(255.0) as u8,
                ];

                // Active Global Field energy wash
                let wash = if scene.global_color.is_some() {
                    0.28 + 0.08 * pulse
                } else {
                    0.12
                };
                c = blend_rgb(c, global_rgb, wash * (1.0 - rn * 0.32));

                // Inner 7-school geometric star + slowly rotating central Spiral medallion
                let rot_ang = angle + scene.time * 0.26;
                let spiral_arm = (rot_ang * 2.0 + rn * 9.0).sin().abs();
                let star_spokes = (angle * 3.5).cos().abs();
                let heptagram = ((angle * 7.0).cos() * 0.06 + 0.44 - rn).abs() < 0.016;
                if rn > 0.13
                    && rn < 0.86
                    && (star_spokes > 0.982 || heptagram || (rn < 0.50 && spiral_arm > 0.96))
                {
                    c = blend_rgb(c, [246, 210, 108], 0.44);
                }

                // Center medallion concentric golden rings
                if (rn - 0.18).abs() < 0.025 || (rn - 0.33).abs() < 0.018 {
                    c = blend_rgb(c, [252, 218, 102], 0.76);
                }

                // High-contrast ornate gold-violet double outer ring rim + school rune ticks
                if (rn - 0.96).abs() < 0.038 {
                    c = blend_rgb(c, [252, 212, 92], 0.96);
                } else if (rn - 0.875).abs() < 0.024 {
                    c = blend_rgb(c, global_rgb, 0.86);
                } else if rn > 0.89 && rn < 0.94 && (angle * 21.0).sin() > 0.50 {
                    c = blend_rgb(c, [255, 232, 132], 0.72);
                }

                // AOE / Global golden expanding floor wave when targeting an AOE spell
                if let Some(wave_rgb) = scene.aoe_wave_color {
                    let wave_r = (scene.time * 0.65).fract();
                    if (rn - wave_r).abs() < 0.08 {
                        let str = 1.0 - (rn - wave_r).abs() / 0.08;
                        c = blend_rgb(c, wave_rgb, str * 0.58);
                    }
                }

                // 8 glowing 3D standing pads (grand 1.45-unit pads with pulsing legal target rings!)
                for pad in &pads {
                    let dx = wx - pad.x;
                    let dz = wz - pad.z;
                    let pr = (dx * dx + dz * dz).sqrt();
                    if pr <= 1.62 {
                        let (ring_rgb, fill_a, rim_a) = match pad.legal {
                            Some(LegalPadHighlight::EnemyRedGold) => {
                                let hi = if pad.aimed {
                                    [255, 106, 78]
                                } else {
                                    blend_rgb([242, 76, 62], [255, 220, 92], pulse)
                                };
                                (hi, 0.36 + 0.16 * pulse, 0.98)
                            }
                            Some(LegalPadHighlight::AllyEmerald) => {
                                let hi = blend_rgb([74, 228, 132], [190, 255, 202], pulse);
                                (hi, 0.36 + 0.16 * pulse, 0.98)
                            }
                            Some(LegalPadHighlight::AoeGold) => {
                                let hi = blend_rgb([252, 202, 76], [255, 246, 174], pulse);
                                (hi, 0.34 + 0.18 * pulse, 0.96)
                            }
                            None if pad.aimed => ([255, 114, 90], 0.38, 0.95),
                            None if pad.active => ([252, 214, 96], 0.40, 0.96),
                            None => (pad.color, 0.26, 0.76),
                        };
                        if pr < 1.12 {
                            c = blend_rgb(c, ring_rgb, fill_a);
                        } else if pr < 1.45 {
                            c = blend_rgb(c, ring_rgb, rim_a);
                        } else {
                            let halo = 1.0 - (pr - 1.45) / 0.17;
                            c = blend_rgb(c, ring_rgb, halo * 0.48);
                        }
                    }
                }

                blend_rgb(c, horizon_rgb, fog * 0.38)
            };

            col = blend_rgb(col, [8, 8, 16], (fog * 0.14).clamp(0.0, 0.14));
            canvas.set_px_depth(px as i32, py as i32, col, depth_z);
        }
    }

    // Layer 2.5: 3D Parabolic Aiming Energy Arc (from caster to aimed target)
    if let Some((from, to, arc_rgb)) = scene.aim_arc {
        const STEPS: usize = 24;
        let start = from + Vec3::new(0.0, 1.55, 0.0);
        let end = to + Vec3::new(0.0, 1.45, 0.0);
        let mut prev: Option<ProjectedPoint> = None;
        for i in 0..=STEPS {
            let t = i as f32 / STEPS as f32;
            let mut pt = start.lerp(end, t);
            pt.y += 4.0 * 2.5 * t * (1.0 - t);
            let cur = project_with_basis(&basis, pt);
            if let (Some(a), Some(b)) = (prev, cur) {
                let flow = ((t * 6.0 - scene.time * 2.8).sin() * 0.5 + 0.5) * 0.55 + 0.35;
                canvas.draw_line_glow(a.sx, a.sy, b.sx, b.sy, arc_rgb, 0.75, 2.3, flow);
            }
            prev = cur;
        }
    }

    // Layer 2.8: 6 Depth-Sorted 3D Arcane Environment Pillars & World Lanterns around outer ring!
    draw_outer_pillars(canvas, &basis, scene.backdrop, scene.time);

    // Layer 3: Enlarged Depth-Sorted 3D Combatant Billboards + Shadows + Orbiting Hanging Effects!
    let mut order: Vec<(usize, f32)> = scene
        .combatants
        .iter()
        .enumerate()
        .filter(|(_, c)| c.alive)
        .filter_map(|(idx, c)| {
            let proj = project_with_basis(&basis, c.world_pos)?;
            Some((idx, proj.depth_z))
        })
        .collect();
    order.sort_by(|a, b| b.1.total_cmp(&a.1));

    let mut projected_seats = Vec::with_capacity(order.len());

    for (idx, _) in order {
        let c = &scene.combatants[idx];
        let recoil = if c.hit_flash > 0.05 {
            let dir_z = if c.world_pos.z < 0.0 { -1.0 } else { 1.0 };
            Vec3::new(0.0, 0.0, dir_z * c.hit_flash * 0.45)
        } else {
            Vec3::ZERO
        };
        let foot_world = c.world_pos + recoil;
        // Natural arena scale (2.85 world units -> Duel Circle diameter is ~7.4x wizard height!)
        let head_world = foot_world + Vec3::new(0.0, 2.85, 0.0);
        let (Some(foot), Some(head)) = (
            project_with_basis(&basis, foot_world),
            project_with_basis(&basis, head_world),
        ) else {
            continue;
        };

        let sprite_h_f = (foot.sy - head.sy).clamp(10.0, h as f32 * 0.60);
        let sprite_w_f = (sprite_h_f * (32.0 / 40.0) / aspect).clamp(8.0, w as f32 * 0.42);
        let draw_w = sprite_w_f.round() as i32;
        let draw_h = sprite_h_f.round() as i32;
        let x0 = (foot.sx - sprite_w_f * 0.5).round() as i32;
        let y0 = (foot.sy - sprite_h_f).round() as i32;

        // 3a. Soft dark ground shadow underneath the wizard
        canvas.draw_ellipse(
            foot.sx,
            foot.sy,
            sprite_w_f * 0.44,
            (sprite_h_f * 0.11).max(1.8),
            [8, 8, 16],
            0.54,
        );

        // 3b. Back-half of 3D orbiting hanging-effect dots (blades / shields / traps / prisms!)
        draw_orbit_dots(
            canvas,
            &basis,
            foot_world,
            &c.orbit_colors,
            scene.time,
            foot.depth_z,
            false,
        );

        // 3c. Scaled `.px v3` billboard sprite with Z-buffer & impact flash / cast outline glow
        let tint = if c.hit_flash > 0.05 {
            SpriteTint::FlashWhite(c.hit_flash)
        } else if c.cast_glow > 0.1 || c.aimed {
            let glow_rgb = if c.aimed {
                [255, 224, 108]
            } else {
                color_to_rgb(school_color(c.school))
            };
            SpriteTint::OutlineGlow(glow_rgb, c.cast_glow.max(0.75))
        } else if c.active {
            SpriteTint::OutlineGlow([250, 212, 92], 0.55)
        } else {
            SpriteTint::None
        };
        if let Some(raster) = c.raster {
            canvas.draw_sprite_scaled_zbuf(raster, x0, y0, draw_w, draw_h, foot.depth_z, tint);
        }

        // 3d. Front-half of 3D orbiting hanging-effect dots in front of sprite!
        draw_orbit_dots(
            canvas,
            &basis,
            foot_world,
            &c.orbit_colors,
            scene.time,
            foot.depth_z,
            true,
        );

        let cell_x0 =
            (area.x as f32 + (x0 as f32 / w as f32) * f32::from(area.width)).floor() as i32;
        let cell_x1 = (area.x as f32 + ((x0 + draw_w) as f32 / w as f32) * f32::from(area.width))
            .ceil() as i32;
        let cell_y0 =
            (area.y as f32 + (y0 as f32 / h as f32) * f32::from(area.height)).floor() as i32;
        let cell_y1 = (area.y as f32 + ((y0 + draw_h) as f32 / h as f32) * f32::from(area.height))
            .ceil() as i32;

        let rx0 = (cell_x0 - 1).clamp(
            i32::from(area.left()),
            i32::from(area.right().saturating_sub(1)),
        ) as u16;
        let rx1 = (cell_x1 + 1).clamp(i32::from(rx0) + 1, i32::from(area.right())) as u16;
        let ry0 = cell_y0.clamp(
            i32::from(area.top()),
            i32::from(area.bottom().saturating_sub(1)),
        ) as u16;
        let ry1 = cell_y1.clamp(i32::from(ry0) + 1, i32::from(area.bottom())) as u16;
        let sprite_rect = Rect::new(rx0, ry0, rx1.saturating_sub(rx0), ry1.saturating_sub(ry0));

        let anchor_x = (area.x as f32 + (foot.sx / w as f32) * f32::from(area.width))
            .round()
            .clamp(
                f32::from(area.left()),
                f32::from(area.right().saturating_sub(1)),
            ) as u16;
        // Place nameplate cleanly ABOVE the head so it never overlaps hats or faces!
        let anchor_y = ry0.saturating_sub(3).max(area.top());

        projected_seats.push(ProjectedSeat {
            seat: c.seat,
            sprite_rect,
            nameplate_anchor: (anchor_x, anchor_y),
            depth_z: foot.depth_z,
        });
    }

    // Layer 4: 3D Spell Trajectories, Bursts & Magic Particles
    if let Some(vfx) = scene.vfx {
        vfx.render_3d(canvas, scene.camera);
    }

    // Blit subpixel canvas to Ratatui Buffer
    canvas.blit(buffer, area);

    // Layer 4b: Floating 3D Damage / Heal / Fizzle text directly onto Buffer
    if let Some(vfx) = scene.vfx {
        vfx.render_floaters(buffer, area, scene.camera, w, h, aspect);
    }

    projected_seats
}

/// Draw 6 depth-sorted 3D outer arena stone pillars with flickering world-themed lanterns/braziers
/// at `r = CIRCLE_RADIUS + 1.55`, creating rich 3D parallax as the camera orbits!
fn draw_outer_pillars(
    canvas: &mut SubpixelCanvas,
    basis: &super::camera3d::CameraBasis,
    backdrop: WorldBackdrop,
    time: f32,
) {
    let pillar_r = CIRCLE_RADIUS + 1.55;
    let (stone_rgb, flame_rgb) = backdrop.pillar_colors();
    let stone_hi = [
        stone_rgb[0].saturating_add(32),
        stone_rgb[1].saturating_add(30),
        stone_rgb[2].saturating_add(34),
    ];
    let stone_dark = [
        stone_rgb[0].saturating_sub(20),
        stone_rgb[1].saturating_sub(20),
        stone_rgb[2].saturating_sub(20),
    ];
    let aspect = canvas.pixel_aspect();

    let mut pillars: Vec<(usize, Vec3, f32)> = (0..6)
        .filter_map(|i| {
            // 30°, 90°, 150°, 210°, 270°, 330° — frames the ring cleanly without blocking center view
            let deg = 30.0 + (i as f32) * 60.0;
            let rad = deg.to_radians();
            let pos = Vec3::new(pillar_r * rad.sin(), 0.0, pillar_r * rad.cos());
            let proj = project_with_basis(basis, pos)?;
            Some((i, pos, proj.depth_z))
        })
        .collect();
    pillars.sort_by(|a, b| b.2.total_cmp(&a.2));

    for (i, base_world, depth_z) in pillars {
        let top_world = base_world + Vec3::new(0.0, 2.85, 0.0);
        let flame_world = base_world + Vec3::new(0.0, 3.30, 0.0);
        let (Some(bot), Some(top), Some(flame)) = (
            project_with_basis(basis, base_world),
            project_with_basis(basis, top_world),
            project_with_basis(basis, flame_world),
        ) else {
            continue;
        };

        let shaft_h = (bot.sy - top.sy).clamp(4.0, canvas.height as f32 * 0.45);
        let half_w = (shaft_h * 0.15 / aspect).clamp(1.0, 7.0);
        let x0 = (bot.sx - half_w).round() as i32;
        let x1 = (bot.sx + half_w).round() as i32;
        let y_top = top.sy.round() as i32;
        let y_bot = bot.sy.round() as i32;

        // Ground shadow
        canvas.draw_ellipse(
            bot.sx,
            bot.sy,
            half_w * 1.5,
            (shaft_h * 0.10).max(1.2),
            [8, 8, 16],
            0.45,
        );

        // Carved stone pillar shaft with cylindrical left-to-right shading + Z-buffer
        let span_x = (x1 - x0).max(1) as f32;
        for y in y_top..=y_bot {
            let is_cap = y <= y_top + 2 || y >= y_bot - 1;
            for x in x0..=x1 {
                let u = (x - x0) as f32 / span_x;
                let col = if is_cap || u < 0.35 {
                    stone_hi
                } else if u > 0.72 {
                    stone_dark
                } else {
                    stone_rgb
                };
                canvas.set_px_depth(x, y, col, depth_z);
            }
        }

        // Animated flickering lantern / brazier flame at pillar summit
        let flicker = 0.78 + 0.22 * (time * 5.2 + i as f32 * 1.9).sin();
        let glow_r = (shaft_h * 0.16 * flicker).clamp(1.6, 5.2);
        canvas.draw_disc_depth(flame.sx, flame.sy, glow_r * 1.45, flame_rgb, 0.38, depth_z);
        canvas.draw_disc_depth(flame.sx, flame.sy, glow_r * 0.85, flame_rgb, 0.90, depth_z);
        canvas.draw_disc_depth(
            flame.sx,
            flame.sy - glow_r * 0.2,
            (glow_r * 0.42).max(0.8),
            [255, 248, 224],
            0.95,
            depth_z,
        );
    }
}

fn draw_orbit_dots(
    canvas: &mut SubpixelCanvas,
    basis: &super::camera3d::CameraBasis,
    foot_world: Vec3,
    colors: &[[u8; 3]],
    time: f32,
    center_depth: f32,
    front_pass: bool,
) {
    if colors.is_empty() {
        return;
    }
    let count = colors.len().min(8);
    for (i, &rgb) in colors.iter().take(count).enumerate() {
        let ang = time * 1.9 + (i as f32 / count as f32) * TAU;
        let pt = Vec3::new(
            foot_world.x + ang.cos() * 1.15,
            1.25 + (ang * 2.0).sin() * 0.16,
            foot_world.z + ang.sin() * 1.15,
        );
        let Some(proj) = project_with_basis(basis, pt) else {
            continue;
        };
        let is_front = proj.depth_z <= center_depth;
        if is_front != front_pass {
            continue;
        }
        let r = (proj.scale * 0.095).clamp(1.1, 2.8);
        canvas.draw_disc(proj.sx, proj.sy, r, rgb, 0.94);
    }
}

/// 360-degree procedural Arc 1 panoramic skybox sampled by `(azimuth, elevation)`.
/// Note: at `yaw = 0`, looking north (`-Z`) maps to `az = ±PI`, i.e., `u ≈ 0.50`!
fn sample_skybox(backdrop: WorldBackdrop, dir: Vec3, time: f32) -> [u8; 3] {
    let az = dir.x.atan2(dir.z); // -PI..=PI
    let el = dir.y.clamp(0.0, 1.0);
    let u = (az / TAU).rem_euclid(1.0); // 0.50 = dead north (-Z, directly behind enemy arc!)

    match backdrop {
        WorldBackdrop::WizardCity => {
            // Deep Ravenwood starry indigo night + moon + Bartleby Grandfather Tree + Wizard Towers!
            let mut col = blend_rgb([36, 44, 88], [10, 12, 32], el.powf(0.58));

            // Radiant moon in the north-west sky (`u = 0.40`)
            let m_dx = wrap_unit(u - 0.40) * 6.0;
            let m_dy = (el - 0.22) * 3.6;
            let md = (m_dx * m_dx + m_dy * m_dy).sqrt();
            if md < 0.14 {
                col = blend_rgb(col, [248, 242, 206], 0.96);
            } else if md < 0.44 {
                col = blend_rgb(col, [132, 158, 232], (1.0 - md / 0.44) * 0.40);
            }

            // Crisp twinkling stars
            let star_h = hash2((u * 96.0).floor() as i32, (el * 52.0).floor() as i32);
            if el > 0.10 && star_h > 0.984 {
                let tw = 0.55 + 0.45 * (time * 2.4 + star_h * 50.0).sin();
                col = blend_rgb(col, [240, 244, 255], tw * 0.90);
            }

            // Iconic Bartleby World Tree directly behind North arc (`u = 0.50`)!
            let b_dx = wrap_unit(u - 0.50);
            let canopy_dist = ((b_dx * 14.0).powi(2) + ((el - 0.14) * 9.0).powi(2)).sqrt();
            let trunk = b_dx.abs() < 0.016 && el < 0.11;
            if canopy_dist < 0.85 {
                // Luminous emerald-jade Bartleby foliage with subtle magical leaf shimmer
                let leaf = (1.0 - canopy_dist / 0.85).clamp(0.0, 1.0);
                let shimmer = 0.7 + 0.3 * (az * 40.0 + el * 30.0).sin();
                col = blend_rgb([24, 68, 56], [78, 208, 138], leaf * 0.65 * shimmer);
            } else if trunk {
                // Glowing mystical cyan-gold Bartleby eyes on trunk
                if (el - 0.065).abs() < 0.012 && (b_dx.abs() - 0.006).abs() < 0.004 {
                    col = [132, 242, 255];
                } else {
                    col = [42, 34, 38];
                }
            } else {
                // Ravenwood gothic spires & pine forest treeline around full 360°
                let spire = ((u * 6.0).fract() - 0.5).abs();
                let tower_h = if spire < 0.055 {
                    0.22 - spire * 2.2
                } else {
                    0.07 + ((az * 9.0).sin() * 0.025).abs() + ((az * 23.0).cos() * 0.014).abs()
                };
                if el < tower_h {
                    if spire < 0.022 && el > 0.06 && el < 0.14 && ((el * 48.0) as i32) % 2 == 0 {
                        col = [252, 208, 96];
                    } else {
                        col = [16, 18, 36];
                    }
                }
            }
            col
        }
        WorldBackdrop::Krokotopia => {
            // Blazing golden-orange desert sunset + Twin Great Pyramids & Glowing Obelisks!
            let mut col = blend_rgb([226, 122, 48], [56, 26, 52], el.powf(0.55));
            let s_dx = wrap_unit(u - 0.50) * 5.2;
            let s_dy = (el - 0.19) * 3.6;
            let sd = (s_dx * s_dx + s_dy * s_dy).sqrt();
            if sd < 0.18 {
                col = blend_rgb(col, [255, 240, 166], 0.98);
            } else if sd < 0.58 {
                col = blend_rgb(col, [252, 174, 76], (1.0 - sd / 0.58) * 0.48);
            }
            // Twin Great Pyramids framing north sky (`u = 0.42` & `u = 0.59`) + carved obelisks
            let p1 = (0.21 - (wrap_unit(u - 0.42) * 2.1).abs()).max(0.0);
            let p2 = (0.18 - (wrap_unit(u - 0.59) * 2.2).abs()).max(0.0);
            let p3 = (0.15 - (wrap_unit(u - 0.15) * 2.0).abs()).max(0.0);
            let ob1 = if wrap_unit(u - 0.31).abs() < 0.010 {
                0.22
            } else {
                0.0
            };
            let ob2 = if wrap_unit(u - 0.70).abs() < 0.010 {
                0.20
            } else {
                0.0
            };
            let dune = 0.045 + (az * 4.0).sin().abs() * 0.022;
            let sil = dune.max(p1).max(p2).max(p3).max(ob1).max(ob2);
            if el < sil {
                // Glowing turquoise hieroglyph accents on obelisks
                if (ob1 > 0.0 || ob2 > 0.0) && el > 0.10 && el < 0.17 {
                    col = [78, 214, 218];
                } else {
                    col = [52, 30, 18];
                }
            }
            col
        }
        WorldBackdrop::Marleybone => {
            // Moonlit London slate-blue mist + Victorian rooftops + Radiant Big Ben Clock Tower!
            let mut col = blend_rgb([64, 82, 110], [16, 22, 38], el.powf(0.58));
            let m_dx = wrap_unit(u - 0.38) * 5.2;
            let m_dy = (el - 0.24) * 3.5;
            let md = (m_dx * m_dx + m_dy * m_dy).sqrt();
            if md < 0.15 {
                col = blend_rgb(col, [238, 244, 252], 0.94);
            } else if md < 0.48 {
                col = blend_rgb(col, [120, 148, 182], (1.0 - md / 0.48) * 0.38);
            }
            // Towering Big Ben directly behind enemy arc (`u = 0.52`)
            let bigben = wrap_unit(u - 0.52).abs();
            let roof = 0.065 + (((u * 18.0).floor() * 1.7).sin().abs()) * 0.045;
            let sil = if bigben < 0.030 {
                0.26 - (bigben * 2.4).max(0.0)
            } else {
                roof
            };
            if el < sil {
                // Radiant golden Big Ben clockface + warm Victorian windows
                if bigben < 0.015 && (el - 0.175).abs() < 0.024 {
                    col = [255, 228, 128];
                } else if el > 0.02 && el < 0.055 && ((u * 80.0) as i32) % 5 == 0 {
                    col = [242, 196, 98];
                } else {
                    col = [20, 26, 40];
                }
            }
            col
        }
        WorldBackdrop::MooShu => {
            // Crimson-rose twilight clouds + Multi-Tiered Red-Eaved Pagoda + Drifting Sakura!
            let mut col = blend_rgb([192, 82, 102], [38, 26, 62], el.powf(0.60));
            let cloud = ((az * 5.0 + time * 0.08).sin() * (el * 14.0).cos()).abs();
            if el > 0.08 && el < 0.34 && cloud > 0.68 {
                col = blend_rgb(col, [244, 158, 166], 0.30);
            }
            // Misty mountains + multi-tiered crimson pagoda right at `u = 0.50`
            let mt = 0.065 + (az * 3.0).sin().abs() * 0.055;
            let pag_d = wrap_unit(u - 0.50).abs();
            let pag = if pag_d < 0.052 {
                let tier = ((el * 26.0).fract() < 0.38) as i32;
                if pag_d < 0.028 + tier as f32 * 0.022 {
                    0.24
                } else {
                    mt
                }
            } else {
                mt
            };
            if el < pag {
                col = if pag_d < 0.052 && el > mt {
                    if ((el * 26.0).fract()) < 0.25 {
                        [186, 44, 52]
                    } else {
                        [62, 20, 28]
                    }
                } else {
                    [24, 42, 40]
                };
            }
            // Drifting cherry blossom petals
            let petal_h = hash2(
                ((u * 52.0 + time * 0.35).floor()) as i32,
                ((el * 38.0 + time * 0.45).floor()) as i32,
            );
            if el > 0.04 && petal_h > 0.982 {
                col = blend_rgb(col, [255, 194, 218], 0.88);
            }
            col
        }
        WorldBackdrop::Dragonspyre => {
            // Volcanic ash crimson sky + Shattered Obsidian Spires + Molten Lava Horizon + Embers!
            let mut col = blend_rgb([174, 50, 28], [26, 12, 22], el.powf(0.52));
            // Glowing magma horizon river
            if el < 0.13 {
                let lava = (1.0 - el / 0.13) * (0.68 + 0.32 * (time * 1.8 + az * 3.0).sin());
                col = blend_rgb(col, [252, 124, 46], lava * 0.48);
            }
            // Rising golden volcanic embers
            let ember_h = hash2(
                ((u * 64.0 + time * 0.2).floor()) as i32,
                ((el * 44.0 - time * 0.75).floor()) as i32,
            );
            if el > 0.03 && ember_h > 0.980 {
                col = blend_rgb(col, [255, 204, 88], 0.92);
            }
            // Shattered obsidian citadel spires
            let crag = 0.075
                + ((az * 7.0).sin().abs().powf(1.4)) * 0.14
                + ((az * 19.0).cos().abs()) * 0.04;
            if el < crag {
                // Molten cracks inside volcanic cliffs
                if el < 0.045 && (az * 15.0).sin().abs() > 0.92 {
                    col = [245, 96, 36];
                } else {
                    col = [22, 10, 16];
                }
            }
            col
        }
    }
}

#[inline]
fn wrap_unit(mut d: f32) -> f32 {
    while d > 0.5 {
        d -= 1.0;
    }
    while d < -0.5 {
        d += 1.0;
    }
    d
}

#[inline]
fn hash2(x: i32, y: i32) -> f32 {
    let mut n = x
        .wrapping_mul(374_761_393)
        .wrapping_add(y.wrapping_mul(668_265_263));
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    ((n ^ (n >> 16)) as u32 & 0xFFFF) as f32 / 65535.0
}
