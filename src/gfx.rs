//! Light 2D drawing: anti-aliased shapes (tiny-skia) + text with the Windows Segoe UI fonts.
use ab_glyph::{point, Font, FontRef, PxScale, ScaleFont};
use tiny_skia::{Color, FillRule, FilterQuality, Paint, Path, PathBuilder, Pixmap, PixmapPaint, Stroke, Transform};

pub type Rgb = (u8, u8, u8);

pub fn hex(s: &str) -> Rgb {
    let v = u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap_or(0);
    let c = (((v >> 16) & 255) as u8, ((v >> 8) & 255) as u8, (v & 255) as u8);
    let t = crate::theme::th();
    if !t.light {
        return c;
    }
    // light theme: fixed bright colours (temperatures, speeds, alerts…) are darkened
    // to stay readable; the theme's own colours do not change.
    if [t.island, t.panel, t.text, t.muted, t.dim, t.border, "#FFFFFF", "#000000"].iter().any(|p| p.eq_ignore_ascii_case(s)) {
        return c;
    }
    let lum = (0.2126 * c.0 as f32 + 0.7152 * c.1 as f32 + 0.0722 * c.2 as f32) / 255.0;
    if lum <= 0.5 {
        return c;
    }
    let k = 0.45 / lum;
    ((c.0 as f32 * k) as u8, (c.1 as f32 * k) as u8, (c.2 as f32 * k) as u8)
}

pub struct Fonts {
    regular: FontRef<'static>,
    bold: FontRef<'static>,
    symbol: FontRef<'static>,
    icons: Option<FontRef<'static>>,
}

impl Fonts {
    pub fn load() -> Option<Fonts> {
        let dir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        // fonts are read on demand by ab_glyph: only the file size stays in memory
        let rd = |n: &str| -> Option<FontRef<'static>> {
            let b = std::fs::read(format!("{}\\Fonts\\{}", dir, n)).ok()?;
            FontRef::try_from_slice(Box::leak(b.into_boxed_slice())).ok()
        };
        let icons = rd("SegoeIcons.ttf").or_else(|| rd("segmdl2.ttf"));
        Some(Fonts { regular: rd("segoeui.ttf")?, bold: rd("segoeuib.ttf")?, symbol: rd("seguisym.ttf")?, icons })
    }

    fn pick(&self, bold: bool, c: char) -> &FontRef<'static> {
        if ('\u{E000}'..='\u{F8FF}').contains(&c) {
            if let Some(i) = &self.icons {
                return i;
            }
        }
        let f = if bold { &self.bold } else { &self.regular };
        if f.glyph_id(c).0 != 0 {
            f
        } else if self.symbol.glyph_id(c).0 != 0 {
            &self.symbol
        } else {
            f
        }
    }
}

/// em size in pixels -> ab_glyph scale (which works in ascent+descent height)
fn scale_of(f: &FontRef<'static>, px: f32) -> PxScale {
    PxScale::from(px * f.height_unscaled() / f.units_per_em().unwrap_or(2048.0))
}

#[derive(Clone, Copy)]
pub enum Align {
    Left,
    Center,
    Right,
}

pub struct Canvas<'a> {
    pub pm: Pixmap,
    f: &'a Fonts,
    pub ox: f32,
    pub oy: f32,
}

fn rrect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let k = 0.552_284_7 * r;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

fn paint(c: Rgb, a: f32) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(Color::from_rgba8(c.0, c.1, c.2, (a.clamp(0.0, 1.0) * 255.0) as u8));
    p.anti_alias = true;
    p
}

impl<'a> Canvas<'a> {
    pub fn new(w: u32, h: u32, f: &'a Fonts) -> Self {
        Canvas { pm: Pixmap::new(w, h).expect("pixmap"), f, ox: 0.0, oy: 0.0 }
    }

