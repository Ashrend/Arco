use std::ops::Range;

use arcade_playback::{ArcSortKey, StaticTraceData};

use super::super::{ArcBodySplit, StaticTraceLayers, Texture, Vertex, camera::Camera};

#[derive(Default)]
pub(in crate::playfield) struct ArcGeometry {
    vertices: Vec<Vertex>,
    pub event_order: u32,
    objects: [Vec<Object>; 10],
}

struct Object {
    center: [f32; 3],
    order: i32,
    distance: f64,
    key: Option<ArcSortKey>,
    event: u32,
    vertices: Range<usize>,
}

impl ArcGeometry {
    pub fn clear(&mut self) {
        self.vertices.clear();
        for bucket in &mut self.objects {
            bucket.clear();
        }
    }

    pub(super) fn object(&mut self, center: [f32; 3], draw: impl FnOnce(&mut Vec<Vertex>)) {
        self.add_object(center, None, None, draw);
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
        let mut static_before = 0;
        let mut vertices = 0;
        for object in body {
            let key = object.key.expect("all Native body objects are keyed");
            let split = data.slopes[static_before..].partition_point(|slope| slope.sort < key);
            if split != 0 {
                static_before += split;
                splits.push(ArcBodySplit {
                    vertex: vertices,
                    static_before: static_before as u32,
                });
                if splits.len() >= super::super::MAX_GPU_BUCKETS {
                    splits.clear();
                    return false;
                }
            }
            vertices += object.vertices.len();
        }
        true
    }

    pub fn compose(
        &mut self,
        camera: &Camera,
        vertices: &mut Vec<Vertex>,
        draw_track_ui: impl FnOnce(&mut Vec<Vertex>),
    ) -> StaticTraceLayers {
        vertices.reserve(self.vertices.len());
        let mut layers = StaticTraceLayers::default();
        let (shadows, foreground) = self.objects.split_at_mut(2);
        for (index, bucket) in shadows.iter_mut().enumerate() {
            compose_bucket(bucket, camera, &self.vertices, vertices);
            if index == 0 {
                layers.shadow = vertices.len();
            }
        }
        draw_track_ui(vertices);
        for (index, bucket) in foreground.iter_mut().enumerate() {
            if index == 1 {
                layers.body_start = vertices.len();
            }
            compose_bucket(bucket, camera, &self.vertices, vertices);
            if index == 1 {
                layers.body_end = vertices.len();
            }
        }
        layers.head = vertices.len();
        layers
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

fn compose_bucket(
    bucket: &mut [Object],
    camera: &Camera,
    source: &[Vertex],
    out: &mut Vec<Vertex>,
) {
    sort_bucket(bucket, Some(camera));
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
