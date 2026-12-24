//! The controls: buttons that change shape under the finger, chips, dialogs and messages.

use crate::{
    motion::{EFFECTS, FAST, SPATIAL, lerp, spring, spring_bool, spring_from},
    theme::{alpha, body, icon_font, label as label_font, mix, th},
};
use eframe::egui::{
    Align2, Area, Color32, Context, CornerRadius, CursorIcon, FontId, Id, Key, Order, Painter, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, Ui, WidgetInfo, Role,
    pos2,
    text::{LayoutJob, TextFormat, TextWrapping},
    vec2,
};

pub fn radius(r: f32) -> CornerRadius {
    CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)
}

pub fn fill(p: &Painter, rect: Rect, r: f32, color: Color32) {
    p.rect_filled(rect, radius(r.min(rect.height().min(rect.width()) / 2.0)), color);
}

/// Text on one line, shortened with "…" when it is wider than `max`. Returns its box.
pub fn text(p: &Painter, pos: Pos2, align: Align2, s: &str, font: FontId, color: Color32, max: f32) -> Rect {
    paragraph(p, pos, align, s, font, color, max, 1)
}

#[allow(clippy::too_many_arguments)]
pub fn paragraph(p: &Painter, pos: Pos2, align: Align2, s: &str, font: FontId, color: Color32, max: f32, rows: usize) -> Rect {
    let mut job = LayoutJob::single_section(s.to_owned(), TextFormat::simple(font, color));
    job.wrap = TextWrapping { max_width: max.max(1.0), max_rows: rows, break_anywhere: rows == 1, ..Default::default() };
    job.halign = align.x();
    let g = p.layout_job(job);
    let size = g.size();
    let rect = align.anchor_size(pos, size);
    let x = pos.x; // the layout itself is aligned around this point
    p.galley(pos2(x, rect.min.y), g, color);
    rect
}

pub fn width(p: &Painter, s: &str, font: FontId) -> f32 {
    p.layout_no_wrap(s.to_owned(), font, Color32::WHITE).size().x
}

pub fn icon(p: &Painter, center: Pos2, glyph: &str, size: f32, filled: bool, color: Color32) {
    p.text(center, Align2::CENTER_CENTER, glyph, icon_font(size, filled), color);
}

pub struct Hit {
    pub r: Response,
    /// 0..1, smoothly.
    pub hover: f32,
    /// 0..1 with a little bounce.
    pub press: f32,
}

/// A clickable area with a name for screen readers.
pub fn hit(ui: &Ui, rect: Rect, id: Id, name: &str) -> Hit {
    let r = ui.interact(rect, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), name));
    let ctx = ui.ctx();
    let hover = spring_bool(ctx, id.with("hover"), r.hovered(), EFFECTS);
    let press = spring_bool(ctx, id.with("press"), r.is_pointer_button_down_on(), FAST);
    Hit { r, hover, press }
}

