//! Native Rust image cropping, anti-aliased tiny-skia callout annotation, and MCP encoding.

use std::io::Cursor;
use std::path::Path;

use anyhow::{Context, Result};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat, RgbaImage};
use noto_sans_mono_bitmap::{get_raster, FontWeight, RasterHeight};
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform,
};

use crate::store::{ArrowAnnotation, FreehandStroke, NumberedPoint};

const MAX_PNG_BYTES: usize = 3_500_000;

#[derive(Debug, Clone, Copy)]
pub struct PointCaptureMetrics {
    pub point_x: u32,
    pub point_y: u32,
    pub crop_x: u32,
    pub crop_y: u32,
    pub crop_width: u32,
    pub crop_height: u32,
    pub context_width: u32,
    pub context_height: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct BoxCaptureMetrics {
    pub box_x: u32,
    pub box_y: u32,
    pub box_width: u32,
    pub box_height: u32,
    pub context_width: u32,
    pub context_height: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct AnnotatedCaptureMetrics {
    pub crop_x: u32,
    pub crop_y: u32,
    pub crop_width: u32,
    pub crop_height: u32,
    pub context_width: u32,
    pub context_height: u32,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct AnnotationSet<'a> {
    pub points: &'a [NumberedPoint],
    pub selected_box: Option<(u32, u32, u32, u32)>,
    pub arrows: &'a [ArrowAnnotation],
    pub freehand_strokes: &'a [FreehandStroke],
}

#[derive(Debug, Clone)]
pub struct EncodedImage {
    pub base64_data: String,
    pub mime_type: String,
    pub width: u32,
    pub height: u32,
}

pub fn get_image_size(path: &Path) -> Result<(u32, u32)> {
    let dims = image::image_dimensions(path)
        .with_context(|| format!("Failed to read dimensions of {}", path.display()))?;
    Ok(dims)
}

/// Compute `(scale, offset_x, offset_y)` to fit an image inside a viewport with uniform padding.
pub fn compute_fit_transform(
    img_w: u32,
    img_h: u32,
    view_w: u32,
    view_h: u32,
    padding: u32,
) -> (f32, f32, f32) {
    let avail_w = (view_w as f32 - 2.0 * padding as f32).max(1.0);
    let avail_h = (view_h as f32 - 2.0 * padding as f32).max(1.0);
    let scale = (avail_w / img_w.max(1) as f32).min(avail_h / img_h.max(1) as f32);
    let draw_w = img_w as f32 * scale;
    let draw_h = img_h as f32 * scale;
    let offset_x = (view_w as f32 - draw_w) / 2.0;
    let offset_y = (view_h as f32 - draw_h) / 2.0;
    (scale, offset_x, offset_y)
}

/// Map window/widget coordinates back to clamped integer image pixel coordinates.
pub fn widget_to_image_coords(
    wx: f32,
    wy: f32,
    img_w: u32,
    img_h: u32,
    scale: f32,
    offset_x: f32,
    offset_y: f32,
) -> (u32, u32) {
    let s = scale.max(1e-6);
    let ix = ((wx - offset_x) / s).round() as i64;
    let iy = ((wy - offset_y) / s).round() as i64;
    let cx = ix.clamp(0, img_w.saturating_sub(1) as i64) as u32;
    let cy = iy.clamp(0, img_h.saturating_sub(1) as i64) as u32;
    (cx, cy)
}

fn rgba_to_pixmap(img: &RgbaImage) -> Result<Pixmap> {
    let (w, h) = img.dimensions();
    let mut pixmap = Pixmap::new(w, h).context("Failed to allocate tiny-skia pixmap")?;
    // Convert straight RGBA to premultiplied RGBA expected by tiny-skia
    for (dst, src) in pixmap
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(img.as_raw().as_chunks::<4>().0)
    {
        let a = src[3] as u16;
        dst[0] = ((src[0] as u16 * a + 127) / 255) as u8;
        dst[1] = ((src[1] as u16 * a + 127) / 255) as u8;
        dst[2] = ((src[2] as u16 * a + 127) / 255) as u8;
        dst[3] = src[3];
    }
    Ok(pixmap)
}

fn save_pixmap_as_rgb_png(pixmap: &Pixmap, out_path: &Path) -> Result<()> {
    let w = pixmap.width();
    let h = pixmap.height();
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for px in pixmap.data().as_chunks::<4>().0 {
        let a = px[3] as u32;
        if a == 255 || a == 0 {
            rgb.push(px[0]);
            rgb.push(px[1]);
            rgb.push(px[2]);
        } else {
            rgb.push(((px[0] as u32 * 255 + a / 2) / a).min(255) as u8);
            rgb.push(((px[1] as u32 * 255 + a / 2) / a).min(255) as u8);
            rgb.push(((px[2] as u32 * 255 + a / 2) / a).min(255) as u8);
        }
    }
    let img = image::RgbImage::from_raw(w, h, rgb)
        .context("Failed to construct RGB image from pixmap")?;
    img.save_with_format(out_path, ImageFormat::Png)
        .with_context(|| format!("Failed to save PNG {}", out_path.display()))?;
    Ok(())
}

/// Draw a dark scrim over the entire pixmap EXCEPT the spotlight hole `(hx, hy, hw, hh)`.
pub fn draw_scrim_outside(pixmap: &mut Pixmap, hx: f32, hy: f32, hw: f32, hh: f32, alpha: u8) {
    let mut pb = PathBuilder::new();
    let w = pixmap.width() as f32;
    let h = pixmap.height() as f32;
    if let Some(outer) = Rect::from_xywh(0.0, 0.0, w, h) {
        pb.push_rect(outer);
    }
    if let Some(inner) = Rect::from_xywh(hx, hy, hw.max(1.0), hh.max(1.0)) {
        pb.push_rect(inner);
    }
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(0, 0, 0, alpha));
        paint.anti_alias = true;
        pixmap.fill_path(
            &path,
            &paint,
            FillRule::EvenOdd,
            Transform::identity(),
            None,
        );
    }
}

