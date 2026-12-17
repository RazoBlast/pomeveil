use super::{Action, Card, Frame, Kind, Rect};
use crate::ancs::{
    paint::{self, SCALE, text},
    protocol::{Banner, CALL, Choice},
};
use gtk::cairo::{Context, Format, ImageSurface, LinearGradient};
use std::f64::consts::{PI, TAU};

fn rounded(c: &Context, w: f64, h: f64, r: f64) {
    c.new_sub_path();
    for (i, (x, y)) in [(w - r, r), (w - r, h - r), (r, h - r), (r, r)]
        .into_iter()
        .enumerate()
    {
        let end = i as f64 * PI / 2.;
        c.arc(x, y, r, end - PI / 2., end);
    }
    c.close_path();
}
fn controls(c: &Context, playing: bool, keys: [bool; 3]) -> Result<(), gtk::cairo::Error> {
    for (i, enabled) in keys.iter().enumerate() {
        let x = 306. + i as f64 * 41.;
        c.set_source_rgba(1., 1., 1., if i == 1 { 0.96 } else { 0.1 });
        c.arc(x, 41., 18., 0., TAU);
        c.fill()?;
        let ink = if i == 1 { 0. } else { 1. };
        c.set_source_rgba(ink, ink, ink, if *enabled { 1. } else { 0.32 });
        if i == 1 && playing {
            c.rectangle(x - 6., 34., 4., 14.);
            c.rectangle(x + 2., 34., 4., 14.);
        } else {
            let d = if i == 0 { -1. } else { 1. };
            c.move_to(x - 5. * d, 34.);
            c.line_to(x + 6. * d, 41.);
            c.line_to(x - 5. * d, 48.);
            c.close_path();
            if i != 1 {
                c.rectangle(x + 6. * d, 34., 2. * d, 14.);
            }
        }
        c.fill()?;
    }
    Ok(())
}

