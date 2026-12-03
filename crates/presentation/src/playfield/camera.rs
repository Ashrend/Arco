const NEAR: f64 = 0.01;
const FAR: f64 = 10_000.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    origin: [u32; 2],
    size: [u32; 2],
    backdrop_size: Option<[u32; 2]>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum CameraMode {
    #[default]
    Gameplay,
    Overhead,
    Side,
}

impl CameraMode {
    pub fn next(self) -> Self {
        match self {
            Self::Gameplay => Self::Overhead,
            Self::Overhead => Self::Side,
            Self::Side => Self::Gameplay,
        }
    }
}

impl Viewport {
    /// Physical window pixels, measured right and down from the top left.
    pub fn new(origin: [u32; 2], size: [u32; 2]) -> Option<Self> {
        (size[0] > 0 && size[1] > 0).then_some(Self {
            origin,
            size,
            backdrop_size: None,
        })
    }

    pub(crate) fn with_window_backdrop(mut self, size: [u32; 2]) -> Self {
        self.backdrop_size = Some(size);
        self
    }

    /// Drawing area of the skin background in physical pixels.
    pub fn backdrop(self) -> Self {
        match self.backdrop_size {
            Some(size) => Self {
                origin: [0, 0],
                size,
                backdrop_size: None,
            },
            None => self,
        }
    }

    pub fn origin(self) -> [u32; 2] {
        self.origin
    }

    pub fn size(self) -> [u32; 2] {
        self.size
    }

    pub(super) fn aspect(self) -> f32 {
        self.size[0] as f32 / self.size[1] as f32
    }

    pub(super) fn is_wide(self) -> bool {
        self.aspect() - 16.0 / 9.0 > -1.0 / 9.0
    }

    fn normalized_point(self, point: [f64; 2]) -> Option<[f64; 2]> {
        let x = (point[0] - f64::from(self.origin[0])) / f64::from(self.size[0]);
        let y = (point[1] - f64::from(self.origin[1])) / f64::from(self.size[1]);
        ((0.0..1.0).contains(&x) && (0.0..1.0).contains(&y))
            .then_some([2.0 * x - 1.0, 1.0 - 2.0 * y])
    }
}

pub(super) struct Camera {
    viewport: Viewport,
    eye: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
    forward: [f64; 3],
    half_width: f64,
    half_height: f64,
    orthographic: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Ray {
    pub origin: [f64; 3],
    pub direction: [f64; 3],
}

#[derive(Default)]
pub(super) struct CameraTilt {
    pub amount: f64,
    last_frame: Option<Instant>,
}

impl CameraTilt {
    pub fn update(&mut self, now: Instant, mode: CameraMode, is_reset: bool, judgment_x: f32) {
        let elapsed = self.last_frame.replace(now).map_or(0.0, |previous| {
            now.saturating_duration_since(previous)
                .as_secs_f64()
                .min(0.1)
        });
        if mode != CameraMode::Gameplay {
            return;
        }
        if !is_reset {
            self.amount = 0.0;
            return;
        }
        let target = f64::from((judgment_x / 4.25).clamp(-1.0, 1.0)) * 0.05;
        let delta = target - self.amount;
        if delta.abs() < 0.001 {
            self.amount = target;
        } else {
            let speed = if target.abs() <= 0.001 { 2.4 } else { 4.8 };
            self.amount += speed * delta * elapsed;
        }
    }
}

impl Camera {
    pub fn transparent_distance(&self, center: [f32; 3]) -> f64 {
        let offset = std::array::from_fn(|axis| f64::from(center[axis]) - self.eye[axis]);
        if self.orthographic {
            dot(offset, self.forward)
        } else {
            dot(offset, offset)
        }
    }

    pub fn new(
        viewport: Viewport,
        mode: CameraMode,
        pose: CameraFrame,
        widen: f32,
        tilt: f64,
    ) -> Self {
        // Arcade-Plus v0.6.11 ArcCameraManager.ResetCamera and UpdateCameraTilt.
        let (eye_z, field_of_view): (f64, f64) = if viewport.is_wide() {
            (9.0, 50.0)
        } else {
            (8.0, 65.0)
        };
        let [x, y, z] = pose.translation;
        let widen = f64::from(widen);
        let z_widen = if viewport.is_wide() { 4.5 } else { 4.0 } * widen;
        let [rx, ry, rz] = pose.rotation;
        let (eye, rotation, size) = match mode {
            CameraMode::Gameplay => (
                [-x, 9.0 + widen * 4.5 + y, eye_z + z_widen + z],
                [
                    if viewport.is_wide() { 26.565 } else { 27.378 } + rx,
                    180.0 + ry,
                    rz,
                ],
                None,
            ),
            CameraMode::Overhead => ([0.0, 9.0, -14.0], [90.0, 180.0, 0.0], Some(15.0)),
            CameraMode::Side => ([3.0, 9.0, -28.0], [90.0, 270.0, 0.0], Some(17.0)),
        };
        let [right, up, forward] = if mode == CameraMode::Gameplay && pose.is_reset {
            let forward = unit([
                -eye[0],
                -5.5 + widen * 4.5 - eye[1],
                -20.0 + z_widen - eye[2],
            ]);
            // Unity uses an up vector of [tilt, 1 - tilt, 0]. The editor reflects X.
            let right = unit(cross(forward, [-tilt, 1.0 - tilt, 0.0]));
            [right, cross(right, forward), forward]
        } else {
            basis(rotation)
        };
        let half_height = size.unwrap_or_else(|| (field_of_view.to_radians() * 0.5).tan());
        let half_width = half_height * f64::from(viewport.size[0]) / f64::from(viewport.size[1]);
        Self {
            viewport,
            eye,
            right,
            up,
            forward,
            half_width,
            half_height,
            orthographic: size.is_some(),
        }
    }

