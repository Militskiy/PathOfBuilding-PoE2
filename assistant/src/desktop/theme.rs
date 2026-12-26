//! Original crest, line icons and an eclipse over a ruined cathedral.
use super::Page;
use eframe::egui::{self, *};

pub const BG: Color32 = rgb(14, 17, 19);
pub const PANEL: Color32 = rgb(21, 25, 28);
pub const RAIL: Color32 = rgb(17, 20, 23);
pub const INK: Color32 = rgb(13, 16, 18);
pub const LINE: Color32 = rgb(54, 57, 57);
pub const GOLD: Color32 = rgb(221, 175, 108);
pub const BRASS: Color32 = rgb(113, 86, 54);
pub const PAPER: Color32 = rgb(244, 230, 202);
pub const TEXT: Color32 = rgb(222, 220, 210);
pub const MUTED: Color32 = rgb(157, 165, 165);
pub const DIM: Color32 = rgb(120, 132, 134);
pub const TEAL: Color32 = rgb(110, 211, 182);
pub const AMBER: Color32 = rgb(253, 177, 82);
pub const BAD: Color32 = rgb(247, 139, 113);
pub const BLUE: Color32 = rgb(130, 186, 234);

pub const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}
pub fn body(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn serif(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("serif".into()))
}
pub fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("strong".into()))
}
pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
pub fn stroke(p: &Painter, r: Rect, radius: u8, c: Color32) {
    p.rect_stroke(r, radius, Stroke::new(1.0, c), StrokeKind::Inside);
}
pub fn line(p: &Painter, a: Pos2, b: Pos2, color: Color32) {
    p.line_segment([a, b], (1.0, color));
}
pub fn label(p: &Painter, at: Pos2, text: impl ToString, font: FontId, color: Color32) {
    p.text(at, Align2::LEFT_CENTER, text, font, color);
}
pub fn center(p: &Painter, at: Pos2, text: impl ToString, font: FontId, color: Color32) {
    p.text(at, Align2::CENTER_CENTER, text, font, color);
}
pub fn right(p: &Painter, at: Pos2, text: impl ToString, font: FontId, color: Color32) {
    p.text(at, Align2::RIGHT_CENTER, text, font, color);
}

pub fn setup(ctx: &Context) -> TextureHandle {
    let mut fonts = FontDefinitions::default();
    let dir = std::path::PathBuf::from(
        std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()),
    )
    .join("Fonts");
    for (name, file) in [
        ("body", "segoeui.ttf"),
        ("strong", "seguisb.ttf"),
        ("serif", "georgia.ttf"),
    ] {
        let family = if name == "body" {
            FontFamily::Proportional
        } else {
            FontFamily::Name(name.into())
        };
        let mut list = fonts.families[&FontFamily::Proportional].clone();
        if let Ok(data) = std::fs::read(dir.join(file)) {
            fonts
                .font_data
                .insert(name.into(), FontData::from_owned(data).into());
            list.insert(0, name.into());
        }
        fonts.families.insert(family, list);
    }
    // A name can contain a script that is missing from the primary typeface.
    // Load only local Windows fallbacks. One font per family is sufficient.
    for candidates in [
        ["msyh.ttc", "simsun.ttc"],
        ["malgun.ttf", "gulim.ttc"],
        ["YuGothM.ttc", "msgothic.ttc"],
    ] {
        for file in candidates {
            if let Ok(data) = std::fs::read(dir.join(file)) {
                fonts
                    .font_data
                    .insert(file.into(), FontData::from_owned(data).into());
                for family in fonts.families.values_mut() {
                    family.push(file.into());
                }
                break;
            }
        }
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(Theme::Dark);
    ctx.global_style_mut(|s| {
        s.visuals = Visuals::dark();
        s.visuals.panel_fill = BG;
        s.visuals.extreme_bg_color = INK;
        s.visuals.override_text_color = Some(TEXT);
        s.visuals.window_fill = PANEL;
        s.visuals.window_stroke = Stroke::new(1.0, BRASS);
        s.visuals.selection.bg_fill = rgb(85, 64, 41);
        s.visuals.selection.stroke = Stroke::new(1.0, GOLD);
        s.visuals.hyperlink_color = TEAL;
        for v in [
            &mut s.visuals.widgets.inactive,
            &mut s.visuals.widgets.active,
            &mut s.visuals.widgets.hovered,
        ] {
            v.corner_radius = CornerRadius::same(4);
            v.bg_stroke = Stroke::new(1.0, LINE);
            v.fg_stroke = Stroke::new(1.3, TEXT);
            v.weak_bg_fill = rgb(31, 35, 38);
            v.bg_fill = INK;
            v.expansion = 0.;
        }
        s.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, BRASS);
        s.visuals.widgets.hovered.weak_bg_fill = rgb(47, 44, 37);
        s.visuals.widgets.active.weak_bg_fill = rgb(63, 50, 33);
        s.spacing.interact_size.y = 34.;
        s.spacing.button_padding = vec2(10., 6.);
        s.spacing.item_spacing = vec2(8., 6.);
        s.text_styles.insert(TextStyle::Body, body(14.));
        s.text_styles.insert(TextStyle::Button, strong(14.));
    });
    let pixels = image::load_from_memory(include_bytes!("../../assets/eclipse.png"))
        .expect("embedded eclipse")
        .thumbnail(1920, 640)
        .into_rgba8();
    let image = egui::ColorImage::from_rgba_unmultiplied(
        [pixels.width() as usize, pixels.height() as usize],
        pixels.as_raw(),
    );
    ctx.load_texture("eclipse", image, TextureOptions::LINEAR)
}