impl Frame {
    pub(crate) fn legacy(b: Banner) -> Self {
        Self::standalone(Card {
            id: 0,
            title: b.title.clone(),
            detail: b.detail.clone(),
            kind: Kind::Notification(b),
            progress: None,
        })
    }
    pub(super) fn standalone(card: Card) -> Self {
        Self {
            vertical: false,
            start: Rect::default(),
            card,
            rect: Rect {
                x: 16,
                y: 14,
                w: 424,
                h: 82,
            },
            output: String::new(),
            expanded: true,
            animate: false,
            legacy: true,
            art: None,
            translucent: false,
        }
    }
    pub fn pulsing(&self) -> bool {
        self.animate
            && ((!self.expanded && matches!(self.card.kind, Kind::Music(true, _)))
                || matches!(&self.card.kind,Kind::Assistant(d) if d.busy))
    }
    fn bar(&self, i: usize, value: f64) -> f64 {
        if !self.pulsing() {
            return value;
        }
        let phase = gtk::glib::monotonic_time() as f64 / 1_000_000.;
        let i = i as f64;
        3. + (value + 2.) * (0.5 + 0.5 * (phase * (5.5 + i * 0.64) + i * 1.7).sin())
    }
    pub fn changing_level(&self) -> bool {
        self.animate
            && matches!(self.card.kind,Kind::Level(t) if t.moving(std::time::Instant::now()))
    }
    pub fn reveal(&self) -> f64 {
        if self.animate
            && let Some(art) = &self.art
        {
            let t = (art.loaded.elapsed().as_secs_f64() / 0.24).min(1.);
            return 1. - (1. - t).powi(3);
        }
        1.
    }
    fn artwork(&self, c: &Context, x: f64, y: f64, side: f64) -> Result<bool, gtk::cairo::Error> {
        use gtk::gdk::prelude::GdkCairoContextExt;
        let Some(art) = &self.art else {
            return Ok(false);
        };
        c.save()?;
        let opacity = self.reveal();
        let side = side * (0.85 + 0.15 * opacity);
        c.translate(x - side / 2., y - side / 2.);
        rounded(c, side, side, side * 0.23);
        c.clip();
        c.scale(side / 320., side / 320.);
        c.set_source_pixbuf(&art.pixbuf(), 0., 0.);
        c.source().set_filter(gtk::cairo::Filter::Good);
        c.paint_with_alpha(opacity)?;
        c.restore()?;
        Ok(true)
    }
    pub fn dragging(&self) -> bool {
        matches!(self.card.kind, Kind::Position)
    }
    pub fn hit(&self, x: f64, y: f64) -> Option<Action> {
        let card = &self.card;
        if matches!(card.kind, Kind::Launcher | Kind::Assistant(_)) {
            return Some(Action::Assistant);
        }
        if matches!(card.kind, Kind::Level(_)) {
            return Some(Action::Dismiss(card.id));
        }
        if self.dragging() {
            return None;
        }
        if self.vertical && self.expanded {
            return self.side_hit(x * 208. / self.rect.w as f64, y * 264. / self.rect.h as f64);
        }
        let x = x * 424. / self.rect.w as f64;
        let y = y * 82. / self.rect.h as f64;
        if self.expanded {
            match &card.kind {
                Kind::Notification(b) => {
                    return crate::ancs::overlay::hit(b.event, x, y)
                        .map(|c| Action::Notification(b.event, c));
                }
                Kind::Music(_, keys) if x >= 285. && (19.0..64.).contains(&y) => {
                    let i = ((x - 285.) / 41.) as usize;
                    return keys
                        .get(i)
                        .copied()
                        .filter(|v| *v)
                        .map(|_| Action::Media(card.id, i as u8));
                }
                _ if x > 380. && !matches!(card.kind, Kind::Music(..)) => {
                    return Some(Action::Dismiss(card.id));
                }
                _ => {}
            }
        }
        Some(Action::Toggle(card.id))
    }
    pub fn render(
        &self,
        hover: Option<Action>,
        w: i32,
        h: i32,
    ) -> Result<ImageSurface, gtk::cairo::Error> {
        let card = &self.card;
        let choice = match hover {
            Some(Action::Notification(_, c)) => Some(c),
            _ => None,
        };
        if self.legacy
            && let Kind::Notification(b) = &card.kind
        {
            return paint::render(b, choice);
        }
        let image = ImageSurface::create(Format::ARgb32, w * SCALE, h * SCALE)?;
        let c = Context::new(&image)?;
        if let Kind::Assistant(d) = &card.kind {
            c.scale(
                (w * SCALE) as f64 / self.rect.w as f64,
                (h * SCALE) as f64 / self.rect.h as f64,
            );
            crate::aira::visual::paint(
                &c,
                self.rect.w as f64,
                self.rect.h as f64,
                d,
                self.animate,
                false,
                self.translucent,
            )?;
            return Ok(image);
        }
        if matches!(card.kind, Kind::Launcher) {
            c.scale((w * SCALE) as f64 / 40., (h * SCALE) as f64 / 40.);
            crate::aira::visual::launcher(&c, hover == Some(Action::Assistant))?;
            return Ok(image);
        }
        let (width, height) = if self.vertical {
            if self.expanded {
                (208., 264.)
            } else {
                (38., 148.)
            }
        } else if self.expanded {
            (424., 82.)
        } else {
            (180., 36.)
        };
        c.scale((w * SCALE) as f64 / width, (h * SCALE) as f64 / height);
        rounded(&c, width, height, if self.expanded { 29. } else { 18. });
        if matches!(card.kind, Kind::Level(_)) {
            c.push_group();
        }
        let bg = LinearGradient::new(0., 0., 0., height);
        bg.add_color_stop_rgba(
            0.,
            0.085,
            0.085,
            0.095,
            if self.translucent { 0.84 } else { 1. },
        );
        bg.add_color_stop_rgba(1., 0., 0., 0., if self.translucent { 0.93 } else { 1. });
        c.set_source(&bg)?;
        c.fill_preserve()?;
        c.set_source_rgba(1., 1., 1., 0.28);
        c.set_line_width(1.5);
        c.stroke()?;
        if let Kind::Level(t) = card.kind {
            let now = std::time::Instant::now();
            let fill = if self.animate {
                t.fill(now)
            } else {
                f64::from(card.progress.unwrap_or(0)) / 100.
            };
            level(&c, self.vertical, t.meter, card, fill)?;
            c.pop_group_to_source()?;
            c.paint_with_alpha(if self.animate { t.opacity(now) } else { 1. })?;
            return Ok(image);
        }
        if !self.vertical
            && let Kind::Notification(b) = &card.kind
        {
            paint::contents(&c, b, choice)?;
            return Ok(image);
        }
        let (symbol, secondary) = match &card.kind {
            Kind::Notification(b) if b.event.category == CALL => ("☎", "Incoming call"),
            Kind::Notification(b) => ("•", b.app.as_str()),
            Kind::Music(_, _) => ("♫", "iPhone"),
            Kind::Connection => ("↔", "Connection"),
            Kind::Battery => ("ϟ", "Battery"),
            Kind::Calendar => ("◷", "Calendar"),
            Kind::File => ("⇅", "File transfer"),
            Kind::Position => ("✥", ""),
            _ => ("P", "Pomeveil"),
        };
        c.set_source_rgb(1., 1., 1.);
        if self.vertical {
            self.side(&c, symbol, secondary, hover)?;
        } else if !self.expanded {
            if !self.artwork(&c, 20., 18., 26.)? {
                text(&c, symbol, (9., 18., 22), 16., true, true);
            }
            text(&c, &card.title, (36., 18., 119), 13., true, false);
            if let Kind::Music(true, _) = card.kind {
                for (i, v) in [7., 14., 10., 5.].into_iter().enumerate() {
                    let v = self.bar(i, v);
                    c.rectangle(155. + i as f64 * 4., 18. - v / 2., 2., v);
                }
                c.fill()?;
            } else {
                c.arc(162., 18., 2.5, 0., TAU);
                c.fill()?;
            }
        } else {
            c.set_source_rgb(0.15, 0.15, 0.17);
            c.arc(43., 41., 24., 0., TAU);
            c.fill()?;
            c.set_source_rgb(1., 1., 1.);
            if !self.artwork(&c, 43., 41., 56.)? {
                text(&c, symbol, (21., 41., 44), 26., true, true);
            }
            let music = matches!(card.kind, Kind::Music(..));
            let len = if music { 193 } else { 293 };
            text(&c, &card.title, (81., 29., len), 17., true, false);
            c.set_source_rgb(0.74, 0.74, 0.77);
            text(
                &c,
                if card.detail.is_empty() {
                    secondary
                } else {
                    &card.detail
                },
                (81., 51., len),
                14.,
                false,
                false,
            );
            if let Some(v) = card.progress {
                c.set_source_rgb(0.22, 0.22, 0.24);
                c.rectangle(81., 67., len as f64, 2.5);
                c.fill()?;
                c.set_source_rgb(1., 1., 1.);
                c.rectangle(81., 67., len as f64 * f64::from(v) / 100., 2.5);
                c.fill()?;
            }
            if let Kind::Music(playing, keys) = card.kind {
                controls(&c, playing, keys)?
            } else {
                text(&c, "×", (378., 41., 30), 21., false, true);
            }
        }
        Ok(image)
    }
}

