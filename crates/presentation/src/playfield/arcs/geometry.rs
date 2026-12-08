use std::{cmp::Reverse, ops::Range};

use arcade_playback::{ArcSortKey, StaticTraceData};

use super::tap::{self, Appearance, ArcTapInstance, SfxMesh};

use super::super::{
    ArcBodySplit, NoteQuad, NoteQuadBatch, StaticTraceLayers, Texture, TraceRun, Vertex,
    camera::Camera, mesh::Material,
};

#[derive(Default)]
pub(in crate::playfield) struct ArcGeometry {
    vertices: Vec<Vertex>,
    pub event_order: u32,
    pub instance_taps: bool,
    pub instance_quads: bool,
    tap_shadows: ArcQuadLayer,
    back_caps: ArcQuadLayer,
    heights: ArcQuadLayer,
    front_caps: ArcQuadLayer,
    connections: ArcQuadLayer,
    taps: [Vec<OrderedTap>; 2],
    pub tap_instances: Vec<ArcTapInstance>,
    pub tap_vertex: usize,
    pub sfx_count: usize,
    objects: [Vec<Object>; 10],
    rank_generation: u64,
    previous_ranks: Vec<(ArcSortKey, u32)>,
    current_ranks: Vec<(ArcSortKey, u32)>,
    shadows: OrderedLayer,
    heads: OrderedLayer,
    pub ordered: Vec<[u32; 3]>,
    pub shadow_runs: Vec<TraceRun>,
    pub head_runs: Vec<TraceRun>,
    pub excluded: Vec<u32>,
    pub judgment: Vec<u32>,
    pub visible_slopes: Vec<u32>,
}

struct OrderedTap {
    appearance: Appearance,
    event: u32,
    sequence: usize,
    distance: i64,
}

#[derive(Default)]
struct ArcQuadLayer {
    quads: Vec<NoteQuad>,
    order: Vec<(Reverse<i64>, u32, usize)>,
    instances: Vec<NoteQuad>,
    before_vertex: usize,
}

impl ArcQuadLayer {
    fn clear(&mut self) {
        self.quads.clear();
        self.order.clear();
        self.instances.clear();
    }

    fn compose(&mut self, before_vertex: usize) {
        self.order.sort_unstable();
        self.instances
            .extend(self.order.iter().map(|&(_, _, index)| self.quads[index]));
        self.before_vertex = before_vertex;
    }

    pub fn batch(&self) -> Option<NoteQuadBatch<'_>> {
        (!self.instances.is_empty()).then_some(NoteQuadBatch {
            before_vertex: self.before_vertex,
            primary: &self.instances,
            secondary: &[],
        })
    }
}

struct Object {
    center: [f32; 3],
    order: i32,
    distance: f64,
    key: Option<ArcSortKey>,
    event: u32,
    vertices: Range<usize>,
}

#[derive(Clone, Copy)]
struct OrderedObject {
    distance: i64,
    event: u32,
    trace: OrderedTrace,
    /// CPU cursor when the segment was submitted (tie-break with clipped neighbors).
    vertex_cursor: u32,
}

#[derive(Clone, Copy)]
struct OrderedTrace {
    instance: u32,
    depths: [f32; 2],
}

#[derive(Default)]
struct OrderedLayer {
    positions: Vec<u64>,
    previous: Vec<OrderedObject>,
    newcomers: Vec<OrderedObject>,
    epoch: u32,
}

impl OrderedLayer {
    const MISSING: OrderedObject = OrderedObject {
        distance: 0,
        event: 0,
        vertex_cursor: 0,
        trace: OrderedTrace {
            instance: u32::MAX,
            depths: [0.0; 2],
        },
    };

    fn prepare(&mut self, count: usize) {
        self.epoch = self.epoch.wrapping_add(1);
        if self.positions.len() != count || self.epoch == 0 {
            self.positions.clear();
            self.positions.resize(count, 0);
            self.previous.clear();
            self.epoch = 1;
        }
        self.previous.fill(Self::MISSING);
        self.newcomers.clear();
    }

    fn push(&mut self, trace_id: u32, object: OrderedObject) {
        let prior = self.positions[trace_id as usize];
        if self.epoch > 1 && (prior >> 32) as u32 == self.epoch - 1 {
            self.previous[prior as u32 as usize] = object;
        } else {
            self.newcomers.push(object);
        }
    }