pub fn diamond(p: &Painter, c: Pos2, r: f32, fill: Color32, border: Color32) {
    let d = vec2(0., r);
    let w = vec2(r, 0.);
    p.add(Shape::convex_polygon(
        vec![c - d, c + w, c + d, c - w],
        fill,
        Stroke::new(1.0, border),
    ));
}

pub fn crest(p: &Painter, c: Pos2, scale: f32) {
    let point = |x: f32, y: f32| c + vec2(x, y) * scale;
    let gold = Stroke::new(1.4 * scale, GOLD);
    p.circle_stroke(c, 16. * scale, (1. * scale, BRASS));
    p.circle_stroke(c, 13.3 * scale, (1. * scale, BRASS));
    for d in [-1., 1.] {
        p.add(Shape::line(
            vec![
                point(0., -23.),
                point(9. * d, -7.),
                point(21. * d, -12.),
                point(14. * d, -1.),
                point(4. * d, 15.),
                point(0., 23.),
            ],
            gold,
        ));
        p.add(Shape::line(
            vec![point(0., 15.), point(15. * d, 5.), point(19. * d, 0.)],
            gold,
        ));
        p.add(Shape::line(
            vec![point(0., -17.), point(8.5 * d, 0.), point(0., 17.)],
            gold,
        ));
    }
    let top = point(0., -12.);
    let tip = point(0., 12.);
    for (a, b, col) in [
        (top, point(-6., 0.), rgb(255, 172, 80)),
        (top, point(6., 0.), rgb(246, 102, 40)),
        (tip, point(6., 0.), rgb(126, 34, 19)),
        (tip, point(-6., 0.), rgb(201, 56, 22)),
    ] {
        p.add(Shape::convex_polygon(vec![c, a, b], col, Stroke::NONE));
    }
    p.circle_filled(point(-1., -2.), 1.8 * scale, PAPER);
}