/// Draw a coral-red open-center target reticle with dark contrast halo.
pub fn draw_reticle(pixmap: &mut Pixmap, cx: f32, cy: f32, radius: f32, tick: f32, stroke_w: f32) {
    let mut pb = PathBuilder::new();
    pb.push_circle(cx, cy, radius);
    let ticks = [
        (-radius - tick, 0.0, -radius + 2.5, 0.0),
        (radius - 2.5, 0.0, radius + tick, 0.0),
        (0.0, -radius - tick, 0.0, -radius + 2.5),
        (0.0, radius - 2.5, 0.0, radius + tick),
    ];
    for (x1, y1, x2, y2) in ticks {
        pb.move_to(cx + x1, cy + y1);
        pb.line_to(cx + x2, cy + y2);
    }
    let Some(path) = pb.finish() else {
        return;
    };

    // Dark outer halo for contrast on bright UIs
    let mut halo_paint = Paint::default();
    halo_paint.set_color(Color::from_rgba8(14, 16, 22, 225));
    halo_paint.anti_alias = true;
    let halo_stroke = Stroke {
        width: stroke_w + 2.6,
        line_cap: LineCap::Round,
        ..Stroke::default()
    };
    pixmap.stroke_path(
        &path,
        &halo_paint,
        &halo_stroke,
        Transform::identity(),
        None,
    );

    // Coral foreground reticle
    let mut fg_paint = Paint::default();
    fg_paint.set_color(Color::from_rgba8(255, 69, 58, 255));
    fg_paint.anti_alias = true;
    let fg_stroke = Stroke {
        width: stroke_w,
        line_cap: LineCap::Round,
        ..Stroke::default()
    };
    pixmap.stroke_path(&path, &fg_paint, &fg_stroke, Transform::identity(), None);
}

