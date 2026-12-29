// SPDX-License-Identifier: GPL-3.0-only

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::sprites::Raster;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BorderStyle {
    Single,
    Rounded,
    Double,
}

impl BorderStyle {
    const fn chars(self) -> (char, char, char, char, char, char) {
        match self {
            Self::Single => ('┌', '─', '┐', '│', '└', '┘'),
            Self::Rounded => ('╭', '─', '╮', '│', '╰', '╯'),
            Self::Double => ('╔', '═', '╗', '║', '╚', '╝'),
        }
    }
}

fn clamp_rect(buffer: &Buffer, area: Rect) -> Rect {
    area.intersection(*buffer.area())
}

pub fn set_cell(buffer: &mut Buffer, x: u16, y: u16, ch: char, fg: Color, bg: Color) {
    let bounds = *buffer.area();
    if x >= bounds.left() && x < bounds.right() && y >= bounds.top() && y < bounds.bottom() {
        buffer[(x, y)].set_char(ch).set_fg(fg).set_bg(bg);
    }
}

pub fn fill(buffer: &mut Buffer, area: Rect, color: Color) {
    let area = clamp_rect(buffer, area);
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            buffer[(x, y)].reset();
            buffer[(x, y)].set_bg(color);
        }
    }
}

pub fn truncate_width(value: &str, max_width: usize) -> String {
    if max_width == 0 {
        return String::new();
    }
    if value.width() <= max_width {
        return value.to_owned();
    }
    if max_width == 1 {
        return "…".to_owned();
    }
    let limit = max_width - 1;
    let mut out = String::new();
    let mut used = 0usize;
    for ch in value.chars() {
        let w = ch.width().unwrap_or(0);
        if used + w > limit {
            break;
        }
        out.push(ch);
        used += w;
    }
    out.push('…');
    out
}

pub fn wrap_lines(value: &str, max_width: usize) -> Vec<String> {
    if max_width == 0 {
        return Vec::new();
    }
    let mut lines = Vec::new();
    for raw_line in value.lines() {
        if raw_line.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut current = String::new();
        let mut used = 0usize;
        for ch in raw_line.chars() {
            let w = ch.width().unwrap_or(0);
            if used + w > max_width && !current.is_empty() {
                lines.push(std::mem::take(&mut current));
                used = 0;
                if ch == ' ' {
                    continue;
                }
            }
            current.push(ch);
            used += w;
        }
        if !current.is_empty() {
            lines.push(current);
        }
    }
    lines
}

pub fn text(buffer: &mut Buffer, area: Rect, value: &str, style: Style) {
    let area = clamp_rect(buffer, area);
    if area.is_empty() {
        return;
    }
    let clipped = truncate_width(value, usize::from(area.width));
    buffer.set_stringn(area.x, area.y, clipped, usize::from(area.width), style);
}

pub fn centered(buffer: &mut Buffer, area: Rect, value: &str, style: Style) {
    let area = clamp_rect(buffer, area);
    if area.is_empty() {
        return;
    }
    let clipped = truncate_width(value, usize::from(area.width));
    let w = u16::try_from(clipped.width()).unwrap_or(area.width);
    let margin = area.width.saturating_sub(w) / 2;
    buffer.set_stringn(
        area.x + margin,
        area.y,
        clipped,
        usize::from(area.width.saturating_sub(margin)),
        style,
    );
}

pub fn right_aligned(buffer: &mut Buffer, area: Rect, value: &str, style: Style) {
    let area = clamp_rect(buffer, area);
    if area.is_empty() {
        return;
    }
    let clipped = truncate_width(value, usize::from(area.width));
    let w = u16::try_from(clipped.width()).unwrap_or(area.width);
    let margin = area.width.saturating_sub(w);
    buffer.set_stringn(
        area.x + margin,
        area.y,
        clipped,
        usize::from(area.width.saturating_sub(margin)),
        style,
    );
}

