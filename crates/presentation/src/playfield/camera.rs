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

/// Which rig reproduces the track angle in `CameraMode::Gameplay`.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum CameraRig {
    /// Upstream Arcade-Plus v0.6.11 `ArcCameraManager`. Used by the editor viewport so
    /// the track keeps the angle the editor's own tools were tuned against.
    #[default]
    ArcadePlus,
    /// Camera rig for fullscreen playback.
    Native,
}

impl CameraRig {
    pub fn next(self) -> Self {
        match self {
            Self::ArcadePlus => Self::Native,
            Self::Native => Self::ArcadePlus,
        }
    }

    /// Discrete track and note style at a given blend.
    pub fn of_mix(mix: f32) -> Self {
        if mix >= 0.5 {
            Self::Native
        } else {
            Self::ArcadePlus
        }
    }
}

/// Fit the viewport to a 1280×720 design box so 16:9 screens keep `design_height = 720`
/// (`aspect_blend = 0`) while 4:3 screens blend smoothly to `960` (`1.0`).
fn design_resolution_for(size: [u32; 2]) -> [f64; 2] {
    let width = f64::from(size[0]).max(1.0);
    let height = f64::from(size[1]).max(1.0);
    let scale = (width / 1280.0).min(height / 720.0);
    [width / scale, height / scale]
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

    pub(super) fn design_resolution(self) -> [f64; 2] {
        design_resolution_for(self.size)
    }

    pub(super) fn aspect_blend(self) -> f64 {
        ((self.design_resolution()[1] - 720.0) / 240.0).clamp(0.0, 1.0)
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
    projection_offset: f64,
    perspective: f64,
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
    pub fn update(
        &mut self,
        now: Instant,
        mode: CameraMode,
        rig_mix: f64,
        is_reset: bool,
        widen: f32,
        [left_extent, right_extent]: [f32; 2],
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
            return;
        }
        // Bank target and response:
        // Tracks left/right arc extents independently and scales by `1 + 0.5 * enwiden`.
        let enwiden_scale = 1.0 + f64::from(widen) * 0.5;
        let extent_delta = f64::from(right_extent - left_extent);
        let target = (extent_delta / enwiden_scale / 4.25).clamp(-1.0, 1.0) * 0.05;
        let delta = target - self.amount;
        // Blend the response on one tilt state so reversing the camera transition
        // keeps the current bank. Use the signed target for the response.
        let upstream_speed = if target.abs() <= 0.001 { 2.4 } else { 4.8 };
        let upstream_step = if delta.abs() < 0.001 {
            1.0
        } else {
            upstream_speed * elapsed
        };
        let native_factor = if target > 0.0001 { 0.04 } else { 0.02 };
        let native_step = if delta.abs() <= 0.0001 {
            1.0
        } else {
            native_factor * (elapsed / 0.004_166_667)
        };
        self.amount += delta * (upstream_step + (native_step - upstream_step) * rig_mix);
    }
}