/// Draw a coral-red callout rectangle with dark contrast backing.
pub fn draw_highlight_box(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, stroke_w: f32) {
    let Some(rect) = Rect::from_xywh(x, y, w.max(1.0), h.max(1.0)) else {
        return;
    };
    let path = PathBuilder::from_rect(rect);

    let mut halo = Paint::default();
    halo.set_color(Color::from_rgba8(14, 16, 22, 220));
    halo.anti_alias = true;
    pixmap.stroke_path(
        &path,
        &halo,
        &Stroke {
            width: stroke_w + 2.5,
            ..Stroke::default()
        },
        Transform::identity(),
        None,
    );

    let mut fg = Paint::default();
    fg.set_color(Color::from_rgba8(255, 69, 58, 255));
    fg.anti_alias = true;
    pixmap.stroke_path(
        &path,
        &fg,
        &Stroke {
            width: stroke_w,
            ..Stroke::default()
        },
        Transform::identity(),
        None,
    );
}

fn draw_badge_text(pixmap: &mut Pixmap, text: &str, cx: i32, cy: i32, color: [u8; 3]) {
    let glyphs: Vec<_> = text
        .chars()
        .filter_map(|ch| get_raster(ch, FontWeight::Bold, RasterHeight::Size16))
        .collect();
    if glyphs.is_empty() {
        return;
    }
    let total_w: i32 = glyphs.iter().map(|g| g.width() as i32).sum();
    let max_h: i32 = glyphs.iter().map(|g| g.height() as i32).max().unwrap_or(0);
    let mut pen_x = cx - total_w / 2;
    let base_y = cy - max_h / 2;
    let pw = pixmap.width() as i32;
    let ph = pixmap.height() as i32;
    let data = pixmap.data_mut();

    for glyph in glyphs {
        for (ry, row) in glyph.raster().iter().enumerate() {
            let py = base_y + ry as i32;
            if py < 0 || py >= ph {
                continue;
            }
            for (rx, &alpha) in row.iter().enumerate() {
                if alpha == 0 {
                    continue;
                }
                let px = pen_x + rx as i32;
                if px < 0 || px >= pw {
                    continue;
                }
                let idx = ((py * pw + px) * 4) as usize;
                let a = alpha as f32 / 255.0;
                let inv = 1.0 - a;
                data[idx] = (color[0] as f32 * a + data[idx] as f32 * inv).round() as u8;
                data[idx + 1] = (color[1] as f32 * a + data[idx + 1] as f32 * inv).round() as u8;
                data[idx + 2] = (color[2] as f32 * a + data[idx + 2] as f32 * inv).round() as u8;
                data[idx + 3] = 255;
            }
        }
        pen_x += glyph.width() as i32;
    }
}

/// Draw a coral-red open-center target reticle with a numbered callout badge (`1`, `2`, `3`, …).
pub fn draw_numbered_reticle(
    pixmap: &mut Pixmap,
    cx: f32,
    cy: f32,
    radius: f32,
    tick: f32,
    stroke_w: f32,
    number: u32,
) {
    draw_reticle(pixmap, cx, cy, radius, tick, stroke_w);

    let label = number.to_string();
    let badge_r = if label.len() >= 2 { 13.0 } else { 11.0 };
    let bx = (cx + radius * 0.85 + badge_r * 0.45).clamp(
        badge_r + 2.0,
        (pixmap.width() as f32 - badge_r - 2.0).max(badge_r + 2.0),
    );
    let by = (cy - radius * 0.85 - badge_r * 0.35).clamp(
        badge_r + 2.0,
        (pixmap.height() as f32 - badge_r - 2.0).max(badge_r + 2.0),
    );

    let mut halo_pb = PathBuilder::new();
    halo_pb.push_circle(bx, by, badge_r + 2.0);
    if let Some(path) = halo_pb.finish() {
        let mut p = Paint::default();
        p.set_color(Color::from_rgba8(14, 16, 22, 235));
        p.anti_alias = true;
        pixmap.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
    }

    let mut badge_pb = PathBuilder::new();
    badge_pb.push_circle(bx, by, badge_r);
    if let Some(path) = badge_pb.finish() {
        let mut p = Paint::default();
        p.set_color(Color::from_rgba8(239, 68, 68, 255));
        p.anti_alias = true;
        pixmap.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
    }

    draw_badge_text(
        pixmap,
        &label,
        bx.round() as i32,
        by.round() as i32,
        [255, 255, 255],
    );
}