fn choices(b: &Banner) -> [Choice; 2] {
    match (
        b.event.allows(Choice::Accept),
        b.event.allows(Choice::Decline),
    ) {
        (true, true) => [Choice::Accept, Choice::Decline],
        (true, false) => [Choice::Accept, Choice::Hide],
        (false, true) => [Choice::Decline, Choice::Hide],
        _ => [Choice::Hide, Choice::Hide],
    }
}
impl Frame {
    fn side_hit(&self, x: f64, y: f64) -> Option<Action> {
        let id = self.card.id;
        match &self.card.kind {
            Kind::Notification(b) => {
                if x >= 164. && y <= 44. {
                    return Some(Action::Notification(b.event, Choice::Hide));
                }
                if b.event.category == CALL && (18.0..190.).contains(&x) {
                    let index = if (166.0..204.).contains(&y) {
                        0
                    } else if (212.0..250.).contains(&y) {
                        1
                    } else {
                        return None;
                    };
                    return Some(Action::Notification(b.event, choices(b)[index]));
                }
                None
            }
            Kind::Music(_, keys) if (194.0..234.).contains(&y) && (43.0..165.).contains(&x) => {
                let i = ((x - 43.) / 41.) as usize;
                keys[i].then_some(Action::Media(id, i as u8))
            }
            _ if x >= 164. && y <= 44. => Some(Action::Dismiss(id)),
            _ => Some(Action::Toggle(id)),
        }
    }
    fn side(
        &self,
        c: &Context,
        symbol: &str,
        secondary: &str,
        hover: Option<Action>,
    ) -> Result<(), gtk::cairo::Error> {
        let card = &self.card;
        if !self.expanded {
            if !self.artwork(c, 19., 22., 26.)? {
                text(c, symbol, (1., 22., 36), 20., true, true);
            }
            for (i, v) in [7., 16., 11., 20., 12., 8.].into_iter().enumerate() {
                let v = self.bar(i, v);
                let y = 56. + i as f64 * 7.;
                c.set_source_rgba(1., 1., 1., 0.45 + 0.09 * i as f64);
                c.rectangle(19. - v / 2., y, v, 2.5);
                c.fill()?;
            }
            c.arc(19., 126., 3., 0., TAU);
            c.fill()?;
            return Ok(());
        }
        text(c, "×", (164., 23., 32), 20., false, true);
        c.set_source_rgb(0.14, 0.14, 0.16);
        c.arc(104., 48., 29., 0., TAU);
        c.fill()?;
        c.set_source_rgb(1., 1., 1.);
        if !self.artwork(c, 104., 48., 66.)? {
            text(c, symbol, (72., 48., 64), 27., true, true);
        }
        text(c, &card.title, (12., 104., 184), 18., true, true);
        c.set_source_rgb(0.75, 0.75, 0.78);
        text(
            c,
            if card.detail.is_empty() {
                secondary
            } else {
                &card.detail
            },
            (12., 131., 184),
            14.,
            false,
            true,
        );
        if let Kind::Notification(b) = &card.kind
            && b.event.category == CALL
        {
            for (i, choice) in choices(b).iter().enumerate() {
                if i == 1 && choices(b)[0] == Choice::Hide {
                    break;
                }
                c.save()?;
                c.translate(18., 166. + 46. * i as f64);
                let (caption, r, g, blue) = match choice {
                    Choice::Accept => (b.accept.as_str(), 0.56, 1., 0.83),
                    Choice::Decline => (b.decline.as_str(), 1., 0.55, 0.6),
                    Choice::Hide => ("Hide", 1., 1., 1.),
                };
                rounded(c, 172., 38., 19.);
                c.set_source_rgba(
                    r,
                    g,
                    blue,
                    if hover == Some(Action::Notification(b.event, *choice)) {
                        0.26
                    } else {
                        0.12
                    },
                );
                c.fill()?;
                c.set_source_rgb(r, g, blue);
                text(c, caption, (6., 19., 160), 15., true, true);
                c.restore()?;
            }
            return Ok(());
        }
        if let Some(v) = card.progress {
            c.set_source_rgb(0.23, 0.23, 0.25);
            c.rectangle(24., 166., 160., 3.);
            c.fill()?;
            c.set_source_rgb(1., 1., 1.);
            c.rectangle(24., 166., 1.6 * f64::from(v), 3.);
            c.fill()?;
        }
        if let Kind::Music(playing, keys) = card.kind {
            c.translate(-243., 173.);
            controls(c, playing, keys)?;
        } else {
            text(c, secondary, (10., 208., 188), 13., true, true);
        }
        Ok(())
    }
}

