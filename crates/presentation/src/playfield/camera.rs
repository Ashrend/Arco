const NEAR: f64 = 0.01;
const FAR: f64 = 10_000.0;

/// Arcaea 7.0.260c native rig uses near 1 / far 10000 in its own world units, which are
/// 100x the editor's. The secondary camera stops at 9000, but it only draws the
/// background and effects, so one rig-wide far plane is enough here.
const NATIVE_NEAR: f64 = 0.01;
const NATIVE_FAR: f64 = 100.0;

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

/// Which rig reproduces the track angle in `CameraMode::Gameplay`.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum CameraRig {
    /// Upstream Arcade-Plus v0.6.11 `ArcCameraManager`. Used by the editor viewport so
    /// the track keeps the angle the editor's own tools were tuned against.
    #[default]
    ArcadePlus,
    /// Arcaea 7.0.260c `CameraController`. Used by fullscreen playback.
    Native,
}

impl CameraRig {
    pub fn next(self) -> Self {
        match self {
            Self::ArcadePlus => Self::Native,
            Self::Native => Self::ArcadePlus,
        }
    }

    /// The rig whose sway model applies at a given blend, split at the midpoint so the
    /// easing never runs both models at once.
    pub fn of_mix(mix: f32) -> Self {
        if mix >= 0.5 { Self::Native } else { Self::ArcadePlus }
    }
}

