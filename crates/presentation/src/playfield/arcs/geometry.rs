use std::ops::Range;

use super::super::{Texture, Vertex, camera::Camera};

#[derive(Default)]
pub(in crate::playfield) struct ArcGeometry {
    vertices: Vec<Vertex>,
    objects: Vec<Object>,
}

struct Object {
    center: [f32; 3],
    order: SortingOrder,
    distance: f64,
    vertices: Range<usize>,
}

impl ArcGeometry {
    pub fn clear(&mut self) {
        self.vertices.clear();
        self.objects.clear();
    }

    pub(super) fn object(&mut self, center: [f32; 3], draw: impl FnOnce(&mut Vec<Vertex>)) {
        self.add_object(center, None, draw);
    }

    pub(super) fn head(&mut self, center: [f32; 3], draw: impl FnOnce(&mut Vec<Vertex>)) {
        self.add_object(center, Some(SortingOrder::Head), draw);
    }

    fn add_object(
        &mut self,
        center: [f32; 3],
        order: Option<SortingOrder>,
        draw: impl FnOnce(&mut Vec<Vertex>),
    ) {
        let start = self.vertices.len();
        draw(&mut self.vertices);
        if let Some(first) = self.vertices.get(start) {
            self.objects.push(Object {
                center,
                order: order.unwrap_or_else(|| SortingOrder::of(first.texture)),
                distance: 0.0,
                vertices: start..self.vertices.len(),
            });
        }
    }

    pub fn compose(
        &mut self,
        camera: &Camera,
        vertices: &mut Vec<Vertex>,
        draw_track_ui: impl FnOnce(&mut Vec<Vertex>),
    ) {
        // The source sorts renderers rather than triangles. Keep a segment's
        // faces and any shader-color subdivisions together even where arcs cross.
        for object in &mut self.objects {
            object.distance = camera.transparent_distance(object.center);
        }
        self.objects.sort_unstable_by(|a, b| {
            a.order
                .cmp(&b.order)
                .then_with(|| b.distance.total_cmp(&a.distance))
                .then_with(|| a.vertices.start.cmp(&b.vertices.start))
        });
        let end_of_shadows = self
            .objects
            .partition_point(|object| object.order <= SortingOrder::TapShadow);
        let (shadows, arcs) = self.objects.split_at(end_of_shadows);
        for object in shadows {
            vertices.extend_from_slice(&self.vertices[object.vertices.clone()]);
        }
        draw_track_ui(vertices);
        for object in arcs {
            vertices.extend_from_slice(&self.vertices[object.vertices.clone()]);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum SortingOrder {
    // Segment.prefab places the segment and its shadow in root SortingGroups.
    ArcShadow,
    TapShadow,
    BackCap,
    ArcBody,
    HeightIndicator,
    FrontCap,
    Connection,
    SfxTap,
    Tap,
    // Arc.prefab places the head on ArcTap at order 1, above its models at order 0.
    Head,
}

impl SortingOrder {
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
            _ => Self::ArcBody,
        }
    }
}