    pub fn fill_rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgb, a: f32) {
        let (x, y) = (x + self.ox, y + self.oy);
        if let Some(p) = rrect(x, y, w, h, r) {
            self.pm.fill_path(&p, &paint(c, a), FillRule::Winding, Transform::identity(), None);
        }
    }

    pub fn stroke_rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgb, a: f32, width: f32) {
        let (x, y) = (x + self.ox, y + self.oy);
        if let Some(p) = rrect(x + width / 2.0, y + width / 2.0, w - width, h - width, r) {
            let s = Stroke { width, ..Stroke::default() };
            self.pm.stroke_path(&p, &paint(c, a), &s, Transform::identity(), None);
        }
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, c: Rgb, a: f32) {
        let (cx, cy) = (cx + self.ox, cy + self.oy);
        if let Some(p) = PathBuilder::from_circle(cx, cy, r) {
            self.pm.fill_path(&p, &paint(c, a), FillRule::Winding, Transform::identity(), None);
        }
    }

    pub fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, c: Rgb, a: f32, width: f32) {
        let (x1, y1, x2, y2) = (x1 + self.ox, y1 + self.oy, x2 + self.ox, y2 + self.oy);
        let mut pb = PathBuilder::new();
        pb.move_to(x1, y1);
        pb.line_to(x2, y2);
        if let Some(p) = pb.finish() {
            let s = Stroke { width, ..Stroke::default() };
            self.pm.stroke_path(&p, &paint(c, a), &s, Transform::identity(), None);
        }
    }

    pub fn polyline(&mut self, pts: &[(f32, f32)], c: Rgb, a: f32, width: f32) {
        let mut pb = PathBuilder::new();
        for (i, (x, y)) in pts.iter().enumerate() {
            let (x, y) = (x + self.ox, y + self.oy);
            if i == 0 {
                pb.move_to(x, y);
            } else {
                pb.line_to(x, y);
            }
        }
        if let Some(p) = pb.finish() {
            let s = Stroke { width, line_cap: tiny_skia::LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Stroke::default() };
            self.pm.stroke_path(&p, &paint(c, a), &s, Transform::identity(), None);
        }
    }

    pub fn fill_poly(&mut self, pts: &[(f32, f32)], c: Rgb, a: f32) {
        let mut pb = PathBuilder::new();
        for (i, (x, y)) in pts.iter().enumerate() {
            let (x, y) = (x + self.ox, y + self.oy);
            if i == 0 {
                pb.move_to(x, y);
            } else {
                pb.line_to(x, y);
            }
        }
        pb.close();
        if let Some(p) = pb.finish() {
            self.pm.fill_path(&p, &paint(c, a), FillRule::Winding, Transform::identity(), None);
        }
    }

    pub fn measure(&self, s: &str, px: f32, bold: bool) -> f32 {
        s.chars()
            .map(|ch| {
                let f = self.f.pick(bold, ch);
                f.as_scaled(scale_of(f, px)).h_advance(f.glyph_id(ch))
            })
            .sum()
    }

    fn line_metrics(&self, px: f32, bold: bool) -> (f32, f32) {
        let f = if bold { &self.f.bold } else { &self.f.regular };
        let sf = f.as_scaled(scale_of(f, px));
        (sf.ascent(), sf.descent())
    }

    fn put(&mut self, x: i32, y: i32, cov: f32, c: Rgb) {
        let (w, h) = (self.pm.width() as i32, self.pm.height() as i32);
        if x < 0 || y < 0 || x >= w || y >= h || cov <= 0.0 {
            return;
        }
        let a = cov.powf(0.8).min(1.0);
        let inv = 1.0 - a;
        let i = ((y * w + x) * 4) as usize;
        let d = self.pm.data_mut();
        d[i] = (c.0 as f32 * a + d[i] as f32 * inv) as u8;
        d[i + 1] = (c.1 as f32 * a + d[i + 1] as f32 * inv) as u8;
        d[i + 2] = (c.2 as f32 * a + d[i + 2] as f32 * inv) as u8;
        d[i + 3] = (255.0 * a + d[i + 3] as f32 * inv) as u8;
    }

    /// Draws an icon (premultiplied RGBA image) scaled into a square of `size` pixels.
    pub fn icon(&mut self, src: &Pixmap, x: f32, y: f32, size: f32) {
        let s = size / src.width() as f32;
        let paint = PixmapPaint { quality: FilterQuality::Bilinear, ..PixmapPaint::default() };
        self.pm.draw_pixmap(0, 0, src.as_ref(), &paint, Transform::from_row(s, 0.0, 0.0, s, x + self.ox, y + self.oy), None);
    }

    /// Image scaled into a rounded rectangle.
    pub fn image_rrect(&mut self, src: &Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let (x, y) = (x + self.ox, y + self.oy);
        let s = (w / src.width() as f32).max(h / src.height() as f32);
        let (dw, dh) = (src.width() as f32 * s, src.height() as f32 * s);
        let tr = Transform::from_row(s, 0.0, 0.0, s, x + (w - dw) / 2.0, y + (h - dh) / 2.0);
        let pat = tiny_skia::Pattern::new(src.as_ref(), tiny_skia::SpreadMode::Pad, FilterQuality::Bicubic, 1.0, tr);
        let mut p = Paint::default();
        p.shader = pat;
        p.anti_alias = true;
        if let Some(path) = rrect(x, y, w, h, r) {
            self.pm.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
        }
    }

    /// Draws text on a baseline; returns the drawn width.
    pub fn text(&mut self, s: &str, px: f32, bold: bool, c: Rgb, x: f32, baseline: f32) -> f32 {
        let fonts = self.f;
        let (x, baseline) = (x + self.ox, baseline + self.oy);
        let mut pen = x;
        for ch in s.chars() {
            let f = fonts.pick(bold, ch);
            let sc = scale_of(f, px);
            let id = f.glyph_id(ch);
            if let Some(og) = f.outline_glyph(id.with_scale_and_position(sc, point(pen, baseline))) {
                let b = og.px_bounds();
                let (bx, by) = (b.min.x as i32, b.min.y as i32);
                og.draw(|gx, gy, cov| self.put(bx + gx as i32, by + gy as i32, cov, c));
            }
            pen += f.as_scaled(sc).h_advance(id);
        }
        pen - x
    }

    pub fn fit(&self, s: &str, px: f32, bold: bool, maxw: f32) -> String {
        if self.measure(s, px, bold) <= maxw {
            return s.to_string();
        }
        let mut t: String = s.to_string();
        while !t.is_empty() {
            t.pop();
            let cand = format!("{}\u{2026}", t.trim_end());
            if self.measure(&cand, px, bold) <= maxw {
                return cand;
            }
        }
        String::new()
    }

    /// Text vertically centered in a rectangle, cut with "..." if too long.
    pub fn text_box(&mut self, s: &str, px: f32, bold: bool, c: Rgb, x: f32, y: f32, w: f32, h: f32, al: Align) {
        let s = self.fit(s, px, bold, w);
        let tw = self.measure(&s, px, bold);
        let (asc, desc) = self.line_metrics(px, bold);
        let by = y + (h - (asc - desc)) / 2.0 + asc;
        let bx = match al {
            Align::Left => x,
            Align::Center => x + (w - tw) / 2.0,
            Align::Right => x + w - tw,
        };
        self.text(&s, px, bold, c, bx, by);
    }
}