/// `FUN_015c1378(a, b)`: `k = clamp(H - 720, 0, 240) / 240`, result `a + (b - a) * k`.
///
/// Arcaea adapts the rig to tall screens by widening the field of view and pulling the
/// camera in, which keeps the design aspect of 1487x720 framed horizontally.
fn screen_blend(height: f64, low: f64, high: f64) -> f64 {
    let t = if height > 720.0 {
        (height - 720.0).min(240.0)
    } else {
        0.0
    };
    (high - low) * (t / 240.0) + low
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

/// The pose and projection of one perspective rig, in a form that can be blended.
struct RigParams {
    eye: [f64; 3],
    target: [f64; 3],
    /// Raw up hint; `assemble` re-orthonormalizes it against the view axis.
    up: [f64; 3],
    half_height: f64,
    half_width: f64,
    near: f64,
    far: f64,
}

pub(super) struct Camera {
    viewport: Viewport,
    eye: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
    forward: [f64; 3],
    half_width: f64,
    half_height: f64,
    near: f64,
    far: f64,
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
    native_steps: f64,
}

impl CameraTilt {
    pub fn update(
        &mut self,
        now: Instant,
        mode: CameraMode,
        rig: CameraRig,
        is_reset: bool,
        judgment_x: f32,
    ) {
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
            self.native_steps = 0.0;
            return;
        }
        match rig {
            CameraRig::ArcadePlus => {
                let target = f64::from((judgment_x / 4.25).clamp(-1.0, 1.0)) * 0.05;
                let delta = target - self.amount;
                if delta.abs() < 0.001 {
                    self.amount = target;
                } else {
                    let speed = if target.abs() <= 0.001 { 2.4 } else { 4.8 };
                    self.amount += speed * delta * elapsed;
                }
            }
            CameraRig::Native => {
                // FUN_00a12fc8: `sway += factor * (range * 0.05 - sway)`, one step per
                // rendered frame. `DAT_00697870` is 0.04 while the arcs move and 0.02
                // while they rest. Sub-step at 60 Hz so the editor reproduces the
                // same curve at any refresh rate.
                let range = f64::from((judgment_x / 4.25).clamp(-1.0, 1.0));
                let target = range * 0.05;
                let factor = if range == 0.0 { 0.02 } else { 0.04 };
                self.native_steps = (self.native_steps + elapsed * 60.0).min(8.0);
                while self.native_steps >= 1.0 {
                    self.native_steps -= 1.0;
                    self.amount += factor * (target - self.amount);
                }
                if (target - self.amount).abs() < 1.0e-4 {
                    self.amount = target;
                }
            }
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
        rig_mix: f64,
        pose: CameraFrame,
        widen: f32,
        tilt: f64,
    ) -> Self {
        let widen = f64::from(widen);
        if mode != CameraMode::Gameplay {
            return Self::orthographic(viewport, mode, pose);
        }
        let upstream = Self::upstream_params(viewport, pose, widen, tilt);
        if rig_mix <= 0.0 {
            return Self::assemble(viewport, upstream);
        }
        let native = Self::native_params(viewport, widen, tilt);
        if rig_mix >= 1.0 {
            return Self::assemble(viewport, native);
        }
        // Blend the two rigs across the editor/fullscreen transition. Interpolating the
        // pose and the projection separately keeps both endpoints exact and keeps every
        // intermediate frame a valid perspective rig.
        let mix = rig_mix;
        let blend = |a: f64, b: f64| a + (b - a) * mix;
        let params = RigParams {
            eye: std::array::from_fn(|axis| blend(upstream.eye[axis], native.eye[axis])),
            target: std::array::from_fn(|axis| blend(upstream.target[axis], native.target[axis])),
            up: std::array::from_fn(|axis| blend(upstream.up[axis], native.up[axis])),
            half_height: blend(upstream.half_height, native.half_height),
            half_width: blend(upstream.half_width, native.half_width),
            near: blend(upstream.near, native.near),
            far: blend(upstream.far, native.far),
        };
        Self::assemble(viewport, params)
    }

    /// Arcade-Plus v0.6.11 `ArcCameraManager.ResetCamera` and `UpdateCameraTilt`.
    fn upstream_params(
        viewport: Viewport,
        pose: CameraFrame,
        widen: f64,
        tilt: f64,
    ) -> RigParams {
        let (eye_z, field_of_view): (f64, f64) = if viewport.is_wide() {
            (9.0, 50.0)
        } else {
            (8.0, 65.0)
        };
        let [x, y, z] = pose.translation;
        let z_widen = if viewport.is_wide() { 4.5 } else { 4.0 } * widen;
        let [rx, ry, rz] = pose.rotation;
        let eye = [-x, 9.0 + widen * 4.5 + y, eye_z + z_widen + z];
        let half_height = (field_of_view.to_radians() * 0.5).tan();
        let half_width = half_height * f64::from(viewport.size[0]) / f64::from(viewport.size[1]);
        if pose.is_reset {
            RigParams {
                eye,
                target: [
                    0.0,
                    -5.5 + widen * 4.5,
                    -20.0 + z_widen,
                ],
                // Unity uses an up vector of [tilt, 1 - tilt, 0]. The editor reflects X.
                up: [-tilt, 1.0 - tilt, 0.0],
                half_height,
                half_width,
                near: NEAR,
                far: FAR,
            }
        } else {
            // A scripted camera pose replaces the look-at rig with a fixed Euler basis.
            let [_right, up, forward] = basis([rx, ry, rz]);
            RigParams {
                eye,
                target: std::array::from_fn(|axis| eye[axis] + forward[axis]),
                up,
                half_height,
                half_width,
                near: NEAR,
                far: FAR,
            }
        }
    }

    /// Arcaea 7.0.260c `CameraController::init` (`FUN_00a70f60`) plus the per-frame
    /// updates `FUN_00a12fc8` (sway) and `FUN_00dcc188` (zoom).
    ///
    /// The native world unit is 100x the editor's, so every literal below is the
    /// verified native constant divided by 100.
    fn native_params(viewport: Viewport, widen: f64, sway: f64) -> RigParams {
        let height = f64::from(viewport.size[1]);
        let field_of_view = screen_blend(height, 50.0, 65.0);
        let aspect_base = screen_blend(height, 720.0, 960.0);
        let cam_z = screen_blend(height, 900.0, 800.0);
        // `aspect = W / aspectBase`, not `W / H`. On a 16:9 screen this holds the
        // design aspect of 1487x720 (2.0653) near 2.0 instead of collapsing to 1.778.
        let aspect = f64::from(viewport.size[0]) / aspect_base;

        let base_pos = [0.0, 9.0, cam_z / 100.0];
        let base_target = [0.0, -5.5, -20.0];
        // FUN_00dcc188: `pos = basePos * factor`, `target = basePos * (factor - 1) +
        // baseTarget`. Both sides move together, so the view axis is preserved and the
        // rig dollies instead of translating. `zoom > 1.0` is what enables the arc
        // tracking compensation, so `enwidencamera` maps onto a zoom above 1.
        let factor = 1.0 + 0.5 * widen;
        let half_height = (field_of_view.to_radians() * 0.5).tan();
        RigParams {
            eye: base_pos.map(|component| component * factor),
            target: std::array::from_fn(|axis| {
                base_pos[axis] * (factor - 1.0) + base_target[axis]
            }),
            // FUN_00a12fc8: `up = (-sway, 1 - sway, 0)`.
            up: [-sway, 1.0 - sway, 0.0],
            half_height,
            half_width: half_height * aspect,
            near: NATIVE_NEAR,
            far: NATIVE_FAR,
        }
    }

    fn assemble(viewport: Viewport, params: RigParams) -> Self {
        let forward = unit(std::array::from_fn(|axis| params.target[axis] - params.eye[axis]));
        let right = unit(cross(forward, params.up));
        let up = cross(right, forward);
        Self {
            viewport,
            eye: params.eye,
            right,
            up,
            forward,
            half_width: params.half_width,
            half_height: params.half_height,
            near: params.near,
            far: params.far,
            orthographic: false,
        }
    }

    fn orthographic(viewport: Viewport, mode: CameraMode, pose: CameraFrame) -> Self {
        let (eye, rotation, size) = match mode {
            CameraMode::Overhead => ([0.0, 9.0, -14.0], [90.0, 180.0, 0.0], 15.0),
            CameraMode::Side => ([3.0, 9.0, -28.0], [90.0, 270.0, 0.0], 17.0),
            CameraMode::Gameplay => unreachable!("handled by the perspective rigs"),
        };
        let _ = pose;
        let [right, up, forward] = basis(rotation);
        Self {
            viewport,
            eye,
            right,
            up,
            forward,
            half_width: size * f64::from(viewport.size[0]) / f64::from(viewport.size[1]),
            half_height: size,
            near: NEAR,
            far: FAR,
            orthographic: true,
        }
    }

    pub fn view_projection(&self) -> [[f32; 4]; 4] {
        let depth_bias = -dot(self.forward, self.eye);
        let depth_scale = if self.orthographic { 1.0 } else { self.far } / (self.far - self.near);
        let rows = [
            row(
                self.right,
                -dot(self.right, self.eye),
                self.half_width.recip(),
            ),
            row(self.up, -dot(self.up, self.eye), self.half_height.recip()),
            row(self.forward, depth_bias - self.near, depth_scale),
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
                    self.eye[axis] + self.near * self.forward[axis] + offset[axis]
                }),
                direction: self.forward,
            })
        } else {
            let direction = std::array::from_fn(|axis| self.forward[axis] + offset[axis]);
            Some(Ray {
                origin: std::array::from_fn(|axis| {
                    self.eye[axis] + self.near * direction[axis]
                }),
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
