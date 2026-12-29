// SPDX-License-Identifier: GPL-3.0-only

//! Unified QBT-grade Royal Arcane Dossier & Showcase UI scaffold (`widgets/dossier.rs`, Contract 10.2).
//!
//! All helpers draw directly to `ratatui::buffer::Buffer` (zero `Paragraph` overlays over Halfblock)
//! using strictly width-1 safe box/block/geometric characters (`U+2500..=U+259F`, `▸`, `●`, `○`, `·`, `×`).

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
};
use unicode_width::UnicodeWidthStr;

use super::{
    button_bar::ButtonBar,
    hitmap::{Target, UiHitMap},
    row,
};
use crate::{
    renderer::halfblock::{self, BorderStyle},
    sprites::Raster,
    theme::Palette,
};

/// Render the unified royal double-gold stage frame with left top-rail engraving
/// (` ╡ WIZARD101 DUEL TUI ╞ `) and optional clickable right top-rail pill (e.g. `[L] 简体中文`).
/// Returns the usable inner `Rect`.
pub fn draw_royal_stage_frame(
    buffer: &mut Buffer,
    hits: &mut UiHitMap,
    area: Rect,
    left_engrave: &str,
    right_pill: Option<(Target, &str, bool)>,
    palette: Palette,
) -> Rect {
    let inner = halfblock::draw_box(
        buffer,
        area,
        BorderStyle::Double,
        palette.border,
        palette.panel,
    );
    if area.width < 24 || area.height < 3 {
        return inner;
    }

    let top_y = area.y;
    if !left_engrave.is_empty() && area.width >= 42 {
        let engrave = format!(" ╡ {left_engrave} ╞ ");
        let max_w = usize::from(area.width.saturating_sub(6));
        let clipped = halfblock::truncate_width(&engrave, max_w);
        buffer.set_stringn(
            area.x + 3,
            top_y,
            clipped,
            max_w,
            Style::new()
                .fg(palette.gold)
                .bg(palette.panel)
                .add_modifier(Modifier::BOLD),
        );
    }

    if let Some((target, pill_text, hovered)) = right_pill {
        let pill = format!(" {pill_text} ");
        let pill_w = u16::try_from(pill.width()).unwrap_or(10);
        if pill_w + 6 < area.width {
            let px = area.x + area.width - pill_w - 3;
            let pill_rect = Rect::new(px, top_y, pill_w, 1);
            hits.add(target, pill_rect);
            let style = if hovered {
                Style::new()
                    .fg(palette.select_fg)
                    .bg(palette.select_bg)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::new()
                    .fg(palette.accent)
                    .bg(palette.panel)
                    .add_modifier(Modifier::BOLD)
            };
            buffer.set_stringn(px, top_y, pill, usize::from(pill_w), style);
        }
    }

    inner
}

/// Configuration for a QBT-style borderless luxury magazine menu row.
pub struct LuxuryMenuRow<'a> {
    pub target: Target,
    pub title: &'a str,
    pub right_badge: &'a str,
    pub badge_color: Option<Color>,
    pub subtitle: &'a str,
    pub selected: bool,
    pub enabled: bool,
}