    fn order(&mut self) -> &[OrderedObject] {
        self.previous
            .retain(|object| object.trace.instance != u32::MAX);
        self.previous.append(&mut self.newcomers);
        self.previous.sort_unstable_by_key(|o| {
            (
                Reverse(o.distance),
                o.event,
                o.vertex_cursor,
                o.trace.instance & 0x1fff_ffff,
            )
        });
        let epoch = u64::from(self.epoch) << 32;
        for (rank, object) in self.previous.iter().enumerate() {
            let trace_id = object.trace.instance & 0x1fff_ffff;
            self.positions[trace_id as usize] = epoch | rank as u64;
        }
        &self.previous
    }
}

fn distance_key(distance: f64) -> i64 {
    // Use the same bit order as f64::total_cmp, computed once per object.
    let bits = distance.to_bits() as i64;
    bits ^ (((bits >> 63) as u64) >> 1) as i64
}

impl ArcGeometry {
    pub fn quad_batches(&self) -> [Option<NoteQuadBatch<'_>>; 5] {
        [
            self.tap_shadows.batch(),
            self.back_caps.batch(),
            self.heights.batch(),
            self.front_caps.batch(),
            self.connections.batch(),
        ]
    }

    pub fn clear(&mut self) {
        self.vertices.clear();
        self.taps.iter_mut().for_each(Vec::clear);
        self.tap_instances.clear();
        self.tap_shadows.clear();
        self.connections.clear();
        self.back_caps.clear();
        self.heights.clear();
        self.front_caps.clear();
        self.tap_vertex = 0;
        self.sfx_count = 0;
        for bucket in &mut self.objects {
            bucket.clear();
        }
        self.ordered.clear();
        self.shadow_runs.clear();
        self.head_runs.clear();
        self.excluded.clear();
        self.judgment.clear();
        self.visible_slopes.clear();
    }

    pub fn prepare_traces(&mut self, data: &StaticTraceData) {
        let count = data.traces.len();
        self.visible_slopes.resize(data.depth_masks.len(), 0);
        self.excluded.resize(count.div_ceil(32), 0);
        self.shadows.prepare(count);
        self.heads.prepare(count);
    }

    pub(super) fn exclude_trace(&mut self, trace: u32) {
        self.excluded[trace as usize / 32] |= 1 << (trace % 32);
    }

    pub(super) fn is_trace_excluded(&self, trace: u32) -> bool {
        self.excluded[trace as usize / 32] & (1 << (trace % 32)) != 0
    }

    pub(super) fn include_segment(&mut self, data: &StaticTraceData, index: u32) {
        self.exclude_trace(index);
        if let Some(ranks) = data.segment_ranks.get(index as usize) {
            for &rank in ranks {
                self.visible_slopes[rank as usize / 32] |= 1 << (rank % 32);
            }
        }
    }

    pub(super) fn tag_judgment(&mut self, index: u32, brightness: Option<f32>) -> u32 {
        let Some(value) = brightness else {
            return index;
        };
        // Two bits per segment: judging and flash. The same bits accompany its ordered shadow.
        // Allocate only touched 256-trace pages. The leading directory holds
        // word offsets (zero means the ordinary, unhighlighted material).
        if self.judgment.is_empty() {
            self.judgment.resize(self.excluded.len().div_ceil(8), 0);
        }
        let page = index as usize / 256;
        let mut first = self.judgment[page] as usize;
        if first == 0 {
            first = self.judgment.len();
            self.judgment.resize(first + 16, 0);
            self.judgment[page] = first as u32;
        }
        let tag = 1 | (u32::from(value != 1.0) << 1);
        self.judgment[first + index as usize % 256 / 16] |= tag << (2 * (index % 16));
        index | (tag << 29)
    }

    pub(super) fn ordered_trace(
        &mut self,
        camera: &Camera,
        trace: u32,
        depths: [f32; 2],
        shadow_x: Option<f32>,
        head: bool,
    ) {
        let event = self.event_order;
        if let Some(x) = shadow_x {
            self.shadows.push(
                trace & 0x1fff_ffff,
                OrderedObject {
                    distance: distance_key(camera.transparent_distance([
                        x,
                        0.028,
                        (depths[0] + depths[1]) * 0.5,
                    ])),
                    event,
                    vertex_cursor: self.vertices.len() as u32,
                    trace: OrderedTrace {
                        instance: trace,
                        depths,
                    },
                },
            );
        }
        if head {
            self.heads.push(
                trace,
                OrderedObject {
                    distance: distance_key(camera.transparent_distance([0.0, 0.0, depths[0]])),
                    event,
                    vertex_cursor: self.vertices.len() as u32,
                    trace: OrderedTrace {
                        instance: trace | (1 << 31),
                        depths,
                    },
                },
            );
        }
    }

