// SPDX-License-Identifier: GPL-3.0-only

use std::sync::OnceLock;

use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use serde::{Deserialize, Serialize};

use crate::sprites::Raster;

/// Calibrated default physical character aspect ratio (`cell_height_px / cell_width_px`)
/// for Windows Terminal Cascadia Mono when ConPTY reports zero pixel dimensions.
pub const DEFAULT_CELL_ASPECT: f32 = 2.32;
pub const MIN_CELL_ASPECT: f32 = 1.80;
pub const MAX_CELL_ASPECT: f32 = 2.70;

/// Probe live terminal pixel dimensions to compute exact `cell_height_px / cell_width_px`,
/// falling back gracefully to [`DEFAULT_CELL_ASPECT`] (`2.32`) when ConPTY reports zeros.
pub fn detect_terminal_cell_aspect() -> f32 {
    if let Ok(ws) = crossterm::terminal::window_size()
        && ws.width > 0
        && ws.height > 0
        && ws.columns > 0
        && ws.rows > 0
    {
        let cw = f32::from(ws.width) / f32::from(ws.columns);
        let ch = f32::from(ws.height) / f32::from(ws.rows);
        if cw > 0.0 && ch > 0.0 {
            return (ch / cw).clamp(MIN_CELL_ASPECT, MAX_CELL_ASPECT);
        }
    }
    DEFAULT_CELL_ASPECT
}

fn cached_terminal_cell_aspect() -> f32 {
    static CELL_ASPECT: OnceLock<f32> = OnceLock::new();
    *CELL_ASPECT.get_or_init(detect_terminal_cell_aspect)
}

/// Dual-resolution terminal pixel rendering mode (ADR-015 / ADR-016 / Contract 10.1).
/// All characters emitted belong strictly to ASCII or `U+2580..=U+259F` (safe block elements).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenderQuality {
    /// 1x2 subpixels per cell via `'▀'` (zero color quantization loss).
    Halfblock,
    /// 2x2 subpixels per cell via safe Unicode quadrant blocks (`U+2580..=U+259F`) with
    /// optimal 7-partition 2-color quantization, doubling horizontal resolution to ~300x84!
    #[default]
    Quadrant2x2,
}

impl RenderQuality {
    pub const fn toggle(self) -> Self {
        match self {
            Self::Halfblock => Self::Quadrant2x2,
            Self::Quadrant2x2 => Self::Halfblock,
        }
    }

    /// Physical width-to-height ratio (`subpixel_w / subpixel_h`) given terminal `cell_aspect`.
    /// - `Halfblock`: 1 col × 2 px -> `W / (H/2) = 2.0 / cell_aspect` (~0.862 at 2.32)
    /// - `Quadrant2x2`: 2 px × 2 px -> `(W/2) / (H/2) = 1.0 / cell_aspect` (~0.431 at 2.32)
    #[inline]
    pub fn pixel_aspect_for(self, cell_aspect: f32) -> f32 {
        let ca = cell_aspect.clamp(MIN_CELL_ASPECT, MAX_CELL_ASPECT);
        match self {
            Self::Halfblock => 2.0 / ca,
            Self::Quadrant2x2 => 1.0 / ca,
        }
    }

    /// Physical width-to-height ratio using the calibrated default terminal aspect (`2.32`).
    #[inline]
    pub fn pixel_aspect(self) -> f32 {
        self.pixel_aspect_for(DEFAULT_CELL_ASPECT)
    }
}

/// Optional per-sprite shading effect when blitting `.px v3` sprites into 3D scenes.
#[derive(Clone, Copy, Debug, Default)]
pub enum SpriteTint {
    #[default]
    None,
    /// Flash toward bright white on damage impact (`0.0..=1.0`).
    FlashWhite(f32),
    /// Colored outer aura / highlight glow around opaque pixels.
    OutlineGlow([u8; 3], f32),
    /// Dimmed silhouette for stunned or faded units (`0.0..=1.0` brightness).
    Dimmed(f32),
}

/// Safe 4-bit quadrant glyph LUT (`bit0=TL, bit1=TR, bit2=BL, bit3=BR`), strictly in `U+2580..=U+259F`.
const QUAD_CHARS: [char; 16] = [
    ' ', '▘', '▝', '▀', '▖', '▌', '▞', '▛', '▗', '▚', '▐', '▜', '▄', '▙', '▟', '█',
];

