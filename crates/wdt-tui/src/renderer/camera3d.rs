// SPDX-License-Identifier: GPL-3.0-only

use std::f32::consts::{PI, TAU};
use std::ops::{Add, Sub};

use wdt_core::{SeatId, TeamSide};

/// Outer radius of the grand stone Duel Circle in 3D world units (Contract 11.2).
pub const CIRCLE_RADIUS: f32 = 10.6;
/// Ring radius where the 8 combatant pads sit (South arc = Player A0..A3, North arc = Enemy B0..B3).
pub const PAD_RING_RADIUS: f32 = 7.45;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    #[inline]
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    #[inline]
    pub fn scale(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }

    #[inline]
    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    #[inline]
    pub fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    #[inline]
    pub fn len(self) -> f32 {
        self.dot(self).sqrt()
    }

    #[inline]
    pub fn normalize(self) -> Self {
        let l = self.len();
        if l > 1e-6 {
            self.scale(1.0 / l)
        } else {
            Self::new(0.0, 0.0, -1.0)
        }
    }

    #[inline]
    pub fn lerp(self, o: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self::new(
            self.x + (o.x - self.x) * t,
            self.y + (o.y - self.y) * t,
            self.z + (o.z - self.z) * t,
        )
    }
}

impl Add for Vec3 {
    type Output = Self;