    pub(super) fn push_tap(&mut self, appearance: Appearance) {
        let bucket = &mut self.taps[usize::from(!appearance.sfx)];
        bucket.push(OrderedTap {
            appearance,
            event: self.event_order,
            sequence: bucket.len(),
            distance: 0,
        });
    }

    pub(super) fn object(&mut self, center: [f32; 3], draw: impl FnOnce(&mut Vec<Vertex>)) {
        self.add_object(center, None, None, draw);
    }

    pub(super) fn note_quad(
        &mut self,
        camera: &Camera,
        center: [f32; 3],
        material: Material,
        corners: [[f32; 3]; 4],
    ) {
        let layer = match (self.instance_quads, material.texture) {
            (true, Texture::ArcTapShadow) => &mut self.tap_shadows,
            (true, Texture::ArcBackCap) => &mut self.back_caps,
            (true, Texture::HeightIndicator) => &mut self.heights,
            (true, Texture::ArcCap | Texture::SfxArcTapShadow) => &mut self.front_caps,
            (true, Texture::ArcConnection) => &mut self.connections,
            _ => {
                self.object(center, |vertices| material.quad(vertices, corners));
                return;
            }
        };
        if corners.iter().flatten().all(|value| value.is_finite()) {
            layer.order.push((
                Reverse(distance_key(camera.transparent_distance(center))),
                self.event_order,
                layer.quads.len(),
            ));
            layer.quads.push(material.note_quad(corners));
        }
    }

    pub(super) fn head(&mut self, center: [f32; 3], draw: impl FnOnce(&mut Vec<Vertex>)) {
        self.add_object(center, Some(SortingOrder::Head), None, draw);
    }

    /// Affdata `ArcRenderOrder`: submits each slope of an arc segment with its height/color
    /// sort key (`3 * color + 4 * int(world_y * 100) + slope_offset`), keeping left and right
    /// slopes cleanly ordered without self-overlapping double-blend seams.
    pub(super) fn arc_slope(
        &mut self,
        center: [f32; 3],
        order: i32,
        key: Option<i32>,
        draw: impl FnOnce(&mut Vec<Vertex>),
    ) {
        self.add_object(center, Some(SortingOrder::ArcBody(order)), key, draw);
    }

    fn add_object(
        &mut self,
        center: [f32; 3],
        order: Option<SortingOrder>,
        arc_key: Option<i32>,
        draw: impl FnOnce(&mut Vec<Vertex>),
    ) {
        let start = self.vertices.len();
        // Leave space for the largest depth-clipped slope (eight triangles).
        self.vertices.reserve(8 * 9);
        draw(&mut self.vertices);
        if let Some(first) = self.vertices.get(start) {
            let sorting = order.unwrap_or_else(|| SortingOrder::of(first.texture));
            let (bucket, order) = sorting.bucket();
            self.objects[bucket].push(Object {
                center,
                order,
                distance: 0.0,
                key: arc_key.map(|key| ArcSortKey {
                    order,
                    key,
                    event: self.event_order,
                }),
                event: self.event_order,
                vertices: start..self.vertices.len(),
            });
        }
    }

