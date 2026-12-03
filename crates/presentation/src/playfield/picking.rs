use super::{NoteHit, Vertex, camera::Ray};

pub(super) fn nearest(ray: Ray, vertices: &[Vertex]) -> Option<NoteHit> {
    let mut best = 120.0;
    let mut hit = None;
    for face in vertices.chunks_exact(3) {
        let Some(target) = face[0].note else { continue };
        let points = std::array::from_fn(|index| face[index].position.map(f64::from));
        if let Some(distance) = intersect(ray, points).filter(|distance| *distance < best) {
            hit = Some(target);
            best = distance;
        }
    }
    hit
}

fn intersect(ray: Ray, [a, b, c]: [[f64; 3]; 3]) -> Option<f64> {
    let edge = difference(b, a);
    let other = difference(c, a);
    let perpendicular = cross(ray.direction, other);
    let det = dot(edge, perpendicular);
    if det.abs() < 1e-10 {
        return None;
    }
    let offset = difference(ray.origin, a);
    let u = dot(offset, perpendicular) / det;
    let second = cross(offset, edge);
    let v = dot(ray.direction, second) / det;
    if u < 0.0 || v < 0.0 || u + v > 1.0 {
        return None;
    }
    let distance = dot(other, second) / det;
    (distance >= 0.0).then_some(distance)
}

fn difference(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|axis| a[axis] - b[axis])
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
