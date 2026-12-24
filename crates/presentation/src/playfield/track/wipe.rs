//! Subdivide only the lane surface and divider quads at the moving fade edges.
//! Keep the original UVs, guide widths, note hit targets and judgment line.
use super::{TRACK_END, TrackStyle, Vertex};
use arco_chart::TrackDirection as Direction;

const SOFT: f32 = 0.045;

// Perspective-compensated distance from the judgment line to the horizon.
fn depth(t: f32) -> f32 {
    const EYE: f32 = 11.;
    -EYE * t / (1. + EYE / (-TRACK_END) - t)
}

pub(super) fn apply(vertices: &mut Vec<Vertex>, first: usize, style: TrackStyle) {
    let Some(w) = style.wipe else {
        return;
    };
    let edge = style.edge() + 0.642857;
    let mid = w.progress * (1. + 2. * SOFT) - SOFT;
    let a = (mid - SOFT).clamp(0., 1.);
    let b = (mid + SOFT).clamp(0., 1.);
    let axis = if matches!(w.direction, Direction::Up | Direction::Down) {
        2
    } else {
        0
    };
    let mut cuts = [0.; 4];
    let n = match w.direction {
        Direction::Up => {
            cuts[0] = depth(b);
            cuts[1] = depth(a);
            2
        }
        Direction::Down => {
            cuts[0] = depth(1. - a);
            cuts[1] = depth(1. - b);
            2
        }
        Direction::Right => {
            cuts[0] = (2. * a - 1.) * edge;
            cuts[1] = (2. * b - 1.) * edge;
            2
        }
        Direction::Left => {
            cuts[0] = (1. - 2. * b) * edge;
            cuts[1] = (1. - 2. * a) * edge;
            2
        }
        Direction::Out => {
            cuts = [-b * edge, -a * edge, a * edge, b * edge];
            4
        }
        Direction::In => {
            cuts = [
                (a - 1.) * edge,
                (b - 1.) * edge,
                (1. - b) * edge,
                (1. - a) * edge,
            ];
            4
        }
        Direction::Fade => return,
    };
    let alpha = |pos: f32| {
        let x = (pos / edge).clamp(-1., 1.);
        let z = (-pos).clamp(0., -TRACK_END);
        let q = z * (1. + 11. / (-TRACK_END)) / (11. + z);
        let progress = match w.direction {
            Direction::Up => q,
            Direction::Down => 1. - q,
            Direction::Left => (1. - x) * 0.5,
            Direction::Right => (x + 1.) * 0.5,
            Direction::In => 1. - x.abs(),
            Direction::Out => x.abs(),
            Direction::Fade => 0.,
        };
        let t = ((mid - progress + SOFT) / (2. * SOFT)).clamp(0., 1.);
        (w.from + (w.to - w.from) * t).clamp(0., 1.)
    };
    let original = vertices.split_off(first);
    for quad in original.chunks_exact(6) {
        let [a, b, c, d] = [quad[0], quad[1], quad[2], quad[5]];
        let (lo, hi, uv) = if axis == 0 {
            (a, c.position[0], 0)
        } else {
            (b, a.position[2], 1)
        };
        let start = lo.position[axis];
        if hi <= start || (axis == 0 && matches!(a.texture, super::Texture::Divider)) {
            let opacity = alpha((start + hi) * 0.5);
            vertices.extend(quad.iter().copied().map(|mut v| {
                v.color[3] *= opacity;
                v
            }));
            continue;
        }
        let end_uv = if axis == 0 { c.uv[uv] } else { a.uv[uv] };
        let mut left = start;
        for right in cuts[..n].iter().copied().chain([hi]) {
            if right <= left || right > hi {
                continue;
            }
            let mut piece = [a, b, c, a, c, d];
            for v in &mut piece {
                let x = if v.position[axis] == start {
                    left
                } else {
                    right
                };
                v.position[axis] = x;
                v.uv[uv] = lo.uv[uv] + (end_uv - lo.uv[uv]) * ((x - start) / (hi - start));
                v.color[3] *= alpha(x);
            }
            vertices.extend(piece);
            left = right;
        }
    }
}
