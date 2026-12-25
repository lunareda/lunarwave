// SPDX-License-Identifier: GPL-3.0-or-later
//! Pictures of the app's main views without a screen or graphics card: the window is run
//! frame by frame and egui's triangles are filled in software.
//!
//! `cargo run -p ferrosignal-app --example screenshots -- [OUT_DIR]` (default `target/screenshots`).

use std::collections::HashMap;
use std::error::Error;
use std::path::{Path, PathBuf};

use egui::epaint::{ImageData, Primitive, Vertex};
use egui::{Color32, Pos2, RawInput, Rect, TextureId, Vec2};
use ferrosignal_app::settings::{AppTheme, Settings};
use ferrosignal_app::viewer::switch_plot;
use ferrosignal_app::{Command, FerroSignalApp};

const SIZE: Vec2 = Vec2::new(1280.0, 800.0);

/// A texture: width, height and premultiplied pixels.
struct Texture {
    size: [usize; 2],
    pixels: Vec<Color32>,
}

#[derive(Default)]
struct Screen {
    ctx: egui::Context,
    textures: HashMap<TextureId, Texture>,
}

impl Screen {
    /// Run a few frames, so fonts load and layouts settle, and return the last as pixels.
    fn shoot(&mut self, app: &mut FerroSignalApp) -> Vec<Color32> {
        let mut last = Vec::new();
        for _ in 0..4 {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SIZE)),
                ..Default::default()
            };
            let out = self.ctx.run(input, |ctx| app.show(ctx));
            for (id, delta) in out.textures_delta.set {
                let (size, pixels) = match &delta.image {
                    ImageData::Color(img) => (img.size, img.pixels.clone()),
                    ImageData::Font(font) => (font.size, font.srgba_pixels(None).collect()),
                };
                match (delta.pos, self.textures.get_mut(&id)) {
                    (Some([x0, y0]), Some(tex)) => {
                        for y in 0..size[1] {
                            for x in 0..size[0] {
                                let (src, dst) = (y * size[0] + x, (y0 + y) * tex.size[0] + x0 + x);
                                if let (Some(p), Some(d)) =
                                    (pixels.get(src), tex.pixels.get_mut(dst))
                                {
                                    *d = *p;
                                }
                            }
                        }
                    }
                    _ => {
                        self.textures.insert(id, Texture { size, pixels });
                    }
                }
            }
            let prims = self.ctx.tessellate(out.shapes, out.pixels_per_point);
            last = self.paint(&prims);
        }
        last
    }

    fn paint(&self, prims: &[egui::ClippedPrimitive]) -> Vec<Color32> {
        let (w, h) = (SIZE.x as usize, SIZE.y as usize);
        let mut buf = vec![Color32::BLACK; w * h];
        for prim in prims {
            let Primitive::Mesh(mesh) = &prim.primitive else {
                continue;
            };
            let Some(tex) = self.textures.get(&mesh.texture_id) else {
                continue;
            };
            let clip = prim
                .clip_rect
                .intersect(Rect::from_min_size(Pos2::ZERO, SIZE));
            for tri in mesh.indices.chunks_exact(3) {
                let vs: Vec<&Vertex> = tri
                    .iter()
                    .filter_map(|&i| mesh.vertices.get(i as usize))
                    .collect();
                if let [a, b, c] = vs.as_slice() {
                    fill(&mut buf, w, clip, [a, b, c], tex);
                }
            }
        }
        buf
    }
}

