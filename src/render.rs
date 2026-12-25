//! Drawing a State onto a pixmap: translucent dim, outlines, label badges, grid. No Wayland in here.

use crate::state::{COLS, Mode, ROWS, SUB, State};
use fontdue::{Font, FontSettings};
use tiny_skia::{Color, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};

const YELLOW: (f32, f32, f32) = (1.0, 0.85, 0.2);

pub struct Fonts {
    font: Font,
}

impl Fonts {
    /// The system's bold monospace font, found with fontconfig or a few well-known paths.
    pub fn load() -> Result<Fonts, String> {
        let mut candidates: Vec<String> = vec![];
        if let Ok(out) = std::process::Command::new("fc-match")
            .args(["-f", "%{file}", "monospace:bold"])
            .output()
        {
            candidates.push(String::from_utf8_lossy(&out.stdout).trim().to_string());
        }
        for p in [
            "/usr/share/fonts/TTF/DejaVuSansMono-Bold.ttf",
            "/usr/share/fonts/dejavu/DejaVuSansMono-Bold.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf",
            "/usr/share/fonts/liberation/LiberationMono-Bold.ttf",
            "/usr/share/fonts/noto/NotoSansMono-Bold.ttf",
        ] {
            candidates.push(p.to_string());
        }
        for path in candidates.iter().filter(|p| !p.is_empty()) {
            if let Ok(bytes) = std::fs::read(path)
                && let Ok(font) = Font::from_bytes(bytes, FontSettings::default())
            {
                return Ok(Fonts { font });
            }
        }
        Err("no monospace font found (install ttf-dejavu)".into())
    }

    pub fn from_bytes(bytes: Vec<u8>) -> Result<Fonts, String> {
        Font::from_bytes(bytes, FontSettings::default())
            .map(|font| Fonts { font })
            .map_err(|e| e.to_string())
    }

    pub fn text_width(&self, size: f32, text: &str) -> f32 {
        text.chars()
            .map(|c| self.font.metrics(c, size).advance_width)
            .sum()
    }

    /// Height of a capital letter: the text's ink height for the short labels used here.
    pub fn cap_height(&self, size: f32) -> f32 {
        self.font.metrics('H', size).height as f32
    }

    /// Draw `text` with its left edge at `x` and baseline at `y`.
    pub fn draw(
        &self,
        pm: &mut Pixmap,
        size: f32,
        (x, y): (f32, f32),
        text: &str,
        rgb: (f32, f32, f32),
        alpha: f32,
    ) {
        let (pw, ph) = (pm.width() as i32, pm.height() as i32);
        let data = pm.data_mut();
        let mut pen = x;
        for c in text.chars() {
            let (m, cov) = self.font.rasterize(c, size);
            let gx = (pen + m.xmin as f32).round() as i32;
            let gy = (y - m.ymin as f32 - m.height as f32).round() as i32;
            for row in 0..m.height as i32 {
                for col in 0..m.width as i32 {
                    let (px, py) = (gx + col, gy + row);
                    if px < 0 || py < 0 || px >= pw || py >= ph {
                        continue;
                    }
                    let a = cov[(row * m.width as i32 + col) as usize] as f32 / 255.0 * alpha;
                    if a <= 0.0 {
                        continue;
                    }
                    let i = ((py * pw + px) * 4) as usize;
                    let inv = 1.0 - a;
                    let blend = |src: f32, dst: u8| {
                        ((src * a * 255.0) + dst as f32 * inv)
                            .round()
                            .clamp(0.0, 255.0) as u8
                    };
                    data[i] = blend(rgb.0, data[i]);
                    data[i + 1] = blend(rgb.1, data[i + 1]);
                    data[i + 2] = blend(rgb.2, data[i + 2]);
                    data[i + 3] = ((a * 255.0) + data[i + 3] as f32 * inv)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                }
            }
            pen += m.advance_width;
        }
    }
}

fn paint(rgb: (f32, f32, f32), a: f32) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(Color::from_rgba(rgb.0, rgb.1, rgb.2, a).unwrap());
    p.anti_alias = true;
    p
}

fn fill_rect(pm: &mut Pixmap, r: [f32; 4], rgb: (f32, f32, f32), a: f32) {
    if let Some(rect) = Rect::from_xywh(r[0], r[1], r[2].max(0.01), r[3].max(0.01)) {
        pm.fill_rect(rect, &paint(rgb, a), Transform::identity(), None);
    }
}

