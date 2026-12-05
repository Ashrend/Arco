use std::io::Cursor;

use arcade_chart::{ArcLineType, Chart, ChartTimeMs, EventKind, TimingGroupAttributes};
use arcade_editor::DraftPreview;
use arcade_playback::Timeline;
use arcade_presentation::playfield::{CameraMode, Playfield, Preview, Texture, Viewport};

use crate::spatial::{camera_mode_name, rasterize_tri};

/// Hook implemented by the desktop GPU renderer to supply live Vulkan 3D frames to MCP.
pub trait PreviewRenderer {
    #[allow(clippy::too_many_arguments)]
    fn render_frame_png(
        &mut self,
        chart: &Chart,
        timeline: &Timeline,
        time: ChartTimeMs,
        camera_mode: CameraMode,
        width: u32,
        height: u32,
        draft: Option<DraftPreview<'_>>,
    ) -> Result<Vec<u8>, String>;
}

/// Simple RGBA8 software canvas for crisp diagrams, HUD badges, and headless 3D fallback.
pub struct Canvas {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

impl Canvas {
    pub fn new(width: usize, height: usize, bg: [u8; 4]) -> Self {
        let mut pixels = vec![0u8; width * height * 4];
        for px in pixels.chunks_exact_mut(4) {
            px.copy_from_slice(&bg);
        }
        Self {
            width,
            height,
            pixels,
        }
    }

    #[inline]
    pub fn blend_pixel(&mut self, x: i32, y: i32, color: [u8; 4]) {
        if x < 0 || y < 0 {
            return;
        }
        let (x, y) = (x as usize, y as usize);
        if x >= self.width || y >= self.height {
            return;
        }
        let idx = (y * self.width + x) * 4;
        let a = u32::from(color[3]);
        if a == 255 {
            self.pixels[idx..idx + 4].copy_from_slice(&color);
        } else if a > 0 {
            let inv = 255 - a;
            for (dst, &src) in self.pixels[idx..idx + 3].iter_mut().zip(&color[..3]) {
                *dst = ((u32::from(src) * a + u32::from(*dst) * inv) / 255) as u8;
            }
            self.pixels[idx + 3] = 255;
        }
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: [u8; 4]) {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.width as i32);
        let y1 = (y + h).min(self.height as i32);
        for py in y0..y1 {
            for px in x0..x1 {
                self.blend_pixel(px, py, color);
            }
        }
    }

    pub fn stroke_rect(&mut self, x: i32, y: i32, w: i32, h: i32, thickness: i32, color: [u8; 4]) {
        let t = thickness.max(1);
        self.fill_rect(x, y, w, t, color);
        self.fill_rect(x, y + h - t, w, t, color);
        self.fill_rect(x, y, t, h, color);
        self.fill_rect(x + w - t, y, t, h, color);
    }

    pub fn fill_circle(&mut self, cx: i32, cy: i32, r: i32, color: [u8; 4]) {
        let r2 = r * r;
        for dy in -r..=r {
            for dx in -r..=r {
                if dx * dx + dy * dy <= r2 {
                    self.blend_pixel(cx + dx, cy + dy, color);
                }
            }
        }
    }