    pub fn trace_splits(&mut self, data: &StaticTraceData, splits: &mut Vec<ArcBodySplit>) -> bool {
        let body = &mut self.objects[3];
        splits.clear();
        if body.iter().any(|object| object.key.is_none()) {
            return false;
        }
        sort_bucket(body, None);
        if self.rank_generation != data.generation {
            self.previous_ranks.clear();
            self.rank_generation = data.generation;
        }
        self.current_ranks.clear();
        let mut previous = self.previous_ranks.as_slice();
        let mut static_before = 0u32;
        let mut vertices = 0;
        for object in body {
            let key = object.key.expect("all Native body objects are keyed");
            // Both lists are in authored slope order. Reuse the previous frame's
            // ranks and bound new searches by the nearest known higher rank.
            while let Some((&(previous_key, _), rest)) = previous.split_first() {
                if previous_key >= key {
                    break;
                }
                previous = rest;
            }
            let rank = match previous.first() {
                Some(&(previous_key, rank)) if previous_key == key => rank,
                higher => {
                    let upper = higher.map_or(data.slopes.len(), |&(_, rank)| rank as usize);
                    let remaining = &data.slopes[static_before as usize..upper];
                    static_before + remaining.partition_point(|slope| slope.sort < key) as u32
                }
            };
            if rank != static_before {
                static_before = rank;
                splits.push(ArcBodySplit {
                    vertex: vertices,
                    static_before,
                });
            }
            self.current_ranks.push((key, rank));
            vertices += object.vertices.len();
        }
        std::mem::swap(&mut self.previous_ranks, &mut self.current_ranks);
        true
    }

    pub fn compose(
        &mut self,
        camera: &Camera,
        vertices: &mut Vec<Vertex>,
        presorted_body: bool,
        sfx_model: Option<&SfxMesh>,
        draw_track_ui: impl FnOnce(&mut Vec<Vertex>),
    ) -> StaticTraceLayers {
        vertices.reserve(self.vertices.len());
        let mut layers = StaticTraceLayers::default();
        let (shadows, foreground) = self.objects.split_at_mut(2);
        layers.shadow_start = vertices.len();
        for (index, bucket) in shadows.iter_mut().enumerate() {
            sort_bucket(bucket, Some(camera));
            if index == 0 {
                compose_ordered(
                    bucket,
                    &mut self.shadows,
                    &self.vertices,
                    vertices,
                    &mut self.ordered,
                    &mut self.shadow_runs,
                    presorted_body,
                );
                layers.shadow = vertices.len();
            } else {
                self.tap_shadows.compose(vertices.len());
                compose_bucket(bucket, &self.vertices, vertices);
            }
        }
        draw_track_ui(vertices);
        for (index, bucket) in foreground.iter_mut().enumerate() {
            match index {
                0 => self.back_caps.compose(vertices.len()),
                2 => self.heights.compose(vertices.len()),
                3 => self.front_caps.compose(vertices.len()),
                4 => self.connections.compose(vertices.len()),
                _ => {}
            }
            if index == 7 {
                self.tap_vertex = vertices.len();
                compose_taps(
                    camera,
                    &mut self.taps,
                    sfx_model,
                    vertices,
                    &mut self.tap_instances,
                );
                if !self.tap_instances.is_empty() {
                    self.sfx_count = self.taps[0].len();
                }
                layers.head_start = vertices.len();
            }
            if index == 1 {
                layers.body_start = vertices.len();
            }
            if index != 1 || !presorted_body {
                sort_bucket(bucket, Some(camera));
            }
            if index == 7 {
                compose_ordered(
                    bucket,
                    &mut self.heads,
                    &self.vertices,
                    vertices,
                    &mut self.ordered,
                    &mut self.head_runs,
                    presorted_body,
                );
            } else {
                compose_bucket(bucket, &self.vertices, vertices);
            }
            if index == 1 {
                layers.body_end = vertices.len();
            }
        }
        layers.head = vertices.len();
        layers
    }
}

fn compose_taps(
    camera: &Camera,
    buckets: &mut [Vec<OrderedTap>; 2],
    model: Option<&SfxMesh>,
    vertices: &mut Vec<Vertex>,
    instances: &mut Vec<ArcTapInstance>,
) {
    if buckets.iter().all(Vec::is_empty) {
        return;
    }
    let mesh = model.unwrap_or_else(|| SfxMesh::bundled());
    for bucket in buckets.iter_mut() {
        for tap in bucket.iter_mut() {
            tap.distance = distance_key(camera.transparent_distance(tap.appearance.position));
        }
        bucket.sort_unstable_by_key(|tap| (Reverse(tap.distance), tap.event, tap.sequence));
    }
    for tap in buckets.iter().flatten() {
        let Some(instance) = tap.appearance.instance(mesh) else {
            instances.clear();
            for tap in buckets.iter().flatten() {
                tap::draw_model(vertices, &tap.appearance, model);
            }
            return;
        };
        instances.push(instance);
    }
}