/// Draw a borderless royal luxury menu item (bright gold `▌` left bar + warm dark `select_bg`
/// highlight + bold `▸ Title` + right-aligned badge + optional 1-row `│` indented subtitle).
pub fn draw_luxury_menu_row(bar: &mut ButtonBar<'_>, area: Rect, spec: LuxuryMenuRow<'_>) {
    if area.is_empty() {
        return;
    }
    if spec.enabled {
        bar.hits.add(spec.target, area);
    }
    let pal = bar.palette;
    let is_selected = spec.selected && spec.enabled;
    let is_hovered = bar.hover == Some(spec.target) && spec.enabled && !is_selected;
    let row0 = row(area, 0);

    if is_selected {
        halfblock::fill(bar.buffer, row0, pal.select_bg);
        halfblock::set_cell(bar.buffer, row0.x, row0.y, '▌', pal.gold, pal.select_bg);

        let badge_w = spec.right_badge.width();
        let avail_title = usize::from(row0.width).saturating_sub(badge_w + 4);
        let title_str = format!(" ▸ {}", spec.title);
        halfblock::text(
            bar.buffer,
            Rect::new(row0.x + 1, row0.y, avail_title as u16, 1),
            &title_str,
            Style::new()
                .fg(pal.select_fg)
                .bg(pal.select_bg)
                .add_modifier(Modifier::BOLD),
        );
        if !spec.right_badge.is_empty() && usize::from(row0.width) > badge_w + 8 {
            let bw = u16::try_from(badge_w).unwrap_or(0);
            let bx = row0.right().saturating_sub(bw + 1);
            halfblock::text(
                bar.buffer,
                Rect::new(bx, row0.y, bw, 1),
                spec.right_badge,
                Style::new()
                    .fg(spec.badge_color.unwrap_or(pal.text))
                    .bg(pal.select_bg)
                    .add_modifier(Modifier::BOLD),
            );
        }

        if area.height >= 2 && !spec.subtitle.is_empty() {
            let row1 = row(area, 1);
            halfblock::set_cell(bar.buffer, row1.x, row1.y, '│', pal.border, pal.panel);
            let sub_rect = Rect::new(
                row1.x.saturating_add(3),
                row1.y,
                row1.width.saturating_sub(4),
                1,
            );
            halfblock::text(
                bar.buffer,
                sub_rect,
                spec.subtitle,
                Style::new().fg(pal.muted).bg(pal.panel),
            );
        }
    } else {
        let row_bg = if is_hovered { pal.panel_alt } else { pal.panel };
        halfblock::fill(bar.buffer, row0, row_bg);
        if is_hovered {
            halfblock::set_cell(bar.buffer, row0.x, row0.y, '▌', pal.border, row_bg);
        }
        let badge_w = spec.right_badge.width();
        let avail_title = usize::from(row0.width).saturating_sub(badge_w + 4);
        let title_str = if is_hovered {
            format!(" ▸ {}", spec.title)
        } else {
            format!("   {}", spec.title)
        };
        let fg = if !spec.enabled {
            pal.muted
        } else if is_hovered {
            pal.gold
        } else {
            pal.text
        };
        halfblock::text(
            bar.buffer,
            Rect::new(row0.x + 1, row0.y, avail_title as u16, 1),
            &title_str,
            Style::new().fg(fg).bg(row_bg),
        );
        if !spec.right_badge.is_empty() && usize::from(row0.width) > badge_w + 8 {
            let bw = u16::try_from(badge_w).unwrap_or(0);
            let bx = row0.right().saturating_sub(bw + 1);
            halfblock::text(
                bar.buffer,
                Rect::new(bx, row0.y, bw, 1),
                spec.right_badge,
                Style::new()
                    .fg(spec.badge_color.unwrap_or(pal.muted))
                    .bg(row_bg),
            );
        }
    }
}

/// Configuration for a physical double-gold museum Showcase Card (QBT right-stage card style).
pub struct ShowcaseCard<'a> {
    pub top_left: &'a str,
    pub top_left_color: Color,
    pub top_center: &'a str,
    pub top_right: &'a str,
    pub top_right_color: Color,
    pub raster: Option<&'a Raster>,
    pub title: &'a str,
    pub title_color: Color,
    pub caption: &'a str,
    pub swatches: Option<&'a [Color]>,
}

/// Render a physical antique-gold double-bordered Showcase Card with lifted warm card matte
/// (`palette.card_matte`), crisp centered pixel art, hairline divider, title, caption, and optional
/// 8-block live theme color swatches (`██`).
pub fn draw_showcase_card(
    buffer: &mut Buffer,
    area: Rect,
    spec: ShowcaseCard<'_>,
    palette: Palette,
) {
    if area.width < 18 || area.height < 10 {
        return;
    }
    let inner = halfblock::draw_box(
        buffer,
        area,
        BorderStyle::Double,
        palette.gold,
        palette.panel,
    );
    if inner.width < 14 || inner.height < 8 {
        return;
    }

    // Header strip: top_left | top_center | top_right
    let h_row = row(inner, 0);
    if !spec.top_left.is_empty() {
        halfblock::text(
            buffer,
            Rect::new(h_row.x + 1, h_row.y, h_row.width.saturating_sub(2), 1),
            spec.top_left,
            Style::new()
                .fg(spec.top_left_color)
                .bg(palette.panel)
                .add_modifier(Modifier::BOLD),
        );
    }
    if !spec.top_center.is_empty() {
        halfblock::centered(
            buffer,
            h_row,
            spec.top_center,
            Style::new().fg(palette.muted).bg(palette.panel),
        );
    }
    if !spec.top_right.is_empty() {
        let badge = format!(" {} ", spec.top_right);
        let bw = u16::try_from(badge.width()).unwrap_or(4).min(h_row.width);
        let bx = h_row.right().saturating_sub(bw + 1).max(h_row.x);
        halfblock::text(
            buffer,
            Rect::new(bx, h_row.y, bw, 1),
            &badge,
            Style::new()
                .fg(palette.background)
                .bg(spec.top_right_color)
                .add_modifier(Modifier::BOLD),
        );
    }

    let has_swatches = spec.swatches.is_some_and(|s| !s.is_empty());
    let footer_h: u16 = if has_swatches && inner.height >= 14 {
        4
    } else {
        3
    };
    let art_h = inner.height.saturating_sub(1 + footer_h);
    if art_h >= 4 {
        let matte = Rect::new(
            inner.x + 1,
            inner.y + 1,
            inner.width.saturating_sub(2),
            art_h,
        );
        halfblock::fill(buffer, matte, palette.card_matte);
        if let Some(raster) = spec.raster {
            halfblock::draw_fit(buffer, matte, raster, palette.card_matte);
        }
    }

    let rule_y = inner.y + 1 + art_h;
    if rule_y < inner.bottom() {
        halfblock::draw_hline(
            buffer,
            Rect::new(inner.x + 1, rule_y, inner.width.saturating_sub(2), 1),
            rule_y,
            '─',
            palette.border_subtle,
            palette.panel,
        );
    }
    if rule_y + 1 < inner.bottom() {
        halfblock::centered(
            buffer,
            Rect::new(inner.x + 1, rule_y + 1, inner.width.saturating_sub(2), 1),
            spec.title,
            Style::new()
                .fg(spec.title_color)
                .bg(palette.panel)
                .add_modifier(Modifier::BOLD),
        );
    }
    if rule_y + 2 < inner.bottom() {
        halfblock::centered(
            buffer,
            Rect::new(inner.x + 1, rule_y + 2, inner.width.saturating_sub(2), 1),
            spec.caption,
            Style::new().fg(palette.muted).bg(palette.panel),
        );
    }
    if let Some(swatches) = spec.swatches
        && has_swatches
        && rule_y + 3 < inner.bottom()
    {
        draw_theme_swatches(
            buffer,
            Rect::new(inner.x + 1, rule_y + 3, inner.width.saturating_sub(2), 1),
            swatches,
            palette.panel,
        );
    }
}

