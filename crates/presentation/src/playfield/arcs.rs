mod geometry;
mod shape;
mod tap;
pub(super) use geometry::ArcGeometry;
pub use tap::SfxMesh;

use arcade_chart::{
    ArcLineType, ArcNote, ArcSpec, ChartTimeMs, EventId, EventKind, TimingGroup,
    TimingGroupAttributes,
};
use arcade_playback::{SceneFrame, ScrollMap};
use shape::{Segment, Shape};

use super::{
    NoteHit, NoteSkin, Preview, SkinSide, Texture, Vertex,
    camera::Camera,
    flash::LongFlashes,
    mesh::{Material, strip},
    track::lane_center,
};

pub(super) fn draw_notes(
    vertices: &mut ArcGeometry,
    preview: &Preview<'_>,
    style: (SkinSide, &NoteSkin),
    scene: &SceneFrame,
    camera: &Camera,
    flashes: &mut LongFlashes,
) {
    let style = (style.0, style.1, camera);
    draw_group(vertices, preview, style, None, scene, flashes);
    for group in preview.chart.timing_groups() {
        draw_group(vertices, preview, style, Some(group), scene, flashes);
    }
    for draft in preview.draft.into_iter().flat_map(|draft| draft.notes) {
        let EventKind::Arc(note) = &draft.event.kind else {
            continue;
        };
        if draft
            .group
            .is_some_and(|group| scene.is_group_hidden(group))
        {
            continue;
        }
        let attributes = draft.group.and_then(|id| {
            preview
                .draft
                .and_then(|d| d.group_attributes(preview.chart, id))
                .or_else(|| preview.chart.timing_group(id).map(|g| &g.attributes))
        });
        ArcDraw {
            note,
            id: draft.event.id,
            scroll: preview.timeline.scroll(draft.group),
            preview,
            side: style.0,
            skin: style.1,
            camera: style.2,
            no_input: attributes.is_some_and(TimingGroupAttributes::no_input),
            group_hidden: false,
            ghost: true,
            scene,
        }
        .draw(vertices, attributes, draft.only_taps, flashes);
    }
}

fn draw_group(
    vertices: &mut ArcGeometry,
    preview: &Preview<'_>,
    style: (SkinSide, &NoteSkin, &Camera),
    group: Option<&TimingGroup>,
    scene: &SceneFrame,
    flashes: &mut LongFlashes,
) {
    let scroll = preview.timeline.scroll(group.map(|group| group.id));
    let attributes = group.map(|group| &group.attributes);
    let no_input = attributes.is_some_and(TimingGroupAttributes::no_input);
    let group_hidden = group.is_some_and(|group| scene.is_group_hidden(group.id));
    let events = group.map_or_else(|| preview.chart.events(), TimingGroup::events);
    for event in events {
        if preview.draft.is_some_and(|draft| draft.hides(event.id)) {
            continue;
        }
        let EventKind::Arc(note) = &event.kind else {
            continue;
        };
        let arc = ArcDraw {
            note,
            id: event.id,
            scroll,
            preview,
            side: style.0,
            skin: style.1,
            camera: style.2,
            no_input,
            group_hidden,
            ghost: false,
            scene,
        };
        arc.draw(vertices, attributes, false, flashes);
    }
}

struct ArcDraw<'a> {
    note: &'a ArcNote,
    id: EventId,
    scroll: &'a ScrollMap,
    preview: &'a Preview<'a>,
    side: SkinSide,
    skin: &'a NoteSkin,
    camera: &'a Camera,
    no_input: bool,
    group_hidden: bool,
    ghost: bool,
    scene: &'a SceneFrame,
}