    pub fn draw_line(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        thickness: f32,
        color: [u8; 4],
    ) {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let steps = dx.abs().max(dy.abs()).ceil().max(1.0) as i32;
        let radius = (thickness * 0.5).floor() as i32;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let px = (x0 + dx * t).round() as i32;
            let py = (y0 + dy * t).round() as i32;
            if radius <= 0 {
                self.blend_pixel(px, py, color);
            } else {
                self.fill_circle(px, py, radius, color);
            }
        }
    }

    pub fn draw_dashed_line(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        dash: f32,
        color: [u8; 4],
    ) {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let len = dx.hypot(dy);
        if len < 0.5 {
            return;
        }
        let steps = len.ceil() as i32;
        let period = (dash.max(2.0) * 2.0) as i32;
        let on = dash.max(2.0) as i32;
        for i in 0..=steps {
            if (i % period) < on {
                let t = i as f32 / steps as f32;
                self.blend_pixel(
                    (x0 + dx * t).round() as i32,
                    (y0 + dy * t).round() as i32,
                    color,
                );
            }
        }
    }

    /// Minimal built-in 5x7 ASCII bitmap text for coordinates, timestamps, and HUD labels.
    pub fn draw_text(&mut self, x: i32, y: i32, text: &str, scale: i32, color: [u8; 4]) {
        let scale = scale.max(1);
        let mut cursor_x = x;
        for ch in text.chars() {
            let glyph = ascii_glyph_5x7(ch);
            for (row, bits) in glyph.iter().enumerate() {
                for col in 0..5 {
                    if (bits >> (4 - col)) & 1 == 1 {
                        self.fill_rect(
                            cursor_x + col * scale,
                            y + (row as i32) * scale,
                            scale,
                            scale,
                            color,
                        );
                    }
                }
            }
            cursor_x += 6 * scale;
        }
    }

    pub fn encode_png(&self) -> Result<Vec<u8>, String> {
        encode_rgba_png(self.width as u32, self.height as u32, &self.pixels)
    }
}

pub fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("PNG 编码头失败: {e}"))?;
        writer
            .write_image_data(rgba)
            .map_err(|e| format!("PNG 编码数据失败: {e}"))?;
    }
    Ok(out)
}

pub fn decode_rgba_png(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::ALPHA | png::Transformations::EXPAND);
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("PNG 解码失败: {e}"))?;
    let mut buf = vec![0u8; reader.output_buffer_size().unwrap_or(0)];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("PNG 帧读取失败: {e}"))?;
    let bytes = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => bytes.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for rgb in bytes.chunks_exact(3) {
                out.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            }
            out
        }
        other => return Err(format!("不支持的 PNG 像素格式: {other:?}")),
    };
    Ok((info.width, info.height, rgba))
}

fn arc_rgb(color: i32, line_type: ArcLineType, is_draft: bool) -> [u8; 4] {
    if is_draft {
        return [255, 210, 70, 235];
    }
    match line_type {
        ArcLineType::Void => [215, 222, 240, 195],
        ArcLineType::Designant => [255, 130, 190, 220],
        ArcLineType::Normal => match color {
            0 => [64, 196, 255, 245], // Blue
            1 => [255, 86, 140, 245], // Red
            2 => [88, 228, 136, 245], // Green
            3 => [255, 196, 92, 245], // Sized
            _ => [190, 170, 255, 245],
        },
    }
}