    #[inline]
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl Sub for Vec3 {
    type Output = Self;

    #[inline]
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ProjectedPoint {
    pub sx: f32,
    pub sy: f32,
    pub depth_z: f32,
    pub scale: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Ray3D {
    pub origin: Vec3,
    pub dir: Vec3,
}

#[derive(Clone, Copy, Debug)]
pub struct CameraBasis {
    pub pos: Vec3,
    pub forward: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub scale_x: f32,
    pub scale_y: f32,
    pub half_w: f32,
    pub half_h: f32,
}

/// Wizard101-style 3D Duel Circle camera choreography state machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraMode {
    PlanningIdle,
    AimingTarget(SeatId),
    ResolutionCaster(SeatId),
    ResolutionImpact(SeatId, Option<SeatId>),
    ManualOrbit,
    TitleShowcase,
}

/// Smoothly damped 3D perspective orbit camera with shortest-arc yaw interpolation.
#[derive(Clone, Debug)]
pub struct Camera3D {
    pub yaw: f32,
    pub pitch: f32,
    pub dist: f32,
    pub focus: Vec3,
    pub target_yaw: f32,
    pub target_pitch: f32,
    pub target_dist: f32,
    pub target_focus: Vec3,
    pub fov_y: f32,
    pub mode: CameraMode,
    pub manual_override: bool,
    pub time_acc: f32,
}

impl Default for Camera3D {
    fn default() -> Self {
        Self::planning_default()
    }
}

impl Camera3D {
    pub fn planning_default() -> Self {
        let focus = Vec3::new(0.0, 0.80, -0.55);
        Self {
            yaw: 0.0,
            pitch: 0.295,
            dist: 11.1,
            focus,
            target_yaw: 0.0,
            target_pitch: 0.295,
            target_dist: 11.1,
            target_focus: focus,
            fov_y: 0.94,
            mode: CameraMode::PlanningIdle,
            manual_override: false,
            time_acc: 0.0,
        }
    }

    pub fn title_showcase() -> Self {
        let focus = Vec3::new(0.0, 0.85, 0.0);
        Self {
            yaw: 0.42,
            pitch: 0.30,
            dist: 11.4,
            focus,
            target_yaw: 0.42,
            target_pitch: 0.30,
            target_dist: 11.4,
            target_focus: focus,
            fov_y: 0.94,
            mode: CameraMode::TitleShowcase,
            manual_override: false,
            time_acc: 0.0,
        }
    }

    /// Smoothly advance camera interpolation (`dt` clamped to `0.0..=0.1s`).
    pub fn step(&mut self, dt: f32) {
        let dt = dt.clamp(0.0, 0.1);
        self.time_acc += dt;
        if self.mode == CameraMode::TitleShowcase {
            self.target_yaw = wrap_pi(self.target_yaw + dt * 0.22);
            self.yaw = self.target_yaw;
            self.pitch = 0.30 + (self.time_acc * 0.35).sin() * 0.03;
            return;
        }
        let speed = match self.mode {
            CameraMode::ManualOrbit => 13.0,
            CameraMode::ResolutionCaster(_) | CameraMode::ResolutionImpact(_, _) => 8.5,
            _ => 6.8,
        };
        let alpha = 1.0 - (-speed * dt).exp();
        self.yaw = wrap_pi(self.yaw + wrap_pi(self.target_yaw - self.yaw) * alpha);
        self.pitch += (self.target_pitch - self.pitch) * alpha;
        self.dist += (self.target_dist - self.dist) * alpha;
        self.focus = self.focus.lerp(self.target_focus, alpha);
    }

    /// Grand Wizard101 planning arena view: 18–20% top 360° skybox + 95–100% wide stone ring!
    pub fn set_planning_idle(&mut self, caster_pos: Vec3) {
        if self.manual_override {
            return;
        }
        self.mode = CameraMode::PlanningIdle;
        let shoulder_yaw = (caster_pos.x * 0.04).clamp(-0.22, 0.22);
        self.target_yaw = shoulder_yaw;
        self.target_pitch = 0.295;
        self.target_dist = 11.1;
        self.target_focus = Vec3::new(caster_pos.x * 0.20, 0.80, -0.55);
    }

    /// Smoothly yaw ±0.38 rad to frame the caster → aimed target line while targeting.
    pub fn set_aiming_target(&mut self, caster_pos: Vec3, target_seat: SeatId, target_pos: Vec3) {
        if self.manual_override {
            return;
        }
        self.mode = CameraMode::AimingTarget(target_seat);
        let mid = caster_pos.lerp(target_pos, 0.55);
        let lateral = if target_seat.team == TeamSide::Player {
            if target_pos.x >= 0.0 { 0.38 } else { -0.38 }
        } else {
            ((target_pos.x - caster_pos.x) * 0.08 + 0.15).clamp(-0.38, 0.38)
        };
        self.target_yaw = lateral;
        self.target_pitch = 0.27;
        self.target_dist = 10.2;
        self.target_focus = Vec3::new(mid.x * 0.48, 0.90, mid.z * 0.48);
    }

    /// Beat 1 (0%–32%): Dramatic low-angle 3/4 hero close-up on the casting combatant.
    pub fn set_resolution_caster(&mut self, actor: SeatId, actor_pos: Vec3) {
        if self.manual_override {
            return;
        }
        self.mode = CameraMode::ResolutionCaster(actor);
        let hero_yaw = match actor.team {
            TeamSide::Player => {
                let sign = if actor_pos.x <= 0.0 { 1.0 } else { -1.0 };
                wrap_pi(sign * 0.58 + actor_pos.x * 0.04)
            }
            TeamSide::Enemy => {
                let sign = if actor_pos.x <= 0.0 { -1.0 } else { 1.0 };
                wrap_pi(sign * 0.44 + actor_pos.x * 0.04)
            }
        };
        self.target_yaw = hero_yaw;
        self.target_pitch = 0.23;
        self.target_dist = 8.4;
        self.target_focus = Vec3::new(actor_pos.x * 0.85, 1.35, actor_pos.z * 0.85);
    }

    /// Beat 2–3 (32%–100%): Sweep across the duel line to showcase 3D projectile & impact!
    pub fn set_resolution_impact(
        &mut self,
        actor: SeatId,
        actor_pos: Vec3,
        primary_target: Option<(SeatId, Vec3)>,
    ) {
        if self.manual_override {
            return;
        }
        self.mode = CameraMode::ResolutionImpact(actor, primary_target.map(|(s, _)| s));
        let (mid, yaw) = if let Some((_, tgt_pos)) = primary_target {
            let line = tgt_pos - actor_pos;
            let perp_yaw = if line.x.abs() + line.z.abs() > 0.2 {
                let base = if actor.team == TeamSide::Player {
                    0.32
                } else {
                    -0.32
                };
                wrap_pi(base + (tgt_pos.x - actor_pos.x) * 0.04)
            } else {
                0.26
            };
            (actor_pos.lerp(tgt_pos, 0.52), perp_yaw)
        } else {
            (Vec3::new(0.0, 0.0, 0.0), 0.24)
        };
        self.target_yaw = yaw;
        self.target_pitch = 0.28;
        self.target_dist = 10.4;
        self.target_focus = Vec3::new(mid.x * 0.70, 1.10, mid.z * 0.70);
    }

    /// Free 360° orbit via keyboard `[Q]`/`[E]` or mouse drag.
    pub fn orbit_manual(&mut self, delta_yaw: f32, delta_pitch: f32) {
        self.manual_override = true;
        self.mode = CameraMode::ManualOrbit;
        self.target_yaw = wrap_pi(self.target_yaw + delta_yaw);
        self.target_pitch = (self.target_pitch + delta_pitch).clamp(0.14, 0.76);
    }

    /// Zoom camera distance via mouse scroll wheel.
    pub fn zoom_manual(&mut self, delta_dist: f32) {
        self.target_dist = (self.target_dist + delta_dist).clamp(7.2, 17.5);
    }

    /// Snap back to automatic Wizard101 camera choreography (`[0]` or `[R]`).
    pub fn reset_auto(&mut self) {
        self.manual_override = false;
        self.mode = CameraMode::PlanningIdle;
        self.target_yaw = 0.0;
        self.target_pitch = 0.295;
        self.target_dist = 11.1;
        self.target_focus = Vec3::new(0.0, 0.80, -0.55);
    }

    /// Effective yaw including gentle living idle breath sway during planning.
    #[inline]
    pub fn effective_yaw(&self) -> f32 {
        if matches!(self.mode, CameraMode::PlanningIdle) && !self.manual_override {
            wrap_pi(self.yaw + (self.time_acc * 0.55).sin() * 0.015)
        } else {
            self.yaw
        }
    }

    pub fn basis(&self, canvas_w: usize, canvas_h: usize, pixel_aspect: f32) -> CameraBasis {
        let yaw = self.effective_yaw();
        let pitch = self.pitch.clamp(0.10, 0.95);
        let cp = pitch.cos();
        let sp = pitch.sin();
        let offset = Vec3::new(
            self.dist * cp * yaw.sin(),
            self.dist * sp,
            self.dist * cp * yaw.cos(),
        );
        let pos = self.focus + offset;
        let forward = (self.focus - pos).normalize();
        let right = forward.cross(Vec3::new(0.0, 1.0, 0.0)).normalize();
        let up = right.cross(forward).normalize();
        let half_w = canvas_w as f32 * 0.5;
        let half_h = canvas_h as f32 * 0.5;
        let scale_y = half_h / (self.fov_y * 0.5).tan().max(0.1);
        let scale_x = scale_y / pixel_aspect.max(0.25);
        CameraBasis {
            pos,
            forward,
            right,
            up,
            scale_x,
            scale_y,
            half_w,
            half_h,
        }
    }

    pub fn project(
        &self,
        world: Vec3,
        canvas_w: usize,
        canvas_h: usize,
        pixel_aspect: f32,
    ) -> Option<ProjectedPoint> {
        let b = self.basis(canvas_w, canvas_h, pixel_aspect);
        project_with_basis(&b, world)
    }

    pub fn screen_ray(
        &self,
        px: f32,
        py: f32,
        canvas_w: usize,
        canvas_h: usize,
        pixel_aspect: f32,
    ) -> Ray3D {
        let b = self.basis(canvas_w, canvas_h, pixel_aspect);
        ray_with_basis(&b, px, py)
    }
}

#[inline]
pub fn project_with_basis(b: &CameraBasis, world: Vec3) -> Option<ProjectedPoint> {
    let rel = world - b.pos;
    let depth_z = rel.dot(b.forward);
    if depth_z <= 0.25 {
        return None;
    }
    let cx = rel.dot(b.right);
    let cy = rel.dot(b.up);
    let sx = b.half_w + (cx / depth_z) * b.scale_x;
    let sy = b.half_h - (cy / depth_z) * b.scale_y;
    Some(ProjectedPoint {
        sx,
        sy,
        depth_z,
        scale: b.scale_y / depth_z,
    })
}

#[inline]
pub fn ray_with_basis(b: &CameraBasis, px: f32, py: f32) -> Ray3D {
    let ndc_x = (px - b.half_w) / b.scale_x;
    let ndc_y = (b.half_h - py) / b.scale_y;
    let dir = (b.forward + b.right.scale(ndc_x) + b.up.scale(ndc_y)).normalize();
    Ray3D { origin: b.pos, dir }
}

#[inline]
pub fn wrap_pi(mut angle: f32) -> f32 {
    while angle > PI {
        angle -= TAU;
    }
    while angle < -PI {
        angle += TAU;
    }
    angle
}

/// Canonical 3D world position for each seat along the South (Player) and North (Enemy) arcs.
pub fn seat_world_pos(seat: SeatId, team_slots: usize) -> Vec3 {
    let n = team_slots.clamp(1, 4);
    let slot = usize::from(seat.slot).min(n - 1);
    let angles_deg: &[f32] = match n {
        1 => &[0.0],
        2 => &[-25.0, 25.0],
        3 => &[-38.0, 0.0, 38.0],
        _ => &[-48.0, -16.0, 16.0, 48.0],
    };
    let rad = angles_deg[slot].to_radians();
    let x = PAD_RING_RADIUS * rad.sin();
    let z = match seat.team {
        TeamSide::Player => PAD_RING_RADIUS * rad.cos(),
        TeamSide::Enemy => -PAD_RING_RADIUS * rad.cos(),
    };
    Vec3::new(x, 0.0, z)
}
