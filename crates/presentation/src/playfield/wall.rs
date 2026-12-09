use super::{
    GuideAxis, TrackStyle, Vertex,
    arcs::world,
    camera::Ray,
    mesh::{Material, strip},
};

pub(super) const X_GRID: [f32; 9] = [-0.5, -0.25, 0.0, 0.25, 0.5, 0.75, 1.0, 1.25, 1.5];
pub(super) const Y_GRID: [f32; 7] = [0.0, 0.2, 0.4, 0.6, 0.8, 1.0, 0.5];
const BOUNDARY_CORNERS: [[f32; 2]; 4] = [[-0.5, 0.0], [0.0, 1.0], [1.0, 1.0], [1.5, 0.0]];
const BOUNDARY_COLOR: [f32; 4] = [0.95, 0.76, 0.38, 0.72];
const BOUNDARY_FILL: [f32; 4] = [0.95, 0.78, 0.42, 0.045];
const BOUNDARY_HALF_PIXELS: f32 = 1.45;
const CROSSHAIR_HALF_PIXELS: f32 = 1.05;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WallHit {
    pub position: [f32; 3],
    pub coordinates: [f32; 2],
}

pub(super) struct Wall<'a> {
    pub depth: f32,
    pub track: TrackStyle,
    pub grid: bool,
    pub positions: [&'a [f32]; 2],
}

impl Wall<'_> {
    pub fn hit(&self, ray: Ray) -> Option<WallHit> {
        if ray.direction[2] >= -1e-10 {
            return None;
        }
        let distance = (f64::from(self.depth) - ray.origin[2]) / ray.direction[2];
        if !(0.0..=120.0).contains(&distance) {
            return None;
        }
        let x = (ray.origin[0] + distance * ray.direction[0]) as f32;
        let y = (ray.origin[1] + distance * ray.direction[1]) as f32;
        if !(-self.track.edge()..=self.track.edge()).contains(&x)
            || !(0.0..=self.height()).contains(&y)
        {
            return None;
        }
        let mut coordinates = [(x + 4.25) / 8.5, (y - 1.0) / 4.5];
        if self.grid {
            coordinates = [
                snap(coordinates[0], self.positions[0]),
                snap(coordinates[1], self.positions[1]),
            ];
        }
        Some(WallHit {
            position: world(coordinates, self.depth),
            coordinates,
        })
    }

    pub fn draw(&self, vertices: &mut Vec<Vertex>, cursor: Option<WallHit>) {
        let z = self.depth;
        let edge = self.track.edge();
        let height = self.height();
        Material::solid([0.06, 0.09, 0.14, 0.22]).wall(vertices, [-edge, edge], [0.0, height], z);
        if self.grid {
            Material::solid(BOUNDARY_FILL).quad(
                vertices,
                BOUNDARY_CORNERS.map(|point| world(point, z + 0.004)),
            );
            for &x in self.positions[0] {
                let (color, minimum) = grid_style(matches!(x, 0.0 | 0.5 | 1.0));
                let [x, _, _] = world([x, 0.0], z);
                if x.abs() <= edge {
                    Material::solid(color).wall_guide(
                        vertices,
                        strip(x, 0.024),
                        [0.0, height],
                        z + 0.007,
                        GuideAxis::WallLane,
                        minimum,
                    );
                }
            }
            for &y in self.positions[1] {
                let (color, minimum) = grid_style(matches!(y, 0.0 | 1.0));
                let [_, y, _] = world([0.0, y], z);
                if y <= height {
                    Material::solid(color).wall_guide(
                        vertices,
                        [-edge, edge],
                        strip(y, 0.024),
                        z + 0.007,
                        GuideAxis::WallBeat,
                        minimum,
                    );
                }
            }
            let [bottom_left, top_left, top_right, bottom_right] =
                BOUNDARY_CORNERS.map(|point| world(point, z + 0.010));
            let border = Material::solid(BOUNDARY_COLOR);
            for [left, right] in [[bottom_left, bottom_right], [top_left, top_right]] {
                border.wall_guide(
                    vertices,
                    [left[0], right[0]],
                    strip(left[1], 0.04),
                    left[2],
                    GuideAxis::WallBeat,
                    BOUNDARY_HALF_PIXELS,
                );
            }
            for (points, axis) in [
                ([bottom_left, top_left], GuideAxis::WallBoundaryLeft),
                ([bottom_right, top_right], GuideAxis::WallBoundaryRight),
            ] {
                border.slanted_wall_guide(vertices, points, axis, BOUNDARY_HALF_PIXELS);
            }
        }
        if let Some(hit) = cursor {
            let [x, y, _] = hit.position;
            let material = Material::solid([0.90, 0.97, 1.0, 0.90]);
            material.wall_guide(
                vertices,
                [-edge, edge],
                strip(y, 0.021),
                z + 0.014,
                GuideAxis::WallBeat,
                CROSSHAIR_HALF_PIXELS,
            );
            material.wall_guide(
                vertices,
                strip(x, 0.023),
                [0.0, height],
                z + 0.014,
                GuideAxis::WallLane,
                CROSSHAIR_HALF_PIXELS,
            );
        }
    }

    fn height(&self) -> f32 {
        5.5 + self.track.camera_widen * 2.745
    }
}