fn fill(buf: &mut [Color32], width: usize, clip: Rect, v: [&Vertex; 3], tex: &Texture) {
    let [a, b, c] = v;
    let area = (b.pos - a.pos).x * (c.pos - a.pos).y - (b.pos - a.pos).y * (c.pos - a.pos).x;
    if area.abs() < 1e-6 {
        return;
    }
    let min = a.pos.min(b.pos).min(c.pos).max(clip.min);
    let max = a.pos.max(b.pos).max(c.pos).min(clip.max);
    for y in (min.y.floor() as i64)..(max.y.ceil() as i64) {
        for x in (min.x.floor() as i64)..(max.x.ceil() as i64) {
            let p = Pos2::new(x as f32 + 0.5, y as f32 + 0.5);
            if !clip.contains(p) {
                continue;
            }
            let wa = ((b.pos - p).x * (c.pos - p).y - (b.pos - p).y * (c.pos - p).x) / area;
            let wb = ((c.pos - p).x * (a.pos - p).y - (c.pos - p).y * (a.pos - p).x) / area;
            let wc = 1.0 - wa - wb;
            if wa < 0.0 || wb < 0.0 || wc < 0.0 {
                continue;
            }
            let mix = |f: fn(&Vertex) -> f32| wa * f(a) + wb * f(b) + wc * f(c);
            let u = mix(|v| v.uv.x);
            let t = mix(|v| v.uv.y);
            let tx = ((u * tex.size[0] as f32) as usize).min(tex.size[0].saturating_sub(1));
            let ty = ((t * tex.size[1] as f32) as usize).min(tex.size[1].saturating_sub(1));
            let texel = tex
                .pixels
                .get(ty * tex.size[0] + tx)
                .copied()
                .unwrap_or(Color32::WHITE);
            let ch = |f: fn(Color32) -> u8| {
                let vc = wa * f(a.color) as f32 + wb * f(b.color) as f32 + wc * f(c.color) as f32;
                vc * f(texel) as f32 / 255.0
            };
            let src = [ch(|c| c.r()), ch(|c| c.g()), ch(|c| c.b()), ch(|c| c.a())];
            if let Some(dst) = buf.get_mut(y as usize * width + x as usize) {
                let keep = 1.0 - src[3] / 255.0;
                let blend = |s: f32, d: u8| (s + d as f32 * keep).round().clamp(0.0, 255.0) as u8;
                *dst = Color32::from_rgba_premultiplied(
                    blend(src[0], dst.r()),
                    blend(src[1], dst.g()),
                    blend(src[2], dst.b()),
                    255,
                );
            }
        }
    }
}

fn save(pixels: &[Color32], path: &Path) -> Result<(), Box<dyn Error>> {
    let data: Vec<u8> = pixels.iter().flat_map(|c| c.to_array()).collect();
    let size = tiny_skia::IntSize::from_wh(SIZE.x as u32, SIZE.y as u32).ok_or("bad size")?;
    let pixmap = tiny_skia::Pixmap::from_vec(data, size).ok_or("bad pixmap")?;
    std::fs::write(path, pixmap.encode_png()?)?;
    println!("Wrote {}", path.display());
    Ok(())
}

fn open(app: &mut FerroSignalApp, screen: &mut Screen, file: &str) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/raw")
        .join(file);
    app.perform(Command::Open(path));
    let _ = screen.shoot(app);
}

fn main() -> Result<(), Box<dyn Error>> {
    let out = std::env::args()
        .nth(1)
        .map_or_else(|| PathBuf::from("target/screenshots"), PathBuf::from);
    std::fs::create_dir_all(&out)?;
    let mut screen = Screen::default();
    let mut app = FerroSignalApp::headless(Settings {
        save_views: false,
        ..Settings::default()
    });
    save(&screen.shoot(&mut app), &out.join("1-start.png"))?;

    open(&mut app, &mut screen, "rc_tran_binary.raw");
    if let Some(doc) = app.active_doc_mut() {
        doc.wf.cursors_enabled = true;
        let span = doc
            .dataset
            .plots
            .get(doc.wf.active_plot_idx)
            .and_then(|p| p.x_values());
        if let Some(xs) = span {
            let end = xs.last().copied().unwrap_or(1.0);
            doc.wf.cursor_a = end * 0.2;
            doc.wf.cursor_b = end * 0.55;
        }
    }
    save(
        &screen.shoot(&mut app),
        &out.join("2-transient-cursors.png"),
    )?;

    open(&mut app, &mut screen, "rlc_ac_binary.raw");
    app.perform(Command::SetTheme(AppTheme::Light));
    save(&screen.shoot(&mut app), &out.join("3-ac-light.png"))?;

    open(&mut app, &mut screen, "multi_binary.raw");
    app.perform(Command::SetTheme(AppTheme::Dark));
    if let Some(doc) = app.active_doc_mut() {
        switch_plot(&mut doc.wf, &doc.dataset, 0);
    }
    save(&screen.shoot(&mut app), &out.join("4-operating-point.png"))?;

    open(&mut app, &mut screen, "sweep_binary.raw");
    app.perform(Command::SetTheme(AppTheme::WarmDark));
    if let Some(doc) = app.active_doc_mut() {
        let runs = doc.dataset.compatible_plot_indices(doc.wf.active_plot_idx);
        let _ = doc.wf.set_overlay_plots(&runs, &doc.dataset);
        doc.wf.color_by_corner = true;
    }
    save(&screen.shoot(&mut app), &out.join("5-sweep-warm.png"))?;

    open(&mut app, &mut screen, "logic_tran_binary.raw");
    app.perform(Command::SetTheme(AppTheme::Dark));
    save(&screen.shoot(&mut app), &out.join("6-logic.png"))?;
    Ok(())
}