/// Renders a crisp 2D frontal `(X, Y)` cross-section plane at `time_ms` with optional `±window_ms` trail.
pub fn render_cross_section_png(
    chart: &Chart,
    draft: Option<DraftPreview<'_>>,
    time: ChartTimeMs,
    window_ms: i64,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, String> {
    let w = width.clamp(320, 1920) as usize;
    let h = height.clamp(240, 1080) as usize;
    let window = window_ms.clamp(0, 2_000);
    let mut canvas = Canvas::new(w, h, [16, 19, 30, 255]);

    let pad_l = 52.0f32;
    let pad_r = 24.0f32;
    let pad_t = 36.0f32;
    let pad_b = 34.0f32;
    let plot_w = (w as f32 - pad_l - pad_r).max(10.0);
    let plot_h = (h as f32 - pad_t - pad_b).max(10.0);

    let x_min = -0.75f32;
    let x_max = 1.75f32;
    let y_min = -0.18f32;
    let y_max = 1.50f32;

    let map_x = |ax: f32| pad_l + ((ax - x_min) / (x_max - x_min)) * plot_w;
    let map_y = |ay: f32| pad_t + (1.0 - (ay - y_min) / (y_max - y_min)) * plot_h;

    // Subtle 4-lane playfield backdrop columns.
    for lane in 0..4 {
        let lx0 = -0.5 + lane as f32 * 0.5;
        let lx1 = lx0 + 0.5;
        let px0 = map_x(lx0).round() as i32;
        let px1 = map_x(lx1).round() as i32;
        let tint = if lane % 2 == 0 {
            [24, 29, 46, 255]
        } else {
            [29, 35, 54, 255]
        };
        canvas.fill_rect(
            px0,
            pad_t.round() as i32,
            (px1 - px0).max(1),
            plot_h.round() as i32,
            tint,
        );
    }

    // Coordinate grid every 0.25 in X and Y.
    for step in -3..=7 {
        let gx = step as f32 * 0.25;
        let px = map_x(gx);
        let major = (step % 2) == 0;
        let col = if major {
            [62, 74, 108, 200]
        } else {
            [40, 48, 72, 140]
        };
        canvas.draw_line(px, pad_t, px, pad_t + plot_h, 1.0, col);
        if major && (-0.5..=1.5).contains(&gx) {
            let label = format!("{gx:.1}");
            canvas.draw_text(
                px.round() as i32 - 10,
                (pad_t + plot_h) as i32 + 6,
                &label,
                1,
                [150, 165, 200, 255],
            );
        }
    }
    for step in 0..=6 {
        let gy = step as f32 * 0.25;
        let py = map_y(gy);
        let col = if (gy - 1.0).abs() < 0.01 {
            [92, 188, 255, 230] // Sky input line
        } else if gy.abs() < 0.01 {
            [225, 232, 250, 235] // Ground judgment line
        } else {
            [42, 50, 74, 160]
        };
        let thick = if (gy - 1.0).abs() < 0.01 || gy.abs() < 0.01 {
            2.0
        } else {
            1.0
        };
        canvas.draw_line(pad_l, py, pad_l + plot_w, py, thick, col);
        let label = format!("{gy:.2}");
        canvas.draw_text(
            6,
            py.round() as i32 - 3,
            &label,
            1,
            if (gy - 1.0).abs() < 0.01 {
                [120, 205, 255, 255]
            } else {
                [150, 165, 200, 255]
            },
        );
    }

    // Lane labels 1..4 along ground plane.
    for lane in 1..=4 {
        let cx = map_x((lane as f32 - 1.5) / 2.0).round() as i32;
        canvas.draw_text(
            cx - 3,
            map_y(0.0).round() as i32 + 6,
            &format!("L{lane}"),
            1,
            [185, 200, 235, 255],
        );
    }

    // Helper to draw a slice of events.
    let draw_events = |canvas: &mut Canvas,
                       events: &[arcade_chart::Event],
                       attrs: Option<&TimingGroupAttributes>,
                       is_draft: bool| {
        let no_input = attrs.is_some_and(TimingGroupAttributes::no_input);
        for event in events {
            if !is_draft && draft.is_some_and(|d| d.hides(event.id)) {
                continue;
            }
            match &event.kind {
                EventKind::Tap(tap) if (tap.timing.0 - time.0).abs() <= window.max(40) => {
                    let cx = map_x(tap.lane.arc_x()).round() as i32;
                    let cy = map_y(0.0).round() as i32;
                    let half = (0.20 / (x_max - x_min) * plot_w).round() as i32;
                    let col = if is_draft {
                        [255, 210, 70, 240]
                    } else if no_input {
                        [160, 165, 190, 160]
                    } else {
                        [230, 245, 255, 245]
                    };
                    canvas.fill_rect(cx - half, cy - 5, half * 2, 10, col);
                    canvas.stroke_rect(cx - half, cy - 5, half * 2, 10, 1, [40, 140, 255, 255]);
                }
                EventKind::Hold(hold)
                    if hold.timing.0 - window <= time.0 && time.0 <= hold.end_timing.0 + window =>
                {
                    let cx = map_x(hold.lane.arc_x()).round() as i32;
                    let cy = map_y(0.0).round() as i32;
                    let half = (0.21 / (x_max - x_min) * plot_w).round() as i32;
                    let col = if is_draft {
                        [255, 190, 60, 215]
                    } else {
                        [115, 175, 255, 215]
                    };
                    canvas.fill_rect(cx - half, cy - 7, half * 2, 14, col);
                }
                EventKind::Arc(arc) => {
                    let spec = &arc.spec;
                    let w_start = time.0 - window;
                    let w_end = time.0 + window;
                    if spec.end_timing.0 >= w_start && spec.timing.0 <= w_end {
                        let col = arc_rgb(spec.color, spec.line_type, is_draft);
                        let trail_col = [col[0], col[1], col[2], (col[3] / 2).max(75)];
                        let seg_start = spec.timing.0.max(w_start);
                        let seg_end = spec.end_timing.0.min(w_end);
                        let steps = 16usize;
                        let mut prev: Option<[f32; 2]> = None;
                        for i in 0..=steps {
                            let frac = i as f32 / steps as f32;
                            let st = seg_start + ((seg_end - seg_start) as f32 * frac) as i64;
                            let [ax, ay] = spec.coordinates_at(spec.fraction_at(ChartTimeMs(st)));
                            let pt = [map_x(ax), map_y(ay)];
                            if let Some(p0) = prev {
                                if spec.line_type == ArcLineType::Void {
                                    canvas.draw_dashed_line(
                                        p0[0], p0[1], pt[0], pt[1], 4.0, trail_col,
                                    );
                                } else {
                                    canvas.draw_line(p0[0], p0[1], pt[0], pt[1], 3.0, trail_col);
                                }
                            }
                            prev = Some(pt);
                        }
                        // Highlight exact position at `time`.
                        if spec.timing.0 <= time.0 && time.0 <= spec.end_timing.0 {
                            let [ax, ay] = spec.coordinates_at(spec.fraction_at(time));
                            let radius = if spec.line_type == ArcLineType::Normal {
                                6
                            } else {
                                4
                            };
                            canvas.fill_circle(
                                map_x(ax).round() as i32,
                                map_y(ay).round() as i32,
                                radius,
                                col,
                            );
                        }
                    }
                    // ArcTaps within window.
                    for tap in arc.taps() {
                        if (tap.timing.0 - time.0).abs() <= window.max(40) {
                            let [ax, ay] = spec.coordinates_at(spec.fraction_at(tap.timing));
                            let cx = map_x(ax).round() as i32;
                            let cy = map_y(ay).round() as i32;
                            let half_w = (0.19 / (x_max - x_min) * plot_w).round() as i32;
                            let col = if is_draft {
                                [255, 225, 95, 245]
                            } else {
                                [238, 228, 255, 245]
                            };
                            canvas.fill_rect(cx - half_w, cy - 4, half_w * 2, 8, col);
                            canvas.stroke_rect(
                                cx - half_w,
                                cy - 4,
                                half_w * 2,
                                8,
                                1,
                                [255, 110, 190, 255],
                            );
                        }
                    }
                }
                EventKind::Flick(flick) if (flick.timing.0 - time.0).abs() <= window.max(40) => {
                    let cx = map_x(flick.position[0]).round() as i32;
                    let cy = map_y(flick.position[1]).round() as i32;
                    canvas.fill_circle(cx, cy, 5, [255, 155, 65, 245]);
                }
                _ => {}
            }
        }
    };

    draw_events(&mut canvas, chart.events(), None, false);
    for group in chart.timing_groups() {
        draw_events(&mut canvas, group.events(), Some(&group.attributes), false);
    }
    let mut staging_count = 0usize;
    if let Some(d) = draft {
        staging_count = d.notes.len();
        for note in d.notes {
            let attrs = note
                .group
                .and_then(|gid| chart.timing_group(gid))
                .map(|g| &g.attributes);
            draw_events(&mut canvas, std::slice::from_ref(&note.event), attrs, true);
        }
    }

    // Top HUD header.
    canvas.fill_rect(0, 0, w as i32, 26, [10, 12, 20, 240]);
    let header = format!(
        "CROSS-SECTION  T={}MS  WIN=+/-{}MS  STAGING:{}",
        time.0, window, staging_count
    );
    canvas.draw_text(10, 9, &header, 1, [225, 235, 255, 255]);
    canvas.stroke_rect(
        pad_l.round() as i32,
        pad_t.round() as i32,
        plot_w.round() as i32,
        plot_h.round() as i32,
        1,
        [78, 92, 132, 220],
    );

    canvas.encode_png()
}

/// Renders a distortion-free 2D top-down `(X, time)` orthographic view across `[start_ms, end_ms]`.
#[allow(clippy::too_many_arguments)]
pub fn render_orthographic_png(
    chart: &Chart,
    timeline: &Timeline,
    draft: Option<DraftPreview<'_>>,
    start_ms: i64,
    end_ms: i64,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, String> {
    let w = width.clamp(320, 1920) as usize;
    let h = height.clamp(320, 1600) as usize;
    let start = start_ms.min(end_ms);
    let end = start_ms.max(end_ms).max(start + 100);
    let span = (end - start) as f32;

    let mut canvas = Canvas::new(w, h, [14, 17, 27, 255]);
    let pad_l = 66.0f32;
    let pad_r = 22.0f32;
    let pad_t = 32.0f32;
    let pad_b = 28.0f32;
    let plot_w = (w as f32 - pad_l - pad_r).max(10.0);
    let plot_h = (h as f32 - pad_t - pad_b).max(10.0);

    let x_min = -0.75f32;
    let x_max = 1.75f32;
    let map_x = |ax: f32| pad_l + ((ax - x_min) / (x_max - x_min)) * plot_w;
    // Time flows bottom-to-top just like Arcaea playfield.
    let map_t = |ms: i64| pad_t + (1.0 - (ms - start) as f32 / span) * plot_h;

    // 4 ground lane columns.
    for lane in 0..4 {
        let lx0 = -0.5 + lane as f32 * 0.5;
        let lx1 = lx0 + 0.5;
        let px0 = map_x(lx0).round() as i32;
        let px1 = map_x(lx1).round() as i32;
        let tint = if lane % 2 == 0 {
            [23, 28, 44, 255]
        } else {
            [28, 34, 52, 255]
        };
        canvas.fill_rect(
            px0,
            pad_t.round() as i32,
            (px1 - px0).max(1),
            plot_h.round() as i32,
            tint,
        );
    }

    // Vertical lane boundaries.
    for boundary in 0..=4 {
        let bx = -0.5 + boundary as f32 * 0.5;
        let px = map_x(bx);
        canvas.draw_line(px, pad_t, px, pad_t + plot_h, 1.0, [68, 82, 120, 210]);
    }
    for lane in 1..=4 {
        let cx = map_x((lane as f32 - 1.5) / 2.0).round() as i32;
        canvas.draw_text(
            cx - 4,
            (pad_t + plot_h) as i32 + 8,
            &format!("L{lane}"),
            1,
            [185, 200, 235, 255],
        );
    }

    // Beat lines from Timeline.
    let mut beats = Vec::new();
    timeline
        .scroll(None)
        .beat_lines(ChartTimeMs(start), ChartTimeMs(end), 4.0, &mut beats);
    for b in &beats {
        if b.time.0 < start || b.time.0 > end {
            continue;
        }
        let py = map_t(b.time.0);
        let col = if b.importance == 0 {
            [86, 178, 195, 195]
        } else {
            [45, 56, 82, 130]
        };
        canvas.draw_line(pad_l, py, pad_l + plot_w, py, 1.0, col);
    }

    // Evenly spaced ms axis ticks on left margin.
    let tick_count = 6;
    for i in 0..=tick_count {
        let ms = start + ((end - start) * i) / tick_count;
        let py = map_t(ms).round() as i32;
        canvas.draw_text(6, py - 3, &format!("{ms}"), 1, [155, 170, 205, 255]);
    }

    let draw_events = |canvas: &mut Canvas, events: &[arcade_chart::Event], is_draft: bool| {
        for event in events {
            if !is_draft && draft.is_some_and(|d| d.hides(event.id)) {
                continue;
            }
            match &event.kind {
                EventKind::Hold(hold) => {
                    if hold.end_timing.0 < start || hold.timing.0 > end {
                        continue;
                    }
                    let cx = map_x(hold.lane.arc_x()).round() as i32;
                    let half = (0.18 / (x_max - x_min) * plot_w).round() as i32;
                    let y0 = map_t(hold.end_timing.0.min(end)).round() as i32;
                    let y1 = map_t(hold.timing.0.max(start)).round() as i32;
                    let col = if is_draft {
                        [255, 200, 70, 200]
                    } else {
                        [95, 155, 235, 195]
                    };
                    canvas.fill_rect(cx - half, y0, half * 2, (y1 - y0).max(2), col);
                }
                EventKind::Tap(tap) => {
                    if tap.timing.0 < start || tap.timing.0 > end {
                        continue;
                    }
                    let cx = map_x(tap.lane.arc_x()).round() as i32;
                    let cy = map_t(tap.timing.0).round() as i32;
                    let half = (0.20 / (x_max - x_min) * plot_w).round() as i32;
                    let col = if is_draft {
                        [255, 215, 75, 245]
                    } else {
                        [235, 245, 255, 245]
                    };
                    canvas.fill_rect(cx - half, cy - 3, half * 2, 6, col);
                }
                EventKind::Arc(arc) => {
                    let spec = &arc.spec;
                    if spec.end_timing.0 >= start && spec.timing.0 <= end {
                        let col = arc_rgb(spec.color, spec.line_type, is_draft);
                        let seg_s = spec.timing.0.max(start);
                        let seg_e = spec.end_timing.0.min(end);
                        let steps = 20usize;
                        let mut prev: Option<[f32; 2]> = None;
                        for i in 0..=steps {
                            let f = i as f32 / steps as f32;
                            let st = seg_s + ((seg_e - seg_s) as f32 * f) as i64;
                            let [ax, _ay] = spec.coordinates_at(spec.fraction_at(ChartTimeMs(st)));
                            let pt = [map_x(ax), map_t(st)];
                            if let Some(p0) = prev {
                                if spec.line_type == ArcLineType::Void {
                                    canvas.draw_dashed_line(p0[0], p0[1], pt[0], pt[1], 4.0, col);
                                } else {
                                    canvas.draw_line(p0[0], p0[1], pt[0], pt[1], 3.0, col);
                                }
                            }
                            prev = Some(pt);
                        }
                    }
                    for tap in arc.taps() {
                        if tap.timing.0 < start || tap.timing.0 > end {
                            continue;
                        }
                        let [ax, _] = spec.coordinates_at(spec.fraction_at(tap.timing));
                        let cx = map_x(ax).round() as i32;
                        let cy = map_t(tap.timing.0).round() as i32;
                        let half = (0.17 / (x_max - x_min) * plot_w).round() as i32;
                        let col = if is_draft {
                            [255, 225, 95, 245]
                        } else {
                            [255, 130, 215, 245]
                        };
                        canvas.fill_rect(cx - half, cy - 3, half * 2, 6, col);
                    }
                }
                EventKind::Flick(flick) => {
                    if flick.timing.0 < start || flick.timing.0 > end {
                        continue;
                    }
                    let cx = map_x(flick.position[0]).round() as i32;
                    let cy = map_t(flick.timing.0).round() as i32;
                    canvas.fill_circle(cx, cy, 4, [255, 160, 70, 245]);
                }
                _ => {}
            }
        }
    };

    draw_events(&mut canvas, chart.events(), false);
    for group in chart.timing_groups() {
        draw_events(&mut canvas, group.events(), false);
    }
    let mut staging_count = 0usize;
    if let Some(d) = draft {
        staging_count = d.notes.len();
        for note in d.notes {
            draw_events(&mut canvas, std::slice::from_ref(&note.event), true);
        }
    }

    canvas.fill_rect(0, 0, w as i32, 24, [10, 12, 20, 240]);
    let header = format!("ORTHO TOP  {}..{}MS  STAGING:{}", start, end, staging_count);
    canvas.draw_text(10, 8, &header, 1, [225, 235, 255, 255]);
    canvas.stroke_rect(
        pad_l.round() as i32,
        pad_t.round() as i32,
        plot_w.round() as i32,
        plot_h.round() as i32,
        1,
        [78, 92, 132, 220],
    );

    canvas.encode_png()
}

/// Software 3D playfield renderer using the exact `Playfield::build` geometry and camera projection.
/// Used in headless `--mcp` mode (and as fallback if GPU readback is unavailable).
#[allow(clippy::too_many_arguments)]
pub fn render_software_3d_png(
    chart: &Chart,
    timeline: &Timeline,
    draft: Option<DraftPreview<'_>>,
    time: ChartTimeMs,
    camera_mode: CameraMode,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, String> {
    let w = width.clamp(320, 1280) as usize;
    let h = height.clamp(180, 720) as usize;
    let mut canvas = Canvas::new(w, h, [14, 16, 26, 255]);
    let mut depth = vec![f32::INFINITY; w * h];

    let mut playfield = Playfield::default();
    playfield.camera_mode = camera_mode;
    playfield.hide_track_cursor = true;
    let viewport = Viewport::new([0, 0], [w as u32, h as u32]).ok_or("无效视口尺寸")?;
    let preview = Preview {
        chart,
        timeline,
        time,
        group: None,
        grid_density: 4.0,
        selected: &[],
        draft,
        auto_judge: false,
        play_start: None,
    };
    let frame = playfield.prepare_preview(viewport, None, preview);
    let vp = frame.view_projection;

    for tri in frame.vertices.chunks_exact(3) {
        if tri[0].screen_space {
            continue;
        }
        let tex = tri[0].texture;
        if matches!(
            tex,
            Texture::Background(_) | Texture::BackgroundDarken | Texture::Cover
        ) {
            continue;
        }
        let Some(screen) = project_triangle(
            &vp,
            [tri[0].position, tri[1].position, tri[2].position],
            w as f32,
            h as f32,
        ) else {
            continue;
        };
        let color = shade_vertex_color(tex, tri[0].color);
        if color[3] < 8 {
            continue;
        }
        rasterize_tri(screen, w, h, |idx, z| {
            if z < depth[idx] {
                if color[3] >= 220 {
                    depth[idx] = z;
                }
                let px = (idx % w) as i32;
                let py = (idx / w) as i32;
                canvas.blend_pixel(px, py, color);
            }
        });
    }

    canvas.fill_rect(0, 0, w as i32, 24, [10, 12, 20, 225]);
    let label = format!(
        "3D {}  T={}MS  (SW-PREVIEW)",
        camera_mode_name(camera_mode).to_ascii_uppercase(),
        time.0
    );
    canvas.draw_text(10, 8, &label, 1, [225, 235, 255, 255]);
    canvas.encode_png()
}

fn project_triangle(
    vp: &[[f32; 4]; 4],
    pts: [[f32; 3]; 3],
    w: f32,
    h: f32,
) -> Option<[[f32; 3]; 3]> {
    let mut out = [[0.0f32; 3]; 3];
    for (i, pos) in pts.iter().enumerate() {
        let x = vp[0][0] * pos[0] + vp[1][0] * pos[1] + vp[2][0] * pos[2] + vp[3][0];
        let y = vp[0][1] * pos[0] + vp[1][1] * pos[1] + vp[2][1] * pos[2] + vp[3][1];
        let z = vp[0][2] * pos[0] + vp[1][2] * pos[1] + vp[2][2] * pos[2] + vp[3][2];
        let pw = vp[0][3] * pos[0] + vp[1][3] * pos[1] + vp[2][3] * pos[2] + vp[3][3];
        if pw <= 0.05 {
            return None;
        }
        let inv = 1.0 / pw;
        let nz = z * inv;
        if !(0.0..=1.0).contains(&nz) {
            return None;
        }
        out[i] = [(x * inv * 0.5 + 0.5) * w, (0.5 - y * inv * 0.5) * h, nz];
    }
    Some(out)
}

fn shade_vertex_color(texture: Texture, vcol: [f32; 4]) -> [u8; 4] {
    let base: [f32; 4] = match texture {
        Texture::Track(_) | Texture::ExtraLane(_) => [0.14, 0.16, 0.24, 1.0],
        Texture::Divider | Texture::CriticalLine | Texture::ExtraCriticalLine => {
            [0.52, 0.58, 0.78, 1.0]
        }
        Texture::SkyInputLine | Texture::SkyInputLabel => [0.38, 0.78, 1.0, 0.95],
        Texture::Tap(_) => [0.92, 0.96, 1.0, 1.0],
        Texture::Hold(_, _) => [0.55, 0.76, 1.0, 0.92],
        Texture::ArcTap(_) | Texture::SfxArcTap(_, _) => [0.95, 0.72, 0.98, 1.0],
        Texture::ArcShadow | Texture::ArcTapShadow | Texture::SfxArcTapShadow => {
            [0.08, 0.09, 0.14, 0.45]
        }
        Texture::ArcBody(_) | Texture::ArcCap | Texture::ArcBackCap | Texture::ArcConnection => {
            [1.0, 1.0, 1.0, 0.9]
        }
        Texture::Flick => [1.0, 0.62, 0.25, 1.0],
        _ => [1.0, 1.0, 1.0, 1.0],
    };
    [
        (base[0] * vcol[0] * 255.0).clamp(0.0, 255.0) as u8,
        (base[1] * vcol[1] * 255.0).clamp(0.0, 255.0) as u8,
        (base[2] * vcol[2] * 255.0).clamp(0.0, 255.0) as u8,
        (base[3] * vcol[3] * 255.0).clamp(0.0, 255.0) as u8,
    ]
}

/// Composites multiple PNG frames into a single tiled strip PNG with timestamp labels.
pub fn compose_strip_png(frames: &[(String, Vec<u8>)], columns: usize) -> Result<Vec<u8>, String> {
    if frames.is_empty() {
        return Err("没有可拼接的帧".into());
    }
    let mut decoded = Vec::with_capacity(frames.len());
    let mut tile_w = 0u32;
    let mut tile_h = 0u32;
    for (label, bytes) in frames {
        let (w, h, rgba) = decode_rgba_png(bytes)?;
        tile_w = tile_w.max(w);
        tile_h = tile_h.max(h);
        decoded.push((label.as_str(), w, h, rgba));
    }
    let cols = columns.clamp(1, frames.len());
    let rows = frames.len().div_ceil(cols);
    let gap = 4usize;
    let header_h = 18usize;
    let cell_w = tile_w as usize + gap;
    let cell_h = tile_h as usize + header_h + gap;
    let total_w = cols * cell_w + gap;
    let total_h = rows * cell_h + gap;

    let mut out = Canvas::new(total_w, total_h, [10, 12, 18, 255]);
    for (idx, (label, fw, fh, rgba)) in decoded.into_iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let ox = gap + col * cell_w;
        let oy = gap + row * cell_h;
        out.fill_rect(
            ox as i32,
            oy as i32,
            tile_w as i32,
            header_h as i32,
            [22, 27, 42, 255],
        );
        out.draw_text(ox as i32 + 6, oy as i32 + 5, label, 1, [230, 240, 255, 255]);
        let img_y = oy + header_h;
        for y in 0..(fh as usize) {
            let src_off = y * (fw as usize) * 4;
            let dst_off = ((img_y + y) * out.width + ox) * 4;
            let len = (fw as usize) * 4;
            out.pixels[dst_off..dst_off + len].copy_from_slice(&rgba[src_off..src_off + len]);
        }
    }
    out.encode_png()
}

fn ascii_glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        '=' => [0x00, 0x00, 0x1F, 0x00, 0x1F, 0x00, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        ':' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        _ => [0x00; 7],
    }
}