/// Shows where the keyboard is.
pub fn focus_ring(ui: &Ui, r: &Response, rect: Rect, corner: f32) {
    if r.has_focus() {
        ui.painter().rect_stroke(rect.expand(3.0), radius(corner + 3.0), Stroke::new(2.5, th().secondary), StrokeKind::Outside);
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    Filled,
    Tonal,
    /// No background until the pointer is over it.
    Plain,
}

impl Look {
    fn colors(self) -> (Color32, Color32) {
        let c = th();
        match self {
            Look::Filled => (c.primary, c.on_primary),
            Look::Tonal => (c.secondary_container, c.on_secondary_container),
            Look::Plain => (Color32::TRANSPARENT, c.on_surface_variant),
        }
    }
}

pub fn state_layer(bg: Color32, fg: Color32, hit: &Hit) -> Color32 {
    let k = 0.09 * hit.hover + 0.05 * hit.press.clamp(0.0, 1.0);
    if bg == Color32::TRANSPARENT { alpha(fg, k) } else { mix(bg, fg, k) }
}

pub fn button_width(ui: &Ui, text: &str, has_icon: bool) -> f32 {
    width(ui.painter(), text, label_font(14.5)) + if has_icon { 24.0 * 2.0 + 24.0 } else { 24.0 * 2.0 }
}

/// A button with words: round at rest, squarer while pressed.
#[allow(clippy::too_many_arguments)]
pub fn button(ui: &Ui, rect: Rect, id: Id, glyph: Option<&str>, name: &str, look: Look, enabled: bool) -> bool {
    let (bg, fg, corner, clicked);
    if enabled {
        let h = hit(ui, rect, id, name);
        let (b, f) = look.colors();
        (bg, fg) = (state_layer(b, f, &h), f);
        corner = lerp(rect.height() / 2.0, 12.0, h.press);
        focus_ring(ui, &h.r, rect, corner);
        clicked = h.r.clicked();
    } else {
        let r = ui.interact(rect, id.with("off"), Sense::hover());
        r.widget_info(|| WidgetInfo::labeled(Role::Button, false, name));
        (bg, fg) = (alpha(th().on_surface, 0.1), alpha(th().on_surface, 0.42));
        corner = rect.height() / 2.0;
        clicked = false;
    }
    fill(ui.painter(), rect, corner, bg);
    let w = width(ui.painter(), name, label_font(14.5));
    let mut x = rect.center().x - (w + if glyph.is_some() { 26.0 } else { 0.0 }) / 2.0;
    if let Some(g) = glyph {
        icon(ui.painter(), pos2(x + 9.0, rect.center().y), g, 20.0, true, fg);
        x += 26.0;
    }
    text(ui.painter(), pos2(x, rect.center().y), Align2::LEFT_CENTER, name, label_font(14.5), fg, rect.right() - x);
    clicked
}

pub fn chip_width(ui: &Ui, name: &str) -> f32 {
    width(ui.painter(), name, label_font(14.0)) + 30.0
}

/// Something that can be chosen. When it is, it is rounder and coloured.
pub fn chip(ui: &Ui, rect: Rect, id: Id, name: &str, role: Role, chosen: bool) -> Response {
    let c = th();
    let h = hit(ui, rect, id, name);
    h.r.widget_info(|| WidgetInfo::selected(role, true, chosen, name));
    let on = spring_bool(ui.ctx(), id.with("on"), chosen, FAST);
    let (bg, fg) = (mix(c.surface_container_highest, c.primary, on), mix(c.on_surface_variant, c.on_primary, on));
    let corner = lerp(lerp(10.0, rect.height() / 2.0, on), 6.0, h.press);
    fill(ui.painter(), rect, corner, state_layer(bg, fg, &h));
    focus_ring(ui, &h.r, rect, corner);
    text(ui.painter(), rect.center(), Align2::CENTER_CENTER, name, label_font(14.0), fg, rect.width());
    h.r
}

pub fn icon_button(ui: &Ui, rect: Rect, id: Id, glyph: &str, name: &str, look: Look) -> bool {
    let h = hit(ui, rect, id, name);
    let (bg, fg) = look.colors();
    let round = rect.height().min(rect.width()) / 2.0;
    let corner = lerp(round, round * 0.42, h.press);
    fill(ui.painter(), rect, corner, state_layer(bg, fg, &h));
    focus_ring(ui, &h.r, rect, corner);
    icon(ui.painter(), rect.center(), glyph, round + 2.0, false, fg);
    h.r.on_hover_text(name).clicked()
}

/// A dialog in the middle of a dimmed window. `content` gets the sheet's box.
/// Returns true when it is over: `content` said so, or a click outside or Escape dismissed it.
pub fn dialog(ctx: &Context, id: Id, opened: f64, size: eframe::egui::Vec2, content: impl FnOnce(&mut Ui, Rect) -> bool) -> bool {
    let screen = ctx.content_rect();
    Area::new(id)
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .constrain(false)
        .fade_in(false)
        .show(ctx, |ui| {
            let back = ui.allocate_rect(screen, Sense::click());
            let fade = spring_from(ctx, id.with(("fade", opened.to_bits())), 0.0, 1.0, EFFECTS);
            let t = spring_from(ctx, id.with(("open", opened.to_bits())), 0.0, 1.0, SPATIAL);
            ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha((110.0 * fade) as u8));
            let size = size.min(screen.size() - vec2(32.0, 32.0));
            let rect = Rect::from_center_size(screen.center() + vec2(0.0, lerp(40.0, 0.0, t)), vec2(size.x, size.y * lerp(0.8, 1.0, t)));
            fill(ui.painter(), rect, 32.0, alpha(th().surface_container_high, fade));
            ui.set_clip_rect(rect.expand(6.0));
            let done = fade > 0.5 && content(ui, rect);
            done || (back.clicked() && back.interact_pointer_pos().is_some_and(|p| !rect.contains(p)))
                || ui.input_mut(|i| i.consume_key(Default::default(), Key::Escape))
        })
        .inner
}

/// A short message near the bottom, with an optional action such as "Undo". True when the action is clicked.
pub fn snackbar(ctx: &Context, id: Id, shown: bool, message: &str, action: Option<&str>, bottom: f32) -> bool {
    let t = spring(ctx, id, if shown { 1.0 } else { 0.0 }, SPATIAL);
    if t < 0.01 {
        return false;
    }
    let c = th();
    let screen = ctx.content_rect();
    let measure = ctx.layer_painter(eframe::egui::LayerId::new(Order::Tooltip, id));
    let aw = action.map_or(0.0, |a| width(&measure, a, label_font(14.5)) + 32.0);
    let w = (width(&measure, message, body(14.5)) + 48.0 + aw).min(screen.width() - 32.0);
    let rect = Rect::from_center_size(pos2(screen.center().x, screen.bottom() - bottom - 24.0 + lerp(60.0, 0.0, t)), vec2(w, 48.0));
    let Some(a) = action else {
        fill(&measure, rect, 24.0, alpha(c.inverse_surface, t));
        text(&measure, rect.center(), Align2::CENTER_CENTER, message, body(14.5), alpha(c.inverse_on_surface, t), w - 40.0);
        return false;
    };
    // With an action the message is a small window of its own, so the button gets the clicks.
    Area::new(id.with("action"))
        .order(Order::Tooltip)
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            ui.allocate_exact_size(rect.size(), Sense::hover());
            let p = ui.painter().clone();
            fill(&p, rect, 24.0, alpha(c.inverse_surface, t));
            text(&p, pos2(rect.left() + 20.0, rect.center().y), Align2::LEFT_CENTER, message, body(14.5), alpha(c.inverse_on_surface, t), w - 44.0 - aw);
            let b = Rect::from_min_max(pos2(rect.right() - aw - 6.0, rect.top() + 6.0), pos2(rect.right() - 6.0, rect.bottom() - 6.0));
            let r = ui.interact(b, id.with("undo"), Sense::click());
            r.widget_info(|| WidgetInfo::labeled(Role::Button, shown, a));
            let over = spring_bool(ctx, id.with("over"), r.hovered() || r.has_focus(), FAST);
            fill(&p, b, 18.0, alpha(c.inverse_primary, 0.18 * over * t));
            text(&p, b.center(), Align2::CENTER_CENTER, a, label_font(14.5), alpha(c.inverse_primary, t), aw);
            if r.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
            shown && r.clicked()
        })
        .inner
}