pub fn draw_box(
    buffer: &mut Buffer,
    area: Rect,
    border: BorderStyle,
    border_fg: Color,
    bg: Color,
) -> Rect {
    let area = clamp_rect(buffer, area);
    if area.is_empty() {
        return Rect::default();
    }
    fill(buffer, area, bg);
    if area.width < 2 || area.height < 2 {
        return area;
    }
    let (tl, h, tr, v, bl, br) = border.chars();
    let left = area.left();
    let right = area.right() - 1;
    let top = area.top();
    let bottom = area.bottom() - 1;

    set_cell(buffer, left, top, tl, border_fg, bg);
    set_cell(buffer, right, top, tr, border_fg, bg);
    set_cell(buffer, left, bottom, bl, border_fg, bg);
    set_cell(buffer, right, bottom, br, border_fg, bg);
    for x in (left + 1)..right {
        set_cell(buffer, x, top, h, border_fg, bg);
        set_cell(buffer, x, bottom, h, border_fg, bg);
    }
    for y in (top + 1)..bottom {
        set_cell(buffer, left, y, v, border_fg, bg);
        set_cell(buffer, right, y, v, border_fg, bg);
    }
    Rect::new(
        area.x + 1,
        area.y + 1,
        area.width.saturating_sub(2),
        area.height.saturating_sub(2),
    )
}

pub fn draw_titled_box(
    buffer: &mut Buffer,
    area: Rect,
    title: &str,
    border: BorderStyle,
    border_fg: Color,
    title_fg: Color,
    bg: Color,
) -> Rect {
    let inner = draw_box(buffer, area, border, border_fg, bg);
    let area = clamp_rect(buffer, area);
    if area.width >= 6 && !title.is_empty() {
        let max_title = usize::from(area.width.saturating_sub(4));
        let pill = format!(" {} ", truncate_width(title, max_title.saturating_sub(2)));
        let pill_w = u16::try_from(pill.width()).unwrap_or(0);
        if pill_w <= area.width.saturating_sub(2) {
            let x = area.x + 2.min(area.width.saturating_sub(pill_w + 1));
            buffer.set_stringn(
                x,
                area.y,
                pill,
                usize::from(area.width.saturating_sub(2)),
                Style::new()
                    .fg(title_fg)
                    .bg(bg)
                    .add_modifier(Modifier::BOLD),
            );
        }
    }
    inner
}

pub fn draw_hline(buffer: &mut Buffer, area: Rect, y: u16, ch: char, fg: Color, bg: Color) {
    let area = clamp_rect(buffer, area);
    if area.is_empty() || y < area.top() || y >= area.bottom() {
        return;
    }
    for x in area.left()..area.right() {
        set_cell(buffer, x, y, ch, fg, bg);
    }
}

pub fn draw_bar(
    buffer: &mut Buffer,
    area: Rect,
    current: u32,
    max: u32,
    fill_fg: Color,
    empty_fg: Color,
    bg: Color,
) {
    let area = clamp_rect(buffer, area);
    if area.is_empty() {
        return;
    }
    let denom = max.max(1);
    let filled = (u32::from(area.width) * current.min(denom)).div_ceil(denom);
    let filled = if current == 0 {
        0
    } else {
        filled.min(u32::from(area.width))
    };
    for i in 0..area.width {
        let (ch, fg) = if u32::from(i) < filled {
            ('█', fill_fg)
        } else {
            ('░', empty_fg)
        };
        set_cell(buffer, area.x + i, area.y, ch, fg, bg);
    }
}

/// Draw a raster at 1:1 if it fits, or shrink proportionally if larger than `area`.
pub fn draw(buffer: &mut Buffer, area: Rect, raster: &Raster, background: Color) -> Rect {
    let area = clamp_rect(buffer, area);
    if area.is_empty() || raster.width == 0 || raster.height == 0 {
        return Rect::default();
    }
    let raster_rows = raster.height.div_ceil(2);
    if area.width >= raster.width && area.height >= raster_rows {
        let x0 = area.x + (area.width - raster.width) / 2;
        let y0 = area.y + (area.height - raster_rows) / 2;
        blit_scaled(
            buffer,
            Rect::new(x0, y0, raster.width, raster_rows),
            raster,
            Some(background),
        );
        return Rect::new(x0, y0, raster.width, raster_rows);
    }
    draw_fit(buffer, area, raster, background)
}

