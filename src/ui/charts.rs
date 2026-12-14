use super::*;
use dispersion::{hedge::Book, risk::Diagnostics};
use std::f32::consts::{FRAC_PI_2, TAU};

fn area(p: &Painter, pts: &[Pos2], bottom: f32, color: Ink) {
    let mut m = Mesh::default();
    for (i, &v) in pts.iter().enumerate() {
        let n = 2 * i as u32;
        m.colored_vertex(v, color.gamma_multiply(0.16));
        m.colored_vertex(pos2(v.x, bottom), Ink::TRANSPARENT);
        if i > 0 {
            m.add_triangle(n - 2, n - 1, n);
            m.add_triangle(n - 1, n, n + 1);
        }
    }
    p.add(Shape::mesh(m));
}
fn spark(p: &Painter, r: Rect, v: &[f64], c: Ink) {
    if v.len() < 2 {
        return;
    }
    let low = v.iter().copied().fold(f64::INFINITY, f64::min);
    let high = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let path: Vec<_> = v
        .iter()
        .enumerate()
        .map(|(i, x)| {
            pos2(
                r.left() + r.width() * i as f32 / (v.len() - 1) as f32,
                r.bottom() - r.height() * ((x - low) / (high - low).max(0.001)) as f32,
            )
        })
        .collect();
    area(p, &path, r.bottom() + 2., c);
    p.line(path, Stroke::new(1.45, c));
}

impl Dashboard {
    pub(super) fn metrics(&mut self, ui: &mut Ui, s: &State, r: &Report) {
        let rects = region(ui, 111.);
        let w = (rects.width() - 3. * GAP) / 4.;
        let p = ui.painter();
        let h = &r.diag.history;
        let end = h.last().unwrap();
        let b = &r.book;
        let eligible = b.pct.abs() <= s.plan.tolerance;
        let color = if eligible { MINT } else { RED };
        let contracts = b
            .rows
            .iter()
            .map(|r| 2 * i64::from(r.qty.abs()))
            .sum::<i64>();
        for (i,(title,value,small,ink,tip)) in [
            ("Faktor-Vega / Pkt.",cash(b.residual,2),format!("{} %  ·  Ziel ±{} %",signed(b.pct,2),num(s.plan.tolerance,2)),color,
            "Rest in USD für einen zusätzlichen SPX-IV-Punkt bei den geschätzten IV-Betas. Zum Öffnen des Vega-Monitors klicken."),
            ("Implizite Korrelation",pct(end.implied),format!("30T-IV  ·  {}",short(end.date)),TEXT,
            "Gleichkorrelations-Proxy aus den letzten abgeschlossenen 30-Tage-IV-Reihen bei IB. Die ausgewählten Aktien ersetzen nur einen Teil des Index."),
            ("Realisierte Korrelation",pct(end.realized),format!("21T  ·  Abstand {}",diff(end.implied-end.realized)),TEXT,
            "Aus der Varianz des Aktienkorbs über 21 Handelstage. Abstand entspricht impliziter minus realisierter Korrelation."),
            ("Netto-Theta",cash(b.theta,0),format!("pro Tag  ·  {contracts} Kontrakte"),tonality(b.theta),
            "Summe des IB-Modell-Thetas beider Seiten in USD pro Tag, einschließlich der Stückzahlen und des Multiplikators.")
        ].into_iter().enumerate(){
            let q=rect(rects.left()+(w+GAP)*i as f32,rects.top(),w,rects.height());
            let response=hit(ui,q,&format!("Kennzahl {title}"));
            block(p,q,12,PANEL,if response.hovered(){DETAIL}else{LINE});
            let x=q.left()+if w>260.{PAD}else{15.};
            let y=q.top();
            let a=left(p,x,y+24.,title,med(13.5),MUTED);
            icon(p,pos2(a.right()+14.,y+24.),13.,Icon::Info,DIM);
            let number=left(p,x,y+56.,value,bold(if w>265.{28.}else{24.}),ink);
            left(p,x,y+88.,small,font(if w<237.{12.0}else{12.8}),if i==0{color}else{MUTED});
            let space=(q.right()-PAD-number.right()-14.).min(96.);
            if space>39.{
                let a=rect(q.right()-PAD-space,y+42.,space,28.);
                if i==0 {
                    let line=center(a.center().x,a.center().y,space,5.);
                    p.rect_filled(line,3,DETAIL);
                    p.rect_filled(line.shrink2(vec2(space*0.1,0.)),3,rgb(0x23564e));
                    let at=a.center()+vec2((b.pct/s.plan.tolerance).clamp(-1.18,1.18) as f32*space*0.4,0.);
                    p.circle(at,6.,color,Stroke::new(2.,PANEL));
                }else if i==1||i==2 {
                    let v:Vec<_>=h[h.len().saturating_sub(33)..].iter().map(|z|if i==1{z.implied}else{z.realized}).collect();
                    spark(p,a,&v,if i==1{MINT}else{LILAC});
                }
            }
            if response.on_hover_text(tip).clicked() {
                match i {
                    0 => self.open(Dialog::Adjust,s),
                    3 => self.goto(Page::Risk),
                    _ => self.open(Dialog::Model,s),
                }
            }
        }
        ui.add_space(GAP);
    }