/// Draw a coral-red arrow from `(x1, y1)` to `(x2, y2)` with dark contrast backing.
pub fn draw_arrow(pixmap: &mut Pixmap, x1: f32, y1: f32, x2: f32, y2: f32, stroke_w: f32) {
    let dx = x2 - x1;
    let dy = y2 - y1;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 4.0 {
        return;
    }
    let ux = dx / len;
    let uy = dy / len;
    let head_len = (stroke_w * 4.5).clamp(12.0, 24.0).min(len * 0.55);
    let head_w = head_len * 0.55;

    let base_x = x2 - ux * head_len;
    let base_y = y2 - uy * head_len;
    let perp_x = -uy;
    let perp_y = ux;

    let left_x = base_x + perp_x * head_w;
    let left_y = base_y + perp_y * head_w;
    let right_x = base_x - perp_x * head_w;
    let right_y = base_y - perp_y * head_w;

    let mut shaft_pb = PathBuilder::new();
    shaft_pb.move_to(x1, y1);
    shaft_pb.line_to(base_x + ux * 2.0, base_y + uy * 2.0);
    let shaft_path = shaft_pb.finish();

    let mut head_pb = PathBuilder::new();
    head_pb.move_to(x2, y2);
    head_pb.line_to(left_x, left_y);
    head_pb.line_to(right_x, right_y);
    head_pb.close();
    let head_path = head_pb.finish();

    let mut halo_paint = Paint::default();
    halo_paint.set_color(Color::from_rgba8(14, 16, 22, 225));
    halo_paint.anti_alias = true;

    let mut fg_paint = Paint::default();
    fg_paint.set_color(Color::from_rgba8(255, 69, 58, 255));
    fg_paint.anti_alias = true;

    if let Some(ref sp) = shaft_path {
        pixmap.stroke_path(
            sp,
            &halo_paint,
            &Stroke {
                width: stroke_w + 2.6,
                line_cap: LineCap::Round,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
    if let Some(ref hp) = head_path {
        pixmap.stroke_path(
            hp,
            &halo_paint,
            &Stroke {
                width: 2.6,
                line_join: LineJoin::Round,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
    if let Some(ref sp) = shaft_path {
        pixmap.stroke_path(
            sp,
            &fg_paint,
            &Stroke {
                width: stroke_w,
                line_cap: LineCap::Round,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
    if let Some(ref hp) = head_path {
        pixmap.fill_path(
            hp,
            &fg_paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

/// Draw a coral-red freehand polyline with dark contrast backing.
pub fn draw_freehand_stroke(pixmap: &mut Pixmap, points: &[(f32, f32)], stroke_w: f32) {
    if points.is_empty() {
        return;
    }
    let mut pb = PathBuilder::new();
    pb.move_to(points[0].0, points[0].1);
    if points.len() == 1 {
        pb.line_to(points[0].0 + 0.5, points[0].1 + 0.5);
    } else {
        for &(px, py) in &points[1..] {
            pb.line_to(px, py);
        }
    }
    let Some(path) = pb.finish() else {
        return;
    };

    let mut halo_paint = Paint::default();
    halo_paint.set_color(Color::from_rgba8(14, 16, 22, 220));
    halo_paint.anti_alias = true;
    pixmap.stroke_path(
        &path,
        &halo_paint,
        &Stroke {
            width: stroke_w + 2.4,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        },
        Transform::identity(),
        None,
    );

    let mut fg_paint = Paint::default();
    fg_paint.set_color(Color::from_rgba8(255, 69, 58, 255));
    fg_paint.anti_alias = true;
    pixmap.stroke_path(
        &path,
        &fg_paint,
        &Stroke {
            width: stroke_w,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        },
        Transform::identity(),
        None,
    );
}

fn render_annotations_on_pixmap(
    pixmap: &mut Pixmap,
    annotations: &AnnotationSet<'_>,
    offset_x: f32,
    offset_y: f32,
    reticle_radius: f32,
    reticle_tick: f32,
    stroke_w: f32,
) {
    if let Some((x1, y1, x2, y2)) = annotations.selected_box {
        let rx = x1.min(x2) as f32 - offset_x;
        let ry = y1.min(y2) as f32 - offset_y;
        let rw = x2.abs_diff(x1) as f32;
        let rh = y2.abs_diff(y1) as f32;
        draw_highlight_box(pixmap, rx, ry, rw, rh, stroke_w);
    }
    for stroke in annotations.freehand_strokes {
        let shifted: Vec<(f32, f32)> = stroke
            .points
            .iter()
            .map(|p| (p.x as f32 - offset_x, p.y as f32 - offset_y))
            .collect();
        draw_freehand_stroke(pixmap, &shifted, stroke_w);
    }
    for arrow in annotations.arrows {
        draw_arrow(
            pixmap,
            arrow.x1 as f32 - offset_x,
            arrow.y1 as f32 - offset_y,
            arrow.x2 as f32 - offset_x,
            arrow.y2 as f32 - offset_y,
            stroke_w,
        );
    }
    for pt in annotations.points {
        draw_numbered_reticle(
            pixmap,
            pt.x as f32 - offset_x,
            pt.y as f32 - offset_y,
            reticle_radius,
            reticle_tick,
            stroke_w,
            pt.index,
        );
    }
}

/// Generate a focused annotated crop AND an annotated full-context image for multi-point, arrow,
/// and/or freehand callout annotations.
pub fn prepare_annotated_capture(
    src_path: &Path,
    annotations: &AnnotationSet<'_>,
    primary_out: &Path,
    context_out: &Path,
    min_crop_w: u32,
    min_crop_h: u32,
) -> Result<AnnotatedCaptureMetrics> {
    let raw = image::open(src_path)
        .with_context(|| format!("Failed to open screenshot {}", src_path.display()))?
        .to_rgba8();
    let (w, h) = raw.dimensions();

    // Compute bounding box covering all annotations (with generous padding)
    let (left, top, cw, ch) = if let Some((x1, y1, x2, y2)) = annotations.selected_box {
        let l = x1.min(x2).min(w.saturating_sub(1));
        let t = y1.min(y2).min(h.saturating_sub(1));
        let r = x1.max(x2).max(l + 1).min(w);
        let b = y1.max(y2).max(t + 1).min(h);
        (l, t, r - l, b - t)
    } else {
        let mut min_x = u32::MAX;
        let mut min_y = u32::MAX;
        let mut max_x = 0u32;
        let mut max_y = 0u32;
        let mut include = |x: u32, y: u32| {
            let cx = x.min(w.saturating_sub(1));
            let cy = y.min(h.saturating_sub(1));
            min_x = min_x.min(cx);
            min_y = min_y.min(cy);
            max_x = max_x.max(cx);
            max_y = max_y.max(cy);
        };
        for p in annotations.points {
            include(p.x, p.y);
        }
        for a in annotations.arrows {
            include(a.x1, a.y1);
            include(a.x2, a.y2);
        }
        for s in annotations.freehand_strokes {
            for p in &s.points {
                include(p.x, p.y);
            }
        }
        if min_x == u32::MAX {
            (0, 0, w, h)
        } else {
            let pad = 90u32;
            let l = min_x.saturating_sub(pad);
            let t = min_y.saturating_sub(pad);
            let r = max_x.saturating_add(pad).min(w);
            let b = max_y.saturating_add(pad).min(h);
            let target_w = (r - l).max(min_crop_w.min(w)).min(w);
            let target_h = (b - t).max(min_crop_h.min(h)).min(h);
            let cx = (l + r) / 2;
            let cy = (t + b) / 2;
            let final_l = cx
                .saturating_sub(target_w / 2)
                .min(w.saturating_sub(target_w));
            let final_t = cy
                .saturating_sub(target_h / 2)
                .min(h.saturating_sub(target_h));
            (final_l, final_t, target_w, target_h)
        }
    };

    // Primary focused crop with annotations rendered inside
    let cropped = image::imageops::crop_imm(&raw, left, top, cw, ch).to_image();
    let mut crop_pm = rgba_to_pixmap(&cropped)?;
    render_annotations_on_pixmap(
        &mut crop_pm,
        annotations,
        left as f32,
        top as f32,
        16.0,
        9.0,
        2.8,
    );
    save_pixmap_as_rgb_png(&crop_pm, primary_out)?;

    // Full context view with scrim outside crop + all annotations
    let mut ctx_pm = rgba_to_pixmap(&raw)?;
    if cw < w || ch < h {
        draw_scrim_outside(
            &mut ctx_pm,
            left as f32,
            top as f32,
            cw as f32,
            ch as f32,
            84,
        );
        draw_highlight_box(
            &mut ctx_pm,
            left as f32,
            top as f32,
            cw as f32,
            ch as f32,
            2.2,
        );
    }
    let ctx_radius = (w.min(h) as f32 / 45.0).clamp(18.0, 32.0);
    render_annotations_on_pixmap(&mut ctx_pm, annotations, 0.0, 0.0, ctx_radius, 12.0, 3.4);
    save_pixmap_as_rgb_png(&ctx_pm, context_out)?;

    Ok(AnnotatedCaptureMetrics {
        crop_x: left,
        crop_y: top,
        crop_width: cw,
        crop_height: ch,
        context_width: w,
        context_height: h,
    })
}

/// Generate a zoomed crop around `(x, y)` with a subtle open reticle AND an annotated full context view.
pub fn prepare_point_capture(
    src_path: &Path,
    x: u32,
    y: u32,
    primary_out: &Path,
    context_out: &Path,
    crop_w: u32,
    crop_h: u32,
) -> Result<PointCaptureMetrics> {
    let raw = image::open(src_path)
        .with_context(|| format!("Failed to open screenshot {}", src_path.display()))?
        .to_rgba8();
    let (w, h) = raw.dimensions();
    let px = x.min(w.saturating_sub(1));
    let py = y.min(h.saturating_sub(1));

    let cw = crop_w.max(120).min(w);
    let ch = crop_h.max(120).min(h);
    let left = px.saturating_sub(cw / 2).min(w.saturating_sub(cw));
    let top = py.saturating_sub(ch / 2).min(h.saturating_sub(ch));

    // Primary zoomed crop with open-center reticle
    let cropped = image::imageops::crop_imm(&raw, left, top, cw, ch).to_image();
    let mut crop_pm = rgba_to_pixmap(&cropped)?;
    draw_reticle(
        &mut crop_pm,
        (px - left) as f32,
        (py - top) as f32,
        16.0,
        9.0,
        2.8,
    );
    save_pixmap_as_rgb_png(&crop_pm, primary_out)?;

    // Annotated full context image
    let mut ctx_pm = rgba_to_pixmap(&raw)?;
    draw_scrim_outside(
        &mut ctx_pm,
        left as f32,
        top as f32,
        cw as f32,
        ch as f32,
        92,
    );
    draw_highlight_box(
        &mut ctx_pm,
        left as f32,
        top as f32,
        cw as f32,
        ch as f32,
        2.8,
    );
    let radius = (w.min(h) as f32 / 45.0).clamp(18.0, 34.0);
    draw_reticle(&mut ctx_pm, px as f32, py as f32, radius, 14.0, 3.8);
    save_pixmap_as_rgb_png(&ctx_pm, context_out)?;

    Ok(PointCaptureMetrics {
        point_x: px,
        point_y: py,
        crop_x: left,
        crop_y: top,
        crop_width: cw,
        crop_height: ch,
        context_width: w,
        context_height: h,
    })
}

/// Generate an untouched high-detail crop of `(x1, y1)..(x2, y2)` AND an annotated full context view.
pub fn prepare_box_capture(
    src_path: &Path,
    x1: u32,
    y1: u32,
    x2: u32,
    y2: u32,
    primary_out: &Path,
    context_out: &Path,
) -> Result<BoxCaptureMetrics> {
    let raw = image::open(src_path)
        .with_context(|| format!("Failed to open screenshot {}", src_path.display()))?
        .to_rgba8();
    let (w, h) = raw.dimensions();

    let left = x1.min(x2).min(w.saturating_sub(1));
    let top = y1.min(y2).min(h.saturating_sub(1));
    let right = x1.max(x2).max(left + 1).min(w);
    let bottom = y1.max(y2).max(top + 1).min(h);
    let cw = right - left;
    let ch = bottom - top;

    // Untouched crop for legible UI text/details
    let cropped =
        DynamicImage::ImageRgba8(image::imageops::crop_imm(&raw, left, top, cw, ch).to_image())
            .to_rgb8();
    cropped
        .save_with_format(primary_out, ImageFormat::Png)
        .with_context(|| format!("Failed to save crop {}", primary_out.display()))?;

    // Full context with scrim outside + coral callout border
    let mut ctx_pm = rgba_to_pixmap(&raw)?;
    draw_scrim_outside(
        &mut ctx_pm,
        left as f32,
        top as f32,
        cw as f32,
        ch as f32,
        92,
    );
    draw_highlight_box(
        &mut ctx_pm,
        left as f32,
        top as f32,
        cw as f32,
        ch as f32,
        3.2,
    );
    save_pixmap_as_rgb_png(&ctx_pm, context_out)?;

    Ok(BoxCaptureMetrics {
        box_x: left,
        box_y: top,
        box_width: cw,
        box_height: ch,
        context_width: w,
        context_height: h,
    })
}

/// Load, optionally downscale with Lanczos3, and base64-encode an image for MCP ImageContent.
pub fn encode_image_for_mcp(path: &Path, max_dimension: u32) -> Result<EncodedImage> {
    let img =
        image::open(path).with_context(|| format!("Failed to open image {}", path.display()))?;
    let (w, h) = (img.width(), img.height());
    let longest = w.max(h);

    let resized = if max_dimension > 0 && longest > max_dimension {
        let scale = max_dimension as f64 / longest as f64;
        let nw = ((w as f64 * scale).round() as u32).max(1);
        let nh = ((h as f64 * scale).round() as u32).max(1);
        img.resize_exact(nw, nh, FilterType::Lanczos3)
    } else {
        img
    };

    let rgb = resized.to_rgb8();
    let (ew, eh) = rgb.dimensions();

    let mut png_bytes = Vec::new();
    DynamicImage::ImageRgb8(rgb.clone())
        .write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)?;

    if png_bytes.len() > MAX_PNG_BYTES {
        let mut jpg_bytes = Vec::new();
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg_bytes, 88);
        enc.encode_image(&rgb)?;
        Ok(EncodedImage {
            base64_data: BASE64.encode(&jpg_bytes),
            mime_type: "image/jpeg".to_string(),
            width: ew,
            height: eh,
        })
    } else {
        Ok(EncodedImage {
            base64_data: BASE64.encode(&png_bytes),
            mime_type: "image/png".to_string(),
            width: ew,
            height: eh,
        })
    }
}

/// Encode a lightweight JPEG `data:` URL thumbnail suitable for inline MCP App UI previews.
pub fn encode_thumbnail_data_url(path: &Path, max_dimension: u32) -> Result<String> {
    let img =
        image::open(path).with_context(|| format!("Failed to open image {}", path.display()))?;
    let (w, h) = (img.width(), img.height());
    let longest = w.max(h);
    let cap = max_dimension.clamp(64, 640);

    let resized = if longest > cap {
        let scale = cap as f64 / longest as f64;
        let nw = ((w as f64 * scale).round() as u32).max(1);
        let nh = ((h as f64 * scale).round() as u32).max(1);
        img.resize_exact(nw, nh, FilterType::Triangle)
    } else {
        img
    };

    let rgb = resized.to_rgb8();
    let mut jpg_bytes = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg_bytes, 82);
    enc.encode_image(&rgb)?;
    Ok(format!(
        "data:image/jpeg;base64,{}",
        BASE64.encode(&jpg_bytes)
    ))
}
