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
            for i in 1..=32 {
                let next = sample(entry + (exit - entry) * f64::from(i) / 32.0);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playfield::{CameraMode, Viewport};
    use arco_chart::{ArcCurve, ArcLineType, Chart, EventKind, Timing};
    use arco_playback::{CameraFrame, Timeline};

    fn timeline(points: &[(i64, f32)]) -> Timeline {
        let mut chart = Chart::default();
        for &(time, bpm) in points {
            chart.push_event(EventKind::Timing(Timing {
                timing: ChartTimeMs(time),
                bpm,
                beats_per_line: 4.0,
            }));
        }
        Timeline::for_aff(&chart)
    }

    fn spec(curve: ArcCurve, line_type: ArcLineType) -> ArcSpec {
        ArcSpec {
            timing: ChartTimeMs(200),
            end_timing: ChartTimeMs(2200),
            start_position: [-0.5, 0.1],
            end_position: [1.5, 1.0],
            curve,
            color: 0,
            effect: String::new(),
            line_type,
            smoothness: None,
        }
    }

    #[test]
    fn ray_picking_returns_the_exact_point_on_the_closest_triangle() {
        let near = NoteHit {
            id: arco_chart::EventId::from_raw(1),
            parent_arc: None,
        };
        let far = NoteHit {
            id: arco_chart::EventId::from_raw(2),
            parent_arc: None,
        };
        let mut vertices = Vec::new();
        for (z, note) in [(-9.0, far), (-3.0, near)] {
            for position in [[0.0, 0.0, z], [1.0, 0.0, z], [0.0, 1.0, z]] {
                vertices.push(Vertex {
                    position,
                    note: Some(note),
                    texture: super::super::Texture::Solid,
                    color: [1.0; 4],
                    uv: [0.0; 2],
                    guide: Default::default(),
                    screen_space: false,
                    selected: false,
                    quad_start: false,
                });
            }
        }
        let ray = Ray {
            origin: [0.25, 0.5, 0.0],
            direction: [0.0, 0.0, -1.0],
        };
        let hit = nearest(ray, &vertices).unwrap();
        assert_eq!(hit.note, near);
        assert_eq!(hit.point, [0.25, 0.5, -3.0]);
    }

    #[test]
    fn perspective_arc_endpoints_snap_before_curve_distance_for_every_line_type() {
        let timeline = timeline(&[(0, 100.0)]);
        let scroll = timeline.scroll(None);
        let now = ChartTimeMs(0);
        let camera = Camera::editor(
            Viewport::new([20, 30], [1280, 720]).unwrap(),
            CameraMode::Gameplay,
            0.0,
            CameraFrame::default(),
            0.0,
            0.0,
        );
        for line in [
            ArcLineType::Normal,
            ArcLineType::Void,
            ArcLineType::Designant,
        ] {
            let spec = spec(ArcCurve::SiSo, line);
            let point = |u: f32| {
                arc_world(
                    spec.coordinates_at(u),
                    -scroll.distance(now, ChartTimeMs(200 + (u * 2000.0).round() as i64)) as f32,
                )
                .map(f64::from)
            };
            for (u, expected) in [(0.32, ArcEnd::Start), (0.68, ArcEnd::End)] {
                let world = point(u);
                let pixel = camera.world_to_screen(world).unwrap();
                for endpoint in [point(0.0), point(1.0)] {
                    assert!(
                        distance_squared(pixel, camera.world_to_screen(endpoint).unwrap())
                            > 26.0_f64.powi(2)
                    );
                }
                assert_eq!(
                    arc_end(&camera, pixel, world, &spec, scroll, now, spec.timing),
                    expected
                );
            }
            for (u, expected) in [(0.0, ArcEnd::Start), (1.0, ArcEnd::End)] {
                let [x, y] = camera.world_to_screen(point(u)).unwrap();
                assert_eq!(
                    arc_end(
                        &camera,
                        [x + 12.0, y - 3.0],
                        point(1.0 - u),
                        &spec,
                        scroll,
                        now,
                        spec.timing
                    ),
                    expected
                );
            }
        }
    }

    #[test]
    fn reversing_scroll_and_sine_curve_keep_the_correct_arc_half() {
        let timeline = timeline(&[(0, 100.0), (1200, -100.0)]);
        let scroll = timeline.scroll(None);
        let mut spec = spec(ArcCurve::SoSi, ArcLineType::Void);
        spec.start_position = [0.1, 0.3];
        spec.end_position = [0.7, 0.3];
        let now = ChartTimeMs(0);
        let camera = Camera::editor(
            Viewport::new([0, 0], [1600, 900]).unwrap(),
            CameraMode::Overhead,
            0.0,
            CameraFrame::default(),
            0.0,
            0.0,
        );
        let world_at = |u: f32, time| {
            arc_world(
                spec.coordinates_at(u),
                -scroll.distance(now, ChartTimeMs(time)) as f32,
            )
            .map(f64::from)
        };
        let [a, b] = [world_at(0.4, 1000), world_at(0.6, 1400)];
        assert!((a[2] - b[2]).abs() < 1e-5);
        for (world, expected) in [(a, ArcEnd::Start), (b, ArcEnd::End)] {
            let pixel = camera.world_to_screen(world).unwrap();
            assert_eq!(
                arc_end(&camera, pixel, world, &spec, scroll, now, spec.timing),
                expected
            );
        }
    }

    #[test]
    fn zero_duration_slam_uses_the_segment_and_coincident_points_choose_end() {
        let timeline = timeline(&[(0, 100.0)]);
        let scroll = timeline.scroll(None);
        let now = ChartTimeMs(0);
        let camera = Camera::editor(
            Viewport::new([0, 0], [1280, 720]).unwrap(),
            CameraMode::Gameplay,
            0.0,
            CameraFrame::default(),
            0.0,
            0.0,
        );
        let mut spec = spec(ArcCurve::So, ArcLineType::Designant);
        spec.end_timing = spec.timing;
        let z = -scroll.distance(now, spec.timing) as f32;
        for (u, expected) in [(0.3, ArcEnd::Start), (0.75, ArcEnd::End)] {
            let pos = std::array::from_fn(|axis| {
                spec.start_position[axis] * (1.0 - u) + spec.end_position[axis] * u
            });
            let world = arc_world(pos, z).map(f64::from);
            assert_eq!(
                arc_end(
                    &camera,
                    camera.world_to_screen(world).unwrap(),
                    world,
                    &spec,
                    scroll,
                    now,
                    spec.timing
                ),
                expected
            );
        }
        spec.end_position = spec.start_position;
        let world = arc_world(spec.start_position, z).map(f64::from);
        assert_eq!(
            arc_end(
                &camera,
                camera.world_to_screen(world).unwrap(),
                world,
                &spec,
                scroll,
                now,
                spec.timing
            ),
            ArcEnd::End
        );
    }
}