impl ArcDraw<'_> {
    fn draw(
        &self,
        vertices: &mut ArcGeometry,
        attributes: Option<&TimingGroupAttributes>,
        only_taps: bool,
        flashes: &mut LongFlashes,
    ) {
        let spec = &self.note.spec;
        let fall = tap::fall_direction(attributes);
        if spec.is_sized_tap() {
            let [start, height] = spec.start_position;
            let end = spec.end_position[0];
            self.draw_tap(
                vertices,
                NoteHit {
                    id: self.id,
                    parent_arc: None,
                },
                spec.timing,
                [(start + end) * 0.5, height],
                (end - start).abs() * 2.0,
                fall,
            );
        } else if !only_taps
            && !self.group_hidden
            && spec.end_timing >= spec.timing
            && (self.is_void() || self.preview.note_visible(spec.end_timing, self.no_input))
        {
            self.draw_arc(vertices, flashes);
        }
        for child in self.note.taps() {
            if !self.ghost
                && self
                    .preview
                    .draft
                    .is_some_and(|draft| draft.hides(child.id))
            {
                continue;
            }
            let point = spec.coordinates_at(spec.fraction_at(child.timing));
            self.draw_tap(
                vertices,
                NoteHit {
                    id: child.id,
                    parent_arc: Some(self.id),
                },
                child.timing,
                point,
                1.0,
                fall,
            );
        }
    }

    fn draw_arc(&self, vertices: &mut ArcGeometry, flashes: &mut LongFlashes) {
        let spec = &self.note.spec;
        let now = self.preview.time;
        if !arc_in_range(spec, self.scroll, now) {
            return;
        }
        let shape = Shape::new(spec, self.scroll, now);
        let width = if self.is_void() { 0.15 } else { 0.9 };
        let judging = self.is_judging();
        let trim = self.is_void() || self.no_input || judging;
        let zero_length = spec.timing == spec.end_timing;
        let has_head = self.ghost || self.preview.timeline.arc_has_head(self.id);
        let distance = self.scroll.distance(now, spec.timing) as f32;
        if zero_length
            && trim
            && (distance < 0.0
                || (now > spec.timing
                    && self
                        .scroll
                        .zero_length_arc_end(spec.timing)
                        .is_some_and(|end| now > end)))
        {
            return;
        }
        let origin = world(spec.start_position, -distance);
        let current = shape.at_judgment();
        let brightness = if judging {
            flashes.brightness(self.id, 5)
        } else {
            1.0
        };
        let material = Material {
            color: [brightness, brightness, brightness, 1.0],
            note: (!self.ghost).then_some(NoteHit {
                id: self.id,
                parent_arc: None,
            }),
            ..Material::sprite(Texture::ArcBody(self.is_void() || self.ghost || judging))
        };
        if let Some((_, ref segment)) = current {
            let mut point = segment.at(segment.judgment_fraction(now));
            point[2] = 0.0;
            self.draw_cap(
                vertices,
                point,
                Texture::ArcBackCap,
                if self.is_void() { 0.5 } else { 1.0 },
                if self.is_void() { 0.21 } else { 0.35 },
            );
        }
        shape.visit_visible(|segment| {
            if trim && !zero_length && segment.times[1] < now {
                return;
            }
            let Some([mut entry, exit]) = segment.depth_range() else {
                return;
            };
            if trim && segment.times[0] < now && segment.times[0] != segment.times[1] {
                entry = entry.max(segment.judgment_fraction(now));
            }
            if entry >= exit {
                return;
            }
            let distance = -segment.points[0][2];
            let fade = if !self.is_void()
                && segment.times[0] >= now
                && distance > 90.0
                && distance < 100.0
            {
                (100.0 - distance) / 10.0
            } else {
                1.0
            };
            self.draw_segment(vertices, material, &segment, [entry, exit], width, fade);
        });
        if distance.abs() <= 100.0 {
            if has_head {
                let head = if !trim || now <= spec.timing {
                    Some(origin)
                } else {
                    match current {
                        Some((0, ref segment)) => {
                            let fraction = segment.judgment_fraction(now);
                            (fraction <= 1.0).then(|| segment.at(fraction.max(0.0)))
                        }
                        _ => None,
                    }
                };
                if let Some(point) = head {
                    let color = tint(self.color(spec.start_position[1]), material.color);
                    let material = Material { color, ..material };
                    let center = [point[0] - origin[0], point[1] - origin[1], point[2]];
                    vertices.head(center, |vertices| {
                        draw_start_head(vertices, material, point, width)
                    });
                }
            }
            if !self.is_void() {
                if (has_head || spec.start_position[1] != spec.end_position[1])
                    && (!trim || now <= spec.timing)
                {
                    let [x, y, z] = origin;
                    let mut color = tint(self.color(spec.start_position[1]), material.color);
                    color[3] *= ((100.0 - distance) / 10.0).min(1.0);
                    vertices.object([x, (y - 0.45) * 0.5, z], |vertices| {
                        Material {
                            color,
                            ..Material::sprite(Texture::HeightIndicator)
                        }
                        .wall(
                            vertices,
                            strip(x, 0.51 * 2.34 * 0.5),
                            [0.0, y - 0.45],
                            z,
                        );
                    });
                }
                if has_head && now <= spec.timing {
                    let cap_alpha = 1.0 - distance.abs() / 100.0;
                    let cap_scale = 0.35 + 0.005 * distance.abs();
                    self.draw_cap(
                        vertices,
                        [origin[0], origin[1], 0.0],
                        if distance < 0.0 {
                            Texture::ArcBackCap
                        } else {
                            Texture::ArcCap
                        },
                        cap_alpha,
                        cap_scale,
                    );
                    if distance >= 0.0 {
                        // Arcaea 7.0.260c (§7.10): approach_arrow centered on arc_cap at 1.5x scale.
                        self.draw_cap(
                            vertices,
                            [origin[0], origin[1], 0.0],
                            Texture::ApproachArrow,
                            cap_alpha * 0.85,
                            cap_scale * 1.5,
                        );
                    }
                }
            }
        }
    }

    fn draw_segment(
        &self,
        vertices: &mut ArcGeometry,
        material: Material,
        segment: &Segment,
        range: [f32; 2],
        width: f32,
        fade: f32,
    ) {
        let [from, to] = range.map(|fraction| segment.at(fraction));
        if from == to {
            return;
        }
        let [low, high] = segment.heights;
        let color_at = |fraction| {
            let mut color = tint(self.color(low + (high - low) * fraction), material.color);
            color[3] *= fade;
            color
        };
        let gray = 90.0 / 255.0;
        let shadow = Material {
            color: [gray, gray, gray, color_at(range[0])[3] * 0.3],
            ..Material::sprite(Texture::ArcShadow)
        };
        let [start, end] = segment.points;
        let center = std::array::from_fn(|axis| (start[axis] + end[axis]) * 0.5);
        vertices.object([center[0], 0.028, center[2]], |vertices| {
            shadow.quad(
                vertices,
                [
                    [from[0] - width, 0.028, from[2]],
                    [to[0] - width, 0.028, to[2]],
                    [to[0] + width, 0.028, to[2]],
                    [from[0] + width, 0.028, from[2]],
                ],
            )
        });

        // Arc.shader clamps abs(uv2.x). Split only at its color breakpoints so
        // perspective interpolation reproduces the per-pixel tint within each band.
        let mut breaks = [range[0], range[1], range[1], range[1], range[1]];
        if self.color(0.0) != self.color(1.0) && low != high {
            for (target, height) in breaks[2..].iter_mut().zip([-1.0, 0.0, 1.0]) {
                *target = ((height - low) / (high - low)).clamp(range[0], range[1]);
            }
            breaks.sort_unstable_by(f32::total_cmp);
        }
        vertices.object(center, |vertices| {
            for pair in breaks.windows(2).filter(|pair| pair[0] < pair[1]) {
                let (first, last) = (pair[0], pair[1]);
                let [from, to] = [first, last].map(|fraction| segment.at(fraction));
                let [near, far] = [first, last].map(color_at);
                let surface = Material {
                    uv: [[0.0, 1.0 - first], [1.0, 1.0 - last]],
                    ..material
                };
                for side in [-width, width] {
                    let start = vertices.len();
                    surface.quad(
                        vertices,
                        [
                            [from[0], from[1] + width * 0.5, from[2]],
                            [to[0], to[1] + width * 0.5, to[2]],
                            [to[0] + side, to[1] - width * 0.5, to[2]],
                            [from[0] + side, from[1] - width * 0.5, from[2]],
                        ],
                    );
                    for (vertex, color) in vertices[start..]
                        .iter_mut()
                        .zip([near, far, far, near, far, near])
                    {
                        vertex.color = color;
                    }
                }
            }
        });
    }

    fn draw_cap(
        &self,
        vertices: &mut ArcGeometry,
        [x, y, z]: [f32; 3],
        texture: Texture,
        alpha: f32,
        scale: f32,
    ) {
        let size = 1.28 * scale;
        let color = if self.note.spec.line_type == ArcLineType::Designant {
            // Arcaea 7.0.260c (§7.10): seg_type 2 tints arc_cap with (240, 41, 97).
            [240.0 / 255.0, 41.0 / 255.0, 97.0 / 255.0, alpha]
        } else {
            [1.0, 1.0, 1.0, alpha]
        };
        vertices.object([x, y, z], |vertices| {
            Material {
                color,
                ..Material::sprite(texture)
            }
            .wall(vertices, strip(x, size), strip(y, size), z);
        });
    }

    fn is_void(&self) -> bool {
        self.note.spec.line_type != ArcLineType::Normal
    }

    fn is_judging(&self) -> bool {
        !self.is_void()
            && self.preview.auto_judge
            && !self.ghost
            && self.preview.timeline.arc_is_judging(
                self.id,
                self.preview.play_start,
                self.preview.time,
            )
    }

    fn draw_tap(
        &self,
        vertices: &mut ArcGeometry,
        hit: NoteHit,
        time: ChartTimeMs,
        coordinates: [f32; 2],
        width: f32,
        fall: [f32; 3],
    ) {
        let [x, y, _] = world(coordinates, 0.0);
        if !self.ghost
            && !self.no_input
            && self.note.spec.line_type != ArcLineType::Designant
            && (self.note.spec.timing < self.note.spec.end_timing || self.note.spec.is_sized_tap())
        {
            self.draw_connections(vertices, time, [x, y - 0.5]);
        }
        let age = self.preview.time.0.saturating_sub(time.0);
        let snap = self.preview.auto_judge && !self.no_input && (1..10).contains(&age);
        if self.group_hidden || (!snap && !self.preview.note_visible(time, self.no_input)) {
            return;
        }
        let distance = if snap {
            0.0
        } else {
            self.scroll.distance(self.preview.time, time) as f32
        };
        let alpha = super::ground::approach_opacity(self.preview.time, time);
        if alpha == 0.0 || !(-100.0..100.0).contains(&distance) {
            return;
        }
        let position = [
            x - distance * fall[0],
            y - 0.5 - distance * fall[1],
            -distance * fall[2] - 0.6,
        ];
        tap::draw(
            vertices,
            tap::Appearance {
                hit: (!self.ghost).then_some(hit),
                side: self.side,
                width,
                position,
                alpha: (240.0 / 255.0) * alpha * if self.ghost { 0.65 } else { 1.0 },
                sfx: self.note.spec.effect.ends_with("_wav"),
                designant: (self.note.spec.line_type == ArcLineType::Designant)
                    .then_some(self.skin.tap_designant.unwrap_or([1.0, 0.2, 0.4, 0.0])),
                selected: self.ghost,
            },
            self.skin.sfx_model.as_ref(),
        );
    }

    fn draw_connections(&self, vertices: &mut ArcGeometry, time: ChartTimeMs, position: [f32; 2]) {
        let now = self.preview.time;
        for tap in self.preview.timeline.ground_taps_at(time) {
            if !self.preview.note_visible(tap.time, false)
                || tap
                    .group
                    .is_some_and(|group| self.scene.is_group_hidden(group))
                || self.preview.draft.is_some_and(|draft| draft.hides(tap.id))
            {
                continue;
            }
            let distance = self
                .preview
                .timeline
                .scroll(tap.group)
                .distance(now, tap.time) as f32;
            if !(-100.0..100.0).contains(&distance) {
                continue;
            }
            let z = -distance;
            let [to_x, to_y] = position;
            let from_x = lane_center(tap.lane);
            let mut color = self.skin.connection.unwrap_or(match self.side {
                SkinSide::Light => [0.471, 0.784, 0.863, 0.8],
                SkinSide::Conflict => [0.667, 0.329, 0.627, 0.8],
            });
            color[3] = 0.8 * ((100.0 - distance) / 10.0).min(1.0);
            let center = [(from_x + to_x) * 0.5, to_y * 0.5, z];
            vertices.object(center, |vertices| {
                Material {
                    color,
                    ..Material::sprite(Texture::ArcConnection)
                }
                .quad(
                    vertices,
                    self.camera
                        .line_ribbon([from_x, 0.0, z], [to_x, to_y, z], 0.05),
                );
            });
        }
    }

    /// The trace's rendered color, from `FUN_01175160` and `FUN_00aa984c`.
    ///
    /// Segment type 0 (an ordinary arc body) takes the dynamic path: the MeshSprite
    /// color is `start + brightness * (end - start)` with
    /// `brightness = 1 - min(|Y| / 550, 1)`, where `Y` is the segment's world height.
    /// The arc center sits at `Y = 550`, so the brightness is 0 there and the trace
    /// shows `start` unchanged. Runtime sampling of 1475 segments only ever observed
    /// the start colors. Segment types 1 and 2 skip the interpolation and take
    /// `start` as a fixed color, which is why `param_1 & 1` is `seg_type != 0`.
    fn color(&self, height: f32) -> [f32; 4] {
        let spec = &self.note.spec;
        let default = arc_color(spec);
        if self.ghost {
            return [0.46, 1.0, 0.69, 0.62];
        }
        let mut color = match spec.line_type {
            ArcLineType::Void => self.skin.void.unwrap_or(default),
            ArcLineType::Designant => self.skin.designant.unwrap_or(default),
            ArcLineType::Normal => {
                let index = if (0..=2).contains(&spec.color) {
                    spec.color as usize
                } else {
                    3
                };
                let start = self.skin.arc_start[index].unwrap_or(default);
                let end = self.skin.arc_end[index].unwrap_or(start);
                // `Y = h * 450 + 100` in native units, which is `h * 4.5 + 1.0` here.
                let world_y = height * 4.5 + 1.0;
                let brightness = 1.0 - (world_y.abs() / ARC_Y).min(1.0);
                std::array::from_fn(|axis| start[axis] + (end[axis] - start[axis]) * brightness)
            }
        };
        color[3] = if spec.line_type == ArcLineType::Void {
            125.0 / 255.0
        } else {
            225.0 / 255.0
        };
        color
    }
}