/// Seven non-redundant 2-cluster partitions of a `2x2` subpixel cell (bit 0 always in `fg`).
/// Every partition guarantees non-empty `fg` (`1..=3` px) and non-empty `bg` (`1..=3` px).
const QUAD_PARTITIONS: [u8; 7] = [
    0b0001, // {TL} vs {TR,BL,BR}
    0b0011, // {TL,TR} vs {BL,BR}
    0b0101, // {TL,BL} vs {TR,BR}
    0b0111, // {TL,TR,BL} vs {BR}
    0b1001, // {TL,BR} vs {TR,BL}
    0b1011, // {TL,TR,BR} vs {BL}
    0b1101, // {TL,BL,BR} vs {TR}
];

/// High-performance pure-CPU 24-bit TrueColor subpixel framebuffer with Z-buffer.
pub struct SubpixelCanvas {
    pub width: usize,
    pub height: usize,
    pub quality: RenderQuality,
    pub cell_aspect: f32,
    pixels: Vec<[u8; 3]>,
    depth: Vec<f32>,
}

impl SubpixelCanvas {
    pub fn new(area: Rect, quality: RenderQuality) -> Self {
        Self::with_cell_aspect(area, quality, cached_terminal_cell_aspect())
    }

    pub fn with_cell_aspect(area: Rect, quality: RenderQuality, cell_aspect: f32) -> Self {
        let width = match quality {
            RenderQuality::Halfblock => usize::from(area.width),
            RenderQuality::Quadrant2x2 => usize::from(area.width) * 2,
        };
        let height = usize::from(area.height) * 2;
        let len = width.saturating_mul(height);
        Self {
            width,
            height,
            quality,
            cell_aspect: cell_aspect.clamp(MIN_CELL_ASPECT, MAX_CELL_ASPECT),
            pixels: vec![[12, 14, 26]; len],
            depth: vec![f32::INFINITY; len],
        }
    }

    #[inline]
    pub fn pixel_aspect(&self) -> f32 {
        self.quality.pixel_aspect_for(self.cell_aspect)
    }

    pub fn clear(&mut self, rgb: [u8; 3]) {
        self.pixels.fill(rgb);
        self.depth.fill(f32::INFINITY);
    }

    #[inline]
    pub fn set_px(&mut self, x: i32, y: i32, rgb: [u8; 3]) {
        if x >= 0 && y >= 0 {
            let (ux, uy) = (x as usize, y as usize);
            if ux < self.width && uy < self.height {
                self.pixels[uy * self.width + ux] = rgb;
            }
        }
    }

    #[inline]
    pub fn set_px_depth(&mut self, x: i32, y: i32, rgb: [u8; 3], z: f32) {
        if x >= 0 && y >= 0 {
            let (ux, uy) = (x as usize, y as usize);
            if ux < self.width && uy < self.height {
                let idx = uy * self.width + ux;
                if z <= self.depth[idx] {
                    self.depth[idx] = z;
                    self.pixels[idx] = rgb;
                }
            }
        }
    }

    #[inline]
    pub fn depth_at(&self, x: i32, y: i32) -> f32 {
        if x >= 0 && y >= 0 {
            let (ux, uy) = (x as usize, y as usize);
            if ux < self.width && uy < self.height {
                return self.depth[uy * self.width + ux];
            }
        }
        f32::INFINITY
    }

    #[inline]
    pub fn blend_px(&mut self, x: i32, y: i32, rgb: [u8; 3], alpha: f32) {
        if x < 0 || y < 0 || alpha <= 0.001 {
            return;
        }
        let (ux, uy) = (x as usize, y as usize);
        if ux < self.width && uy < self.height {
            let idx = uy * self.width + ux;
            self.pixels[idx] = blend_rgb(self.pixels[idx], rgb, alpha);
        }
    }

    #[inline]
    pub fn blend_px_depth(&mut self, x: i32, y: i32, rgb: [u8; 3], alpha: f32, z: f32) {
        if x < 0 || y < 0 || alpha <= 0.001 {
            return;
        }
        let (ux, uy) = (x as usize, y as usize);
        if ux < self.width && uy < self.height {
            let idx = uy * self.width + ux;
            if z <= self.depth[idx] + 0.15 {
                self.pixels[idx] = blend_rgb(self.pixels[idx], rgb, alpha);
            }
        }
    }