pub fn icon(p: &Painter, page: Page, c: Pos2, color: Color32) {
    let st = Stroke::new(1.55, color);
    let path = |pts: &[(f32, f32)]| {
        p.add(Shape::line(
            pts.iter().map(|(x, y)| c + vec2(*x, *y)).collect(),
            st,
        ));
    };
    match page {
        Page::Quick => {
            path(&[
                (-9., -3.),
                (-5., -8.),
                (5., -8.),
                (9., -3.),
                (0., 9.),
                (-9., -3.),
                (9., -3.),
            ]);
            path(&[(-5., -8.), (-3., -3.), (0., 9.), (3., -3.), (5., -8.)]);
            path(&[(-3., -3.), (0., -8.), (3., -3.)]);
        }
        Page::Upgrade => {
            for s in [-1., 1.] {
                path(&[
                    (s * 8., -9.),
                    (s * 7., -4.),
                    (-s * 5., 6.),
                    (-s * 7., 4.),
                    (s * 3., -8.),
                    (s * 8., -9.),
                ]);
                path(&[(-s * 3., 8.), (-s * 9., 2.)]);
                path(&[(-s * 5., 5.), (-s * 9., 9.)]);
            }
        }
        Page::History => {
            let arc = (0..27)
                .map(|i| {
                    let a = -2.7 + i as f32 * 0.215;
                    c + vec2(a.cos(), a.sin()) * 8.
                })
                .collect();
            p.add(Shape::line(arc, st));
            path(&[(-8., -8.), (-8., -3.), (-3., -3.)]);
            path(&[(0., -5.), (0., 0.), (4., 2.)]);
        }
        Page::Uniques => {
            p.circle_stroke(c + vec2(0., 2.8), 6.5, st);
            p.circle_stroke(c + vec2(0., 3.4), 4., (1., color));
            diamond(p, c - vec2(0., 5.4), 4.3, RAIL, color);
            path(&[(-5., -3.), (-8., -7.), (-3., -6.)]);
            path(&[(5., -3.), (8., -7.), (3., -6.)]);
        }
        Page::Bases => {
            path(&[
                (-10., -3.),
                (-3., -3.),
                (-3., -6.),
                (9., -6.),
                (9., -1.),
                (4., 0.),
                (2., 3.),
                (6., 6.),
                (6., 8.),
                (-5., 8.),
                (-5., 6.),
                (-2., 3.),
                (-3., 0.),
                (-8., -1.),
                (-10., -3.),
            ]);
            path(&[(-2., -3.), (9., -3.)]);
        }
        Page::Crafting => {
            path(&[(-8., 8.), (-1., 0.), (2., 2.), (-6., 10.), (-8., 8.)]);
            path(&[(-5., -6.), (-1., -10.), (9., 0.), (5., 4.), (-5., -6.)]);
            path(&[(-9., -3.), (-8., -6.), (-5., -6.)]);
            path(&[(6., -9.), (6., -5.)]);
            path(&[(4., -7.), (8., -7.)]);
        }
        Page::Account => {
            p.circle_stroke(c + vec2(0., -5.), 4.2, st);
            path(&[
                (-9., 9.),
                (-8., 4.),
                (-4., 1.),
                (0., 3.),
                (4., 1.),
                (8., 4.),
                (9., 9.),
                (-9., 9.),
            ]);
        }
        Page::Exchange => {
            path(&[(-9., -4.), (8., -4.), (4., -8.)]);
            path(&[(9., 4.), (-8., 4.), (-4., 8.)]);
            p.circle_stroke(c, 6., (1.0, color));
            diamond(p, c, 2.4, RAIL, color);
        }
        Page::Cache => {
            for i in [0., 5.5, 11.] {
                path(&[
                    (-8., i - 6.),
                    (-8., i - 3.),
                    (-5., i - 1.),
                    (5., i - 1.),
                    (8., i - 3.),
                    (8., i - 6.),
                ]);
            }
            path(&[
                (-8., -6.),
                (-4., -8.),
                (4., -8.),
                (8., -6.),
                (4., -4.),
                (-4., -4.),
                (-8., -6.),
            ]);
        }
    }
}

pub fn pill_color(value: &str) -> Color32 {
    match value.to_lowercase().as_str() {
        "keep" | "faster" | "more life" | "more dps" | "upgrade" | "current" | "observed asks" => {
            TEAL
        }
        "review" | "requirements" | "slower" | "loses cap" | "review loss" | "hold" | "stale"
        | "check minimums" | "expired" | "older asks" | "broader" => AMBER,
        "unavailable" | "disenchant" => rgb(193, 162, 236),
        "sell" | "unique" | "ask" | "buy/sell mid" => GOLD,
        "trade avg" | "via div" | "via chaos" | "midpoint" | "asks" => TEAL,
        "estimate" | "rare" => BLUE,
        _ => MUTED,
    }
}