/// `DAT_01ce02f8`: the world height that drives the trace's brightness falloff.
const ARC_Y: f32 = 5.5;

fn draw_start_head(
    vertices: &mut Vec<Vertex>,
    material: Material,
    [x, y, z]: [f32; 3],
    width: f32,
) {
    let ridge = [x, y + width * 0.5, z];
    let tip = [x, y - width * 0.5, z + width];
    let left = [x - width, tip[1], z];
    let right = [x + width, tip[1], z];
    material.triangle(vertices, [ridge, tip, left], [[0., 1.], [1., 0.], [1., 1.]]);
    material.triangle(
        vertices,
        [ridge, right, tip],
        [[0., 1.], [1., 0.], [1., 0.]],
    );
}

fn tint(color: [f32; 4], light: [f32; 4]) -> [f32; 4] {
    std::array::from_fn(|axis| color[axis] * light[axis])
}

/// `FUN_00aa984c`'s color table. These are the `startColor` values, which is also what
/// a segment renders as whenever its brightness lands on 0.
fn arc_color(spec: &ArcSpec) -> [f32; 4] {
    match spec.line_type {
        // Segment type 1, "other": (145, 120, 170).
        ArcLineType::Void => [145.0 / 255.0, 120.0 / 255.0, 170.0 / 255.0, 0.4167],
        // Segment type 2: (240, 41, 97).
        ArcLineType::Designant => [240.0 / 255.0, 41.0 / 255.0, 97.0 / 255.0, 0.88],
        ArcLineType::Normal => match spec.color {
            0 => [0.047, 0.8314, 0.8314, 0.8824],
            1 => [1.0, 0.5882, 0.8627, 0.8824],
            2 => [0.0, 1.0, 0.4759, 0.8824],
            _ => [0.8, 0.8, 0.8, 0.8824],
        },
    }
}