    /// Additive glow pixel for spells, beams, and magic particles.
    #[inline]
    pub fn add_px(&mut self, x: i32, y: i32, rgb: [u8; 3], intensity: f32) {
        if x < 0 || y < 0 || intensity <= 0.001 {
            return;
        }
        let (ux, uy) = (x as usize, y as usize);
        if ux < self.width && uy < self.height {
            let idx = uy * self.width + ux;
            let base = self.pixels[idx];
            self.pixels[idx] = [
                (f32::from(base[0]) + f32::from(rgb[0]) * intensity).min(255.0) as u8,
                (f32::from(base[1]) + f32::from(rgb[1]) * intensity).min(255.0) as u8,
                (f32::from(base[2]) + f32::from(rgb[2]) * intensity).min(255.0) as u8,
            ];
        }
    }

    pub fn draw_disc(&mut self, cx: f32, cy: f32, radius: f32, rgb: [u8; 3], alpha: f32) {
        let aspect = self.pixel_aspect();
        let rx = (radius / aspect).max(0.5);
        let ry = radius.max(0.5);
        let x0 = (cx - rx).floor() as i32;
        let x1 = (cx + rx).ceil() as i32;
        let y0 = (cy - ry).floor() as i32;
        let y1 = (cy + ry).ceil() as i32;
        for y in y0..=y1 {
            let dy = (y as f32 - cy) / ry;
            for x in x0..=x1 {
                let dx = (x as f32 - cx) / rx;
                let d2 = dx * dx + dy * dy;
                if d2 <= 1.0 {
                    let edge = (1.0 - d2.sqrt()).clamp(0.0, 1.0);
                    let falloff = (edge * 2.2).min(1.0);
                    self.blend_px(x, y, rgb, alpha * falloff);
                }
            }
        }
    }

    pub fn draw_disc_depth(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        rgb: [u8; 3],
        alpha: f32,
        z: f32,
    ) {
        let aspect = self.pixel_aspect();
        let rx = (radius / aspect).max(0.5);
        let ry = radius.max(0.5);
        let x0 = (cx - rx).floor() as i32;
        let x1 = (cx + rx).ceil() as i32;
        let y0 = (cy - ry).floor() as i32;
        let y1 = (cy + ry).ceil() as i32;
        for y in y0..=y1 {
            let dy = (y as f32 - cy) / ry;
            for x in x0..=x1 {
                let dx = (x as f32 - cx) / rx;
                let d2 = dx * dx + dy * dy;
                if d2 <= 1.0 {
                    let edge = (1.0 - d2.sqrt()).clamp(0.0, 1.0);
                    let falloff = (edge * 2.0).min(1.0);
                    self.blend_px_depth(x, y, rgb, alpha * falloff, z);
                }
            }
        }
    }