fn compose_ordered(
    cpu: &[Object],
    gpu: &mut OrderedLayer,
    source: &[Vertex],
    vertices: &mut Vec<Vertex>,
    ordered: &mut Vec<[u32; 3]>,
    runs: &mut Vec<TraceRun>,
    use_gpu: bool,
) {
    if !use_gpu {
        compose_bucket(cpu, source, vertices);
        return;
    }
    let mut gpu = gpu.order().iter().peekable();
    let mut push_gpu = |trace: OrderedTrace, runs: &mut Vec<TraceRun>| {
        push_run(runs, ordered.len(), 1, true);
        ordered.push([
            trace.instance,
            trace.depths[0].to_bits(),
            trace.depths[1].to_bits(),
        ]);
    };
    for object in cpu {
        let key = (
            Reverse(distance_key(object.distance)),
            object.event,
            object.vertices.start,
        );
        while let Some(next) = gpu.next_if(|next| {
            (
                Reverse(next.distance),
                next.event,
                next.vertex_cursor as usize,
            ) <= key
        }) {
            push_gpu(next.trace, runs);
        }
        push_run(runs, vertices.len(), object.vertices.len(), false);
        vertices.extend_from_slice(&source[object.vertices.clone()]);
    }
    for next in gpu {
        push_gpu(next.trace, runs);
    }
}

fn push_run(runs: &mut Vec<TraceRun>, first: usize, count: usize, static_mesh: bool) {
    if let Some(last) = runs.last_mut()
        && last.static_mesh == static_mesh
    {
        debug_assert_eq!(last.first + last.count, first as u32);
        last.count += count as u32;
    } else {
        runs.push(TraceRun {
            first: first as u32,
            count: count as u32,
            static_mesh,
        });
    }
}

fn sort_bucket(bucket: &mut [Object], camera: Option<&Camera>) {
    // Keep a renderer's faces together and retain event order for equal keys.
    if bucket.iter().all(|object| object.key.is_some()) {
        bucket.sort_unstable_by_key(|object| (object.key, object.vertices.start));
    } else if let Some(camera) = camera {
        for object in &mut *bucket {
            object.distance = camera.transparent_distance(object.center);
        }
        bucket.sort_unstable_by(|a, b| {
            a.order
                .cmp(&b.order)
                .then_with(|| match (a.key, b.key) {
                    (Some(left), Some(right)) => {
                        left.order.cmp(&right.order).then(left.key.cmp(&right.key))
                    }
                    _ => b.distance.total_cmp(&a.distance),
                })
                .then_with(|| a.event.cmp(&b.event))
                .then_with(|| a.vertices.start.cmp(&b.vertices.start))
        });
    }
}

fn compose_bucket(bucket: &[Object], source: &[Vertex], out: &mut Vec<Vertex>) {
    for object in bucket {
        out.extend_from_slice(&source[object.vertices.clone()]);
    }
}

enum SortingOrder {
    // Segment.prefab places the segment and its shadow in root SortingGroups.
    ArcShadow,
    TapShadow,
    BackCap,
    ArcBody(i32),
    HeightIndicator,
    FrontCap,
    Connection,
    SfxTap,
    Tap,
    // Arc.prefab places the head on ArcTap at order 1, above its models at order 0.
    Head,
}

impl SortingOrder {
    fn bucket(self) -> (usize, i32) {
        match self {
            Self::ArcShadow => (0, 0),
            Self::TapShadow => (1, 0),
            Self::BackCap => (2, 0),
            Self::ArcBody(order) => (3, order),
            Self::HeightIndicator => (4, 0),
            Self::FrontCap => (5, 0),
            Self::Connection => (6, 0),
            Self::SfxTap => (7, 0),
            Self::Tap => (8, 0),
            Self::Head => (9, 0),
        }
    }

    fn of(texture: Texture) -> Self {
        match texture {
            Texture::ArcTapShadow => Self::TapShadow,
            Texture::ArcBackCap => Self::BackCap,
            Texture::ArcShadow => Self::ArcShadow,
            Texture::HeightIndicator => Self::HeightIndicator,
            Texture::ArcCap | Texture::ApproachArrow | Texture::SfxArcTapShadow => Self::FrontCap,
            Texture::ArcConnection => Self::Connection,
            Texture::SfxArcTap(..) => Self::SfxTap,
            Texture::ArcTap(_) => Self::Tap,
            _ => Self::ArcBody(0),
        }
    }
}