pub(super) fn world([x, y]: [f32; 2], z: f32) -> [f32; 3] {
    [x * 8.5 - 4.25, y * 4.5 + 1.0, z]
}

pub(super) fn judgment_point(
    spec: &ArcSpec,
    scroll: &ScrollMap,
    time: ChartTimeMs,
) -> Option<[f32; 3]> {
    if !arc_in_range(spec, scroll, time) {
        return None;
    }
    let (_, segment) = Shape::new(spec, scroll, time).at_judgment()?;
    let mut point = segment.at(segment.judgment_fraction(time));
    point[2] = 0.0;
    Some(point)
}

pub(super) fn judgment_x(preview: &Preview<'_>, scene: &SceneFrame) -> f32 {
    let now = preview.time;
    preview
        .chart
        .entries()
        .filter_map(|(location, event)| {
            let EventKind::Arc(note) = &event.kind else {
                return None;
            };
            let spec = &note.spec;
            if spec.line_type != ArcLineType::Normal
                || spec.timing >= now
                || spec.end_timing < now
                || location
                    .group
                    .is_some_and(|group| scene.is_group_hidden(group))
            {
                return None;
            }
            let scroll = preview.timeline.scroll(location.group);
            judgment_point(spec, scroll, now).map(|point| point[0])
        })
        .sum()
}

fn arc_in_range(spec: &ArcSpec, scroll: &ScrollMap, time: ChartTimeMs) -> bool {
    let start = scroll.distance(time, spec.timing);
    let end = scroll.distance(time, spec.end_timing);
    start.min(end) <= 100.0 && start.max(end) >= -100.0
}