    pub fn view_projection(&self) -> [[f32; 4]; 4] {
        let depth_bias = -dot(self.forward, self.eye);
        let depth_scale = if self.orthographic { 1.0 } else { FAR } / (FAR - NEAR);
        let rows = [
            row(
                self.right,
                -dot(self.right, self.eye),
                self.half_width.recip(),
            ),
            row(self.up, -dot(self.up, self.eye), self.half_height.recip()),
            row(self.forward, depth_bias - NEAR, depth_scale),
            if self.orthographic {
                [0.0, 0.0, 0.0, 1.0]
            } else {
                row(self.forward, depth_bias, 1.0)
            },
        ];
        std::array::from_fn(|column| std::array::from_fn(|row| rows[row][column] as f32))
    }

    pub fn ray_at(&self, point: [f64; 2]) -> Option<Ray> {
        let [x, y] = self.viewport.normalized_point(point)?;
        let offset: [f64; 3] = std::array::from_fn(|axis| {
            self.right[axis] * x * self.half_width + self.up[axis] * y * self.half_height
        });
        if self.orthographic {
            Some(Ray {
                origin: std::array::from_fn(|axis| {
                    self.eye[axis] + NEAR * self.forward[axis] + offset[axis]
                }),
                direction: self.forward,
            })
        } else {
            let direction = std::array::from_fn(|axis| self.forward[axis] + offset[axis]);
            Some(Ray {
                origin: std::array::from_fn(|axis| self.eye[axis] + NEAR * direction[axis]),
                direction: unit(direction),
            })
        }
    }

    pub fn billboard(&self, center: [f32; 3], half_size: f32) -> [[f32; 3]; 4] {
        [[-1.0, -1.0], [-1.0, 1.0], [1.0, 1.0], [1.0, -1.0]]
            .map(|[x, y]| self.plane_offset(center, [x * half_size, y * half_size]))
    }

    pub fn plane_offset(&self, center: [f32; 3], [x, y]: [f32; 2]) -> [f32; 3] {
        std::array::from_fn(|axis| {
            center[axis] + self.right[axis] as f32 * x + self.up[axis] as f32 * y
        })
    }

    pub fn effect_position(&self, anchor: [f32; 3]) -> [f32; 3] {
        // ArcEffectPlane is 12.07477 world units along GameplayCamera's forward axis.
        // Intersect the camera-to-note ray with it to keep the screen anchor unchanged.
        let direction = std::array::from_fn(|axis| f64::from(anchor[axis]) - self.eye[axis]);
        let depth = dot(self.forward, direction);
        if depth <= 0.0 {
            return anchor;
        }
        std::array::from_fn(|axis| (self.eye[axis] + direction[axis] * (12.07477 / depth)) as f32)
    }

    /// Unity's view-aligned LineRenderer extrudes across the view at the line's center.
    pub fn line_ribbon(&self, from: [f32; 3], to: [f32; 3], half_width: f32) -> [[f32; 3]; 4] {
        let along = std::array::from_fn(|axis| f64::from(to[axis] - from[axis]));
        let view = if self.orthographic {
            self.forward
        } else {
            std::array::from_fn(|axis| {
                (f64::from(from[axis]) + f64::from(to[axis])) * 0.5 - self.eye[axis]
            })
        };
        let side = cross(along, view);
        let offset = if dot(side, side) > 1.0e-16 {
            unit(side)
        } else {
            self.right
        };
        [(from, -1.0), (to, -1.0), (to, 1.0), (from, 1.0)].map(|(point, sign)| {
            std::array::from_fn(|axis| point[axis] + offset[axis] as f32 * half_width * sign)
        })
    }
}

fn basis(rotation: [f64; 3]) -> [[f64; 3]; 3] {
    let [pitch, yaw, roll] = rotation.map(f64::to_radians);
    let (sin_pitch, cos_pitch) = pitch.sin_cos();
    let (sin_yaw, cos_yaw) = yaw.sin_cos();
    let (sin_roll, cos_roll) = roll.sin_cos();
    [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|[x, y, z]| {
        let [x, y, z] = [
            x,
            y * cos_pitch - z * sin_pitch,
            y * sin_pitch + z * cos_pitch,
        ];
        let [x, y, z] = [x * cos_yaw + z * sin_yaw, y, -x * sin_yaw + z * cos_yaw];
        [
            -(x * cos_roll - y * sin_roll),
            x * sin_roll + y * cos_roll,
            z,
        ]
    })
}

fn row([x, y, z]: [f64; 3], offset: f64, scale: f64) -> [f64; 4] {
    [x * scale, y * scale, z * scale, offset * scale]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(vector: [f64; 3]) -> [f64; 3] {
    let length = dot(vector, vector).sqrt();
    if length == 0.0 {
        return [1.0, 0.0, 0.0];
    }
    vector.map(|component| component / length)
}

fn dot(left: [f64; 3], right: [f64; 3]) -> f64 {
    left[0] * right[0] + left[1] * right[1] + left[2] * right[2]
}
use arcade_playback::CameraFrame;
use std::time::Instant;