    pub fn draw_ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, rgb: [u8; 3], alpha: f32) {
        if rx < 0.5 || ry < 0.5 {
            return;
        }
        let x0 = (cx - rx).floor() as i32;
        let x1 = (cx + rx).ceil() as i32;
        let y0 = (cy - ry).floor() as i32;
        let y1 = (cy + ry).ceil() as i32;
        for y in y0..=y1 {
            let dy = (y as f32 - cy) / ry;
            for x in x0..=x1 {
                let dx = (x as f32 - cx) / rx;
                let d2 = dx * dx + dy * dy;
                if d2 <= 1.0 {
                    let soft = (1.0 - d2).clamp(0.0, 1.0);
                    self.blend_px(x, y, rgb, alpha * soft);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_line_glow(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        rgb: [u8; 3],
        core_r: f32,
        glow_r: f32,
        alpha: f32,
    ) {
        let aspect = self.pixel_aspect();
        let pad_x = (glow_r / aspect).ceil() as i32 + 1;
        let pad_y = glow_r.ceil() as i32 + 1;
        let min_x = (x0.min(x1).floor() as i32 - pad_x).max(0);
        let max_x = (x0.max(x1).ceil() as i32 + pad_x).min(self.width as i32 - 1);
        let min_y = (y0.min(y1).floor() as i32 - pad_y).max(0);
        let max_y = (y0.max(y1).ceil() as i32 + pad_y).min(self.height as i32 - 1);
        let vx = (x1 - x0) * aspect;
        let vy = y1 - y0;
        let len2 = (vx * vx + vy * vy).max(0.0001);
        for y in min_y..=max_y {
            let py = y as f32;
            for x in min_x..=max_x {
                let px = x as f32;
                let dx0 = (px - x0) * aspect;
                let dy0 = py - y0;
                let t = ((dx0 * vx + dy0 * vy) / len2).clamp(0.0, 1.0);
                let cx = dx0 - vx * t;
                let cy = dy0 - vy * t;
                let dist = (cx * cx + cy * cy).sqrt();
                if dist <= core_r {
                    let bright = [
                        rgb[0].saturating_add(45),
                        rgb[1].saturating_add(45),
                        rgb[2].saturating_add(45),
                    ];
                    self.blend_px(x, y, bright, alpha);
                } else if dist <= glow_r {
                    let fall = (1.0 - (dist - core_r) / (glow_r - core_r).max(0.1)).powi(2);
                    self.add_px(x, y, rgb, alpha * fall * 0.72);
                }
            }
        }
    }

    /// Nearest-neighbor scaled sprite draw with Z-buffer depth testing and optional flash/outline glow.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_sprite_scaled_zbuf(
        &mut self,
        raster: &Raster,
        x0: i32,
        y0: i32,
        draw_w: i32,
        draw_h: i32,
        depth_z: f32,
        tint: SpriteTint,
    ) {
        if draw_w <= 0 || draw_h <= 0 || raster.width == 0 || raster.height == 0 {
            return;
        }
        let rw = i32::from(raster.width);
        let rh = i32::from(raster.height);
        let start_x = x0.max(0);
        let end_x = (x0 + draw_w).min(self.width as i32);
        let start_y = y0.max(0);
        let end_y = (y0 + draw_h).min(self.height as i32);

        for sy in start_y..end_y {
            let ry = (((sy - y0) * rh) / draw_h).clamp(0, rh - 1) as u16;
            for sx in start_x..end_x {
                let rx = (((sx - x0) * rw) / draw_w).clamp(0, rw - 1) as u16;
                let idx = sy as usize * self.width + sx as usize;
                // Small bias prevents billboard feet from z-fighting with the stone floor
                if depth_z > self.depth[idx] + 0.35 {
                    continue;
                }
                if let Some(col) = raster.pixel(rx, ry) {
                    let mut rgb = color_to_rgb(col);
                    match tint {
                        SpriteTint::None => {}
                        SpriteTint::FlashWhite(amount) => {
                            rgb = blend_rgb(rgb, [255, 252, 244], amount.clamp(0.0, 1.0));
                        }
                        SpriteTint::OutlineGlow(glow_rgb, amount) => {
                            let is_edge = rx == 0
                                || ry == 0
                                || rx + 1 == raster.width
                                || ry + 1 == raster.height
                                || raster.pixel(rx - 1, ry).is_none()
                                || raster.pixel(rx + 1, ry).is_none()
                                || raster.pixel(rx, ry - 1).is_none()
                                || raster.pixel(rx, ry + 1).is_none();
                            if is_edge {
                                rgb = blend_rgb(rgb, glow_rgb, amount.clamp(0.0, 1.0));
                            }
                        }
                        SpriteTint::Dimmed(factor) => {
                            let f = factor.clamp(0.1, 1.0);
                            rgb = [
                                (f32::from(rgb[0]) * f) as u8,
                                (f32::from(rgb[1]) * f) as u8,
                                (f32::from(rgb[2]) * f) as u8,
                            ];
                        }
                    }
                    self.depth[idx] = depth_z;
                    self.pixels[idx] = rgb;
                } else if let SpriteTint::OutlineGlow(glow_rgb, amount) = tint {
                    let neighbor_opaque = (rx > 0 && raster.pixel(rx - 1, ry).is_some())
                        || (rx + 1 < raster.width && raster.pixel(rx + 1, ry).is_some())
                        || (ry > 0 && raster.pixel(rx, ry - 1).is_some())
                        || (ry + 1 < raster.height && raster.pixel(rx, ry + 1).is_some());
                    if neighbor_opaque {
                        self.pixels[idx] =
                            blend_rgb(self.pixels[idx], glow_rgb, (amount * 0.65).clamp(0.0, 0.85));
                    }
                }
            }
        }
    }

    /// Blit the full subpixel framebuffer into the Ratatui `Buffer` inside `area`.
    pub fn blit(&self, buffer: &mut Buffer, area: Rect) {
        let target = area.intersection(*buffer.area());
        if target.is_empty() || self.width == 0 || self.height == 0 {
            return;
        }
        match self.quality {
            RenderQuality::Halfblock => self.blit_halfblock(buffer, area, target),
            RenderQuality::Quadrant2x2 => self.blit_quadrant(buffer, area, target),
        }
    }

    fn blit_halfblock(&self, buffer: &mut Buffer, origin: Rect, target: Rect) {
        for cell_y in target.top()..target.bottom() {
            let local_y = usize::from(cell_y - origin.y);
            let top_row = local_y * 2;
            let bot_row = (top_row + 1).min(self.height - 1);
            let top_off = top_row * self.width;
            let bot_off = bot_row * self.width;
            for cell_x in target.left()..target.right() {
                let local_x = usize::from(cell_x - origin.x);
                if local_x >= self.width {
                    continue;
                }
                let t = self.pixels[top_off + local_x];
                let b = self.pixels[bot_off + local_x];
                let cell = &mut buffer[(cell_x, cell_y)];
                if t == b {
                    cell.set_char(' ')
                        .set_fg(Color::Rgb(t[0], t[1], t[2]))
                        .set_bg(Color::Rgb(b[0], b[1], b[2]));
                } else {
                    cell.set_char('▀')
                        .set_fg(Color::Rgb(t[0], t[1], t[2]))
                        .set_bg(Color::Rgb(b[0], b[1], b[2]));
                }
            }
        }
    }

    fn blit_quadrant(&self, buffer: &mut Buffer, origin: Rect, target: Rect) {
        for cell_y in target.top()..target.bottom() {
            let local_y = usize::from(cell_y - origin.y);
            let py0 = local_y * 2;
            let py1 = (py0 + 1).min(self.height - 1);
            let row0 = py0 * self.width;
            let row1 = py1 * self.width;
            for cell_x in target.left()..target.right() {
                let local_x = usize::from(cell_x - origin.x);
                let px0 = local_x * 2;
                let px1 = (px0 + 1).min(self.width - 1);
                if px0 >= self.width {
                    continue;
                }
                let block = [
                    self.pixels[row0 + px0],
                    self.pixels[row0 + px1],
                    self.pixels[row1 + px0],
                    self.pixels[row1 + px1],
                ];
                let (ch, fg, bg) = quantize_2x2_optimal(block);
                buffer[(cell_x, cell_y)]
                    .set_char(ch)
                    .set_fg(Color::Rgb(fg[0], fg[1], fg[2]))
                    .set_bg(Color::Rgb(bg[0], bg[1], bg[2]));
            }
        }
    }
}

/// Optimal 7-partition minimum-SSE 2-color quantizer for a `2x2` RGB subpixel block.
/// Evaluates all 7 non-redundant 2-cluster partitions to maximize edge sharpness on curves & sprites.
#[inline]
fn quantize_2x2_optimal(c: [[u8; 3]; 4]) -> (char, [u8; 3], [u8; 3]) {
    if c[0] == c[1] && c[0] == c[2] && c[0] == c[3] {
        return (' ', c[0], c[0]);
    }
    let mut best_err = u32::MAX;
    let mut best_mask = 0u8;
    let mut best_fg = c[0];
    let mut best_bg = c[1];

    for mask in QUAD_PARTITIONS {
        let mut fg_sum = [0u32; 3];
        let mut fg_cnt = 0u32;
        let mut bg_sum = [0u32; 3];
        let mut bg_cnt = 0u32;

        for (idx, px) in c.into_iter().enumerate() {
            if (mask & (1u8 << idx)) != 0 {
                fg_sum[0] += u32::from(px[0]);
                fg_sum[1] += u32::from(px[1]);
                fg_sum[2] += u32::from(px[2]);
                fg_cnt += 1;
            } else {
                bg_sum[0] += u32::from(px[0]);
                bg_sum[1] += u32::from(px[1]);
                bg_sum[2] += u32::from(px[2]);
                bg_cnt += 1;
            }
        }

        let fg = avg_rgb(fg_sum, fg_cnt, c[0]);
        let bg = avg_rgb(bg_sum, bg_cnt, c[1]);
        let mut err = 0u32;
        for (idx, px) in c.into_iter().enumerate() {
            let rep = if (mask & (1u8 << idx)) != 0 { fg } else { bg };
            err = err.saturating_add(rgb_dist2(px, rep));
        }

        if err < best_err {
            best_err = err;
            best_mask = mask;
            best_fg = fg;
            best_bg = bg;
            if err == 0 {
                break;
            }
        }
    }

    (QUAD_CHARS[usize::from(best_mask)], best_fg, best_bg)
}

#[inline]
fn avg_rgb(sum: [u32; 3], count: u32, fallback: [u8; 3]) -> [u8; 3] {
    match sum[0].checked_div(count) {
        Some(r) => [
            r as u8,
            sum[1].checked_div(count).unwrap_or(0) as u8,
            sum[2].checked_div(count).unwrap_or(0) as u8,
        ],
        None => fallback,
    }
}

#[inline]
fn rgb_dist2(a: [u8; 3], b: [u8; 3]) -> u32 {
    let dr = i32::from(a[0]) - i32::from(b[0]);
    let dg = i32::from(a[1]) - i32::from(b[1]);
    let db = i32::from(a[2]) - i32::from(b[2]);
    // Perceptually weighted Euclidean squared distance
    (dr * dr * 2 + dg * dg * 4 + db * db) as u32
}

#[inline]
pub fn blend_rgb(base: [u8; 3], over: [u8; 3], alpha: f32) -> [u8; 3] {
    let a = alpha.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    [
        (f32::from(base[0]) * inv + f32::from(over[0]) * a).round() as u8,
        (f32::from(base[1]) * inv + f32::from(over[1]) * a).round() as u8,
        (f32::from(base[2]) * inv + f32::from(over[2]) * a).round() as u8,
    ]
}

#[inline]
pub fn color_to_rgb(color: Color) -> [u8; 3] {
    match color {
        Color::Rgb(r, g, b) => [r, g, b],
        Color::White => [242, 242, 245],
        Color::Black => [14, 14, 20],
        Color::Yellow => [245, 204, 78],
        Color::Red => [232, 84, 72],
        Color::Green => [96, 214, 128],
        Color::Blue => [88, 154, 240],
        Color::Cyan => [92, 216, 240],
        Color::Magenta => [196, 114, 240],
        _ => [156, 148, 174],
    }
}

/// Render a high-resolution map/illustration raster into `area` using `SubpixelCanvas`
/// (`Quadrant2x2` doubles horizontal resolution for `240x120` Spiral & World Zone maps!).
/// Returns the exact cell `Rect` occupied by the fitted raster so anchor pills align precisely.
pub fn draw_raster_fit(
    buffer: &mut Buffer,
    area: Rect,
    raster: &Raster,
    bg_rgb: [u8; 3],
    quality: RenderQuality,
) -> Rect {
    let area = area.intersection(*buffer.area());
    if area.is_empty() || raster.width == 0 || raster.height == 0 {
        return Rect::default();
    }
    let raster_rows = raster.height.div_ceil(2);
    let scale_w = f32::from(area.width) / f32::from(raster.width);
    let scale_h = f32::from(area.height) / f32::from(raster_rows);
    let scale = scale_w.min(scale_h);
    let draw_w = ((f32::from(raster.width) * scale).floor() as u16)
        .max(1)
        .min(area.width);
    let draw_h = ((f32::from(raster_rows) * scale).floor() as u16)
        .max(1)
        .min(area.height);
    let x0 = area.x + (area.width - draw_w) / 2;
    let y0 = area.y + (area.height - draw_h) / 2;
    let target = Rect::new(x0, y0, draw_w, draw_h);

    let eff_quality = if target.width < 24 || target.height < 8 {
        RenderQuality::Halfblock
    } else {
        quality
    };
    let mut canvas = SubpixelCanvas::new(target, eff_quality);
    canvas.clear(bg_rgb);

    let cw = canvas.width.max(1);
    let ch = canvas.height.max(1);
    let rw = usize::from(raster.width);
    let rh = usize::from(raster.height);
    for py in 0..ch {
        let ry = (py * rh / ch).min(rh - 1) as u16;
        for px in 0..cw {
            let rx = (px * rw / cw).min(rw - 1) as u16;
            if let Some(col) = raster.pixel(rx, ry) {
                canvas.set_px(px as i32, py as i32, color_to_rgb(col));
            }
        }
    }
    canvas.blit(buffer, target);
    target
}
