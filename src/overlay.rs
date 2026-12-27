//! Native Wayland/X11 Point & Highlight overlay built with winit + softbuffer + tiny-skia.

use std::num::NonZeroU32;
use std::path::Path;
use std::rc::Rc;

use anyhow::{Context, Result};
use image::imageops::FilterType;
use image::RgbaImage;
use noto_sans_mono_bitmap::{get_raster, FontWeight, RasterHeight};
use softbuffer::{Context as SbContext, Surface};
use tiny_skia::{
    Color, FillRule, LineCap, Paint, PathBuilder, Pixmap, Rect, Stroke, StrokeDash, Transform,
};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, KeyEvent, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{CursorIcon, Window, WindowId};

use crate::imaging::{
    compute_fit_transform, draw_arrow, draw_freehand_stroke, draw_highlight_box,
    draw_numbered_reticle, draw_reticle, widget_to_image_coords,
};

const TOOLBAR_H: u32 = 56;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectionMode {
    Full,
    Point,
    Box,
    Annotated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AnnotationTool {
    Select,
    MultiPoint,
    Arrow,
    Freehand,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AnnotationKind {
    Point,
    Arrow,
    Freehand,
    Box,
}

#[derive(Debug, Clone)]
pub struct OverlaySelection {
    pub cancelled: bool,
    pub mode: SelectionMode,
    pub point: Option<(u32, u32)>,
    pub selected_box: Option<(u32, u32, u32, u32)>,
    pub points: Vec<(u32, u32)>,
    pub arrows: Vec<(u32, u32, u32, u32)>,
    pub freehand_strokes: Vec<Vec<(u32, u32)>>,
    pub note: String,
}

impl Default for OverlaySelection {
    fn default() -> Self {
        Self {
            cancelled: true,
            mode: SelectionMode::Full,
            point: None,
            selected_box: None,
            points: Vec::new(),
            arrows: Vec::new(),
            freehand_strokes: Vec::new(),
            note: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct UiButton {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl UiButton {
    fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

struct CachedScaledImage {
    target_w: u32,
    target_h: u32,
    rgba: RgbaImage,
}

struct OverlayApp {
    src_img: RgbaImage,
    img_w: u32,
    img_h: u32,
    crop_w: u32,
    crop_h: u32,
    quick_commit: bool,

    window: Option<Rc<Window>>,
    surface: Option<Surface<Rc<Window>, Rc<Window>>>,
    scaled_cache: Option<CachedScaledImage>,

    win_w: u32,
    win_h: u32,
    scale: f32,
    offset_x: f32,
    offset_y: f32,

    cursor_pos: (f32, f32),
    dragging: bool,
    drag_start: (f32, f32),
    drag_curr: (f32, f32),

    mode: SelectionMode,
    tool: AnnotationTool,
    point_img: Option<(u32, u32)>,
    box_img: Option<(u32, u32, u32, u32)>,
    points_img: Vec<(u32, u32)>,
    arrows_img: Vec<(u32, u32, u32, u32)>,
    freehand_strokes: Vec<Vec<(u32, u32)>>,
    active_stroke: Vec<(u32, u32)>,
    undo_stack: Vec<AnnotationKind>,
    note: String,
    ctrl_held: bool,

    btn_tool_point: UiButton,
    btn_tool_arrow: UiButton,
    btn_tool_draw: UiButton,
    btn_undo: UiButton,
    btn_reset: UiButton,
    btn_cancel: UiButton,
    btn_attach: UiButton,

    result: OverlaySelection,
}

impl OverlayApp {
    fn new(src_img: RgbaImage, crop_w: u32, crop_h: u32, quick_commit: bool) -> Self {
        let (img_w, img_h) = src_img.dimensions();
        let zero = UiButton {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        };
        Self {
            src_img,
            img_w,
            img_h,
            crop_w,
            crop_h,
            quick_commit,
            window: None,
            surface: None,
            scaled_cache: None,
            win_w: 1280,
            win_h: 800,
            scale: 1.0,
            offset_x: 0.0,
            offset_y: TOOLBAR_H as f32,
            cursor_pos: (0.0, 0.0),
            dragging: false,
            drag_start: (0.0, 0.0),
            drag_curr: (0.0, 0.0),
            mode: SelectionMode::Full,
            tool: AnnotationTool::Select,
            point_img: None,
            box_img: None,
            points_img: Vec::new(),
            arrows_img: Vec::new(),
            freehand_strokes: Vec::new(),
            active_stroke: Vec::new(),
            undo_stack: Vec::new(),
            note: String::new(),
            ctrl_held: false,
            btn_tool_point: zero,
            btn_tool_arrow: zero,
            btn_tool_draw: zero,
            btn_undo: zero,
            btn_reset: zero,
            btn_cancel: zero,
            btn_attach: zero,
            result: OverlaySelection::default(),
        }
    }

    fn has_multi_annotations(&self) -> bool {
        self.points_img.len() > 1
            || !self.arrows_img.is_empty()
            || !self.freehand_strokes.is_empty()
    }

    fn commit(&mut self, event_loop: &ActiveEventLoop) {
        let (mode, point, points) = if self.has_multi_annotations() {
            (
                SelectionMode::Annotated,
                self.points_img.first().copied(),
                self.points_img.clone(),
            )
        } else if self.points_img.len() == 1 && self.box_img.is_none() {
            (
                SelectionMode::Point,
                self.points_img.first().copied(),
                Vec::new(),
            )
        } else {
            (self.mode.clone(), self.point_img, Vec::new())
        };
        self.result = OverlaySelection {
            cancelled: false,
            mode,
            point,
            selected_box: self.box_img,
            points,
            arrows: self.arrows_img.clone(),
            freehand_strokes: self.freehand_strokes.clone(),
            note: self.note.trim().to_string(),
        };
        event_loop.exit();
    }

    fn cancel(&mut self, event_loop: &ActiveEventLoop) {
        self.result = OverlaySelection::default();
        event_loop.exit();
    }

    fn reset_selection(&mut self) {
        self.mode = SelectionMode::Full;
        self.point_img = None;
        self.box_img = None;
        self.points_img.clear();
        self.arrows_img.clear();
        self.freehand_strokes.clear();
        self.active_stroke.clear();
        self.undo_stack.clear();
        self.dragging = false;
    }

    fn undo_last(&mut self) {
        if let Some(kind) = self.undo_stack.pop() {
            match kind {
                AnnotationKind::Point => {
                    self.points_img.pop();
                    self.point_img = self.points_img.last().copied();
                }
                AnnotationKind::Arrow => {
                    self.arrows_img.pop();
                }
                AnnotationKind::Freehand => {
                    self.freehand_strokes.pop();
                }
                AnnotationKind::Box => {
                    self.box_img = None;
                }
            }
            self.mode = if self.has_multi_annotations() {
                SelectionMode::Annotated
            } else if self.box_img.is_some() {
                SelectionMode::Box
            } else if self.point_img.is_some() {
                SelectionMode::Point
            } else {
                SelectionMode::Full
            };
        } else {
            self.reset_selection();
        }
    }

    fn request_redraw(&self) {
        if let Some(win) = &self.window {
            win.request_redraw();
        }
    }

    fn layout_toolbar_buttons(&mut self) {
        let w = self.win_w as f32;
        let bh = 34.0;
        let by = (TOOLBAR_H as f32 - bh) / 2.0;

        let attach_w = 136.0;
        let cancel_w = 96.0;
        let reset_w = 66.0;
        let undo_w = 60.0;
        let tool_w = 68.0;
        let gap = 6.0;
        let right_pad = 14.0;

        self.btn_attach = UiButton {
            x: (w - right_pad - attach_w).max(10.0),
            y: by,
            w: attach_w,
            h: bh,
        };
        self.btn_cancel = UiButton {
            x: (self.btn_attach.x - gap - cancel_w).max(10.0),
            y: by,
            w: cancel_w,
            h: bh,
        };
        self.btn_reset = UiButton {
            x: (self.btn_cancel.x - gap - reset_w).max(10.0),
            y: by,
            w: reset_w,
            h: bh,
        };
        self.btn_undo = UiButton {
            x: (self.btn_reset.x - gap - undo_w).max(10.0),
            y: by,
            w: undo_w,
            h: bh,
        };
        self.btn_tool_draw = UiButton {
            x: (self.btn_undo.x - gap - 10.0 - tool_w).max(10.0),
            y: by,
            w: tool_w,
            h: bh,
        };
        self.btn_tool_arrow = UiButton {
            x: (self.btn_tool_draw.x - gap - tool_w).max(10.0),
            y: by,
            w: tool_w,
            h: bh,
        };
        self.btn_tool_point = UiButton {
            x: (self.btn_tool_arrow.x - gap - tool_w).max(10.0),
            y: by,
            w: tool_w,
            h: bh,
        };
    }

    fn render(&mut self) {
        let Some(window) = self.window.clone() else {
            return;
        };
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        self.win_w = size.width;
        self.win_h = size.height;
        self.layout_toolbar_buttons();

        let Some(mut pixmap) = Pixmap::new(self.win_w, self.win_h) else {
            return;
        };
        // Dark matte backdrop (#101319)
        pixmap.fill(Color::from_rgba8(16, 19, 25, 255));

        // Compute canvas fit below toolbar
        let canvas_h = self.win_h.saturating_sub(TOOLBAR_H).max(1);
        let (scale, ox, oy_local) =
            compute_fit_transform(self.img_w, self.img_h, self.win_w, canvas_h, 14);
        let oy = oy_local + TOOLBAR_H as f32;
        self.scale = scale;
        self.offset_x = ox;
        self.offset_y = oy;

        let draw_w = ((self.img_w as f32 * scale).round() as u32).max(1);
        let draw_h = ((self.img_h as f32 * scale).round() as u32).max(1);

        // Cache resized screenshot so pointer drags stay buttery smooth
        let needs_resize = self
            .scaled_cache
            .as_ref()
            .is_none_or(|c| c.target_w != draw_w || c.target_h != draw_h);
        if needs_resize {
            let scaled =
                image::imageops::resize(&self.src_img, draw_w, draw_h, FilterType::Triangle);
            self.scaled_cache = Some(CachedScaledImage {
                target_w: draw_w,
                target_h: draw_h,
                rgba: scaled,
            });
        }

        if let Some(cache) = &self.scaled_cache {
            blit_rgba_to_pixmap(
                &mut pixmap,
                &cache.rgba,
                ox.round() as i32,
                oy.round() as i32,
            );
        }

        // Subtle image border
        if let Some(border_rect) =
            Rect::from_xywh(ox - 0.5, oy - 0.5, draw_w as f32 + 1.0, draw_h as f32 + 1.0)
        {
            let mut p = Paint::default();
            p.set_color(Color::from_rgba8(255, 255, 255, 36));
            pixmap.stroke_path(
                &PathBuilder::from_rect(border_rect),
                &p,
                &Stroke {
                    width: 1.0,
                    ..Stroke::default()
                },
                Transform::identity(),
                None,
            );
        }

        // Draw committed multi-point / box / arrow / freehand annotations
        if self.has_multi_annotations() || (!self.dragging && self.mode == SelectionMode::Annotated)
        {
            if let Some((x1, y1, x2, y2)) = self.box_img {
                let rx = ox + x1.min(x2) as f32 * scale;
                let ry = oy + y1.min(y2) as f32 * scale;
                let rw = (x2.abs_diff(x1)) as f32 * scale;
                let rh = (y2.abs_diff(y1)) as f32 * scale;
                draw_highlight_box(&mut pixmap, rx, ry, rw, rh, 2.4);
            }
            for stroke in &self.freehand_strokes {
                let screen_pts: Vec<(f32, f32)> = stroke
                    .iter()
                    .map(|&(px, py)| (ox + px as f32 * scale, oy + py as f32 * scale))
                    .collect();
                draw_freehand_stroke(&mut pixmap, &screen_pts, 2.8);
            }
            for &(x1, y1, x2, y2) in &self.arrows_img {
                draw_arrow(
                    &mut pixmap,
                    ox + x1 as f32 * scale,
                    oy + y1 as f32 * scale,
                    ox + x2 as f32 * scale,
                    oy + y2 as f32 * scale,
                    2.8,
                );
            }
            for (idx, &(px, py)) in self.points_img.iter().enumerate() {
                draw_numbered_reticle(
                    &mut pixmap,
                    ox + px as f32 * scale,
                    oy + py as f32 * scale,
                    15.0,
                    8.0,
                    2.6,
                    (idx + 1) as u32,
                );
            }
        } else if !self.dragging {
            match self.mode {
                SelectionMode::Box => {
                    if let Some((x1, y1, x2, y2)) = self.box_img {
                        let rx = ox + x1.min(x2) as f32 * scale;
                        let ry = oy + y1.min(y2) as f32 * scale;
                        let rw = (x2.abs_diff(x1)) as f32 * scale;
                        let rh = (y2.abs_diff(y1)) as f32 * scale;
                        draw_canvas_scrim(
                            &mut pixmap,
                            ox,
                            oy,
                            draw_w as f32,
                            draw_h as f32,
                            rx,
                            ry,
                            rw,
                            rh,
                            110,
                        );
                        draw_highlight_box(&mut pixmap, rx, ry, rw, rh, 2.6);
                    }
                }
                SelectionMode::Point => {
                    if let Some((px, py)) = self.point_img {
                        let wx = ox + px as f32 * scale;
                        let wy = oy + py as f32 * scale;
                        let cw = self.crop_w.min(self.img_w);
                        let ch = self.crop_h.min(self.img_h);
                        let cl = px.saturating_sub(cw / 2).min(self.img_w.saturating_sub(cw));
                        let ct = py.saturating_sub(ch / 2).min(self.img_h.saturating_sub(ch));
                        let rx = ox + cl as f32 * scale;
                        let ry = oy + ct as f32 * scale;
                        let rw = cw as f32 * scale;
                        let rh = ch as f32 * scale;

                        draw_canvas_scrim(
                            &mut pixmap,
                            ox,
                            oy,
                            draw_w as f32,
                            draw_h as f32,
                            rx,
                            ry,
                            rw,
                            rh,
                            95,
                        );
                        if let Some(rect) = Rect::from_xywh(rx, ry, rw.max(1.0), rh.max(1.0)) {
                            let mut dash_paint = Paint::default();
                            dash_paint.set_color(Color::from_rgba8(255, 120, 108, 225));
                            dash_paint.anti_alias = true;
                            let dash_stroke = Stroke {
                                width: 1.8,
                                dash: StrokeDash::new(vec![6.0, 4.0], 0.0),
                                ..Stroke::default()
                            };
                            pixmap.stroke_path(
                                &PathBuilder::from_rect(rect),
                                &dash_paint,
                                &dash_stroke,
                                Transform::identity(),
                                None,
                            );
                        }
                        draw_reticle(&mut pixmap, wx, wy, 16.0, 9.0, 2.8);
                    }
                }
                SelectionMode::Full | SelectionMode::Annotated => {}
            }
        }

        // Draw active drag preview
        if self.dragging {
            let (sx, sy) = self.drag_start;
            let (cx, cy) = self.drag_curr;
            match self.tool {
                AnnotationTool::Arrow => {
                    draw_arrow(&mut pixmap, sx, sy, cx, cy, 2.8);
                }
                AnnotationTool::Freehand => {
                    let screen_pts: Vec<(f32, f32)> = self
                        .active_stroke
                        .iter()
                        .map(|&(px, py)| (ox + px as f32 * scale, oy + py as f32 * scale))
                        .collect();
                    draw_freehand_stroke(&mut pixmap, &screen_pts, 2.8);
                }
                AnnotationTool::Select if (cx - sx).abs() >= 10.0 || (cy - sy).abs() >= 10.0 => {
                    let rx = sx.min(cx);
                    let ry = sy.min(cy);
                    let rw = (cx - sx).abs();
                    let rh = (cy - sy).abs();
                    draw_canvas_scrim(
                        &mut pixmap,
                        ox,
                        oy,
                        draw_w as f32,
                        draw_h as f32,
                        rx,
                        ry,
                        rw,
                        rh,
                        110,
                    );
                    draw_highlight_box(&mut pixmap, rx, ry, rw, rh, 2.5);
                }
                _ => {}
            }
        }

        // Top toolbar chrome
        draw_filled_rect(
            &mut pixmap,
            0.0,
            0.0,
            self.win_w as f32,
            TOOLBAR_H as f32,
            Color::from_rgba8(22, 26, 35, 255),
        );
        draw_filled_rect(
            &mut pixmap,
            0.0,
            (TOOLBAR_H - 1) as f32,
            self.win_w as f32,
            1.0,
            Color::from_rgba8(44, 52, 68, 255),
        );

        // Brand pill
        draw_rounded_rect(
            &mut pixmap,
            14.0,
            13.0,
            98.0,
            30.0,
            6.0,
            Color::from_rgba8(239, 68, 68, 255),
        );
        draw_text(
            &mut pixmap,
            "SPOTBEAM",
            25,
            20,
            FontWeight::Bold,
            RasterHeight::Size16,
            [255, 255, 255],
        );

        // Status text
        let status_text = if self.has_multi_annotations() {
            let mut parts = Vec::new();
            if !self.points_img.is_empty() {
                parts.push(format!("{}pt", self.points_img.len()));
            }
            if !self.arrows_img.is_empty() {
                parts.push(format!("{}arr", self.arrows_img.len()));
            }
            if !self.freehand_strokes.is_empty() {
                parts.push(format!("{}draw", self.freehand_strokes.len()));
            }
            parts.join(" ")
        } else {
            match self.mode {
                SelectionMode::Point => {
                    let (px, py) = self.point_img.unwrap_or((0, 0));
                    format!("Point ({px}, {py})")
                }
                SelectionMode::Box => {
                    let (x1, y1, x2, y2) = self.box_img.unwrap_or((0, 0, 0, 0));
                    format!("Area {}x{}", x2.abs_diff(x1), y2.abs_diff(y1))
                }
                SelectionMode::Annotated => "Annotated".to_string(),
                SelectionMode::Full => match self.tool {
                    AnnotationTool::Select => "Click/drag to spotlight".to_string(),
                    AnnotationTool::MultiPoint => "Click to add #1, #2...".to_string(),
                    AnnotationTool::Arrow => "Drag to draw arrow".to_string(),
                    AnnotationTool::Freehand => "Drag to draw freehand".to_string(),
                },
            }
        };
        draw_text(
            &mut pixmap,
            &status_text,
            124,
            20,
            FontWeight::Regular,
            RasterHeight::Size16,
            [216, 222, 233],
        );

        // Note field in middle of toolbar
        let note_x = (124.0 + status_text.len() as f32 * 9.2 + 16.0)
            .min(self.btn_tool_point.x - 140.0)
            .max(310.0);
        let note_w = (self.btn_tool_point.x - 12.0 - note_x).max(0.0);
        if note_w > 100.0 {
            draw_rounded_rect(
                &mut pixmap,
                note_x,
                11.0,
                note_w,
                34.0,
                6.0,
                Color::from_rgba8(14, 17, 23, 255),
            );
            draw_rounded_border(
                &mut pixmap,
                note_x,
                11.0,
                note_w,
                34.0,
                6.0,
                Color::from_rgba8(55, 65, 81, 255),
            );
            let max_chars = ((note_w - 20.0) / 8.8).floor() as usize;
            if self.note.is_empty() {
                let placeholder = "Optional note...";
                let clipped: String = placeholder.chars().take(max_chars).collect();
                draw_text(
                    &mut pixmap,
                    &clipped,
                    note_x as i32 + 10,
                    20,
                    FontWeight::Regular,
                    RasterHeight::Size16,
                    [120, 130, 148],
                );
            } else {
                let display_note = if self.note.chars().count() > max_chars.saturating_sub(1) {
                    let skip = self
                        .note
                        .chars()
                        .count()
                        .saturating_sub(max_chars.saturating_sub(1));
                    self.note.chars().skip(skip).collect::<String>()
                } else {
                    self.note.clone()
                };
                let with_caret = format!("{display_note}_");
                draw_text(
                    &mut pixmap,
                    &with_caret,
                    note_x as i32 + 10,
                    20,
                    FontWeight::Regular,
                    RasterHeight::Size16,
                    [243, 244, 246],
                );
            }
        }

        // Annotation tool buttons & action buttons
        let (mx, my) = self.cursor_pos;
        let tool_buttons = [
            (self.btn_tool_point, "Point+", AnnotationTool::MultiPoint),
            (self.btn_tool_arrow, "Arrow", AnnotationTool::Arrow),
            (self.btn_tool_draw, "Draw", AnnotationTool::Freehand),
        ];
        for (btn, label, tool_kind) in tool_buttons {
            let active = self.tool == tool_kind;
            let bg = if active {
                Color::from_rgba8(79, 70, 229, 255)
            } else if btn.contains(mx, my) {
                Color::from_rgba8(52, 60, 76, 255)
            } else {
                Color::from_rgba8(32, 38, 49, 255)
            };
            draw_rounded_rect(&mut pixmap, btn.x, btn.y, btn.w, btn.h, 6.0, bg);
            let pad_x = ((btn.w - label.len() as f32 * 8.4) / 2.0).max(4.0) as i32;
            draw_text(
                &mut pixmap,
                label,
                btn.x as i32 + pad_x,
                btn.y as i32 + 9,
                if active {
                    FontWeight::Bold
                } else {
                    FontWeight::Regular
                },
                RasterHeight::Size16,
                if active {
                    [255, 255, 255]
                } else {
                    [216, 222, 233]
                },
            );
        }

        let undo_bg = if self.btn_undo.contains(mx, my) {
            Color::from_rgba8(52, 60, 76, 255)
        } else {
            Color::from_rgba8(38, 44, 56, 255)
        };
        draw_rounded_rect(
            &mut pixmap,
            self.btn_undo.x,
            self.btn_undo.y,
            self.btn_undo.w,
            self.btn_undo.h,
            6.0,
            undo_bg,
        );
        draw_text(
            &mut pixmap,
            "Undo",
            self.btn_undo.x as i32 + 12,
            self.btn_undo.y as i32 + 9,
            FontWeight::Regular,
            RasterHeight::Size16,
            if self.undo_stack.is_empty() {
                [120, 130, 148]
            } else {
                [229, 231, 235]
            },
        );

        let reset_bg = if self.btn_reset.contains(mx, my) {
            Color::from_rgba8(52, 60, 76, 255)
        } else {
            Color::from_rgba8(38, 44, 56, 255)
        };
        draw_rounded_rect(
            &mut pixmap,
            self.btn_reset.x,
            self.btn_reset.y,
            self.btn_reset.w,
            self.btn_reset.h,
            6.0,
            reset_bg,
        );
        draw_text(
            &mut pixmap,
            "Reset",
            self.btn_reset.x as i32 + 11,
            self.btn_reset.y as i32 + 9,
            FontWeight::Regular,
            RasterHeight::Size16,
            [229, 231, 235],
        );

        let cancel_bg = if self.btn_cancel.contains(mx, my) {
            Color::from_rgba8(52, 60, 76, 255)
        } else {
            Color::from_rgba8(38, 44, 56, 255)
        };
        draw_rounded_rect(
            &mut pixmap,
            self.btn_cancel.x,
            self.btn_cancel.y,
            self.btn_cancel.w,
            self.btn_cancel.h,
            6.0,
            cancel_bg,
        );
        draw_text(
            &mut pixmap,
            "Esc Cancel",
            self.btn_cancel.x as i32 + 8,
            self.btn_cancel.y as i32 + 9,
            FontWeight::Regular,
            RasterHeight::Size16,
            [229, 231, 235],
        );

        let attach_bg = if self.btn_attach.contains(mx, my) {
            Color::from_rgba8(220, 38, 38, 255)
        } else {
            Color::from_rgba8(239, 68, 68, 255)
        };
        draw_rounded_rect(
            &mut pixmap,
            self.btn_attach.x,
            self.btn_attach.y,
            self.btn_attach.w,
            self.btn_attach.h,
            6.0,
            attach_bg,
        );
        draw_text(
            &mut pixmap,
            "Attach [Enter]",
            self.btn_attach.x as i32 + 10,
            self.btn_attach.y as i32 + 9,
            FontWeight::Bold,
            RasterHeight::Size16,
            [255, 255, 255],
        );

        // Present pixmap into softbuffer surface (0x00RRGGBB)
        if let Some(surface) = &mut self.surface {
            if let (Some(w_nz), Some(h_nz)) =
                (NonZeroU32::new(self.win_w), NonZeroU32::new(self.win_h))
            {
                let _ = surface.resize(w_nz, h_nz);
                if let Ok(mut buffer) = surface.buffer_mut() {
                    for (dst, src) in buffer.iter_mut().zip(pixmap.data().as_chunks::<4>().0) {
                        *dst = ((src[0] as u32) << 16) | ((src[1] as u32) << 8) | (src[2] as u32);
                    }
                    let _ = buffer.present();
                }
            }
        }
    }
}

impl ApplicationHandler for OverlayApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Spotbeam — Click to Point or Drag to Highlight")
            .with_inner_size(LogicalSize::new(
                self.img_w.clamp(920, 1440),
                (self.img_h + TOOLBAR_H).clamp(620, 920),
            ))
            .with_maximized(true);

        if let Ok(win) = event_loop.create_window(attrs) {
            win.set_cursor(CursorIcon::Crosshair);
            let win = Rc::new(win);
            if let Ok(ctx) = SbContext::new(win.clone()) {
                if let Ok(surface) = Surface::new(&ctx, win.clone()) {
                    self.surface = Some(surface);
                }
            }
            win.request_redraw();
            self.window = Some(win);
        } else {
            event_loop.exit();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => self.cancel(event_loop),
            WindowEvent::Resized(_) => self.request_redraw(),
            WindowEvent::RedrawRequested => self.render(),
            WindowEvent::ModifiersChanged(mods) => {
                self.ctrl_held = mods.state().control_key();
            }
            WindowEvent::CursorMoved {
                position: PhysicalPosition { x, y },
                ..
            } => {
                let (fx, fy) = (x as f32, y as f32);
                self.cursor_pos = (fx, fy);
                if let Some(win) = &self.window {
                    if fy <= TOOLBAR_H as f32 {
                        let on_btn = self.btn_attach.contains(fx, fy)
                            || self.btn_cancel.contains(fx, fy)
                            || self.btn_reset.contains(fx, fy)
                            || self.btn_undo.contains(fx, fy)
                            || self.btn_tool_point.contains(fx, fy)
                            || self.btn_tool_arrow.contains(fx, fy)
                            || self.btn_tool_draw.contains(fx, fy);
                        win.set_cursor(if on_btn {
                            CursorIcon::Pointer
                        } else {
                            CursorIcon::Default
                        });
                    } else {
                        win.set_cursor(CursorIcon::Crosshair);
                    }
                }
                if self.dragging {
                    let clamped_y = fy.max(TOOLBAR_H as f32);
                    self.drag_curr = (fx, clamped_y);
                    if self.tool == AnnotationTool::Freehand {
                        let pt = widget_to_image_coords(
                            fx,
                            clamped_y,
                            self.img_w,
                            self.img_h,
                            self.scale,
                            self.offset_x,
                            self.offset_y,
                        );
                        if self.active_stroke.last() != Some(&pt) {
                            self.active_stroke.push(pt);
                        }
                    }
                }
                self.request_redraw();
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let (mx, my) = self.cursor_pos;
                match (button, state) {
                    (MouseButton::Right, ElementState::Pressed) => {
                        self.undo_last();
                        self.request_redraw();
                    }
                    (MouseButton::Left, ElementState::Pressed) => {
                        if my <= TOOLBAR_H as f32 {
                            if self.btn_attach.contains(mx, my) {
                                self.commit(event_loop);
                            } else if self.btn_cancel.contains(mx, my) {
                                self.cancel(event_loop);
                            } else if self.btn_reset.contains(mx, my) {
                                self.reset_selection();
                                self.request_redraw();
                            } else if self.btn_undo.contains(mx, my) {
                                self.undo_last();
                                self.request_redraw();
                            } else if self.btn_tool_point.contains(mx, my) {
                                self.tool = if self.tool == AnnotationTool::MultiPoint {
                                    AnnotationTool::Select
                                } else {
                                    AnnotationTool::MultiPoint
                                };
                                self.request_redraw();
                            } else if self.btn_tool_arrow.contains(mx, my) {
                                self.tool = if self.tool == AnnotationTool::Arrow {
                                    AnnotationTool::Select
                                } else {
                                    AnnotationTool::Arrow
                                };
                                self.request_redraw();
                            } else if self.btn_tool_draw.contains(mx, my) {
                                self.tool = if self.tool == AnnotationTool::Freehand {
                                    AnnotationTool::Select
                                } else {
                                    AnnotationTool::Freehand
                                };
                                self.request_redraw();
                            }
                        } else {
                            self.dragging = true;
                            self.drag_start = (mx, my);
                            self.drag_curr = (mx, my);
                            if self.tool == AnnotationTool::Freehand {
                                let pt = widget_to_image_coords(
                                    mx,
                                    my,
                                    self.img_w,
                                    self.img_h,
                                    self.scale,
                                    self.offset_x,
                                    self.offset_y,
                                );
                                self.active_stroke.clear();
                                self.active_stroke.push(pt);
                            }
                            self.request_redraw();
                        }
                    }
                    (MouseButton::Left, ElementState::Released) if self.dragging => {
                        self.dragging = false;
                        let (sx, sy) = self.drag_start;
                        let (ex, ey) = self.drag_curr;
                        match self.tool {
                            AnnotationTool::MultiPoint => {
                                let (px, py) = widget_to_image_coords(
                                    sx,
                                    sy,
                                    self.img_w,
                                    self.img_h,
                                    self.scale,
                                    self.offset_x,
                                    self.offset_y,
                                );
                                self.points_img.push((px, py));
                                self.point_img = Some((px, py));
                                self.undo_stack.push(AnnotationKind::Point);
                                self.mode = if self.has_multi_annotations() {
                                    SelectionMode::Annotated
                                } else {
                                    SelectionMode::Point
                                };
                            }
                            AnnotationTool::Arrow => {
                                let (x1, y1) = widget_to_image_coords(
                                    sx,
                                    sy,
                                    self.img_w,
                                    self.img_h,
                                    self.scale,
                                    self.offset_x,
                                    self.offset_y,
                                );
                                let (x2, y2) = widget_to_image_coords(
                                    ex,
                                    ey,
                                    self.img_w,
                                    self.img_h,
                                    self.scale,
                                    self.offset_x,
                                    self.offset_y,
                                );
                                if x2.abs_diff(x1) >= 6 || y2.abs_diff(y1) >= 6 {
                                    self.arrows_img.push((x1, y1, x2, y2));
                                    self.undo_stack.push(AnnotationKind::Arrow);
                                    self.mode = SelectionMode::Annotated;
                                }
                            }
                            AnnotationTool::Freehand => {
                                if !self.active_stroke.is_empty() {
                                    let stroke = std::mem::take(&mut self.active_stroke);
                                    self.freehand_strokes.push(stroke);
                                    self.undo_stack.push(AnnotationKind::Freehand);
                                    self.mode = SelectionMode::Annotated;
                                }
                            }
                            AnnotationTool::Select => {
                                if (ex - sx).abs() < 10.0 && (ey - sy).abs() < 10.0 {
                                    let (px, py) = widget_to_image_coords(
                                        sx,
                                        sy,
                                        self.img_w,
                                        self.img_h,
                                        self.scale,
                                        self.offset_x,
                                        self.offset_y,
                                    );
                                    self.mode = SelectionMode::Point;
                                    self.point_img = Some((px, py));
                                    self.box_img = None;
                                    self.points_img = vec![(px, py)];
                                    self.arrows_img.clear();
                                    self.freehand_strokes.clear();
                                    self.undo_stack = vec![AnnotationKind::Point];
                                } else {
                                    let (x1, y1) = widget_to_image_coords(
                                        sx,
                                        sy,
                                        self.img_w,
                                        self.img_h,
                                        self.scale,
                                        self.offset_x,
                                        self.offset_y,
                                    );
                                    let (x2, y2) = widget_to_image_coords(
                                        ex,
                                        ey,
                                        self.img_w,
                                        self.img_h,
                                        self.scale,
                                        self.offset_x,
                                        self.offset_y,
                                    );
                                    if x2.abs_diff(x1) < 6 || y2.abs_diff(y1) < 6 {
                                        self.mode = SelectionMode::Point;
                                        self.point_img = Some((x1, y1));
                                        self.box_img = None;
                                        self.points_img = vec![(x1, y1)];
                                        self.arrows_img.clear();
                                        self.freehand_strokes.clear();
                                        self.undo_stack = vec![AnnotationKind::Point];
                                    } else {
                                        self.mode = SelectionMode::Box;
                                        self.box_img =
                                            Some((x1.min(x2), y1.min(y2), x1.max(x2), y1.max(y2)));
                                        self.point_img = None;
                                        self.points_img.clear();
                                        self.arrows_img.clear();
                                        self.freehand_strokes.clear();
                                        self.undo_stack = vec![AnnotationKind::Box];
                                    }
                                }
                            }
                        }
                        if self.quick_commit && self.tool == AnnotationTool::Select {
                            self.commit(event_loop);
                        } else {
                            self.request_redraw();
                        }
                    }
                    _ => {}
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key,
                        state: ElementState::Pressed,
                        text,
                        ..
                    },
                ..
            } => match logical_key {
                Key::Named(NamedKey::Escape) => self.cancel(event_loop),
                Key::Named(NamedKey::Enter) => self.commit(event_loop),
                Key::Named(NamedKey::Backspace) => {
                    self.note.pop();
                    self.request_redraw();
                }
                Key::Character(ref c) if self.ctrl_held && c.eq_ignore_ascii_case("u") => {
                    self.note.clear();
                    self.request_redraw();
                }
                Key::Character(ref c) if self.ctrl_held && c.eq_ignore_ascii_case("z") => {
                    self.undo_last();
                    self.request_redraw();
                }
                Key::Character(ref c) if self.ctrl_held && c == "1" => {
                    self.tool = AnnotationTool::Select;
                    self.request_redraw();
                }
                Key::Character(ref c) if self.ctrl_held && c == "2" => {
                    self.tool = AnnotationTool::MultiPoint;
                    self.request_redraw();
                }
                Key::Character(ref c) if self.ctrl_held && c == "3" => {
                    self.tool = AnnotationTool::Arrow;
                    self.request_redraw();
                }
                Key::Character(ref c) if self.ctrl_held && c == "4" => {
                    self.tool = AnnotationTool::Freehand;
                    self.request_redraw();
                }
                _ => {
                    if !self.ctrl_held {
                        if let Some(t) = text {
                            for ch in t.chars() {
                                if !ch.is_control() && self.note.chars().count() < 240 {
                                    self.note.push(ch);
                                }
                            }
                            self.request_redraw();
                        }
                    }
                }
            },
            _ => {}
        }
    }
}

fn blit_rgba_to_pixmap(dst: &mut Pixmap, src: &RgbaImage, ox: i32, oy: i32) {
    let dw = dst.width() as i32;
    let dh = dst.height() as i32;
    let (sw, sh) = (src.width() as i32, src.height() as i32);
    let dst_data = dst.data_mut();
    let src_data = src.as_raw();

    for sy in 0..sh {
        let dy = oy + sy;
        if dy < TOOLBAR_H as i32 || dy >= dh {
            continue;
        }
        let sx_start = (-ox).max(0);
        let sx_end = (dw - ox).min(sw);
        if sx_start >= sx_end {
            continue;
        }
        let src_row = (sy * sw + sx_start) as usize * 4;
        let dst_row = (dy * dw + (ox + sx_start)) as usize * 4;
        let count = (sx_end - sx_start) as usize * 4;
        dst_data[dst_row..dst_row + count].copy_from_slice(&src_data[src_row..src_row + count]);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_canvas_scrim(
    pixmap: &mut Pixmap,
    cx: f32,
    cy: f32,
    cw: f32,
    ch: f32,
    hx: f32,
    hy: f32,
    hw: f32,
    hh: f32,
    alpha: u8,
) {
    let mut pb = PathBuilder::new();
    if let Some(outer) = Rect::from_xywh(cx, cy, cw.max(1.0), ch.max(1.0)) {
        pb.push_rect(outer);
    }
    if let Some(inner) = Rect::from_xywh(hx, hy, hw.max(1.0), hh.max(1.0)) {
        pb.push_rect(inner);
    }
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(0, 0, 0, alpha));
        pixmap.fill_path(
            &path,
            &paint,
            FillRule::EvenOdd,
            Transform::identity(),
            None,
        );
    }
}

fn draw_filled_rect(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, color: Color) {
    if let Some(rect) = Rect::from_xywh(x, y, w.max(1.0), h.max(1.0)) {
        let mut paint = Paint::default();
        paint.set_color(color);
        pixmap.fill_rect(rect, &paint, Transform::identity(), None);
    }
}

fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w / 2.0).min(h / 2.0);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();
    pb.finish()
}

fn draw_rounded_rect(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, color: Color) {
    if let Some(path) = rounded_rect_path(x, y, w, h, r) {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        pixmap.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

fn draw_rounded_border(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, color: Color) {
    if let Some(path) = rounded_rect_path(x, y, w, h, r) {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        let stroke = Stroke {
            width: 1.2,
            line_cap: LineCap::Round,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}

fn draw_text(
    pixmap: &mut Pixmap,
    text: &str,
    x: i32,
    y: i32,
    weight: FontWeight,
    height: RasterHeight,
    rgb: [u8; 3],
) {
    let pw = pixmap.width() as i32;
    let ph = pixmap.height() as i32;
    let data = pixmap.data_mut();
    let mut pen_x = x;

    for ch in text.chars() {
        let glyph = get_raster(ch, weight, height).or_else(|| get_raster('?', weight, height));
        let Some(raster) = glyph else {
            pen_x += 9;
            continue;
        };
        for (row_i, row) in raster.raster().iter().enumerate() {
            let dy = y + row_i as i32;
            if dy < 0 || dy >= ph {
                continue;
            }
            for (col_i, &intensity) in row.iter().enumerate() {
                if intensity == 0 {
                    continue;
                }
                let dx = pen_x + col_i as i32;
                if dx < 0 || dx >= pw {
                    continue;
                }
                let idx = (dy * pw + dx) as usize * 4;
                let a = intensity as u32;
                let inv = 255 - a;
                data[idx] = ((rgb[0] as u32 * a + data[idx] as u32 * inv) / 255) as u8;
                data[idx + 1] = ((rgb[1] as u32 * a + data[idx + 1] as u32 * inv) / 255) as u8;
                data[idx + 2] = ((rgb[2] as u32 * a + data[idx + 2] as u32 * inv) / 255) as u8;
                data[idx + 3] = 255;
            }
        }
        pen_x += raster.width() as i32;
    }
}

/// Launch the native Wayland/X11 Point & Highlight overlay on `image_path`.
pub fn run_point_overlay(
    image_path: &Path,
    crop_w: u32,
    crop_h: u32,
    quick_commit: bool,
) -> Result<OverlaySelection> {
    let src_img = image::open(image_path)
        .with_context(|| format!("Failed to open {} for overlay", image_path.display()))?
        .to_rgba8();

    let event_loop = EventLoop::new().context("Failed to initialize native display event loop")?;
    let mut app = OverlayApp::new(src_img, crop_w, crop_h, quick_commit);
    event_loop
        .run_app(&mut app)
        .context("Native overlay event loop exited with error")?;
    Ok(app.result)
}