fn level(
    c: &Context,
    vertical: bool,
    meter: super::levels::Meter,
    card: &Card,
    value: f64,
) -> Result<(), gtk::cairo::Error> {
    use super::levels::Meter;

    c.save()?;
    if vertical {
        c.translate(19., 20.);
    } else {
        c.translate(22., 18.);
    }
    c.set_line_width(1.7);
    c.set_line_cap(gtk::cairo::LineCap::Round);
    c.set_source_rgb(1., 1., 1.);
    match meter {
        Meter::Brightness => {
            c.arc(0., 0., 4.5, 0., TAU);
            c.fill()?;
            for _ in 0..8 {
                c.move_to(7., 0.);
                c.line_to(9., 0.);
                c.rotate(PI / 4.);
            }
            c.stroke()?;
        }
        Meter::Volume(muted) => {
            c.move_to(-9., -3.);
            for (x, y) in [(-5., -3.), (-0.5, -7.), (-0.5, 7.), (-5., 3.), (-9., 3.)] {
                c.line_to(x, y);
            }
            c.close_path();
            c.fill()?;
            if muted {
                for y in [-2.5, 2.5] {
                    c.move_to(3., y);
                    c.line_to(8., -y);
                }
            } else if value > 0. {
                c.arc(-1., 0., 5., -0.62, 0.62);
                if value > 0.45 {
                    c.new_sub_path();
                    c.arc(-1., 0., 9., -0.68, 0.68);
                }
            }
            c.stroke()?;
        }
    }
    c.restore()?;
    c.save()?;
    if vertical {
        c.translate(19., 112.);
        c.rotate(-PI / 2.);
    } else {
        c.translate(42., 18.);
    }
    let length = if vertical { 72. } else { 82. };
    c.set_line_width(5.);
    c.set_line_cap(gtk::cairo::LineCap::Round);
    for (fraction, alpha) in [(1., 0.24), (value, 1.)] {
        if fraction > 0. {
            c.set_source_rgba(1., 1., 1., alpha);
            c.move_to(0., 0.);
            c.line_to(length * fraction, 0.);
            c.stroke()?;
        }
    }
    c.restore()?;
    c.set_source_rgb(1., 1., 1.);
    if vertical {
        text(c, &card.title, (1., 130., 36), 11., true, true);
    } else {
        text(c, &card.title, (132., 18., 40), 13., true, true);
    }
    Ok(())
}
