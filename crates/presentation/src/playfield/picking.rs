use super::{
    NoteHit, Vertex,
    camera::{Camera, Ray},
};
use arco_chart::{ArcSpec, ChartTimeMs};
use arco_editor::ArcEnd;
use arco_playback::{ScrollMap, arc_world};

#[derive(Clone, Copy, Debug)]
pub(super) struct Intersection {
    pub note: NoteHit,
    pub point: [f64; 3],
}

pub(super) fn nearest(ray: Ray, vertices: &[Vertex]) -> Option<Intersection> {
    let mut best = 120.0;
    let mut hit = None;
    for face in vertices.chunks_exact(3) {
        let Some(target) = face[0].note else { continue };
        let points = std::array::from_fn(|index| face[index].position.map(f64::from));
        if let Some(distance) = intersect(ray, points).filter(|distance| *distance < best) {
            hit = Some(Intersection {
                note: target,
                point: std::array::from_fn(|axis| {
                    ray.origin[axis] + distance * ray.direction[axis]
                }),
            });
            best = distance;
        }
    }
    hit
}

/// Compare against the projected curve, using the hit depth to distinguish overlapping spans.
pub(super) fn arc_end(
    camera: &Camera,
    pointer: [f64; 2],
    hit: [f64; 3],
    spec: &ArcSpec,
    scroll: &ScrollMap,
    now: ChartTimeMs,
    visible_start: ChartTimeMs,
) -> ArcEnd {
    let point = |coordinates, z| arc_world(coordinates, z as f32).map(f64::from);
    let start_z = -scroll.distance(now, spec.timing);
    let end_z = -scroll.distance(now, spec.end_timing);
    let start = point(spec.start_position, start_z);
    let end = point(spec.end_position, end_z);
    if spec.timing == spec.end_timing && start == end {
        return ArcEnd::End;
    }
    let endpoints = [(start, spec.timing), (end, spec.end_timing)].map(|(world, time)| {
        if time < visible_start || world[2].abs() > 100.0 {
            None
        } else {
            camera.world_to_screen(world)
        }
    });
    if let Some((index, _)) = endpoints
        .into_iter()
        .enumerate()
        .filter_map(|(index, point)| Some((index, distance_squared(pointer, point?))))
        .filter(|&(_, distance)| distance <= 26.0_f64.powi(2))
        .min_by(|a, b| a.1.total_cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
    {
        return if index == 0 {
            ArcEnd::Start
        } else {
            ArcEnd::End
        };
    }

    let mut best: Option<(f64, f64, f64)> = None;
    let mut consider = |[a, b]: [[f64; 3]; 2], [u, v]: [f64; 2]| {
        let (Some(a_screen), Some(b_screen)) =
            (camera.world_to_screen(a), camera.world_to_screen(b))
        else {
            return;
        };
        let along = segment_fraction(pointer, a_screen, b_screen);
        let closest = std::array::from_fn(|i| a_screen[i] + along * (b_screen[i] - a_screen[i]));
        let distance = distance_squared(pointer, closest);
        let depth = (hit[2] - (a[2] + along * (b[2] - a[2]))).abs();
        if best.is_none_or(|(d, z, _)| {
            distance.sqrt() + 1.0 < d.sqrt() || (distance.sqrt() <= d.sqrt() + 1.0 && depth < z)
        }) {
            best = Some((distance, depth, u + along * (v - u)));
        }
    };

    if spec.timing == spec.end_timing {
        consider([start, end], [0.0, 1.0]);
    } else {
        // Sample only portions inside the rendered depth range. Split at Timing changes
        // so a stopped or reversing scroll span is considered independently.
        let duration = (i128::from(spec.end_timing.0) - i128::from(spec.timing.0)) as f64;
        scroll.for_each_segment(visible_start, spec.end_timing, |from, to| {
            let z = -scroll.distance(now, from);
            let travel = -scroll.distance(from, to);
            let visible = if travel == 0.0 {
                if z.abs() > 100.0 {
                    return;
                }
                [0.0, 1.0]
            } else {
                let a = (-100.0 - z) / travel;
                let b = (100.0 - z) / travel;
                let range = [a.min(b).max(0.0), a.max(b).min(1.0)];
                if range[0] > range[1] {
                    return;
                }
                range
            };
            let first = (i128::from(from.0) - i128::from(spec.timing.0)) as f64 / duration;
            let span = (i128::from(to.0) - i128::from(from.0)) as f64 / duration;
            let sample = |fraction| {
                let u = first + span * fraction;
                (
                    point(spec.coordinates_at(u as f32), z + travel * fraction),
                    u,
                )
            };
            let [entry, exit] = visible;
            let mut previous = sample(entry);
            // Timing boundaries may split an easing interval. Keep the actual
            // table knots inside the visible part rather than shifting the grid.
            let knots = spec
                .plugin_samples()
                .map(|s| s.segments())
                .filter(|_| span > 0.);
            let steps = knots.unwrap_or(32);
            for i in 1..=steps {
                let position = if knots.is_some() {
                    if i == steps {
                        exit
                    } else {
                        let f = (i as f64 / steps as f64 - first) / span;
                        if f <= entry || f >= exit {
                            continue;
                        }
                        f
                    }
                } else {
                    entry + (exit - entry) * i as f64 / steps as f64
                };
                let next = sample(position);
                consider([previous.0, next.0], [previous.1, next.1]);
                previous = next;
            }
        });
    }
    let fraction = best.map_or_else(|| segment_fraction(hit, start, end), |(_, _, u)| u);
    if fraction < 0.5 {
        ArcEnd::Start
    } else {
        ArcEnd::End
    }
}

fn distance_squared<const N: usize>(a: [f64; N], b: [f64; N]) -> f64 {
    (0..N).map(|i| (a[i] - b[i]).powi(2)).sum()
}

fn segment_fraction<const N: usize>(point: [f64; N], a: [f64; N], b: [f64; N]) -> f64 {
    let length = distance_squared(a, b);
    if length <= f64::EPSILON {
        return 1.0;
    }
    let projection: f64 = (0..N).map(|i| (point[i] - a[i]) * (b[i] - a[i])).sum();
    (projection / length).clamp(0.0, 1.0)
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
