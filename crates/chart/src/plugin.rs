/// Qualified, portable type identifier. Its spelling survives missing plugins.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Ord, PartialOrd)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "String", into = "String"))]
pub struct PluginKey {
    bytes: [u8; 64],
    len: u8,
}

impl PluginKey {
    pub fn parse(name: &str) -> Option<Self> {
        if name.len() > 64
            || !name.contains('.')
            || !name.split('.').all(|part| {
                part.starts_with(|ch: char| ch.is_ascii_alphabetic())
                    && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            })
        {
            return None;
        }
        let mut bytes = [0; 64];
        bytes[..name.len()].copy_from_slice(name.as_bytes());
        Some(Self {
            bytes,
            len: name.len() as u8,
        })
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len as usize]).expect("validated ASCII")
    }
}

impl std::fmt::Debug for PluginKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl TryFrom<String> for PluginKey {
    type Error = &'static str;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value).ok_or("invalid plugin identifier")
    }
}

impl From<PluginKey> for String {
    fn from(value: PluginKey) -> Self {
        value.as_str().to_owned()
    }
}

use crate::{Chart, EventKind};
use std::{collections::HashMap, sync::Arc};

/// Equally spaced XY ratios. Plugins are never called during playback.
#[derive(Clone, Debug, PartialEq)]
pub struct CurveSamples(Arc<[[f32; 2]]>);

impl CurveSamples {
    pub fn new(points: Vec<[f32; 2]>) -> Option<Self> {
        if !(2..=257).contains(&points.len())
            || points.first() != Some(&[0., 0.])
            || points.last() != Some(&[1., 1.])
            || points
                .iter()
                .flatten()
                .any(|v| !v.is_finite() || v.abs() > 8.)
        {
            return None;
        }
        Some(Self(points.into()))
    }
    pub fn segments(&self) -> usize {
        self.0.len() - 1
    }
    pub fn sample(&self, t: f32) -> [f32; 2] {
        let index = t.clamp(0., 1.) * self.segments() as f32;
        let i = (index as usize).min(self.segments() - 1);
        let f = index - i as f32;
        std::array::from_fn(|j| self.0[i][j] * (1. - f) + self.0[i + 1][j] * f)
    }
}

/// The reference is chart data. Resolved samples are local to the editor session.
#[derive(Clone, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PluginCurve {
    pub key: PluginKey,
    #[cfg_attr(feature = "serde", serde(skip))]
    samples: Option<CurveSamples>,
}

impl PartialEq for PluginCurve {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

impl PluginCurve {
    pub fn new(key: PluginKey) -> Self {
        Self { key, samples: None }
    }
    pub fn samples(&self) -> Option<&CurveSamples> {
        self.samples.as_ref()
    }
}

#[derive(Clone, Debug, Default)]
pub struct CurveLibrary(Arc<HashMap<PluginKey, CurveSamples>>);

impl FromIterator<(PluginKey, CurveSamples)> for CurveLibrary {
    fn from_iter<T: IntoIterator<Item = (PluginKey, CurveSamples)>>(iter: T) -> Self {
        Self(Arc::new(iter.into_iter().collect()))
    }
}

impl CurveLibrary {
    pub fn contains(&self, key: &PluginKey) -> bool {
        self.0.contains_key(key)
    }
    pub(crate) fn bind(&self, kind: &mut EventKind) {
        if let EventKind::Arc(arc) = kind
            && let Some(curve) = &mut arc.spec.plugin_curve
        {
            curve.samples = self.0.get(&curve.key).cloned();
        }
    }
}

// Local resources must not affect chart equality, IDs or edit history.
#[derive(Clone, Debug, Default)]
pub(crate) struct Bindings(pub CurveLibrary, pub crate::StageLibrary);
impl PartialEq for Bindings {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Chart {
    pub fn curve_library(&self) -> &CurveLibrary {
        &self.bindings.0
    }
    pub fn bind_curves(&mut self, library: CurveLibrary) -> bool {
        let prev = &self.bindings.0.0;
        if Arc::ptr_eq(prev, &library.0) || (prev.is_empty() && library.0.is_empty()) {
            return false;
        }
        let mut changed = false;
        for event in self.events.iter_mut().chain(
            self.timing_groups
                .iter_mut()
                .flat_map(|g| g.events.iter_mut()),
        ) {
            if let EventKind::Arc(arc) = &event.kind
                && arc.spec.plugin_curve.is_some()
            {
                library.bind(&mut event.kind);
                changed = true;
            }
        }
        self.bindings.0 = library;
        changed
    }
}