    pub(super) fn chart(&mut self, ui: &Ui, r: Rect, d: &Diagnostics, tracking: bool) {
        let p = ui.painter();
        panel(p, r);
        let (title, tip, first, second) = if tracking {
            (
                "SPX und Aktienkorb",
                "Kumulierte Kurse ab dem ersten angezeigten Tag. Für den Aktienkorb gelten die heutigen Vega-Anteile. Kein Options-P&L.",
                "SPX",
                "Aktienkorb",
            )
        } else {
            (
                "Korrelationsverlauf",
                "Historische implizite Korrelation aus IB-IV und dem ausgewählten Teilkorb. Realisiert über 21 gemeinsame Handelstage.",
                "Implizit · 30T",
                "Realisiert · 21T",
            )
        };
        heading(ui, r, title, tip);
        let next = segments(
            ui,
            rect(r.right() - PAD - 133., r.top() + 13., 133., 31.),
            "Zeitraum",
            &["1M", "3M", "6M"],
            self.range,
        );
        if self.range != next {
            self.range = next;
            self.chart_index = None;
        }
        let n = [21, 63, 126][self.range];
        let h = &d.history[d.history.len().saturating_sub(n)..];
        if h.len() < 2 {
            return;
        }
        let mut low = f64::INFINITY;
        let mut high = f64::NEG_INFINITY;
        let values: Vec<_> = h
            .iter()
            .map(|v| {
                let (a, b) = if tracking {
                    (
                        (1. + v.index_ret) / (1. + h[0].index_ret) - 1.,
                        (1. + v.basket_ret) / (1. + h[0].basket_ret) - 1.,
                    )
                } else {
                    (v.implied, v.realized)
                };
                low = low.min(a).min(b);
                high = high.max(a).max(b);
                [a, b]
            })
            .collect();
        let size = (high - low).max(0.005);
        let step = [
            0.0005, 0.001, 0.002, 0.005, 0.01, 0.02, 0.025, 0.05, 0.10, 0.20, 0.25, 0.5, 1.0, 2.,
            5., 10., 20., 50., 100.,
        ]
        .into_iter()
        .find(|v| 6.5 * v >= size)
        .unwrap_or(size / 6.);
        low = (low / step - 0.10).floor() * step;
        high = (high / step + 0.12).ceil() * step;
        let plot = Rect::from_min_max(
            pos2(r.left() + PAD + 7., r.top() + 93.),
            pos2(r.right() - PAD - 53., r.bottom() - 42.),
        );
        let x = |i: usize| plot.left() + plot.width() * i as f32 / (h.len() - 1) as f32;
        let y = |v: f64| plot.bottom() - plot.height() * ((v - low) / (high - low)) as f32;
        let response = ui
            .interact(
                plot.expand(6.),
                ui.make_persistent_id("Verlauf"),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(CursorIcon::Crosshair);
        if response.clicked() {
            response.request_focus();
        }
        let hovered = response
            .hover_pos()
            .or(response.interact_pointer_pos())
            .map(|pt| {
                ((h.len() - 1) as f32 * ((pt.x - plot.left()) / plot.width()).clamp(0., 1.)).round()
                    as usize
            });
        if let Some(i) = hovered {
            self.chart_index = Some(i);
        }
        if response.has_focus() {
            if ui.input(|k| k.key_pressed(Key::ArrowLeft)) {
                self.chart_index = Some(self.chart_index.unwrap_or(h.len() - 1).saturating_sub(1));
            }
            if ui.input(|k| k.key_pressed(Key::ArrowRight)) {
                self.chart_index = Some((self.chart_index.unwrap_or(0) + 1).min(h.len() - 1));
            }
        } else if hovered.is_none() {
            self.chart_index = None;
        }
        let cursor = self.chart_index.unwrap_or(h.len() - 1).min(h.len() - 1);
        let mut lx = r.left() + PAD;
        for (label, col, k) in [(first, MINT, 0), (second, LILAC, 1)] {
            dot(p, lx + 4., r.top() + 62., col);
            let q = left(p, lx + 16., r.top() + 62., label, font(13.), MUTED);
            lx = left(
                p,
                q.right() + 8.,
                r.top() + 62.,
                pct(values[cursor][k]),
                bold(13.5),
                BODY,
            )
            .right()
                + 26.;
        }
        if lx < r.right() - 106. {
            right(
                p,
                r.right() - PAD,
                r.top() + 62.,
                date(h[cursor].date),
                med(12.5),
                if self.chart_index.is_some() {
                    TEXT
                } else {
                    DIM
                },
            );
        }
        let ticks = ((high - low) / step).round() as usize;
        for i in 0..=ticks.min(12) {
            let t = low + i as f64 * step;
            let y = y(t);
            let col = if t.abs() < 1e-10 { DETAIL } else { LINE };
            let mut j = plot.left();
            while j < plot.right() {
                p.line_segment(
                    [pos2(j, y), pos2((j + 3.).min(plot.right()), y)],
                    Stroke::new(1., col),
                );
                j += 7.;
            }
            right(
                p,
                r.right() - PAD,
                y,
                percent(
                    t * 100.,
                    if step < 0.01 || (step * 100.).fract() > 0.1 {
                        1
                    } else {
                        0
                    },
                ),
                font(12.),
                MUTED,
            );
        }
        let count = (plot.width() / 104.).floor().clamp(4., 8.) as usize;
        for j in 0..=count {
            let i = (j * (h.len() - 1) + count / 2) / count;
            let align = if j == 0 {
                Align2::LEFT_CENTER
            } else if j == count {
                Align2::RIGHT_CENTER
            } else {
                Align2::CENTER_CENTER
            };
            p.text(
                pos2(x(i), plot.bottom() + 23.),
                align,
                short(h[i].date),
                font(12.),
                MUTED,
            );
        }
        if self.chart_index.is_some() {
            p.line_segment(
                [pos2(x(cursor), plot.top()), pos2(x(cursor), plot.bottom())],
                Stroke::new(1., DIM),
            );
        }
        for (j, c) in [(0, MINT), (1, LILAC)] {
            let points: Vec<_> = values
                .iter()
                .enumerate()
                .map(|(i, v)| pos2(x(i), y(v[j])))
                .collect();
            if j == 0 {
                area(p, &points, plot.bottom(), c);
            }
            let at = points[cursor];
            p.line(points, Stroke::new(1.9, c));
            p.circle(at, 4.6, c, Stroke::new(1.6, PANEL));
        }
    }

    pub(super) fn allocation(&mut self, ui: &Ui, r: Rect, b: &Book, d: &Diagnostics, s: &State) {
        let p = ui.painter();
        panel(p, r);
        heading(
            ui,
            r,
            "Korbgewichtung",
            "Anteil am absoluten Aktien-Vega nach Stückelung. Die Zielwerte stammen aus der Anpassung an den SPX.",
        );
        if button(
            ui,
            rect(r.right() - 116., r.top() + 13., 105., 30.),
            "Korbwahl",
            Icon::Right,
            Ghost,
        ) {
            self.goto(Page::Selection);
        }
        let stocks = &b.rows[1..];
        let w = r.width();
        let radius = ((w - 174.) * 0.46).clamp(64., (r.height() - 120.) * 0.5);
        let legend_x = (r.left() + PAD + radius * 2. + 22.).min(r.right() - 155.);
        let at = pos2((r.left() + PAD + legend_x - 19.) * 0.5, r.center().y + 1.);
        let radius = radius.min(at.x - r.left() - PAD + 1.);
        let ring = Rect::from_center_size(at, Vec2::splat(2. * radius + 8.));
        let resp = hit(ui, ring, "Gewichte im Kreis");
        let delta = resp.hover_pos().map(|v| v - at);
        let mut hover = None;
        let mut additional = 0.;
        let line_height = (r.height() - 121.) / 6.;
        let top = at.y - 2.5 * line_height;
        for i in 0..6 {
            let (name, value, color) = if i == 5 {
                additional = stocks[i..].iter().map(|x| x.weight).sum();
                (format!("Weitere {}", stocks.len() - 5), additional, DIM)
            } else {
                (stocks[i].symbol.clone(), stocks[i].weight, STOCK[i])
            };
            let y = top + line_height * i as f32;
            let a = rect(
                legend_x - 6.,
                y - line_height / 2.,
                r.right() - legend_x - PAD + 11.,
                line_height,
            );
            let resp = hit(ui, a, &format!("Gewicht {name}"));
            if resp.hovered() {
                p.rect_filled(a, 5, INSET);
                hover = Some(i);
            }
            if resp.clicked() {
                if i < 5 {
                    self.inspected = name.clone();
                    self.open(Dialog::Detail, s);
                } else {
                    self.goto(Page::Selection);
                }
            }
            dot(p, legend_x + 5., y, color);
            left(p, legend_x + 18., y, name, bold(13.), TEXT);
            right(p, r.right() - PAD, y, pct(value), font(13.), BODY);
        }
        let mut angle = 0.;
        let mut picked = None;
        for (i, stock) in stocks.iter().enumerate() {
            let stop = angle + stock.weight as f32 * TAU;
            let under = delta.is_some_and(|v| {
                let t = (v.angle() + FRAC_PI_2).rem_euclid(TAU);
                (radius * 0.70..=radius + 3.).contains(&v.length()) && t >= angle && t < stop
            });
            if under {
                picked = Some(i);
            }
            let thick = radius * 0.238;
            let on = under || hover == Some(i) || hover == Some(5) && i >= 5;
            let mid = radius - thick / 2. + if on { 2. } else { 0. };
            let len = ((stop - angle) * 42.).ceil().max(3.) as usize;
            let points = (0..=len)
                .map(|k| {
                    let a =
                        angle - FRAC_PI_2 + 0.011 + (stop - angle - 0.022) * k as f32 / len as f32;
                    at + Vec2::angled(a) * mid
                })
                .collect();
            p.line(points, Stroke::new(thick, STOCK[i]));
            angle = stop;
        }
        if resp.clicked() {
            if let Some(i) = picked {
                self.inspected = stocks[i].symbol.clone();
                self.open(Dialog::Detail, s);
            } else {
                self.goto(Page::Selection);
            }
        }
        let (title, sub, tone) = if let Some(i) = picked.or(hover.filter(|&i| i < 5)) {
            (stocks[i].symbol.clone(), pct(stocks[i].weight), STOCK[i])
        } else if hover == Some(5) {
            ("Rest".into(), pct(additional), BODY)
        } else {
            (stocks.len().to_string(), "Aktien".into(), TEXT)
        };
        middle(
            p,
            center(at.x, at.y - 9., 100., 30.),
            &title,
            bold(if title.len() >= 4 { 18. } else { 27. }),
            tone,
        );
        middle(
            p,
            center(at.x, at.y + 16., 100., 20.),
            sub,
            font(13.),
            MUTED,
        );
        hline(p, r.left() + PAD, r.right() - PAD, r.bottom() - 48.);
        kv(
            p,
            row(r, r.height() - 48., 48.),
            "SPX-Korrelation · 20T",
            num(d.tracking, 3),
            TEXT,
        );
    }
}

/// Up to 60 successful packets, spaced by observation. Separation at every
/// interruption prevents the line from implying values across a feed gap.
pub(super) fn monitor(ui: &mut Ui, s: &State) {
    let v = &s.readings;
    if v.is_empty() {
        return;
    }
    let card = region(ui, 218.);
    let p = ui.painter();
    block(p, card, 9, BAR, LINE);
    let bounds = card.shrink2(vec2(16., 12.));
    let tol = s.plan.tolerance;
    let outside = v.iter().filter(|o| o.pct.abs() > tol).count();
    let extreme = v.iter().map(|o| o.pct.abs()).fold(0., f64::max);
    left(
        p,
        bounds.left(),
        bounds.top() + 10.,
        format!("{} Kurspakete   ·   {} außerhalb", v.len(), outside),
        med(13.5),
        if outside > 0 { AMBER } else { BODY },
    );
    right(
        p,
        bounds.right(),
        bounds.top() + 10.,
        format!("Größter Betrag   {}", percent(extreme, 3)),
        font(13.),
        MUTED,
    );
    let plot = rect(
        bounds.left() + 3.,
        bounds.top() + 37.,
        bounds.width() - 89.,
        bounds.height() - 67.,
    );
    let span = tol.max(extreme) * 1.15;
    let y = |pct: f64| plot.center().y - plot.height() * 0.5 * (pct / span) as f32;
    let x = |i: usize| {
        if v.len() == 1 {
            plot.center().x
        } else {
            plot.left() + plot.width() * i as f32 / (v.len() - 1) as f32
        }
    };
    let band = Rect::from_min_max(pos2(plot.left(), y(tol)), pos2(plot.right(), y(-tol)));
    p.rect_filled(band, 0, rgb(0x12322f));
    for level in [-1., 0., 1.] {
        let a = level * if extreme > tol * 2. { extreme } else { tol };
        hline(p, plot.left(), plot.right(), y(a));
        right(
            p,
            bounds.right(),
            y(a),
            format!("{} %", signed(a, 2)),
            font(12.),
            if level == 0. {
                MUTED
            } else if extreme > tol * 2. {
                BODY
            } else {
                MINT
            },
        );
    }
    let hover = ui.interact(
        plot.expand(4.),
        ui.make_persistent_id("vega-drift"),
        Sense::hover(),
    );
    let selected = hover.hover_pos().map(|point| {
        let f = ((point.x - plot.left()) / plot.width()).clamp(0., 1.);
        (f * (v.len() - 1) as f32).round() as usize
    });
    let mut prev = None;
    for (i, o) in v.iter().enumerate() {
        let point = pos2(x(i), y(o.pct));
        let color = if o.pct.abs() > tol { RED } else { MINT };
        if let Some(a) = prev
            && !o.gap
        {
            p.line_segment([a, point], Stroke::new(1.6, BLUE));
        }
        let hot = selected == Some(i);
        p.circle_filled(point, if hot { 5. } else { 2.8 }, color);
        if hot {
            hover.clone().on_hover_text(format!(
                "{} Uhr\n{} je Punkt   ·   {} %",
                when(o.time),
                cash(o.usd, 2),
                signed(o.pct, 3)
            ));
        }
        prev = Some(point);
    }
    let label_y = bounds.bottom() - 7.;
    left(
        p,
        bounds.left(),
        label_y,
        timestamp(v[0].time, "%d.%m.  %H:%M:%S"),
        font(12.),
        MUTED,
    );
    middle(
        p,
        center(bounds.center().x - 25., label_y, 200., 15.),
        "Messfolge   ·   Zielband in Grün",
        font(12.),
        MUTED,
    );
    if v.len() > 1 {
        right(
            p,
            plot.right(),
            label_y,
            timestamp(v.back().unwrap().time, "%d.%m.  %H:%M:%S"),
            font(12.),
            MUTED,
        );
    }
    ui.add_space(12.);
}