/// Draw centered 8-swatch live theme palette strip (`██ ██ ██ ...`).
pub fn draw_theme_swatches(buffer: &mut Buffer, area: Rect, swatches: &[Color], bg: Color) {
    if area.is_empty() || swatches.is_empty() {
        return;
    }
    let total_w = u16::try_from(swatches.len() * 3)
        .unwrap_or(0)
        .saturating_sub(1);
    let sx = area.x + area.width.saturating_sub(total_w) / 2;
    for (i, &col) in swatches.iter().enumerate() {
        let x = sx + u16::try_from(i * 3).unwrap_or(0);
        if x + 1 < area.right() {
            buffer.set_stringn(x, area.y, "██", 2, Style::new().fg(col).bg(bg));
        }
    }
}

/// Draw a subtle hairline vertical divider between two columns on a shared royal stage.
pub fn draw_vertical_hairline(buffer: &mut Buffer, area: Rect, palette: Palette) {
    if area.width == 0 || area.height < 3 {
        return;
    }
    for y in (area.y + 1)..area.bottom().saturating_sub(1) {
        halfblock::set_cell(buffer, area.x, y, '│', palette.border_subtle, palette.panel);
    }
}

/// Draw a refined horizontal section divider (`── LABEL ──────────`).
pub fn draw_section_divider(
    buffer: &mut Buffer,
    area: Rect,
    y: u16,
    label: &str,
    palette: Palette,
) {
    if area.is_empty() || y < area.top() || y >= area.bottom() {
        return;
    }
    halfblock::draw_hline(buffer, area, y, '─', palette.border_subtle, palette.panel);
    if !label.is_empty() && area.width >= 8 {
        let pill = format!(" {label} ");
        let max_w = usize::from(area.width.saturating_sub(4));
        let clipped = halfblock::truncate_width(&pill, max_w);
        buffer.set_stringn(
            area.x + 2,
            y,
            clipped,
            max_w,
            Style::new()
                .fg(palette.accent)
                .bg(palette.panel)
                .add_modifier(Modifier::BOLD),
        );
    }
}

/// Draw a labeled progress/stat bar (`Label   ██████░░░  cur/max`).
pub fn draw_stat_bar(
    buffer: &mut Buffer,
    area: Rect,
    label: &str,
    current: u32,
    max: u32,
    bar_color: Color,
    palette: Palette,
) {
    if area.is_empty() {
        return;
    }
    let ratio_txt = format!(" {current}/{max}");
    let label_w = u16::try_from(label.width() + 1).unwrap_or(10);
    let ratio_w = u16::try_from(ratio_txt.width()).unwrap_or(8);
    if area.width <= label_w + ratio_w + 4 {
        let compact = format!("{label}{ratio_txt}");
        halfblock::text(
            buffer,
            area,
            &compact,
            Style::new().fg(palette.text).bg(palette.panel),
        );
        return;
    }
    halfblock::text(
        buffer,
        Rect::new(area.x, area.y, label_w, 1),
        label,
        Style::new().fg(palette.text).bg(palette.panel),
    );
    let bar_x = area.x + label_w;
    let bar_w = area.width.saturating_sub(label_w + ratio_w);
    halfblock::draw_bar(
        buffer,
        Rect::new(bar_x, area.y, bar_w, 1),
        current,
        max,
        bar_color,
        palette.border_subtle,
        palette.panel,
    );
    halfblock::right_aligned(
        buffer,
        area,
        &ratio_txt,
        Style::new()
            .fg(bar_color)
            .bg(palette.panel)
            .add_modifier(Modifier::BOLD),
    );
}
