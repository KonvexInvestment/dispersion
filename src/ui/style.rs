//! Small, shared visual vocabulary for the native desk.
use super::fmt::num;
use eframe::egui::*;

pub type Ink = Color32;
pub const fn rgb(v: u32) -> Ink {
    Ink::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
pub const BG: Ink = rgb(0x0b1017);
pub const BAR: Ink = rgb(0x0f151e);
pub const PANEL: Ink = rgb(0x121a24);
pub const INSET: Ink = rgb(0x18222f);
pub const LINE: Ink = rgb(0x283546);
pub const DETAIL: Ink = rgb(0x36465b);
pub const TEXT: Ink = rgb(0xf1f5fa);
pub const BODY: Ink = rgb(0xd0dcea);
pub const MUTED: Ink = rgb(0x97aac0);
pub const DIM: Ink = rgb(0x7488a1);
pub const MINT: Ink = rgb(0x46dfbd);
pub const LILAC: Ink = rgb(0xaa9bff);
pub const RED: Ink = rgb(0xff8292);
pub const AMBER: Ink = rgb(0xf5bd6a);
pub const BLUE: Ink = rgb(0x85b8ff);
pub const GAP: f32 = 14.;
pub const PAD: f32 = 19.;
pub const STOCK: [Ink; 15] = [
    MINT,
    rgb(0x788eff),
    rgb(0xb498ff),
    rgb(0xf6b662),
    rgb(0xed819f),
    rgb(0x58bbef),
    rgb(0x76cda3),
    rgb(0xd69cdd),
    rgb(0xe4cf82),
    rgb(0x7299be),
    rgb(0xee9469),
    rgb(0xbcdf8f),
    rgb(0x5bafba),
    rgb(0xc0b9f4),
    rgb(0xc47c8d),
];
pub fn tonality(x: f64) -> Ink {
    if x > 0. {
        MINT
    } else if x < 0. {
        RED
    } else {
        BODY
    }
}
pub fn mix(x: Ink, y: Ink, t: f32) -> Ink {
    let a = x.to_array();
    let b = y.to_array();
    let v = |i: usize| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t.clamp(0., 1.)) as u8;
    Ink::from_rgb(v(0), v(1), v(2))
}
pub fn font(s: f32) -> FontId {
    FontId::proportional(s)
}
pub fn bold(s: f32) -> FontId {
    FontId::new(s, FontFamily::Name("Strong".into()))
}
pub fn med(s: f32) -> FontId {
    FontId::new(s, FontFamily::Name("Medium".into()))
}
pub fn setup(ctx: &Context) {
    let mut defs = FontDefinitions::default();
    let fallback = defs.families[&FontFamily::Proportional].clone();
    let source = std::fs::read("/System/Library/Fonts/SFNS.ttf")
        .ok()
        .map(FontData::from_owned);
    for (name, weight, family) in [
        ("Regular", 420., FontFamily::Proportional),
        ("Medium", 525., FontFamily::Name("Medium".into())),
        ("Strong", 630., FontFamily::Name("Strong".into())),
    ] {
        let mut chain = fallback.clone();
        if let Some(mut f) = source.clone() {
            f.tweak.coords.push(b"wght", weight);
            defs.font_data.insert(name.into(), f.into());
            chain.insert(0, name.into());
        }
        defs.families.insert(family, chain);
    }
    ctx.set_fonts(defs);
    ctx.set_theme(Theme::Dark);
    ctx.global_style_mut(|s| {
        s.visuals = Visuals::dark();
        s.visuals.panel_fill = BG;
        s.visuals.window_fill = INSET;
        s.visuals.faint_bg_color = PANEL;
        s.visuals.extreme_bg_color = BG;
        s.visuals.override_text_color = Some(BODY);
        s.visuals.selection.bg_fill = rgb(0x246659);
        s.visuals.selection.stroke = Stroke::new(1.5, MINT);
        s.visuals.window_stroke = Stroke::new(1., DETAIL);
        s.visuals.widgets.inactive.bg_fill = INSET;
        s.visuals.widgets.inactive.weak_bg_fill = INSET;
        s.visuals.widgets.inactive.bg_stroke = Stroke::new(1., DETAIL);
        s.visuals.widgets.hovered.bg_fill = LINE;
        s.visuals.widgets.hovered.weak_bg_fill = LINE;
        s.visuals.widgets.hovered.bg_stroke = Stroke::new(1., MINT);
        s.visuals.widgets.active.bg_stroke = Stroke::new(1., MINT);
        s.visuals.hyperlink_color = MINT;
        s.spacing.item_spacing = vec2(8., 0.);
        s.spacing.interact_size.y = 30.;
        s.spacing.button_padding = vec2(10., 6.);
        s.text_styles.insert(TextStyle::Body, font(14.));
        s.text_styles.insert(TextStyle::Button, med(14.));
        s.text_styles.insert(TextStyle::Monospace, font(14.));
        s.interaction.tooltip_delay = 0.30;
    });
}
pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
pub fn center(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_center_size(pos2(x, y), vec2(w, h))
}
pub fn region(ui: &mut Ui, h: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover())
        .0
}
pub fn panels(r: Rect, f: f32) -> (Rect, Rect) {
    let w = ((r.width() - GAP) * f).floor();
    (
        rect(r.left(), r.top(), w, r.height()),
        rect(r.left() + w + GAP, r.top(), r.width() - w - GAP, r.height()),
    )
}
pub fn row(r: Rect, top: f32, height: f32) -> Rect {
    rect(r.left(), r.top() + top, r.width(), height)
}
pub fn block(p: &Painter, r: Rect, radius: u8, fill: Ink, border: Ink) {
    p.rect(r, radius, fill, Stroke::new(1., border), StrokeKind::Inside);
}
pub fn panel(p: &Painter, r: Rect) {
    block(p, r, 12, PANEL, LINE)
}
pub fn hline(p: &Painter, x: f32, end: f32, y: f32) {
    p.line_segment([pos2(x, y), pos2(end, y)], Stroke::new(1., LINE));
}
pub fn line(p: &Painter, r: Rect, y: f32) {
    hline(p, r.left() + 1., r.right() - 1., y)
}
pub fn left(p: &Painter, x: f32, y: f32, t: impl ToString, f: FontId, c: Ink) -> Rect {
    p.text(pos2(x, y), Align2::LEFT_CENTER, t, f, c)
}
pub fn right(p: &Painter, x: f32, y: f32, t: impl ToString, f: FontId, c: Ink) -> Rect {
    p.text(pos2(x, y), Align2::RIGHT_CENTER, t, f, c)
}
pub fn middle(p: &Painter, r: Rect, t: impl ToString, f: FontId, c: Ink) {
    p.text(r.center(), Align2::CENTER_CENTER, t, f, c);
}
pub fn wrap(p: &Painter, at: Pos2, w: f32, t: impl ToString, f: FontId, c: Ink) -> f32 {
    let g = p.layout(t.to_string(), f, c, w);
    let h = g.size().y;
    p.galley(at, g, c);
    h
}
pub fn width(p: &Painter, t: &str, f: FontId) -> f32 {
    p.layout_no_wrap(t.into(), f, TEXT).size().x
}
pub fn fit_left(p: &Painter, r: Rect, t: &str, mut f: FontId, c: Ink) {
    let w = width(p, t, f.clone());
    if w > r.width() {
        f.size = (f.size * r.width() / w).max(10.);
    }
    left(&p.with_clip_rect(r), r.left(), r.center().y, t, f, c);
}
pub fn pill(p: &Painter, x: f32, y: f32, t: impl ToString, c: Ink) -> Rect {
    let s = t.to_string();
    let r = rect(x, y - 10.5, width(p, &s, bold(11.5)) + 15., 21.);
    p.rect_filled(r, 5, mix(PANEL, c, 0.12));
    middle(p, r, s, bold(11.5), c);
    r
}
pub fn dot(p: &Painter, x: f32, y: f32, c: Ink) {
    p.circle_filled(pos2(x, y), 4., c);
}
pub fn kv(p: &Painter, r: Rect, k: &str, v: impl ToString, c: Ink) {
    let x = r.left() + PAD;
    let v = right(p, r.right() - PAD, r.center().y, v, med(14.), c);
    fit_left(
        p,
        rect(x, r.top(), (v.left() - 12. - x).max(5.), r.height()),
        k,
        font(13.5),
        MUTED,
    );
}
pub fn pairs(p: &Painter, r: Rect, y: f32, height: f32, items: &[(&str, String, Ink)]) {
    for (i, (k, v, c)) in items.iter().enumerate() {
        let b = row(r, y + i as f32 * height, height);
        if i > 0 {
            hline(p, b.left() + PAD, b.right() - PAD, b.top());
        }
        kv(p, b, k, v, *c);
    }
}
pub fn hit(ui: &Ui, r: Rect, id: &str) -> Response {
    let resp = ui
        .interact(r, ui.make_persistent_id(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, id));
    if resp.has_focus() {
        ui.painter()
            .rect_stroke(r.expand(1.), 6, Stroke::new(1.5, MINT), StrokeKind::Outside);
    }
    #[cfg(feature = "qa")]
    super::qa::register(ui, r, id);
    resp
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    None,
    Home,
    Layers,
    Pnl,
    Pulse,
    Data,
    Scan,
    Tune,
    Download,
    Right,
    Info,
    Close,
    Check,
    Lock,
    Calendar,
    Search,
    Next,
}
pub fn icon(p: &Painter, at: Pos2, size: f32, kind: Icon, c: Ink) {
    let q = size / 20.;
    let pt = |a: f32, b: f32| at + vec2(a - 10., b - 10.) * q;
    let stroke = Stroke::new((1.65 * q).max(1.), c);
    let path = |a: &[(f32, f32)]| {
        p.line(a.iter().map(|(x, y)| pt(*x, *y)).collect(), stroke);
    };
    let circle = |x, y, d| {
        p.circle_stroke(pt(x, y), d * q, stroke);
    };
    match kind {
        Icon::None => (),
        Icon::Pnl => {
            path(&[(1.5, 2.), (1.5, 18.), (19., 18.)]);
            path(&[(4., 13.), (8.5, 8.), (12., 11.), (18., 3.5)]);
            path(&[(13., 3.5), (18., 3.5), (18., 8.5)]);
        }
        Icon::Home => {
            for x in [2., 11.5] {
                for y in [2., 11.5] {
                    p.rect_stroke(
                        Rect::from_min_size(pt(x, y), Vec2::splat(q * 6.5)),
                        1,
                        stroke,
                        StrokeKind::Middle,
                    );
                }
            }
        }
        Icon::Layers => {
            path(&[(1., 6.), (10., 1.5), (19., 6.), (10., 10.5), (1., 6.)]);
            for y in [10., 14.] {
                path(&[(1., y), (10., y + 4.5), (19., y)]);
            }
        }
        Icon::Pulse => path(&[
            (0., 10.),
            (5., 10.),
            (8., 2.),
            (12., 18.),
            (15., 10.),
            (20., 10.),
        ]),
        Icon::Data => {
            for y in [4., 10., 16.] {
                let start = if y == 4. { -20 } else { 0 };
                p.line(
                    (start..=20)
                        .map(|i| {
                            let a = i as f32 * std::f32::consts::PI / 20.;
                            pt(10. + 7. * a.cos(), y + 2.6 * a.sin())
                        })
                        .collect(),
                    stroke,
                );
            }
            for x in [3., 17.] {
                path(&[(x, 4.), (x, 16.)]);
            }
        }
        Icon::Scan => {
            for sign in [1., -1.] {
                p.line(
                    (0..=18)
                        .map(|i| {
                            let a = 0.19 + i as f32 * 2.35 / 18.;
                            pt(10. + 7.4 * sign * a.cos(), 10. + 7.4 * sign * a.sin())
                        })
                        .collect(),
                    stroke,
                );
                path(&[
                    (10. - 6.1 * sign, 10. + 0.7 * sign),
                    (10. - 6.1 * sign, 10. + 4.4 * sign),
                    (10. - 2.1 * sign, 10. + 4.4 * sign),
                ]);
            }
        }
        Icon::Tune => {
            for (x, y) in [(6., 5.5), (14., 14.5)] {
                path(&[(1., y), (x - 2., y)]);
                circle(x, y, 2.);
                path(&[(x + 2., y), (19., y)]);
            }
        }
        Icon::Download => {
            path(&[(10., 1.), (10., 13.)]);
            path(&[(5., 8.), (10., 13.), (15., 8.)]);
            path(&[(2., 13.), (2., 18.), (18., 18.), (18., 13.)]);
        }
        Icon::Right => {
            path(&[(2., 10.), (18., 10.)]);
            path(&[(12., 4.), (18., 10.), (12., 16.)]);
        }
        Icon::Next => path(&[(7., 4.), (13., 10.), (7., 16.)]),
        Icon::Info => {
            circle(10., 10., 8.5);
            path(&[(10., 9.), (10., 14.)]);
            p.circle_filled(pt(10., 6.), q * 1.1, c);
        }
        Icon::Close => {
            path(&[(4., 4.), (16., 16.)]);
            path(&[(4., 16.), (16., 4.)]);
        }
        Icon::Check => path(&[(2., 10.), (8., 16.), (18., 4.)]),
        Icon::Lock => {
            p.rect_stroke(
                Rect::from_min_max(pt(3., 9.), pt(17., 18.)),
                2,
                stroke,
                StrokeKind::Middle,
            );
            path(&[
                (6., 9.),
                (6., 5.),
                (8., 2.5),
                (12., 2.5),
                (14., 5.),
                (14., 9.),
            ]);
        }
        Icon::Calendar => {
            p.rect_stroke(
                Rect::from_min_max(pt(2., 4.), pt(18., 18.)),
                2,
                stroke,
                StrokeKind::Middle,
            );
            path(&[(2., 8.), (18., 8.)]);
            for x in [6., 14.] {
                path(&[(x, 1.), (x, 6.)]);
            }
        }
        Icon::Search => {
            circle(8., 8., 6.);
            path(&[(12., 12.), (18., 18.)]);
        }
    }
}
pub fn logo(p: &Painter, origin: Pos2, size: f32) {
    let draw = |points: &[(f32, f32)], ink| {
        p.add(Shape::convex_polygon(
            points
                .iter()
                .map(|(x, y)| origin + vec2(*x, *y) * (size / 36.))
                .collect(),
            ink,
            Stroke::NONE,
        ));
    };
    draw(&[(1., 26.), (13., 5.), (21., 5.), (9., 26.)], MINT);
    draw(&[(11., 31.), (26., 5.), (34., 5.), (19., 31.)], MINT);
    draw(
        &[(24., 31.), (31., 19.), (35., 26.), (32., 31.)],
        rgb(0x93fae2),
    );
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonStyle {
    Primary,
    Quiet,
    Ghost,
    Off,
}
pub use ButtonStyle::{Ghost, Off, Primary, Quiet};
pub fn button(ui: &Ui, r: Rect, label: &str, i: Icon, b: ButtonStyle) -> bool {
    button_id(ui, r, label, label, i, b)
}
pub fn button_id(ui: &Ui, r: Rect, id: &str, label: &str, i: Icon, b: ButtonStyle) -> bool {
    let p = ui.painter();
    let resp = (b != Off).then(|| hit(ui, r, id));
    let hover = resp.as_ref().is_some_and(|x| x.hovered());
    let fg = match b {
        Primary => BG,
        Quiet => TEXT,
        Ghost => {
            if hover {
                TEXT
            } else {
                MINT
            }
        }
        Off => DIM,
    };
    let (fill, stroke) = match b {
        Primary => {
            let v = if hover { rgb(0x72ecd2) } else { MINT };
            (v, v)
        }
        Quiet => (
            if hover { LINE } else { INSET },
            if hover { DIM } else { DETAIL },
        ),
        Off => (INSET, LINE),
        Ghost => (Ink::TRANSPARENT, Ink::TRANSPARENT),
    };
    if b != Ghost {
        block(p, r, 7, fill, stroke);
    }
    let f = if b == Ghost {
        med(13.)
    } else if r.height() < 33. {
        bold(12.5)
    } else {
        bold(14.)
    };
    let slot = if i == Icon::None { 0. } else { 22. };
    let w = width(p, label, f.clone()) + slot;
    let x = r.center().x - w * 0.5;
    let y = r.center().y;
    if i != Icon::None {
        icon(p, pos2(x + 7., y), 15., i, fg);
    }
    left(p, x + slot, y, label, f, fg);
    resp.is_some_and(|x| x.clicked())
}
pub fn segments(ui: &Ui, r: Rect, id: &str, opts: &[&str], value: usize) -> usize {
    let p = ui.painter();
    block(p, r, 7, BG, LINE);
    let n = opts.len() as f32;
    let w = (r.width() - 6.) / n;
    let mut next = value;
    for (k, name) in opts.iter().enumerate() {
        let rect = rect(
            r.left() + 3. + w * k as f32,
            r.top() + 3.,
            w,
            r.height() - 6.,
        );
        let resp = hit(ui, rect, &format!("{id}-{name}"));
        let selected = k == value;
        if resp.clicked() {
            next = k;
        }
        if selected || resp.hovered() {
            p.rect_filled(rect, 5, if selected { LINE } else { INSET });
        }
        middle(
            p,
            rect,
            name,
            med(12.5),
            if selected { TEXT } else { MUTED },
        );
    }
    next
}
pub fn heading(ui: &Ui, r: Rect, title: &str, hint: &str) -> f32 {
    let q = left(
        ui.painter(),
        r.left() + PAD,
        r.top() + 28.,
        title,
        bold(17.),
        TEXT,
    );
    if !hint.is_empty() {
        let c = q.right_center() + vec2(17., 0.);
        let resp = ui.interact(
            Rect::from_center_size(c, Vec2::splat(21.)),
            ui.make_persistent_id(("hint", title)),
            Sense::hover(),
        );
        icon(
            ui.painter(),
            c,
            14.,
            Icon::Info,
            if resp.hovered() { MINT } else { DIM },
        );
        resp.on_hover_text(hint);
        c.x + 11.
    } else {
        q.right()
    }
}
pub fn progress(ui: &Ui, r: Rect, done: usize, total: usize) {
    let f = if total > 0 {
        done as f32 / total as f32
    } else {
        0.
    };
    let p = ui.painter();
    p.rect_filled(r, 4, LINE);
    let a = if total > 0 {
        rect(r.left(), r.top(), f.clamp(0., 1.) * r.width(), r.height())
    } else {
        let t = ui.input(|s| s.time * 3.).sin() as f32;
        rect(
            r.left() + r.width() * (0.375 + t * 0.375),
            r.top(),
            r.width() * 0.25,
            r.height(),
        )
    };
    if a.width() > 0. {
        p.rect_filled(a, 4, MINT);
    }
}
pub fn diff(x: f64) -> String {
    format!("{}{} Pp.", if x > 0. { "+" } else { "" }, num(100. * x, 1))
}