/// Aspect-preserving nearest-neighbor fit that scales UP or DOWN to maximize `area`.
pub fn draw_fit(buffer: &mut Buffer, area: Rect, raster: &Raster, background: Color) -> Rect {
    draw_fit_opt(buffer, area, raster, Some(background))
}

/// Aspect-preserving fit that composites transparently over existing Halfblock arena pixels!
pub fn draw_fit_over(buffer: &mut Buffer, area: Rect, raster: &Raster) -> Rect {
    draw_fit_opt(buffer, area, raster, None)
}

/// Auto-crop transparent margins around the opaque artwork bounding box (+1px safety margin)
/// and scale it cleanly into `area`, making small hand-card spell art 3x wider and crisper!
pub fn draw_fit_cropped(
    buffer: &mut Buffer,
    area: Rect,
    raster: &Raster,
    background: Color,
) -> Rect {
    let area = clamp_rect(buffer, area);
    if area.is_empty() || raster.width == 0 || raster.height == 0 {
        return Rect::default();
    }
    let mut min_x = raster.width;
    let mut max_x = 0u16;
    let mut min_y = raster.height;
    let mut max_y = 0u16;
    let mut found = false;
    for y in 0..raster.height {
        for x in 0..raster.width {
            if raster.pixel(x, y).is_some() {
                found = true;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
    }
    if !found {
        return draw_fit(buffer, area, raster, background);
    }
    let x0 = min_x.saturating_sub(1);
    let y0 = min_y.saturating_sub(1);
    let x1 = (max_x + 1).min(raster.width - 1);
    let y1 = (max_y + 1).min(raster.height - 1);
    let crop_w = (x1 - x0 + 1).max(1);
    let crop_h = (y1 - y0 + 1).max(1);
    let crop_rows = crop_h.div_ceil(2);

    let scale_w = f32::from(area.width) / f32::from(crop_w);
    let scale_h = f32::from(area.height) / f32::from(crop_rows);
    let scale = scale_w.min(scale_h);
    let draw_w = ((f32::from(crop_w) * scale).floor() as u16)
        .max(1)
        .min(area.width);
    let draw_h = ((f32::from(crop_rows) * scale).floor() as u16)
        .max(1)
        .min(area.height);
    let tx0 = area.x + (area.width - draw_w) / 2;
    let ty0 = area.y + (area.height - draw_h) / 2;
    let target = Rect::new(tx0, ty0, draw_w, draw_h);

    let w = u32::from(target.width);
    let h2 = u32::from(target.height) * 2;
    for y in 0..target.height {
        let py_top =
            y0 + (u32::from(y) * 2 * u32::from(crop_h) / h2).min(u32::from(crop_h - 1)) as u16;
        let py_bot = y0
            + ((u32::from(y) * 2 + 1) * u32::from(crop_h) / h2).min(u32::from(crop_h - 1)) as u16;
        for x in 0..target.width {
            let px = x0 + (u32::from(x) * u32::from(crop_w) / w).min(u32::from(crop_w - 1)) as u16;
            let upper = raster.pixel(px, py_top);
            let lower = raster.pixel(px, py_bot);
            let cell = &mut buffer[(target.x + x, target.y + y)];
            match (upper, lower) {
                (None, None) => {}
                (None, Some(bottom)) => {
                    cell.set_char('▀').set_fg(background).set_bg(bottom);
                }
                (Some(top), None) => {
                    cell.set_char('▀').set_fg(top).set_bg(background);
                }
                (Some(top), Some(bottom)) => {
                    cell.set_char('▀').set_fg(top).set_bg(bottom);
                }
            }
        }
    }
    target
}

fn draw_fit_opt(
    buffer: &mut Buffer,
    area: Rect,
    raster: &Raster,
    background: Option<Color>,
) -> Rect {
    let area = clamp_rect(buffer, area);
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
    blit_scaled(buffer, target, raster, background);
    target
}

fn blit_scaled(buffer: &mut Buffer, target: Rect, raster: &Raster, bg_override: Option<Color>) {
    let target = clamp_rect(buffer, target);
    if target.is_empty() {
        return;
    }
    let w = u32::from(target.width);
    let h2 = u32::from(target.height) * 2;
    for y in 0..target.height {
        let py_top = (u32::from(y) * 2 * u32::from(raster.height) / h2)
            .min(u32::from(raster.height - 1)) as u16;
        let py_bot = ((u32::from(y) * 2 + 1) * u32::from(raster.height) / h2)
            .min(u32::from(raster.height - 1)) as u16;
        for x in 0..target.width {
            let px = (u32::from(x) * u32::from(raster.width) / w).min(u32::from(raster.width - 1))
                as u16;
            let upper = raster.pixel(px, py_top);
            let lower = raster.pixel(px, py_bot);
            let cell = &mut buffer[(target.x + x, target.y + y)];
            let (existing_top, existing_bot) = match bg_override {
                Some(bg) => (bg, bg),
                None => extract_halfblock_colors(cell),
            };
            match (upper, lower) {
                (None, None) => {}
                (None, Some(bottom)) => {
                    cell.set_char('▀').set_fg(existing_top).set_bg(bottom);
                }
                (Some(top), None) => {
                    cell.set_char('▀').set_fg(top).set_bg(existing_bot);
                }
                (Some(top), Some(bottom)) => {
                    cell.set_char('▀').set_fg(top).set_bg(bottom);
                }
            }
        }
    }
}

fn extract_halfblock_colors(cell: &ratatui::buffer::Cell) -> (Color, Color) {
    match cell.symbol() {
        "▀" => (cell.fg, cell.bg),
        "▄" => (cell.bg, cell.fg),
        _ => (cell.bg, cell.bg),
    }
}

/// Pad specification for the procedural 24-bit TrueColor Halfblock Wizard101 Duel Circle.
#[derive(Clone, Copy, Debug)]
pub struct CirclePadSpec {
    pub occupied: bool,
    pub active: bool,
    pub targeted: bool,
    pub color: Color,
}

/// Geometry returned by `draw_duel_circle_floor` so sprites & badges snap exactly onto pads.
#[derive(Clone, Debug)]
pub struct DuelCircleGeometry {
    pub north_pads: Vec<(u16, u16)>,
    pub south_pads: Vec<(u16, u16)>,
    pub center: (u16, u16),
}

/// Procedurally render Wizard101's iconic elliptical glowing stone Duel Circle (轮盘式魔法阵)
/// at full Halfblock pixel resolution (`area.width × area.height*2`), including glowing outer rim,
/// inner arcane spiral spokes, 8 circular standing pads, Global Field aura tint, and targeting arc.
#[allow(clippy::too_many_arguments)]
pub fn draw_duel_circle_floor(
    buffer: &mut Buffer,
    area: Rect,
    floor_bg: Color,
    rim_gold: Color,
    aura_color: Option<Color>,
    north_pads: &[CirclePadSpec],
    south_pads: &[CirclePadSpec],
    beam: Option<(usize, usize)>,
) -> DuelCircleGeometry {
    let area = clamp_rect(buffer, area);
    if area.width < 12 || area.height < 6 {
        return DuelCircleGeometry {
            north_pads: Vec::new(),
            south_pads: Vec::new(),
            center: (area.x + area.width / 2, area.y + area.height / 2),
        };
    }

    let pw = usize::from(area.width);
    let ph = usize::from(area.height) * 2;
    let cx = (pw as f32 - 1.0) * 0.5;
    let cy = (ph as f32 - 1.0) * 0.5;
    let rx = (pw as f32 * 0.46).max(6.0);
    let ry = (ph as f32 * 0.44).max(5.0);

    // Place occupied pads gracefully along the elliptical North (enemy) and South (ally) arcs.
    let north_centers = arc_pad_centers(cx, cy, rx * 0.72, ry * 0.64, true, north_pads.len());
    let south_centers = arc_pad_centers(cx, cy, rx * 0.72, ry * 0.64, false, south_pads.len());

    let (bg_r, bg_g, bg_b) = to_rgb(floor_bg);
    let (gold_r, gold_g, gold_b) = to_rgb(rim_gold);
    let (aura_r, aura_g, aura_b) = to_rgb(aura_color.unwrap_or(Color::Rgb(118, 92, 186)));
    let pad_rx = (rx * 0.14).clamp(4.0, 9.5);
    let pad_ry = (ry * 0.22).clamp(2.4, 4.8);

    // Optional glowing targeting beam from active south pad to aimed north pad.
    let beam_pts = beam
        .and_then(|(s_idx, n_idx)| Some((*south_centers.get(s_idx)?, *north_centers.get(n_idx)?)));

    let mut pixels = vec![floor_bg; pw * ph];

    for py in 0..ph {
        let dy = (py as f32 - cy) / ry;
        for px in 0..pw {
            let dx = (px as f32 - cx) / rx;
            let r2 = dx * dx + dy * dy;
            let r = r2.sqrt();
            let mut col = floor_bg;

            // 1. Stone Duel Circle floor & concentric arcane rings
            if r <= 1.03 {
                // Base dark polished stone floor with subtle radial depth gradient
                let stone_boost = (1.0 - r * 0.35).clamp(0.45, 1.0);
                let sr = (bg_r as f32 * 0.75 + 22.0 * stone_boost) as u8;
                let sg = (bg_g as f32 * 0.75 + 20.0 * stone_boost) as u8;
                let sb = (bg_b as f32 * 0.75 + 34.0 * stone_boost) as u8;
                col = Color::Rgb(sr, sg, sb);

                // Subtle Global / Arcane inner wash
                if r < 0.88 {
                    let wash = if aura_color.is_some() { 0.20 } else { 0.10 };
                    col = blend_rgb(col, (aura_r, aura_g, aura_b), wash * (1.0 - r * 0.4));
                }

                // 7-school radial rune spokes & subtle swirling spiral arms inside the ring
                let angle = dy.atan2(dx);
                let spoke = ((angle * 3.5).cos()).abs();
                let spiral = ((angle * 2.0 + r * 5.2).sin()).abs();
                if r > 0.16 && r < 0.90 && (spoke > 0.985 || (r < 0.72 && spiral > 0.97)) {
                    col = blend_rgb(col, (aura_r, aura_g, aura_b), 0.32);
                }

                // Inner center spiral medallion ring
                if (r - 0.22).abs() < 0.045 || (r - 0.36).abs() < 0.025 {
                    col = blend_rgb(col, (gold_r, gold_g, gold_b), 0.55);
                }

                // Outer ornate double magic ring rim (Wizard101 signature!)
                if (r - 0.96).abs() < 0.045 {
                    col = blend_rgb(col, (gold_r, gold_g, gold_b), 0.90);
                } else if (r - 0.87).abs() < 0.028 {
                    col = blend_rgb(col, (aura_r, aura_g, aura_b), 0.78);
                } else if r > 0.89 && r < 0.93 {
                    // Dotted rune ticks around the outer border
                    if ((angle * 16.0).sin()) > 0.45 {
                        col = blend_rgb(col, (gold_r, gold_g, gold_b), 0.60);
                    }
                }
            } else if r <= 1.09 {
                // Soft outer glow halo around the magic circle
                let t = (1.09 - r) / 0.06;
                col = blend_rgb(floor_bg, (aura_r, aura_g, aura_b), t * 0.28);
            }

            // 2. Targeting arc across the ring (caster -> aimed enemy)
            if let Some(((sx, sy), (nx, ny))) = beam_pts {
                let vx = nx - sx;
                let vy = ny - sy;
                let len2 = (vx * vx + vy * vy).max(1.0);
                let t = (((px as f32 - sx) * vx + (py as f32 - sy) * vy) / len2).clamp(0.0, 1.0);
                if t > 0.12 && t < 0.88 {
                    let bx = sx + vx * t;
                    let by = sy + vy * t;
                    let dist = ((px as f32 - bx).powi(2) + (py as f32 - by).powi(2)).sqrt();
                    let dash = ((t * 18.0) as i32) % 2 == 0;
                    if dist < 1.15 && dash {
                        col = blend_rgb(col, (gold_r, gold_g, gold_b), 0.82);
                    }
                }
            }

            // 3. Standing sigil pads along North & South arcs
            for (centers, specs) in [(&north_centers, north_pads), (&south_centers, south_pads)] {
                for (&(pcx, pcy), spec) in centers.iter().zip(specs.iter()) {
                    let pdx = (px as f32 - pcx) / pad_rx;
                    let pdy = (py as f32 - pcy) / pad_ry;
                    let pr = (pdx * pdx + pdy * pdy).sqrt();
                    if pr <= 1.08 {
                        let pad_rgb = if spec.active {
                            (gold_r, gold_g, gold_b)
                        } else if spec.targeted {
                            (245, 92, 82)
                        } else if spec.occupied {
                            to_rgb(spec.color)
                        } else {
                            (72, 66, 98)
                        };
                        if pr <= 0.78 {
                            let fill_alpha = if spec.active || spec.targeted {
                                0.42
                            } else if spec.occupied {
                                0.28
                            } else {
                                0.14
                            };
                            col = blend_rgb(col, pad_rgb, fill_alpha);
                        } else {
                            let rim_alpha = if spec.active || spec.targeted {
                                0.96
                            } else if spec.occupied {
                                0.76
                            } else {
                                0.36
                            };
                            col = blend_rgb(col, pad_rgb, rim_alpha);
                        }
                    }
                }
            }

            pixels[py * pw + px] = col;
        }
    }

    // Blit pixel array into Halfblock terminal cells.
    for row_idx in 0..usize::from(area.height) {
        let top_row = row_idx * 2;
        let bot_row = top_row + 1;
        for col_idx in 0..pw {
            let top = pixels[top_row * pw + col_idx];
            let bot = pixels[bot_row * pw + col_idx];
            buffer[(area.x + col_idx as u16, area.y + row_idx as u16)]
                .set_char('▀')
                .set_fg(top)
                .set_bg(bot);
        }
    }

    DuelCircleGeometry {
        north_pads: north_centers
            .into_iter()
            .map(|(x, y)| (area.x + x.round() as u16, area.y + (y / 2.0).round() as u16))
            .collect(),
        south_pads: south_centers
            .into_iter()
            .map(|(x, y)| (area.x + x.round() as u16, area.y + (y / 2.0).round() as u16))
            .collect(),
        center: (area.x + area.width / 2, area.y + area.height / 2),
    }
}

fn arc_pad_centers(
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    north: bool,
    count: usize,
) -> Vec<(f32, f32)> {
    let n = count.clamp(1, 4);
    let angles_deg: &[f32] = match n {
        1 => &[90.0],
        2 => &[118.0, 62.0],
        3 => &[132.0, 90.0, 48.0],
        _ => &[142.0, 108.0, 72.0, 38.0],
    };
    angles_deg
        .iter()
        .map(|&deg| {
            let rad = deg.to_radians();
            let x = cx - rad.cos() * rx;
            let y = if north {
                cy - rad.sin() * ry
            } else {
                cy + rad.sin() * ry
            };
            (x, y)
        })
        .collect()
}

fn to_rgb(color: Color) -> (u8, u8, u8) {
    match color {
        Color::Rgb(r, g, b) => (r, g, b),
        Color::White => (240, 240, 240),
        Color::Black => (16, 16, 20),
        Color::Yellow => (235, 195, 72),
        Color::Red => (224, 84, 72),
        Color::Green => (90, 205, 128),
        Color::Blue => (88, 152, 236),
        Color::Cyan => (92, 212, 235),
        Color::Magenta => (188, 110, 232),
        _ => (140, 134, 158),
    }
}

fn blend_rgb(base: Color, tint: (u8, u8, u8), alpha: f32) -> Color {
    let (br, bg, bb) = to_rgb(base);
    let a = alpha.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    Color::Rgb(
        (br as f32 * inv + tint.0 as f32 * a).round() as u8,
        (bg as f32 * inv + tint.1 as f32 * a).round() as u8,
        (bb as f32 * inv + tint.2 as f32 * a).round() as u8,
    )
}