fn stroke_rect(pm: &mut Pixmap, r: [f32; 4], rgb: (f32, f32, f32), a: f32, width: f32) {
    if let Some(rect) = Rect::from_xywh(r[0], r[1], r[2].max(0.01), r[3].max(0.01)) {
        let path = PathBuilder::from_rect(rect);
        let stroke = Stroke {
            width,
            ..Stroke::default()
        };
        pm.stroke_path(&path, &paint(rgb, a), &stroke, Transform::identity(), None);
    }
}

/// A dark box with yellow text, as the label of one target.
fn badge(pm: &mut Pixmap, fonts: &Fonts, size: f32, text: &str, x: f32, y: f32) {
    let (w, h) = (
        fonts.text_width(size, text) + 8.0,
        fonts.cap_height(size) + 8.0,
    );
    fill_rect(pm, [x, y, w, h], (0.1, 0.1, 0.1), 0.85);
    fonts.draw(
        pm,
        size,
        (x + 4.0, y + 4.0 + fonts.cap_height(size)),
        text,
        YELLOW,
        1.0,
    );
}

fn f(r: [f64; 4]) -> [f32; 4] {
    [r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32]
}

fn draw_targets(pm: &mut Pixmap, fonts: &Fonts, st: &State) {
    let size = match st.mode {
        Mode::Words => 11.0,
        Mode::Scroll => 24.0,
        _ => 13.0,
    };
    let off = if st.mode == Mode::Scroll { 10.0 } else { 0.0 }; // sections are big: keep their label off the edge
    for (i, t) in st.targets.as_ref().into_iter().flatten().enumerate() {
        let r = f(t.rect);
        if Some(i) == st.start {
            fill_rect(pm, r, YELLOW, 0.45);
        }
        if t.label.starts_with(&st.typed) {
            stroke_rect(pm, r, YELLOW, 0.6, 1.0);
            badge(pm, fonts, size, &t.label, r[0] + off, r[1] + off);
        }
    }
}

fn draw_grid(pm: &mut Pixmap, fonts: &Fonts, st: &State) {
    let [x0, y0, w, h] = f(st.rect);
    if !st.refine {
        let (cw, ch) = (w / COLS.len() as f32, h / ROWS.len() as f32);
        let size = cw.min(ch) * 0.3;
        for (i, c) in COLS.chars().enumerate() {
            for (j, r) in ROWS.chars().enumerate() {
                let label = format!("{c}{r}");
                let dim = !st.typed.is_empty() && !label.starts_with(&st.typed);
                let (x, y) = (x0 + i as f32 * cw, y0 + j as f32 * ch);
                stroke_rect(
                    pm,
                    [x, y, cw, ch],
                    (1.0, 1.0, 1.0),
                    if dim { 0.12 } else { 0.5 },
                    2.0,
                );
                if !dim {
                    let (bw, bh) = (
                        fonts.text_width(size, &label) + 8.0,
                        fonts.cap_height(size) + 8.0,
                    );
                    badge(
                        pm,
                        fonts,
                        size,
                        &label,
                        x + cw / 2.0 - bw / 2.0,
                        y + ch / 2.0 - bh / 2.0,
                    );
                }
            }
        }
        return;
    }
    stroke_rect(pm, [x0, y0, w, h], YELLOW, 0.9, 2.0);
    let size = (w.min(h) / 9.0).max(10.0);
    for (j, row) in SUB.iter().enumerate() {
        for (i, k) in row.chars().enumerate() {
            let (cx, cy) = (
                x0 + (i as f32 + 0.5) * w / 3.0,
                y0 + (j as f32 + 0.5) * h / 3.0,
            );
            stroke_rect(
                pm,
                [
                    x0 + i as f32 * w / 3.0,
                    y0 + j as f32 * h / 3.0,
                    w / 3.0,
                    h / 3.0,
                ],
                (1.0, 1.0, 1.0),
                0.5,
                1.0,
            );
            let text = k.to_string();
            fonts.draw(
                pm,
                size,
                (
                    cx - fonts.text_width(size, &text) / 2.0,
                    cy + fonts.cap_height(size) / 2.0,
                ),
                &text,
                YELLOW,
                1.0,
            );
        }
    }
}

