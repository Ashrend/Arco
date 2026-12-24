use crate::Event;

/// Stable identity within a chart. The displayed number follows the group's current position.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TimingGroupId(pub(crate) usize);

impl TimingGroupId {
    pub const fn raw(self) -> usize {
        self.0
    }

    pub const fn from_raw(raw: usize) -> Self {
        Self(raw)
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TimingGroupAttributes {
    text: String,
    no_input: bool,
    fading_holds: bool,
    trace_col: bool,
    angle_x: i32,
    angle_y: i32,
}

#[cfg(feature = "serde")]
impl serde::Serialize for TimingGroupAttributes {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.text)
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for TimingGroupAttributes {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Ok(Self::from_text(text))
    }
}

impl TimingGroupAttributes {
    pub fn from_text(text: impl Into<String>) -> Self {
        let mut attributes = Self {
            text: text.into(),
            ..Self::default()
        };
        for part in attributes.text.split('_') {
            match part {
                "noinput" => attributes.no_input = true,
                "fadingholds" => attributes.fading_holds = true,
                _ => {
                    if let Some(rgb) = part.strip_prefix("tracecol") {
                        // The official flag selects the gold trace texture regardless of RGB.
                        attributes.trace_col |=
                            rgb.len() == 6 && rgb.bytes().all(|byte| byte.is_ascii_hexdigit());
                    } else if let Some(angle) = angle(part, "anglex") {
                        attributes.angle_x = angle;
                    } else if let Some(angle) = angle(part, "angley") {
                        attributes.angle_y = angle;
                    }
                }
            }
        }
        attributes
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn no_input(&self) -> bool {
        self.no_input
    }

    pub fn fading_holds(&self) -> bool {
        self.fading_holds
    }

    pub fn trace_col(&self) -> bool {
        self.trace_col
    }

    pub fn angle_x(&self) -> i32 {
        self.angle_x
    }

    pub fn angle_y(&self) -> i32 {
        self.angle_y
    }
}

fn angle(part: &str, axis: &str) -> Option<i32> {
    let digits = part.strip_prefix(axis)?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    // An overflowing directive resets the previous value in Arcade-Plus.
    Some(digits.parse().unwrap_or_default())
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TimingGroup {
    pub id: TimingGroupId,
    pub attributes: TimingGroupAttributes,
    pub(crate) events: Vec<Event>,
}

impl TimingGroup {
    pub fn events(&self) -> &[Event] {
        &self.events
    }
}