impl Camera {
    pub fn transparent_distance(&self, center: [f32; 3]) -> f64 {
        let offset = std::array::from_fn(|axis| f64::from(center[axis]) - self.eye[axis]);
        if self.perspective == 0.0 {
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
        if mode != CameraMode::Gameplay {
            return Self::orthographic(viewport, mode, pose);
        }
        Self::perspective(viewport, rig_mix, pose, widen, tilt, false)
    }

    pub fn editor(
        viewport: Viewport,
        mode: CameraMode,
        rig_mix: f64,
        pose: CameraFrame,
        widen: f32,
        tilt: f64,
    ) -> Self {
        if mode == CameraMode::Gameplay || rig_mix >= 1.0 {
            return Self::perspective(viewport, rig_mix, pose, widen, tilt, true);
        }
        let mut camera = Self::orthographic(viewport, mode, pose);
        if rig_mix <= 0.0 {
            return camera;
        }
        let native = Self::assemble(
            viewport,
            Self::gameplay_params(
                viewport,
                pose,
                f64::from(widen),
                tilt,
                viewport.aspect_blend(),
            ),
        );
        // Normalize the perspective lens at track depth before blending it with the flat view.
        const TRACK_DEPTH: f64 = 25.0;
        let blend = |a: f64, b: f64| a + (b - a) * rig_mix;
        let blend_vector =
            |a: [f64; 3], b: [f64; 3]| std::array::from_fn(|axis| blend(a[axis], b[axis]));
        camera.eye = blend_vector(camera.eye, native.eye);
        camera.forward = unit(blend_vector(camera.forward, native.forward));
        camera.right = unit(cross(camera.forward, blend_vector(camera.up, native.up)));
        camera.up = cross(camera.right, camera.forward);
        camera.half_height = blend(camera.half_height, native.half_height * TRACK_DEPTH);
        camera.half_width = blend(camera.half_width, native.half_width * TRACK_DEPTH);
        camera.projection_offset = 1.0 - rig_mix;
        camera.perspective = rig_mix / TRACK_DEPTH;
        camera
    }

    fn perspective(
        viewport: Viewport,
        rig_mix: f64,
        pose: CameraFrame,
        widen: f32,
        tilt: f64,
        editor_view: bool,
    ) -> Self {
        let widen = f64::from(widen);
        let native = || Self::gameplay_params(viewport, pose, widen, tilt, viewport.aspect_blend());
        if rig_mix >= 1.0 {
            return Self::assemble(viewport, native());
        }
        // Subtle editor-mode offset from 16:9 gameplay (54.5° FOV / eye_z = 8.70) so
        // editing gains extra margin and slightly steeper track readability without fisheye.
        const EDITOR_ASPECT_BLEND: f64 = 0.30;
        let upstream = if editor_view {
            Self::gameplay_params(
                viewport,
                pose,
                widen,
                tilt,
                viewport.aspect_blend().max(EDITOR_ASPECT_BLEND),
            )
        } else {
            Self::upstream_params(viewport, pose, widen, tilt)
        };
        if rig_mix <= 0.0 {
            return Self::assemble(viewport, upstream);
        }
        let native = native();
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
    fn upstream_params(viewport: Viewport, pose: CameraFrame, widen: f64, tilt: f64) -> RigParams {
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
                target: [0.0, -5.5 + widen * 4.5, -20.0 + z_widen],
                // Reflect the X component of the up vector `[tilt, 1 - tilt, 0]`.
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

    /// Smooth aspect-blended gameplay rig.
    ///
    /// Blends FOV (50°..65°), camera Z (9..8) and `enwidencamera` Z offset (4.5..4.0) from
    /// the design-space height (`720..960`), keeping 16:9 displays at 50° / Z=9 regardless of
    /// physical pixel resolution and preserving scripted AFF `camera()` poses.
    fn gameplay_params(
        viewport: Viewport,
        pose: CameraFrame,
        widen: f64,
        sway: f64,
        blend: f64,
    ) -> RigParams {
        let field_of_view = 50.0 + (65.0 - 50.0) * blend;
        let eye_z = 9.0 + (8.0 - 9.0) * blend;
        let z_widen = (4.5 + (4.0 - 4.5) * blend) * widen;
        let [x, y, z] = pose.translation;
        let [rx, ry, rz] = pose.rotation;
        let eye = [-x, 9.0 + widen * 4.5 + y, eye_z + z_widen + z];
        let half_height = (field_of_view.to_radians() * 0.5).tan();
        let half_width = half_height * f64::from(viewport.size[0]) / f64::from(viewport.size[1]);
        if pose.is_reset {
            RigParams {
                eye,
                target: [0.0, -5.5 + widen * 4.5, -20.0 + z_widen],
                up: [-sway, 1.0 - sway, 0.0],
                half_height,
                half_width,
                near: NEAR,
                far: FAR,
            }
        } else {
            // AFF rotations are offsets from ResetRotation, which faces down
            // the track. A zero scripted rotation must preserve that direction.
            let pitch = (14.5 / (20.0 + eye_z)).atan().to_degrees();
            let [_right, up, forward] = basis([pitch + rx, 180.0 + ry, rz]);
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

    fn assemble(viewport: Viewport, params: RigParams) -> Self {
        let forward = unit(std::array::from_fn(|axis| {
            params.target[axis] - params.eye[axis]
        }));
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
            projection_offset: 0.0,
            perspective: 1.0,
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
            projection_offset: 1.0,
            perspective: 0.0,
        }
    }

    fn clip_w(&self, depth: f64) -> f64 {
        self.projection_offset + self.perspective * depth
    }

    pub fn view_projection(&self) -> [[f32; 4]; 4] {
        let depth_bias = -dot(self.forward, self.eye);
        let depth_scale = self.clip_w(self.far) / (self.far - self.near);
        let rows = [
            row(
                self.right,
                -dot(self.right, self.eye),
                self.half_width.recip(),
            ),
            row(self.up, -dot(self.up, self.eye), self.half_height.recip()),
            row(self.forward, depth_bias - self.near, depth_scale),
            [
                self.forward[0] * self.perspective,
                self.forward[1] * self.perspective,
                self.forward[2] * self.perspective,
                self.clip_w(depth_bias),
            ],
        ];
        std::array::from_fn(|column| std::array::from_fn(|row| rows[row][column] as f32))
    }

    /// Projects a point in front of the near plane to physical window pixels.
    pub fn world_to_screen(&self, position: [f64; 3]) -> Option<[f64; 2]> {
        let offset = std::array::from_fn(|axis| position[axis] - self.eye[axis]);
        let depth = dot(offset, self.forward);
        let w = self.clip_w(depth);
        if !(self.near..=self.far).contains(&depth) || w <= 0.0 {
            return None;
        }
        let x = dot(offset, self.right) / (w * self.half_width);
        let y = dot(offset, self.up) / (w * self.half_height);
        Some([
            f64::from(self.viewport.origin[0]) + (1.0 + x) * f64::from(self.viewport.size[0]) * 0.5,
            f64::from(self.viewport.origin[1]) + (1.0 - y) * f64::from(self.viewport.size[1]) * 0.5,
        ])
    }

    pub fn ray_at(&self, point: [f64; 2]) -> Option<Ray> {
        let [x, y] = self.viewport.normalized_point(point)?;
        let offset: [f64; 3] = std::array::from_fn(|axis| {
            self.right[axis] * x * self.half_width + self.up[axis] * y * self.half_height
        });
        let direction =
            std::array::from_fn(|axis| self.forward[axis] + self.perspective * offset[axis]);
        Some(Ray {
            origin: std::array::from_fn(|axis| {
                self.eye[axis]
                    + self.near * self.forward[axis]
                    + self.clip_w(self.near) * offset[axis]
            }),
            direction: unit(direction),
        })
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
        let w = self.clip_w(depth);
        if w <= 0.0 {
            return anchor;
        }
        let scale = self.clip_w(12.07477) / w;
        std::array::from_fn(|axis| {
            let lateral = direction[axis] - depth * self.forward[axis];
            (self.eye[axis] + 12.07477 * self.forward[axis] + lateral * scale) as f32
        })
    }

    pub fn viewport(&self) -> Viewport {
        self.viewport
    }

    /// Frustum scale for ArcTap and long-note effects:
    /// `(frustum_height / 40) * min(aspect / (16/9), 1)`.
    pub fn effect_scale(&self) -> f32 {
        let frustum_height = 2.0 * self.clip_w(12.07477) * self.half_height;
        let aspect_scale = (self.viewport.aspect() / (16.0 / 9.0)).min(1.0);
        (frustum_height as f32 / 40.0) * aspect_scale
    }

    /// Projects a world-space point into normalized device coordinates `[-1, 1]²`.
    pub fn world_to_ndc(&self, position: [f32; 3]) -> Option<[f32; 2]> {
        let offset = std::array::from_fn(|axis| f64::from(position[axis]) - self.eye[axis]);
        let x = dot(offset, self.right);
        let y = dot(offset, self.up);
        let w = self.clip_w(dot(offset, self.forward));
        (w > 1.0e-4).then(|| {
            [
                (x / (w * self.half_width)) as f32,
                (y / (w * self.half_height)) as f32,
            ]
        })
    }

    /// A view-aligned line extrudes across the view at the line's center.
    pub fn line_ribbon(&self, from: [f32; 3], to: [f32; 3], half_width: f32) -> [[f32; 3]; 4] {
        let along = std::array::from_fn(|axis| f64::from(to[axis] - from[axis]));
        let view = std::array::from_fn(|axis| {
            let center = (f64::from(from[axis]) + f64::from(to[axis])) * 0.5;
            self.perspective * (center - self.eye[axis])
                + self.projection_offset * self.forward[axis]
        });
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
use arco_playback::CameraFrame;
use std::time::Instant;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projects_physical_pixels_with_viewport_offset_and_rejects_points_behind_the_camera() {
        let viewport = Viewport::new([37, 83], [960, 540]).unwrap();
        for (mode, mix) in [
            (CameraMode::Gameplay, 0.0),
            (CameraMode::Gameplay, 1.0),
            (CameraMode::Overhead, 0.0),
            (CameraMode::Side, 0.0),
            (CameraMode::Side, 0.5),
        ] {
            let camera = Camera::editor(viewport, mode, mix, CameraFrame::default(), 0.0, 0.0);
            let center = std::array::from_fn(|axis| camera.eye[axis] + 20.0 * camera.forward[axis]);
            let screen = camera.world_to_screen(center).unwrap();
            assert!((screen[0] - 517.0).abs() < 1e-10);
            assert!((screen[1] - 353.0).abs() < 1e-10);
            let off_center =
                std::array::from_fn(|axis| center[axis] + camera.up[axis] + camera.right[axis]);
            let screen = camera.world_to_screen(off_center).unwrap();
            assert!(screen[0] > 517.0 && screen[1] < 353.0);
            let ray = camera.ray_at(screen).unwrap();
            let offset = std::array::from_fn(|axis| off_center[axis] - ray.origin[axis]);
            assert!(
                cross(ray.direction, offset)
                    .iter()
                    .all(|value| value.abs() < 1e-9)
            );
            let behind = std::array::from_fn(|axis| camera.eye[axis] - camera.forward[axis]);
            assert_eq!(camera.world_to_screen(behind), None);
        }
    }

    #[test]
    fn orthographic_editor_views_blend_to_native_and_keep_projection_aligned_with_rays() {
        let size = [1280, 720];
        let viewport = Viewport::new([0, 0], size).unwrap();
        let pose = CameraFrame::default();
        let native = Camera::new(viewport, CameraMode::Gameplay, 1.0, pose, 0.0, 0.0);
        let point = [0.0, 0.0, -15.0];
        for mode in [CameraMode::Overhead, CameraMode::Side] {
            let editor = Camera::new(viewport, mode, 0.0, pose, 0.0, 0.0);
            let from = Camera::editor(viewport, mode, 0.0, pose, 0.0, 0.0);
            let to = Camera::editor(viewport, mode, 1.0, pose, 0.0, 0.0);
            assert_eq!(from.view_projection(), editor.view_projection());
            assert_eq!(to.view_projection(), native.view_projection());

            let mut previous = from.world_to_ndc(point).unwrap();
            for step in 1..=100 {
                let camera =
                    Camera::editor(viewport, mode, f64::from(step) / 100.0, pose, 0.0, 0.0);
                let ndc = camera.world_to_ndc(point).unwrap();
                assert!(
                    ndc.into_iter()
                        .zip(previous)
                        .all(|(a, b)| (a - b).abs() < 0.06)
                );
                previous = ndc;
                let screen = [
                    f64::from(1.0 + ndc[0]) * f64::from(size[0]) * 0.5,
                    f64::from(1.0 - ndc[1]) * f64::from(size[1]) * 0.5,
                ];
                let ray = camera.ray_at(screen).unwrap();
                let offset = std::array::from_fn(|axis| f64::from(point[axis]) - ray.origin[axis]);
                assert!(
                    cross(ray.direction, offset)
                        .iter()
                        .all(|value| value.abs() < 1e-5)
                );
            }
        }
    }

    #[test]
    fn native_zero_scripted_rotation_preserves_reset_projection() {
        for size in [[1280, 720], [1024, 768], [1600, 900]] {
            let viewport = Viewport::new([0, 0], size).unwrap();
            let reset = Camera::new(
                viewport,
                CameraMode::Gameplay,
                1.0,
                CameraFrame::default(),
                0.0,
                0.0,
            );
            let scripted = Camera::new(
                viewport,
                CameraMode::Gameplay,
                1.0,
                CameraFrame {
                    is_reset: false,
                    ..CameraFrame::default()
                },
                0.0,
                0.0,
            );
            for point in [[0.0, 0.0, 0.0], [-4.25, 5.5, -30.0]] {
                let expected = reset.world_to_ndc(point).unwrap();
                let actual = scripted.world_to_ndc(point).unwrap();
                assert!((expected[0] - actual[0]).abs() < 1e-6);
                assert!((expected[1] - actual[1]).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn native_tilt_uses_signed_response_rate() {
        let now = Instant::now();
        for (extent, expected) in [([0.0, 4.25], 0.008), ([4.25, 0.0], -0.004)] {
            let mut tilt = CameraTilt {
                last_frame: Some(now),
                ..Default::default()
            };
            tilt.update(
                now + std::time::Duration::from_secs_f64(1.0 / 60.0),
                CameraMode::Gameplay,
                1.0,
                true,
                0.0,
                extent,
            );
            assert!((tilt.amount - expected).abs() < 1e-8);
        }
    }
}
