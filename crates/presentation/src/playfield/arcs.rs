mod geometry;
mod shape;
mod tap;
pub(super) use geometry::ArcGeometry;
pub use tap::{ArcTapInstance, ArcTapModelVertex, SfxMesh, arc_tap_box_model};

use arcade_chart::{
    ArcLineType, ArcNote, ArcSpec, ChartTimeMs, EventId, EventKind, TimingGroupAttributes,
};
pub(super) use arcade_playback::arc_world as world;
use arcade_playback::{
    ArcCandidatePath, ArcScroll, IndexedArc, RenderIndex, SceneFrame, ScrollMap, arc_base_order,
    arc_sort_key,
};
use shape::{Segment, Shape};

use super::{
    NoteHit, NoteSkin, Preview, SkinSide, Texture, Vertex,
    camera::Camera,
    flash::LongFlashes,
    mesh::{Material, strip},
    track::lane_center,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TracePath {
    Cpu,
    Gpu,
    RestoreFuture,
}

pub(super) fn draw_notes(
    vertices: &mut ArcGeometry,
    preview: &Preview<'_>,
    style: (SkinSide, &NoteSkin, super::CameraRig, TracePath),
    scene: &SceneFrame,
    camera: &Camera,
    flashes: &mut LongFlashes,
    scratch: &mut super::NoteScratch,
) {
    let (side, skin, rig, path) = style;
    let timeline = preview.timeline;
    let render = timeline.render_index();
    let candidates = match (rig, path) {
        (super::CameraRig::ArcadePlus, _) => ArcCandidatePath::ArcadePlus,
        (super::CameraRig::Native, TracePath::Gpu) => ArcCandidatePath::NativeGpu,
        (super::CameraRig::Native, _) => ArcCandidatePath::Native,
    };
    let camera_x = camera.view_projection()[0];
    let flat_shadows = camera_x[1] == 0.0 && camera_x[3] == 0.0;
    let mut connections = scratch.connections.as_slice();
    for (slot, group) in render.groups.iter().enumerate() {
        let group_connections = RenderIndex::take_connections(&mut connections, slot);
        let group_hidden = group.id.is_some_and(|id| scene.is_group_hidden(id));
        if group_hidden && (!group.has_arctaps || group_connections.is_empty()) {
            continue;
        }
        let chart_group = slot
            .checked_sub(1)
            .map(|index| &preview.chart.timing_groups()[index]);
        let attributes = chart_group.map(|group| &group.attributes);
        let no_input = attributes.is_some_and(TimingGroupAttributes::no_input);
        let now_offset = scratch.offsets[group.scroll_slot];
        group.arc_candidates(
            preview.time,
            (!group_hidden).then_some(now_offset),
            candidates,
            preview.auto_judge && !no_input,
            group_connections,
            &mut scratch.arcs,
        );
        let events = chart_group.map_or_else(|| preview.chart.events(), |group| group.events());
        let draw = |note, id, indexed| ArcDraw {
            group_key: group.id.map_or(0, |id| id.raw() as i32),
            note,
            id,
            scroll: timeline.scroll_by_slot(group.scroll_slot),
            now_offset,
            offsets: &scratch.offsets,
            indexed,
            native_points: indexed.map_or(&[][..], |arc| group.native_points(arc)),
            preview,
            side,
            skin,
            rig,
            camera,
            no_input,
            trace_col: attributes.is_some_and(TimingGroupAttributes::trace_col),
            group_hidden,
            ghost: false,
            scene,
            path,
        };
        let fall = tap::fall_direction(attributes);
        for &candidate in &scratch.arcs {
            let event = &events[candidate.event_index];
            if preview.draft.is_some_and(|draft| draft.hides(event.id)) {
                continue;
            }
            let EventKind::Arc(note) = &event.kind else {
                unreachable!()
            };
            let indexed = candidate.is_body().then(|| &group.arcs[candidate.index]);
            if path == TracePath::RestoreFuture
                && !indexed.and_then(|arc| arc.gpu_trace).is_some_and(|trace| {
                    !vertices.is_trace_excluded(trace)
                        && (note.spec.timing > preview.time
                            || note.spec.timing == note.spec.end_timing)
                })
                && indexed.is_none_or(|arc| arc.gpu_segments.is_empty())
            {
                continue;
            }
            vertices.event_order = group.event_base + candidate.event_index as u32;
            let arc = draw(note, event.id, indexed);
            if indexed.is_some() {
                arc.draw_body(vertices, flashes);
            } else {
                let tap = &group.arctaps[candidate.index];
                if preview.draft.is_some_and(|draft| draft.hides(tap.tap_id)) {
                    continue;
                }
                arc.draw_tap(
                    vertices,
                    TapDraw {
                        ground: timeline.connected_ground_taps(tap),
                        hit: NoteHit {
                            id: tap.tap_id,
                            parent_arc: (!tap.is_sized_tap).then_some(tap.parent_id),
                        },
                        time: tap.timing,
                        coordinates: tap.coordinates,
                        width: tap.width,
                        offset: tap.offset,
                        velocity: tap.velocity,
                    },
                    fall,
                );
            }
        }
        if path == TracePath::Gpu && !group_hidden {
            for candidate in group.static_arcs(now_offset, flat_shadows) {
                let instance = candidate.trace;
                let trace = &render.static_traces.traces[instance as usize];
                let zero = trace.flags & 4 != 0;
                let timing = ChartTimeMs(i64::from(trace.timing_ms));
                if !zero && timing <= preview.time {
                    continue;
                }
                let depths @ [start, end] = trace.native_depths(now_offset);
                if zero
                    && (start > 0.0
                        || (preview.time > timing
                            && trace.flags & 8 != 0
                            && preview.time.0 > i64::from(trace.zero_length_end_ms)))
                {
                    continue;
                }
                let near = start.max(end);
                let far = start.min(end);
                let body = near >= -90.0 && far <= 90.0;
                let head = trace.flags & 2 != 0
                    && preview.time <= timing
                    && start <= 90.0
                    && start + 0.15 >= -90.0;
                vertices.event_order = group.event_base + candidate.event_index;
                // The CPU clips individual triangles before projection. Preserve
                // that tessellation where either layer meets a Z clipping plane.
                if (body && (far < -90.0 || near > 90.0))
                    || (head && (start < -90.0 || start + 0.15 > 90.0))
                {
                    vertices.exclude_trace(instance);
                    let arc = &group.arcs[candidate.arc_index as usize];
                    let EventKind::Arc(note) = &events[candidate.event_index as usize].kind else {
                        unreachable!()
                    };
                    draw(note, arc.id, Some(arc)).draw_body(vertices, flashes);
                    continue;
                }
                let distinct = trace.world_start != trace.world_end || start != end;
                // Equal-Z ground quads cannot cover a pixel when world X
                // changes neither clip-space Y nor W.
                let shadow = (body && distinct && (start != end || !flat_shadows))
                    .then(|| (trace.world_start[0] + trace.world_end[0]) * 0.5);
                vertices.ordered_trace(camera, instance, depths, shadow, head);
            }
        }
    }
    vertices.event_order = u32::MAX;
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
        let scroll_slot = timeline.scroll_slot(draft.group);
        ArcDraw {
            note,
            group_key: draft.group.map_or(0, |id| id.raw() as i32),
            id: draft.event.id,
            scroll: timeline.scroll_by_slot(scroll_slot),
            now_offset: scratch.offsets[scroll_slot],
            offsets: &scratch.offsets,
            indexed: None,
            native_points: &[],
            preview,
            side,
            skin,
            rig,
            camera,
            no_input: attributes.is_some_and(TimingGroupAttributes::no_input),
            trace_col: attributes.is_some_and(TimingGroupAttributes::trace_col),
            group_hidden: false,
            ghost: true,
            scene,
            path: TracePath::Cpu,
        }
        .draw_draft(vertices, attributes, draft.only_taps, flashes);
    }
}