fn grid_style(major: bool) -> ([f32; 4], f32) {
    if major {
        ([0.88, 0.93, 0.99, 0.46], 1.25)
    } else {
        ([0.76, 0.83, 0.92, 0.28], 1.05)
    }
}

pub fn parse_grid(input: &str) -> Option<Vec<f32>> {
    let mut positions = Vec::new();
    let parse = |value: &str| {
        value
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|value| value.is_finite())
    };
    for item in input
        .split(';')
        .map(str::trim)
        .filter(|item| !item.is_empty())
    {
        if let Some((start, rest)) = item.split_once('>') {
            let (end, step) = rest.split_once('/')?;
            let (start, end, step) = (parse(start)?, parse(end)?, parse(step)?);
            if start > end || step <= 0. {
                return None;
            }
            let count = (((end - start) / step) + 1e-5).floor() as usize;
            if count >= 512 || positions.len() + count >= 512 {
                return None;
            }
            positions.extend((0..=count).map(|index| start + index as f32 * step));
        } else {
            if positions.len() >= 512 {
                return None;
            }
            positions.push(parse(item)?);
        }
    }
    Some(positions)
}

fn snap(value: f32, positions: &[f32]) -> f32 {
    positions
        .iter()
        .copied()
        .min_by(|a, b| (a - value).abs().total_cmp(&(b - value).abs()))
        .filter(|candidate| (candidate - value).abs() < 0.3)
        .unwrap_or(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_wall_draws_the_play_area_at_its_current_depth() {
        let wall = Wall {
            depth: -15.0,
            track: TrackStyle::default(),
            grid: true,
            positions: [&[], &[]],
        };
        let mut vertices = Vec::new();
        wall.draw(&mut vertices, None);
        let z = wall.depth + 0.004;
        let corners = [
            [-8.5, 1.0, z],
            [-4.25, 5.5, z],
            [4.25, 5.5, z],
            [8.5, 1.0, z],
        ];
        let fill = &vertices[6..12];
        assert_eq!([0, 1, 2, 5].map(|i| fill[i].position), corners);
        assert!(fill.iter().all(|vertex| vertex.color == BOUNDARY_FILL));
        let edges = &vertices[12..];
        assert_eq!(edges.len(), 24);
        assert!(edges.iter().all(|vertex| {
            vertex.color == BOUNDARY_COLOR
                && vertex.position[2] == wall.depth + 0.010
                && vertex.guide.minimum == BOUNDARY_HALF_PIXELS
        }));
    }
}