pub fn identify(response: &Response, label: &str) {
    response
        .ctx
        .accesskit_node_builder(response.id, |node| node.set_label(label));
}
pub fn click(ui: &mut Ui, r: Rect, id: impl std::hash::Hash + std::fmt::Debug) -> Response {
    let response = ui
        .interact(r, ui.scope_id().with(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    response
}

pub fn button(ui: &mut Ui, r: Rect, id: &str, name: &str, gold: bool, enabled: bool) -> bool {
    let response = enabled.then(|| click(ui, r, id));
    if let Some(s) = &response {
        s.widget_info(|| {
            WidgetInfo::labeled(
                Role::Button,
                true,
                match id {
                    "previous" => "Previous page",
                    "next" => "Next page",
                    "clear-notice" => "Dismiss notice",
                    "cache-rail" => "Refresh market",
                    _ => name,
                },
            )
        });
    }
    let hover = response
        .as_ref()
        .is_some_and(|s| s.hovered() || s.has_focus());
    let p = ui.painter();
    let (fill, edge, fg) = if !enabled {
        (rgb(30, 33, 35), LINE, DIM)
    } else if gold {
        (
            if hover { rgb(249, 202, 130) } else { GOLD },
            rgb(249, 213, 151),
            rgb(35, 25, 11),
        )
    } else {
        (
            if hover {
                rgb(57, 48, 35)
            } else {
                rgb(34, 32, 28)
            },
            if hover { GOLD } else { BRASS },
            GOLD,
        )
    };
    p.rect_filled(r, 4, fill);
    stroke(p, r, 4, edge);
    if gold && enabled {
        stroke(p, r.shrink(3.), 2, Color32::from_black_alpha(53));
    }
    center(p, r.center() - vec2(0., 1.), name, strong(14.5), fg);
    if response.as_ref().is_some_and(|s| s.has_focus()) {
        stroke(p, r.expand(2.), 5, TEAL);
    }
    response.is_some_and(|s| s.clicked())
}

/// egui gives Tab focus even to a clipped button. Reveal it in its own
/// scroller when focus changes, without fighting subsequent manual scrolling.
pub fn reveal_focus(ui: &Ui) {
    if let Some(id) = ui.memory(|m| m.focused())
        && let Some(control) = ui.ctx().read_response(id)
        && control.gained_focus()
        && control.layer_id == ui.layer_id()
        && ui.min_rect().contains(control.rect.center())
    {
        control.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
    }
}

/// A consistent title and dismiss control remain visible when the body scrolls.
/// Reset the height limit every frame so a short consent screen can grow into
/// a full snapshot or recovery review without inheriting the old size.
pub fn modal(
    ctx: &Context,
    id: Id,
    heading: &str,
    dismiss: Option<&str>,
    content: impl FnOnce(&mut Ui),
) -> bool {
    let area = ctx.content_rect().size();
    let width = (area.x - 74.).clamp(240., 536.);
    let height = (area.y - 78.).max(156.);
    let mut close = false;
    let popup = Modal::new(id)
        .area(
            Modal::default_area(id)
                .fade_in(false)
                .default_size(vec2(width + 44., height + 44.)),
        )
        .backdrop_color(Color32::from_black_alpha(167))
        .frame(
            Frame::new()
                .fill(PANEL)
                .stroke(Stroke::new(1., BRASS))
                .corner_radius(8)
                .inner_margin(22),
        )
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.set_max_height(height);
            ui.horizontal(|ui| {
                ui.label(RichText::new(heading).font(serif(25.)).color(PAPER));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close = ui
                        .add_enabled(dismiss.is_some(), Button::new(dismiss.unwrap_or("Close")))
                        .clicked();
                });
            });
            ui.add_space(8.);
            ui.separator();
            ui.add_space(6.);
            // High-DPI and small windows can put the final action below the fold.
            // Keep the thumb visible without requiring the pointer to enter first.
            ui.spacing_mut().scroll = egui::style::ScrollStyle {
                foreground_color: true,
                floating_allocated_width: 8.,
                ..egui::style::ScrollStyle::thin()
            };
            ScrollArea::vertical()
                .id_salt(heading)
                .max_height((height - 65.).max(100.))
                .show(ui, |ui| {
                    content(ui);
                    reveal_focus(ui);
                });
        });
    dismiss.is_some() && (close || popup.should_close())
}
pub fn section(ui: &mut Ui, title: &str, draw: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1., LINE))
        .corner_radius(6)
        .inner_margin(16)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).font(serif(21.)).color(PAPER));
            draw(ui)
        });
}

pub fn primary(text: &str) -> Button<'static> {
    Button::new(RichText::new(text).font(strong(14.)).color(INK))
        .fill(GOLD)
        .min_size(vec2(144., 35.))
}