struct TapDraw<'a> {
    ground: &'a [arcade_playback::GroundTap],
    hit: NoteHit,
    time: ChartTimeMs,
    coordinates: [f32; 2],
    width: f32,
    offset: f64,
    velocity: f32,
}

struct ArcDraw<'a> {
    group_key: i32,
    note: &'a ArcNote,
    id: EventId,
    scroll: &'a ScrollMap,
    now_offset: f64,
    offsets: &'a [f64],
    indexed: Option<&'a IndexedArc>,
    native_points: &'a [[f32; 2]],
    preview: &'a Preview<'a>,
    side: SkinSide,
    skin: &'a NoteSkin,
    rig: super::CameraRig,
    camera: &'a Camera,
    no_input: bool,
    trace_col: bool,
    group_hidden: bool,
    ghost: bool,
    scene: &'a SceneFrame,
    path: TracePath,
}

impl ArcDraw<'_> {
    fn draw_draft(
        &self,
        vertices: &mut ArcGeometry,
        attributes: Option<&TimingGroupAttributes>,
        only_taps: bool,
        flashes: &mut LongFlashes,
    ) {
        let spec = &self.note.spec;
        let fall = tap::fall_direction(attributes);
        if !only_taps {
            self.draw_body(vertices, flashes);
        }
        let mut draw_tap = |hit, time, coordinates, width| {
            let (offset, velocity) = self.scroll.offset_and_velocity_at(time);
            self.draw_tap(
                vertices,
                TapDraw {
                    ground: self.preview.timeline.ground_taps_at(time),
                    hit,
                    time,
                    coordinates,
                    width,
                    offset,
                    velocity: velocity as f32,
                },
                fall,
            );
        };
        if spec.is_sized_tap() {
            let [start, height] = spec.start_position;
            let end = spec.end_position[0];
            draw_tap(
                NoteHit {
                    id: self.id,
                    parent_arc: None,
                },
                spec.timing,
                [(start + end) * 0.5, height],
                (end - start).abs() * 2.0,
            );
        }
        for child in self.note.taps() {
            draw_tap(
                NoteHit {
                    id: child.id,
                    parent_arc: Some(self.id),
                },
                child.timing,
                spec.coordinates_at(spec.fraction_at(child.timing)),
                1.0,
            );
        }
    }

    fn draw_body(&self, vertices: &mut ArcGeometry, flashes: &mut LongFlashes) {
        let spec = &self.note.spec;
        if !self
            .indexed
            .map_or_else(|| spec.is_sized_tap(), |arc| arc.is_sized_tap)
            && spec.end_timing >= spec.timing
            && (self.is_void() || self.preview.note_visible(spec.end_timing, self.no_input))
        {
            self.draw_arc(vertices, flashes);
        }
    }

    fn draw_arc(&self, vertices: &mut ArcGeometry, flashes: &mut LongFlashes) {
        let spec = &self.note.spec;
        let now = self.preview.time;
        let arc_scroll = self
            .indexed
            .map_or_else(|| ArcScroll::new(spec, self.scroll), |arc| arc.scroll);
        if !arc_scroll.in_range(self.now_offset, self.rig == super::CameraRig::Native) {
            return;
        }
        if self.rig == super::CameraRig::Native
            && self.is_void()
            && spec.timing < spec.end_timing
            && now > spec.end_timing
        {
            if self.path == TracePath::RestoreFuture {
                return;
            }
            // A finished trace has no untrimmed segments. Its last cap can
            // still fade according to wall time, independently of the body.
            if let Some((point, alpha, scale)) = flashes.trace_cap(
                self.id,
                now,
                spec.end_timing,
                self.has_trace_successor(),
                None,
            ) {
                self.draw_cap(vertices, point, Texture::ArcBackCap, alpha, scale);
            }
            return;
        }
        let shape = match self.rig {
            super::CameraRig::Native => {
                Shape::native(spec, self.scroll, now, self.now_offset, arc_scroll)
                    .with_native_points(self.native_points)
            }
            super::CameraRig::ArcadePlus => Shape::new(spec, self.scroll, now, self.now_offset),
        };
        let width = if self.is_void() { 0.15 } else { 0.9 };
        let judging = self.is_judging();
        let trim = self.is_void() || self.no_input || judging;
        let zero_length = spec.timing == spec.end_timing;
        let has_head = self.indexed.is_none_or(|arc| arc.has_head);
        let distance = (arc_scroll.start_offset - self.now_offset) as f32;
        if zero_length
            && trim
            && (distance < 0.0
                || (now > spec.timing
                    && self
                        .indexed
                        .map_or_else(
                            || self.scroll.zero_length_arc_end(spec.timing),
                            |arc| arc.zero_length_end,
                        )
                        .is_some_and(|end| now > end)))
        {
            return;
        }
        let origin = world(spec.start_position, -distance);
        let restore_segments = self.path == TracePath::RestoreFuture
            && self.indexed.is_some_and(|arc| !arc.gpu_segments.is_empty());
        let current = shape.at_judgment();
        let brightness = if judging && restore_segments {
            flashes.current_brightness(self.id)
        } else if judging {
            flashes.brightness(self.id, 5)
        } else {
            1.0
        };
        let material_color = match self.rig {
            super::CameraRig::Native => [1.0, 1.0, 1.0, brightness],
            super::CameraRig::ArcadePlus => [brightness, brightness, brightness, 1.0],
        };
        let body_texture = if self.uses_gold_trace() {
            Texture::TraceBodyGold
        } else {
            Texture::ArcBody(self.is_void() || self.ghost || judging)
        };
        let material = Material {
            color: material_color,
            note: (!self.ghost).then_some(NoteHit {
                id: self.id,
                parent_arc: None,
            }),
            ..Material::sprite(body_texture)
        };
        let current_cap = current.as_ref().map(|(_, segment)| {
            let mut point = segment.at(segment.judgment_fraction(now));
            point[2] = 0.0;
            (
                point,
                if self.is_void() { 0.5 } else { 1.0 },
                if self.is_void() { 0.21 } else { 0.35 },
            )
        });
        let cap = if restore_segments {
            None
        } else if self.rig == super::CameraRig::Native && self.is_void() {
            let successor = self.has_trace_successor();
            flashes.trace_cap(self.id, now, spec.end_timing, successor, current_cap)
        } else {
            current_cap
        };
        if let Some((point, alpha, scale)) = cap {
            self.draw_cap(vertices, point, Texture::ArcBackCap, alpha, scale);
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
            let instance = self.indexed.and_then(|arc| {
                let index = arc.gpu_segments.start + segment.index as u32;
                (index < arc.gpu_segments.end).then_some(index)
            });
            if restore_segments {
                if !instance.is_some_and(|index| vertices.is_trace_excluded(index)) {
                    return;
                }
            } else if let Some(index) = instance
                && self.path == TracePath::Gpu
                && (self.is_void() || segment.times[0] != segment.times[1])
                && [entry, exit] == [0.0, 1.0]
                && self.draw_static_segment(
                    vertices,
                    &segment,
                    index,
                    judging.then_some(brightness),
                )
            {
                return;
            }
            let distance = -segment.points[1][2];
            let fade = if !self.is_void() {
                arc_distance_alpha(distance, zero_length)
            } else {
                1.0
            };
            self.draw_segment(vertices, material, &segment, [entry, exit], width, fade);
        });
        if restore_segments && self.is_void() {
            return;
        }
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
                    let gpu_head = self.static_head(point, origin, judging);
                    if let Some(index) = gpu_head
                        && self.path == TracePath::Gpu
                    {
                        vertices.ordered_trace(self.camera, index, [point[2]; 2], None, true);
                    } else if !restore_segments || gpu_head.is_some() {
                        let head_base = if self.uses_gold_trace() {
                            [1.0, 1.0, 1.0, self.color(spec.start_position[1])[3]]
                        } else {
                            self.color(spec.start_position[1])
                        };
                        let mut color = tint(head_base, material.color);
                        if !self.is_void() {
                            color[3] *= arc_distance_alpha(-point[2], zero_length);
                            if self.rig == super::CameraRig::Native {
                                color[3] *= 225.0 / 255.0;
                            }
                        }
                        let material = Material { color, ..material };
                        let center = [point[0] - origin[0], point[1] - origin[1], point[2]];
                        vertices.head(center, |vertices| {
                            let start = vertices.len();
                            draw_start_head(vertices, material, point, width);
                            if self.rig == super::CameraRig::Native {
                                clip_arc_depth(vertices, start);
                            }
                        });
                    }
                }
            }
            if !restore_segments && !self.is_void() {
                if (has_head || spec.start_position[1] != spec.end_position[1])
                    && (self.rig == super::CameraRig::Native || !trim || now <= spec.timing)
                {
                    let first = shape.segment(0);
                    let judgment = current.as_ref().map_or(first.points[0], |(_, segment)| {
                        segment.at(segment.judgment_fraction(now))
                    });
                    let position = if self.rig == super::CameraRig::Native {
                        flashes.height_indicator(
                            self.id,
                            super::flash::HeightIndicatorInput {
                                timing: now,
                                end: spec.end_timing,
                                past_start: now > spec.timing,
                                clipping: trim && now > spec.timing,
                                velocity: arc_scroll.start_velocity as f32,
                                start: origin,
                                end_z: first.points[1][2],
                                judgment,
                            },
                        )
                    } else {
                        Some(origin)
                    };
                    if let Some([x, y, z]) = position {
                        // Affdata `ArcArcVisual.UpdateHeightIndicator`: always uses HighColor with
                        // `Alpha * (225/255) * ArcDistanceAlpha`.
                        let base = match self.rig {
                            super::CameraRig::Native => self.color(1.0),
                            super::CameraRig::ArcadePlus => self.color(spec.start_position[1]),
                        };
                        let mut color = tint(base, material.color);
                        color[3] *= arc_distance_alpha(distance, zero_length);
                        let top = (y - 0.45).max(0.05);
                        vertices.note_quad(
                            self.camera,
                            [x, (top + 0.05) * 0.5, z],
                            Material {
                                color,
                                ..Material::sprite(Texture::HeightIndicator)
                            },
                            super::mesh::wall_corners(strip(x, 0.6), [0.05, top], z),
                        );
                    }
                }
                if has_head && now <= spec.timing {
                    let cap_alpha = (1.0 - distance.abs() / 100.0).clamp(0.0, 1.0);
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
                }
            }
        }
    }

    fn static_head(&self, point: [f32; 3], origin: [f32; 3], judging: bool) -> Option<u32> {
        let segments = &self.indexed?.gpu_segments;
        if self.path == TracePath::Cpu
            || self.is_void()
            || segments.is_empty()
            || judging
            || point != origin
            || point[2] < -90.0
            || point[2] + 0.9 > 90.0
        {
            return None;
        }
        let index = segments.start;
        let trace = &self.preview.timeline.render_index().static_traces.traces[index as usize];
        (trace.world_start == [point[0], point[1]]
            && trace.normal_start_height == self.note.spec.start_position[1])
            .then_some(index)
    }

    fn draw_static_segment(
        &self,
        vertices: &mut ArcGeometry,
        segment: &Segment,
        index: u32,
        judgment: Option<f32>,
    ) -> bool {
        let [start, end] = segment.points;
        let depths = [start[2], end[2]];
        if depths.into_iter().any(|z| z.abs() > 90.0)
            || ![start, end].into_iter().flatten().all(f32::is_finite)
        {
            return false;
        }
        let data = &self.preview.timeline.render_index().static_traces;
        let trace = &data.traces[index as usize];
        let [now_high, now_low] = arcade_playback::split_offset(self.now_offset);
        let gpu_depths =
            [trace.start_offset, trace.start_offset + trace.native_travel].map(|offset| {
                let [high, low] = arcade_playback::split_offset(offset);
                (now_high - high) + (now_low - low)
            });
        // Segment clipping uses f64 scroll offsets. Keep the CPU tessellation
        // if splitting the offsets for WGSL would change endpoint rounding.
        if gpu_depths != depths {
            return false;
        }
        vertices.include_segment(data, index);
        let shadow = (start != end).then(|| (start[0] + end[0]) * 0.5);
        let tagged = vertices.tag_judgment(index, judgment);
        vertices.ordered_trace(self.camera, tagged, depths, shadow, false);
        true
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
        let native = self.rig == super::CameraRig::Native;
        let slam = native && !self.is_void() && segment.times[0] == segment.times[1];
        let depths = [from[2], to[2]];
        if native
            && !slam
            && (depths.into_iter().all(|z| z < -90.0) || depths.into_iter().all(|z| z > 90.0))
        {
            return;
        }
        let clip_slope = native && depths.into_iter().any(|z| z.abs() > 90.0);
        // Affdata ArcSegmentData supplies ToHeight in both ClipHeight.z and .w.
        let [low, high] = match self.rig {
            super::CameraRig::Native => [segment.heights[1]; 2],
            super::CameraRig::ArcadePlus => segment.heights,
        };
        let gold = self.uses_gold_trace();
        let color_at_height = |height| {
            let base = if gold {
                // Affdata `ArcArcVisual.SegmentColor`: golden trace segments use pure white RGB
                // so `trace_body_gold.png` provides the gold tone without double-tinting.
                [1.0, 1.0, 1.0, self.color(height)[3]]
            } else {
                self.color(height)
            };
            let mut color = tint(base, material.color);
            color[3] *= fade;
            color
        };
        let constant_color = (low == high && low.is_finite()).then(|| color_at_height(low));
        let color_at = |fraction| {
            constant_color.unwrap_or_else(|| color_at_height(low + (high - low) * fraction))
        };
        // Affdata `ArcSkinManager.GetSegmentShadowTint` + `ArcSegmentData.Submit`:
        // black shadow on Light side, subtle white shadow on Conflict side.
        let shadow_rgb = match self.side {
            SkinSide::Light => 0.0,
            SkinSide::Conflict => 1.0,
        };
        let trace_shadow_scale = if gold { 188.0 / 255.0 } else { 125.0 / 255.0 };
        let shadow_alpha = match (self.rig, self.side, self.is_void()) {
            (super::CameraRig::Native, SkinSide::Light, false) => {
                (50.0 / 255.0) * color_at(range[0])[3]
            }
            (super::CameraRig::Native, SkinSide::Light, true) => {
                (30.0 / 255.0) * trace_shadow_scale
            }
            (super::CameraRig::Native, SkinSide::Conflict, false) => {
                (20.0 / 255.0) * color_at(range[0])[3]
            }
            (super::CameraRig::Native, SkinSide::Conflict, true) => {
                (10.0 / 255.0) * trace_shadow_scale
            }
            (super::CameraRig::ArcadePlus, SkinSide::Light, false) => {
                (50.0 / 255.0) * color_at(range[0])[3]
            }
            (super::CameraRig::ArcadePlus, SkinSide::Light, true) => {
                (30.0 / 255.0) * color_at(range[0])[3]
            }
            (super::CameraRig::ArcadePlus, SkinSide::Conflict, false) => {
                (20.0 / 255.0) * color_at(range[0])[3]
            }
            (super::CameraRig::ArcadePlus, SkinSide::Conflict, true) => {
                (10.0 / 255.0) * color_at(range[0])[3]
            }
        };
        let shadow = Material {
            color: [shadow_rgb, shadow_rgb, shadow_rgb, shadow_alpha],
            ..Material::sprite(Texture::ArcShadow)
        };
        let [start, end] = segment.points;
        let center = std::array::from_fn(|axis| (start[axis] + end[axis]) * 0.5);
        let shadow_points = if slam {
            let mut end = [to[0]; 2];
            if let Some(successor) = self.shadow_successor() {
                let spec = &successor.spec;
                let travel = (spec.end_timing.0 as f64 - spec.timing.0 as f64)
                    * self.scroll.velocity_at(spec.timing);
                let distance = 3000.0 + f64::from(to[2] - from[2]);
                let fraction = if travel != 0.0 && distance <= travel {
                    (distance / travel) as f32
                } else {
                    0.0
                };
                end[0] = world(spec.start_position, 0.0)[0];
                let x = world(spec.coordinates_at(fraction), 0.0)[0];
                end[1] = if from[0] > to[0] {
                    x.min(from[0])
                } else {
                    x.max(from[0])
                };
            }
            slam_shadow(from, to, width, end)
        } else {
            [
                [from[0] - width, 0.028, from[2]],
                [to[0] - width, 0.028, to[2]],
                [to[0] + width, 0.028, to[2]],
                [from[0] + width, 0.028, from[2]],
            ]
        };
        vertices.object([center[0], 0.028, center[2]], |vertices| {
            let start = vertices.len();
            shadow.quad(vertices, shadow_points);
            if slam || clip_slope {
                clip_arc_depth(vertices, start);
            }
        });

        // Arc.shader clamps abs(uv2.x). Split only at its color breakpoints so
        // perspective interpolation reproduces the per-pixel tint within each band.
        let mut breaks = [range[0], range[1], range[1], range[1], range[1]];
        if low != high && self.color(0.0) != self.color(1.0) {
            for (target, height) in breaks[2..].iter_mut().zip([-1.0, 0.0, 1.0]) {
                *target = ((height - low) / (high - low)).clamp(range[0], range[1]);
            }
            breaks.sort_unstable_by(f32::total_cmp);
        }
        // Affdata `ArcRenderOrder.SegmentOrder`: separate the two slopes by +500 so
        // adjacent curving segments render cleanly without double-blended seams, and
        // inset UVs inside the texel body so 1px dark/semi-transparent borders never bleed.
        let base_order = match self.rig {
            super::CameraRig::ArcadePlus => 0,
            super::CameraRig::Native => arc_base_order(self.note.spec.color, segment.points[1][1]),
        };
        let key = (self.rig == super::CameraRig::Native)
            .then(|| arc_sort_key(self.group_key, &self.note.spec, segment.index as i32));
        for (slope_index, side) in [(0, -width), (1, width)] {
            vertices.arc_slope(
                center,
                base_order.wrapping_add(slope_index * 500),
                key,
                |vertices| {
                    let first_vertex = vertices.len();
                    if let Some(color) = constant_color {
                        let [first, last] = range;
                        Material {
                            color,
                            uv: [[0.01, 0.99 - first * 0.98], [0.99, 0.99 - last * 0.98]],
                            ..material
                        }
                        .quad(vertices, slope_points(from, to, width, side));
                        if clip_slope {
                            clip_arc_depth(vertices, first_vertex);
                        }
                        return;
                    }
                    for pair in breaks.windows(2).filter(|pair| pair[0] < pair[1]) {
                        let (first, last) = (pair[0], pair[1]);
                        let [from, to] = [first, last].map(|fraction| segment.at(fraction));
                        let [near, far] = [first, last].map(color_at);
                        let surface = Material {
                            uv: [[0.01, 0.99 - first * 0.98], [0.99, 0.99 - last * 0.98]],
                            ..material
                        };
                        let start = vertices.len();
                        surface.quad(vertices, slope_points(from, to, width, side));
                        for (vertex, color) in vertices[start..]
                            .iter_mut()
                            .zip([near, far, far, near, far, near])
                        {
                            vertex.color = color;
                        }
                    }
                    if self.rig == super::CameraRig::Native {
                        clip_arc_depth(vertices, first_vertex);
                    }
                },
            );
        }
    }

    fn draw_cap(
        &self,
        vertices: &mut ArcGeometry,
        [x, y, z]: [f32; 3],
        texture: Texture,
        alpha: f32,
        scale: f32,
    ) {
        // Affdata ArcCapSpriteSize=252 with 100 pixels per world unit.
        let size = match self.rig {
            super::CameraRig::Native => 1.26 * scale,
            super::CameraRig::ArcadePlus => 1.28 * scale,
        };
        let color = if self.note.spec.line_type == ArcLineType::Designant {
            // Arcaea 7.0.260c (搂7.10): seg_type 2 tints arc_cap with (240, 41, 97).
            [240.0 / 255.0, 41.0 / 255.0, 97.0 / 255.0, alpha]
        } else {
            [1.0, 1.0, 1.0, alpha]
        };
        vertices.note_quad(
            self.camera,
            [x, y, z],
            Material {
                color,
                ..Material::sprite(texture)
            },
            super::mesh::wall_corners(strip(x, size), strip(y, size), z),
        );
    }

    fn shadow_successor(&self) -> Option<&ArcNote> {
        let spec = &self.note.spec;
        let location = match self.indexed {
            Some(arc) if spec.timing == spec.end_timing => arc.shadow_successor,
            // Native fractional segments can share an integer millisecond even
            // when the authored arc has nonzero duration.
            _ => self
                .preview
                .timeline
                .arc_shadow_successor_for_spec(self.id, spec),
        }?;
        let event = self
            .preview
            .chart
            .events_in(location.group)?
            .get(location.index)?;
        match &event.kind {
            EventKind::Arc(note) => Some(note),
            _ => None,
        }
    }

    fn has_trace_successor(&self) -> bool {
        self.indexed.map_or_else(
            || {
                self.preview
                    .timeline
                    .draft_has_trace_successor(self.id, &self.note.spec)
            },
            |arc| arc.has_trace_successor,
        )
    }

    fn is_void(&self) -> bool {
        self.indexed.map_or_else(
            || self.note.spec.line_type != ArcLineType::Normal,
            |arc| arc.is_void,
        )
    }

    /// Official v7.0.0 `timinggroup(tracecol...)` golden trace: applies only to `arctype=true`
    /// (`ArcLineType::Void`) traces when `tracecol` is present on the owning timing group.
    fn uses_gold_trace(&self) -> bool {
        !self.ghost && self.trace_col && self.note.spec.line_type == ArcLineType::Void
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
        TapDraw {
            ground,
            hit,
            time,
            coordinates,
            width,
            offset,
            velocity,
        }: TapDraw<'_>,
        fall: [f32; 3],
    ) {
        let [x, y, _] = world(coordinates, 0.0);
        if !self.ghost
            && !self.no_input
            && self.note.spec.line_type != ArcLineType::Designant
            && (self.note.spec.timing < self.note.spec.end_timing || self.note.spec.is_sized_tap())
        {
            self.draw_connections(vertices, ground, [x, y - 0.5]);
        }
        let age = self.preview.time.0.saturating_sub(time.0);
        let snap = self.preview.auto_judge && !self.no_input && (1..10).contains(&age);
        if self.group_hidden || (!snap && !self.preview.note_visible(time, self.no_input)) {
            return;
        }
        let distance = if snap {
            0.0
        } else {
            (offset - self.now_offset) as f32
        };
        let alpha = super::ground::tap_alpha(distance);
        if alpha == 0.0 || !(-100.0..100.0).contains(&distance) {
            return;
        }
        let position = [
            x - distance * fall[0],
            y - match self.rig {
                super::CameraRig::Native => 0.45,
                super::CameraRig::ArcadePlus => 0.5,
            } - distance * fall[1],
            -distance * fall[2] - 0.6,
        ];
        let shadow_depth_scale = match self.rig {
            super::CameraRig::Native => (velocity.abs() * 0.015).clamp(1.0, 1.5),
            super::CameraRig::ArcadePlus => 1.0,
        };
        tap::draw(
            vertices,
            self.camera,
            tap::Appearance {
                hit: (!self.ghost).then_some(hit),
                side: self.side,
                rig: self.rig,
                width,
                shadow_depth_scale,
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

    fn draw_connections(
        &self,
        vertices: &mut ArcGeometry,
        ground: &[arcade_playback::GroundTap],
        position: [f32; 2],
    ) {
        for tap in ground {
            if !self.preview.note_visible(tap.time, false)
                || tap
                    .group
                    .is_some_and(|group| self.scene.is_group_hidden(group))
                || self.preview.draft.is_some_and(|draft| draft.hides(tap.id))
            {
                continue;
            }
            let distance = (tap.offset - self.offsets[tap.scroll_slot]) as f32;
            if !(-100.0..100.0).contains(&distance) {
                continue;
            }
            let z = -distance;
            let [to_x, to_y] = position;
            let from_x = lane_center(tap.lane);
            let mut color = self.skin.connection.unwrap_or(match self.side {
                SkinSide::Light => [120.0 / 255.0, 200.0 / 255.0, 220.0 / 255.0, 130.0 / 255.0],
                SkinSide::Conflict => [170.0 / 255.0, 100.0 / 255.0, 160.0 / 255.0, 130.0 / 255.0],
            });
            color[3] = match self.rig {
                super::CameraRig::Native => {
                    super::ground::tap_alpha(distance)
                        * (130.0 / 255.0)
                        * (1.0 - 0.333_335 * self.scene.camera_widen)
                }
                super::CameraRig::ArcadePlus => {
                    (130.0 / 255.0) * ((100.0 - distance) / 10.0).min(1.0)
                }
            };
            let half_width = match self.rig {
                super::CameraRig::Native => 0.075,
                super::CameraRig::ArcadePlus => 0.05,
            };
            let center = [(from_x + to_x) * 0.5, to_y * 0.5, z];
            vertices.note_quad(
                self.camera,
                center,
                Material {
                    color,
                    ..Material::sprite(Texture::ArcConnection)
                },
                self.camera
                    .line_ribbon([from_x, 0.0, z], [to_x, to_y, z], half_width),
            );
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
            ArcLineType::Void if self.uses_gold_trace() => {
                [244.0 / 255.0, 185.0 / 255.0, 66.0 / 255.0, 1.0]
            }
            ArcLineType::Void => self.skin.void.unwrap_or(default),
            ArcLineType::Designant => self.skin.designant.unwrap_or(default),
            ArcLineType::Normal => {
                let index = if (0..=2).contains(&spec.color) {
                    spec.color as usize
                } else {
                    3
                };
                let high = self.skin.arc_start[index].unwrap_or(default);
                let low = self.skin.arc_end[index].unwrap_or(high);
                match self.rig {
                    super::CameraRig::Native => {
                        // Affdata `NoteIndirect` / `Arc.shader`: interpolates `LowColor` (y=0)
                        // toward `HighColor` (y=1) by `clamp(|height|, 0, 1)`.
                        let t = height.abs().clamp(0.0, 1.0);
                        std::array::from_fn(|axis| low[axis] + (high[axis] - low[axis]) * t)
                    }
                    super::CameraRig::ArcadePlus => {
                        let world_y = height * 4.5 + 1.0;
                        let brightness = 1.0 - (world_y.abs() / ARC_Y).min(1.0);
                        std::array::from_fn(|axis| {
                            high[axis] + (low[axis] - high[axis]) * brightness
                        })
                    }
                }
            }
        };
        color[3] = match (self.rig, spec.line_type) {
            // Affdata `ArcArcManager`: gold trace uses `0.65 * (188/255)`, normal Trace uses
            // `0.4166667`, normal Arc uses `(225/255)^2`.
            (super::CameraRig::Native, ArcLineType::Void) if self.uses_gold_trace() => {
                0.65 * (188.0 / 255.0)
            }
            (super::CameraRig::Native, ArcLineType::Void) => 0.416_666_7,
            (super::CameraRig::Native, _) => (225.0 / 255.0) * (225.0 / 255.0),
            (super::CameraRig::ArcadePlus, ArcLineType::Void) if self.uses_gold_trace() => {
                188.0 / 255.0
            }
            (super::CameraRig::ArcadePlus, ArcLineType::Void) => 125.0 / 255.0,
            (super::CameraRig::ArcadePlus, _) => 225.0 / 255.0,
        };
        color
    }
}

/// `DAT_01ce02f8`: the world height that drives the trace's brightness falloff.
const ARC_Y: f32 = 5.5;

fn slope_points(from: [f32; 3], to: [f32; 3], width: f32, side: f32) -> [[f32; 3]; 4] {
    [
        [from[0], from[1] + width * 0.5, from[2]],
        [to[0], to[1] + width * 0.5, to[2]],
        [to[0] + side, to[1] - width * 0.5, to[2]],
        [from[0] + side, from[1] - width * 0.5, from[2]],
    ]
}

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
pub(super) const DEFAULT_VOID_COLOR: [f32; 4] =
    [145.0 / 255.0, 120.0 / 255.0, 170.0 / 255.0, 0.4167];

fn arc_color(spec: &ArcSpec) -> [f32; 4] {
    match spec.line_type {
        // Segment type 1, "other": (145, 120, 170).
        ArcLineType::Void => DEFAULT_VOID_COLOR,
        // Segment type 2: (240, 41, 97).
        ArcLineType::Designant => [240.0 / 255.0, 41.0 / 255.0, 97.0 / 255.0, 0.88],
        ArcLineType::Normal => default_normal_color(spec.color),
    }
}

fn default_normal_color(index: i32) -> [f32; 4] {
    match index {
        0 => [0.047, 0.8314, 0.8314, 0.8824],
        1 => [1.0, 0.5882, 0.8627, 0.8824],
        2 => [0.0, 1.0, 0.4759, 0.8824],
        _ => [0.8, 0.8, 0.8, 0.8824],
    }
}

pub(super) fn normal_palette(skin: &NoteSkin) -> [[[f32; 4]; 4]; 2] {
    let high = std::array::from_fn(|i| {
        skin.arc_start[i].unwrap_or_else(|| default_normal_color(i as i32))
    });
    let low = std::array::from_fn(|i| skin.arc_end[i].unwrap_or(high[i]));
    [low, high]
}

pub(super) fn judgment_point_for_rig(
    spec: &ArcSpec,
    scroll: &ScrollMap,
    time: ChartTimeMs,
    rig: super::CameraRig,
    now_offset: f64,
    arc: ArcScroll,
) -> Option<[f32; 3]> {
    if !arc.in_range(now_offset, rig == super::CameraRig::Native) {
        return None;
    }
    let shape = match rig {
        super::CameraRig::Native => Shape::native(spec, scroll, time, now_offset, arc),
        super::CameraRig::ArcadePlus => Shape::new(spec, scroll, time, now_offset),
    };
    let (_, segment) = shape.at_judgment()?;
    let mut point = segment.at(segment.judgment_fraction(time));
    point[2] = 0.0;
    Some(point)
}

/// Affdata `ArcadeAlphaAppearance.ArcDistanceAlpha`: fades far segments smoothly from
/// `225/255` down to `75/255` over 10 world units starting at `85` (`80` for slams).
fn arc_distance_alpha(forward_distance: f32, zero_duration: bool) -> f32 {
    let threshold = if zero_duration { 80.0 } else { 85.0 };
    if forward_distance < threshold {
        1.0
    } else {
        let t = ((forward_distance - threshold) * 0.1).clamp(0.0, 1.0);
        (225.0 + (75.0 - 225.0) * t) / 255.0
    }
}

/// Affdata `ArcArcManager.RecordJudgePosition`: returns `[left_extent, right_extent]`
/// across all currently judging normal arcs for smooth camera tilt.
pub(super) fn judgment_extents(
    preview: &Preview<'_>,
    scene: &SceneFrame,
    rig: super::CameraRig,
    offsets: &[f64],
) -> [f32; 2] {
    let now = preview.time;
    let timeline = preview.timeline;
    let render = timeline.render_index();
    let mut left = 0.0_f32;
    let mut right = 0.0_f32;
    for arc in render.judge.normal_arcs.active(now) {
        if arc.group.is_some_and(|group| scene.is_group_hidden(group)) {
            continue;
        }
        let group = &render.groups[arc.order.0];
        let events = preview.chart.events_in(group.id).unwrap();
        let EventKind::Arc(note) = &events[arc.order.1].kind else {
            unreachable!()
        };
        let scroll = timeline.scroll_by_slot(group.scroll_slot);
        if let Some(point) = judgment_point_for_rig(
            &note.spec,
            scroll,
            now,
            rig,
            offsets[group.scroll_slot],
            arc.scroll,
        ) {
            left = left.max(-point[0]);
            right = right.max(point[0]);
        }
    }
    [left, right]
}

/// Affdata ArcSegmentData.Submit's zero-duration shadow matrix, applied to its
/// [-1,+1] x [0,1] shadow quad. The slam projects three units towards the camera.
fn slam_shadow(from: [f32; 3], to: [f32; 3], width: f32, end: [f32; 2]) -> [[f32; 3]; 4] {
    let edge = if from[0] > to[0] { width } else { -width };
    let offset = 0.05 * (end[1] - end[0]);
    let start_x = from[0] + edge + offset;
    let end_x = end[0] + edge + offset;
    [
        [start_x, 0.0, from[2]],
        [end_x, 0.0, from[2]],
        [end_x, 0.0, from[2] - 3.0],
        [start_x, 0.0, from[2] - 3.0],
    ]
}

/// NoteIndirect modes 2/4 discard fragments outside |world Z| <= 90.
fn clip_arc_depth(vertices: &mut Vec<Vertex>, start: usize) {
    if vertices[start..]
        .iter()
        .all(|v| v.position[2].abs() <= 90.0)
    {
        return;
    }
    if vertices[start..].iter().all(|v| v.position[2] < -90.0)
        || vertices[start..].iter().all(|v| v.position[2] > 90.0)
    {
        vertices.truncate(start);
        return;
    }
    // A slope supplies at most four color bands (eight triangles). The head
    // and shadow each supply two triangles. Copy only this object's suffix.
    let count = vertices.len() - start;
    let mut original = [vertices[start]; 24];
    original[..count].copy_from_slice(&vertices[start..]);
    vertices.truncate(start);
    for triangle in original[..count].chunks_exact(3) {
        let mut polygon = [triangle[0]; 8];
        let mut scratch = polygon;
        polygon[..3].copy_from_slice(triangle);
        let mut len = 3;
        for (plane, direction) in [(-90.0, 1.0), (90.0, -1.0)] {
            if len == 0 {
                break;
            }
            len = clip_depth_plane(&polygon[..len], &mut scratch, plane, direction);
            std::mem::swap(&mut polygon, &mut scratch);
        }
        for index in 1..len.saturating_sub(1) {
            vertices.extend(
                [polygon[0], polygon[index], polygon[index + 1]].map(|mut vertex| {
                    vertex.quad_start = false;
                    vertex
                }),
            );
        }
    }
}

fn clip_depth_plane(
    input: &[Vertex],
    output: &mut [Vertex; 8],
    plane: f32,
    direction: f32,
) -> usize {
    let mut len = 0;
    let mut previous = input[input.len() - 1];
    let mut previous_inside = (previous.position[2] - plane) * direction >= 0.0;
    for &current in input {
        let inside = (current.position[2] - plane) * direction >= 0.0;
        if inside != previous_inside {
            let t = (plane - previous.position[2]) / (current.position[2] - previous.position[2]);
            let mut crossing = previous;
            crossing.position = std::array::from_fn(|i| {
                previous.position[i] + (current.position[i] - previous.position[i]) * t
            });
            crossing.uv =
                std::array::from_fn(|i| previous.uv[i] + (current.uv[i] - previous.uv[i]) * t);
            crossing.color = std::array::from_fn(|i| {
                previous.color[i] + (current.color[i] - previous.color[i]) * t
            });
            output[len] = crossing;
            len += 1;
        }
        if inside {
            output[len] = current;
            len += 1;
        }
        previous = current;
        previous_inside = inside;
    }
    len
}

#[cfg(test)]
mod visual_tests {
    use super::*;
    use arcade_playback::Timeline;
    #[test]
    fn native_culling_keeps_visible_body_across_a_later_bpm_reversal() {
        let chart = arcade_aff::decode(
            b"-\ntiming(0,100,4);timing(10000,-100,4);arc(0,20000,0,1,s,0,1,0,none,false);",
        )
        .unwrap()
        .chart;
        let timeline = Timeline::for_aff(&chart);
        let spec = chart
            .events()
            .iter()
            .find_map(|event| match &event.kind {
                EventKind::Arc(note) => Some(&note.spec),
                _ => None,
            })
            .unwrap();
        let scroll = timeline.scroll(None);
        let arc = ArcScroll::new(spec, scroll);
        let offset = scroll.offset_at(ChartTimeMs(5000));
        assert!(arc.in_range(offset, true));
        assert!(!arc.in_range(offset, false));
    }
    #[test]
    fn slam_shadows_project_three_world_units_in_both_horizontal_directions() {
        let right = slam_shadow([0.0, 5.0, -10.0], [4.0, 2.0, -10.0], 0.9, [4.0; 2]);
        assert_eq!(
            right,
            [
                [-0.9, 0.0, -10.0],
                [3.1, 0.0, -10.0],
                [3.1, 0.0, -13.0],
                [-0.9, 0.0, -13.0]
            ]
        );
        let left = slam_shadow([4.0, 2.0, -10.0], [0.0, 5.0, -10.0], 0.9, [0.0; 2]);
        assert_eq!(left[0], [4.9, 0.0, -10.0]);
        assert_eq!(left[2], [0.9, 0.0, -13.0]);
    }

    #[test]
    fn arc_topology_uses_strict_trace_matching_and_the_last_equal_time_shadow_successor() {
        let chart = arcade_aff::decode(
            b"-\ntiming(0,100,4);\
    arc(100,100,0,1,s,0,1,0,none,false);\
    arc(108,400,1,0,s,1,0,0,none,false);\
    arc(50,100,0,0,s,0,0,0,none,true);\
    arc(109,200,0,1,s,0.00002,0,0,none,true);\
    arc(110,200,0,1,s,0,0,0,none,true);\
    timinggroup(){timing(0,100,4);arc(108,300,1,0,s,1,0,0,none,false);};",
        )
        .unwrap()
        .chart;
        let timeline = Timeline::for_aff(&chart);
        let ids: Vec<_> = chart
            .events()
            .iter()
            .filter_map(|event| {
                matches!(event.kind, arcade_chart::EventKind::Arc(_)).then_some(event.id)
            })
            .collect();
        let (location, _) = chart.entries().last().unwrap();
        assert_eq!(timeline.arc_shadow_successor(ids[0]), Some(location));
        assert!(!timeline.arc_has_trace_successor(ids[2]));
    }
}