/// Draw the whole overlay for `st` onto `pm` (which starts out empty).
pub fn draw(pm: &mut Pixmap, fonts: &Fonts, st: &State) {
    let dim = if st.targets.is_some() { 0.15 } else { 0.25 };
    pm.fill(Color::from_rgba(0.0, 0.0, 0.0, dim).unwrap());
    if st.targets.is_some() {
        draw_targets(pm, fonts, st);
    } else {
        draw_grid(pm, fonts, st);
    }
}

/// tiny-skia keeps premultiplied RGBA; wl_shm's Argb8888 is premultiplied BGRA bytes on little-endian.
pub fn to_argb8888(pm: &Pixmap, out: &mut [u8]) {
    let (src, _) = pm.data().as_chunks::<4>();
    let (dst, _) = out.as_chunks_mut::<4>();
    for (s, d) in src.iter().zip(dst.iter_mut()) {
        *d = [s[2], s[1], s[0], s[3]];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Item;
    use crate::state::tests::session;

    fn fonts() -> Option<Fonts> {
        let f = Fonts::load();
        if f.is_err() {
            eprintln!("skipped: no monospace font installed");
        }
        f.ok()
    }

    /// Pixels that are clearly yellow (premultiplied: red and green high, blue low relative to them).
    fn yellowish(pm: &Pixmap) -> usize {
        pm.pixels()
            .iter()
            .filter(|p| p.red() > 120 && p.green() > 100 && (p.blue() as u32) * 2 < p.red() as u32)
            .count()
    }

    /// Set HINTS_TEST_PNG_DIR to also write what the tests draw, for looking at.
    fn save(pm: &Pixmap, name: &str) {
        if let Ok(dir) = std::env::var("HINTS_TEST_PNG_DIR") {
            pm.save_png(std::path::Path::new(&dir).join(format!("{name}.png")))
                .unwrap();
        }
    }

    #[test]
    fn labels_are_drawn_as_yellow_text_on_dark_badges() {
        let Some(fonts) = fonts() else { return };
        let (st, _) = session(
            Mode::Links,
            Some(vec![Item {
                rect: [20.0, 20.0, 100.0, 30.0],
                text: None,
            }]),
            "",
        );
        let mut pm = Pixmap::new(200, 100).unwrap();
        draw(&mut pm, &fonts, &st);
        save(&pm, "links");
        assert!(yellowish(&pm) > 20, "no yellow label text was drawn");
        // the badge behind the label is dark and mostly opaque
        let p = pm.pixel(22, 22).unwrap();
        assert!(p.alpha() > 180 && p.red() < 60, "{p:?}");
    }

    #[test]
    fn typed_prefix_hides_labels_that_do_not_match() {
        let Some(fonts) = fonts() else { return };
        let items: Vec<Item> = (0..2)
            .map(|i| Item {
                rect: [10.0 + 100.0 * i as f64, 10.0, 60.0, 30.0],
                text: None,
            })
            .collect();
        let (mut st, _) = session(Mode::Links, Some(items), "");
        let (mut before, mut after) =
            (Pixmap::new(240, 60).unwrap(), Pixmap::new(240, 60).unwrap());
        draw(&mut before, &fonts, &st);
        st.typed = "a".into();
        draw(&mut after, &fonts, &st);
        // the second target ("s") loses its label and outline when only "a" matches
        let right = |pm: &Pixmap| {
            (100..200)
                .flat_map(|x| (0..60).map(move |y| (x, y)))
                .filter(|&(x, y)| pm.pixel(x, y).unwrap().alpha() > 100)
                .count()
        };
        assert!(right(&before) > right(&after));
    }

    #[test]
    fn grid_draws_a_cell_label_for_every_cell() {
        let Some(fonts) = fonts() else { return };
        let (st, _) = session(Mode::Grid, None, "");
        let mut pm = Pixmap::new(1000, 800).unwrap();
        draw(&mut pm, &fonts, &st);
        save(&pm, "grid");
        assert!(yellowish(&pm) > 14 * 8 * 10);
    }

    #[test]
    fn argb_conversion_swaps_red_and_blue() {
        let mut pm = Pixmap::new(1, 1).unwrap();
        pm.fill(Color::from_rgba8(10, 20, 30, 255));
        let mut out = [0u8; 4];
        to_argb8888(&pm, &mut out);
        assert_eq!(out, [30, 20, 10, 255]);
    }
}
