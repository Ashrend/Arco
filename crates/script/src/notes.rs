use arcade_aff::SortMode;
use arcade_chart::{
    ArcCurve, ArcLineType, Chart, ChartTimeMs, EventId, EventKind, GroundLane,
    TimingGroupAttributes, TimingGroupId,
};
use arcade_editor::{ChartOp, EventPatch, parse_curve};
use mlua::{
    IntoLua, Lua, MetaMethod, Result as LuaResult, UserData, UserDataFields, UserDataMethods, Value,
};

use crate::math::{LuaVec2, LuaVec3, extract_vec2};
use crate::session::{ScriptSession, SharedSession};

pub fn with_session<T>(
    lua: &Lua,
    f: impl FnOnce(&mut ScriptSession) -> LuaResult<T>,
) -> LuaResult<T> {
    let shared = lua
        .app_data_ref::<SharedSession>()
        .ok_or_else(|| mlua::Error::RuntimeError("只能在运行脚本工具期间访问谱面".into()))?
        .clone();
    let mut session = shared.borrow_mut();
    f(&mut session)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NoteTag {
    Tap,
    Hold,
    Arc,
    ArcTap,
    Flick,
    Timing,
    Camera,
    SceneControl,
}

impl NoteTag {
    pub fn from_event(kind: &EventKind, is_child: bool) -> Self {
        if is_child {
            return Self::ArcTap;
        }
        match kind {
            EventKind::Tap(_) => Self::Tap,
            EventKind::Hold(_) => Self::Hold,
            EventKind::Arc(_) => Self::Arc,
            EventKind::Flick(_) => Self::Flick,
            EventKind::Timing(_) => Self::Timing,
            EventKind::Camera(_) => Self::Camera,
            EventKind::SceneControl(_) => Self::SceneControl,
        }
    }

    pub fn type_id(self) -> i32 {
        match self {
            Self::Tap => 1,
            Self::Hold => 2,
            Self::Arc => 3,
            Self::Flick => 4,
            Self::Timing => 5,
            Self::ArcTap => 6,
            Self::Camera | Self::SceneControl => 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LuaEventRef {
    pub id: EventId,
    pub tag: NoteTag,
}

impl mlua::FromLua for LuaEventRef {
    fn from_lua(value: Value, _lua: &Lua) -> LuaResult<Self> {
        match value {
            Value::UserData(ud) => Ok(*ud.borrow::<Self>()?),
            other => Err(mlua::Error::FromLuaConversionError {
                from: other.type_name(),
                to: "LuaEventRef".into(),
                message: None,
            }),
        }
    }
}

impl LuaEventRef {
    pub fn from_id(session: &ScriptSession, id: EventId) -> Option<Self> {
        let located = session.engine.chart().locate_note(id)?;
        let tag = NoteTag::from_event(&located.event.kind, located.child.is_some());
        Some(Self { id, tag })
    }
}

pub fn curve_to_int(curve: ArcCurve) -> i32 {
    match curve {
        ArcCurve::S => 0,
        ArcCurve::B => 1,
        ArcCurve::Si => 2,
        ArcCurve::So => 3,
        ArcCurve::SiSi => 4,
        ArcCurve::SiSo => 5,
        ArcCurve::SoSi => 6,
        ArcCurve::SoSo => 7,
    }
}

pub fn curve_to_str(curve: ArcCurve) -> &'static str {
    match curve {
        ArcCurve::S => "s",
        ArcCurve::B => "b",
        ArcCurve::Si => "si",
        ArcCurve::So => "so",
        ArcCurve::SiSi => "sisi",
        ArcCurve::SiSo => "siso",
        ArcCurve::SoSi => "sosi",
        ArcCurve::SoSo => "soso",
    }
}

pub fn parse_curve_value(value: &Value) -> LuaResult<ArcCurve> {
    match value {
        Value::Integer(n) => match n {
            0 => Ok(ArcCurve::S),
            1 => Ok(ArcCurve::B),
            2 => Ok(ArcCurve::Si),
            3 => Ok(ArcCurve::So),
            4 => Ok(ArcCurve::SiSi),
            5 => Ok(ArcCurve::SiSo),
            6 => Ok(ArcCurve::SoSi),
            7 => Ok(ArcCurve::SoSo),
            _ => Err(mlua::Error::RuntimeError(format!(
                "无效的 Arc 曲线编号: {n}"
            ))),
        },
        Value::String(s) => {
            let text = s.to_str()?;
            parse_curve(&text)
                .ok_or_else(|| mlua::Error::RuntimeError(format!("无效的 Arc 曲线名称: {text}")))
        }
        _ => Err(mlua::Error::RuntimeError("无效的 Arc 曲线参数".into())),
    }
}

pub fn arc_type_to_int(line_type: ArcLineType) -> i32 {
    match line_type {
        ArcLineType::Normal => 0,
        ArcLineType::Void => 1,
        ArcLineType::Designant => 2,
    }
}

pub fn int_to_arc_type(value: i32) -> LuaResult<ArcLineType> {
    match value {
        0 => Ok(ArcLineType::Normal),
        1 => Ok(ArcLineType::Void),
        2 => Ok(ArcLineType::Designant),
        _ => Err(mlua::Error::RuntimeError(format!(
            "无效的 ArcType: {value}"
        ))),
    }
}

#[derive(Clone, Debug)]
pub enum LuaListItem {
    Event(LuaEventRef),
    Int(i64),
    Vec2(LuaVec2),
    List(LuaList),
}

impl IntoLua for LuaListItem {
    fn into_lua(self, lua: &Lua) -> LuaResult<Value> {
        match self {
            Self::Event(e) => e.into_lua(lua),
            Self::Int(n) => n.into_lua(lua),
            Self::Vec2(v) => v.into_lua(lua),
            Self::List(l) => l.into_lua(lua),
        }
    }
}

/// 0-based `List<T>` compatible wrapper matching Arcade-Alpha `DEFINE.lua` conventions
/// (`list.Count`, `list[0]..list[Count-1]`) plus `#list` and `list:ToTable()`.
#[derive(Clone, Debug, Default)]
pub struct LuaList {
    pub items: Vec<LuaListItem>,
}

impl LuaList {
    pub fn from_events(events: Vec<LuaEventRef>) -> Self {
        Self {
            items: events.into_iter().map(LuaListItem::Event).collect(),
        }
    }
}

impl UserData for LuaList {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("Count", |_, this| Ok(this.items.len()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("ToTable", |lua, this, ()| {
            let tbl = lua.create_table()?;
            for (idx, item) in this.items.iter().cloned().enumerate() {
                tbl.set(idx + 1, item)?;
            }
            Ok(tbl)
        });
        methods.add_meta_method(MetaMethod::Len, |_, this, ()| Ok(this.items.len()));
        methods.add_meta_method(MetaMethod::Index, |lua, this, key: Value| match key {
            Value::Integer(i) if i >= 0 => {
                if let Some(item) = this.items.get(i as usize).cloned() {
                    item.into_lua(lua)
                } else {
                    Ok(Value::Nil)
                }
            }
            Value::String(s) if s.to_str()? == "Count" => this.items.len().into_lua(lua),
            _ => Ok(Value::Nil),
        });
    }
}

impl UserData for LuaEventRef {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("ID", |_, this| Ok(this.id.raw()));
        fields.add_field_method_get("Timing", |lua, this| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                Ok(located
                    .child
                    .map_or_else(|| located.event.kind.timing().0, |tap| tap.timing.0))
            })
        });
        fields.add_field_method_set("Timing", |lua, this, value: i64| {
            with_session(lua, |session| {
                let op = if this.tag == NoteTag::ArcTap {
                    ChartOp::RetimeArcTap {
                        id: this.id,
                        timing: ChartTimeMs(value),
                    }
                } else {
                    ChartOp::PatchEvent {
                        id: this.id,
                        patch: EventPatch {
                            timing: Some(ChartTimeMs(value)),
                            ..EventPatch::default()
                        },
                    }
                };
                session.apply_op(op)?;
                Ok(())
            })
        });

        fields.add_field_method_get("EndTiming", |lua, this| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                match &located.event.kind {
                    EventKind::Hold(h) => Ok(h.end_timing.0),
                    EventKind::Arc(a) => Ok(a.spec.end_timing.0),
                    other => Ok(other.timing().0),
                }
            })
        });
        fields.add_field_method_set("EndTiming", |lua, this, value: i64| {
            with_session(lua, |session| {
                session.apply_op(ChartOp::PatchEvent {
                    id: this.id,
                    patch: EventPatch {
                        end_timing: Some(ChartTimeMs(value)),
                        ..EventPatch::default()
                    },
                })?;
                Ok(())
            })
        });

        fields.add_field_method_get("GroupID", |lua, this| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                Ok(session.group_number(located.location.group))
            })
        });
        fields.add_field_method_set("GroupID", |lua, this, group_num: usize| {
            with_session(lua, |session| {
                let target_group = session.group_id_from_number(group_num)?;
                session.apply_op(ChartOp::MoveEventGroup {
                    id: this.id,
                    target_group,
                })?;
                Ok(())
            })
        });

        fields.add_field_method_get("IsFloatLane", |lua, this| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                Ok(matches!(
                    &located.event.kind,
                    EventKind::Tap(t) if matches!(t.lane, GroundLane::Position(_))
                ) || matches!(
                    &located.event.kind,
                    EventKind::Hold(h) if matches!(h.lane, GroundLane::Position(_))
                ))
            })
        });

        fields.add_field_method_get("Track", |lua, this| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                let lane = match &located.event.kind {
                    EventKind::Tap(t) => Some(t.lane),
                    EventKind::Hold(h) => Some(h.lane),
                    _ => None,
                };
                Ok(match lane {
                    Some(GroundLane::Number(n)) => i64::from(n),
                    _ => 0,
                })
            })
        });
        fields.add_field_method_set("Track", |lua, this, track: i64| {
            with_session(lua, |session| {
                let lane = u8::try_from(track)
                    .map(GroundLane::Number)
                    .map_err(|_| mlua::Error::RuntimeError("轨道索引超出范围".into()))?;
                session.apply_op(ChartOp::PatchEvent {
                    id: this.id,
                    patch: EventPatch {
                        lane: Some(lane),
                        ..EventPatch::default()
                    },
                })?;
                Ok(())
            })
        });

        fields.add_field_method_get("Lane", |lua, this| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                let lane = match &located.event.kind {
                    EventKind::Tap(t) => Some(t.lane),
                    EventKind::Hold(h) => Some(h.lane),
                    _ => None,
                };
                Ok(match lane {
                    Some(GroundLane::Position(x)) => x,
                    Some(GroundLane::Number(n)) => (f32::from(n) - 1.5) / 2.0,
                    None => 0.0,
                })
            })
        });
        fields.add_field_method_set("Lane", |lua, this, x: f32| {
            with_session(lua, |session| {
                session.apply_op(ChartOp::PatchEvent {
                    id: this.id,
                    patch: EventPatch {
                        lane: Some(GroundLane::Position(x)),
                        ..EventPatch::default()
                    },
                })?;
                Ok(())
            })
        });

        fields.add_field_method_get("StartPosition", |lua, this| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                match &located.event.kind {
                    EventKind::Arc(arc) => Ok(LuaVec2 {
                        x: arc.spec.start_position[0],
                        y: arc.spec.start_position[1],
                    }),
                    _ => Err(mlua::Error::RuntimeError("该事件不是 Arc".into())),
                }
            })
        });
        fields.add_field_method_set("StartPosition", |lua, this, val: Value| {
            let pos = extract_vec2(&val)?;
            with_session(lua, |session| {
                session.apply_op(ChartOp::PatchEvent {
                    id: this.id,
                    patch: EventPatch {
                        start_position: Some(pos),
                        ..EventPatch::default()
                    },
                })?;
                Ok(())
            })
        });

        fields.add_field_method_get("EndPosition", |lua, this| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                match &located.event.kind {
                    EventKind::Arc(arc) => Ok(LuaVec2 {
                        x: arc.spec.end_position[0],
                        y: arc.spec.end_position[1],
                    }),
                    _ => Err(mlua::Error::RuntimeError("该事件不是 Arc".into())),
                }
            })
        });
        fields.add_field_method_set("EndPosition", |lua, this, val: Value| {
            let pos = extract_vec2(&val)?;
            with_session(lua, |session| {
                session.apply_op(ChartOp::PatchEvent {
                    id: this.id,
                    patch: EventPatch {
                        end_position: Some(pos),
                        ..EventPatch::default()
                    },
                })?;
                Ok(())
            })
        });

        fields.add_field_method_get("LineType", |lua, this| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                match &located.event.kind {
                    EventKind::Arc(arc) => Ok(curve_to_int(arc.spec.curve)),
                    _ => Ok(0),
                }
            })
        });
        fields.add_field_method_set("LineType", |lua, this, val: Value| {
            let curve = parse_curve_value(&val)?;
            with_session(lua, |session| {
                session.apply_op(ChartOp::PatchEvent {
                    id: this.id,
                    patch: EventPatch {
                        curve: Some(curve),
                        ..EventPatch::default()
                    },
                })?;
                Ok(())
            })
        });

        fields.add_field_method_get("LineTypeString", |lua, this| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                match &located.event.kind {
                    EventKind::Arc(arc) => Ok(curve_to_str(arc.spec.curve).to_owned()),
                    _ => Ok(String::new()),
                }
            })
        });

        fields.add_field_method_get("Color", |lua, this| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                match &located.event.kind {
                    EventKind::Arc(arc) => Ok(arc.spec.color),
                    _ => Ok(0),
                }
            })
        });
        fields.add_field_method_set("Color", |lua, this, color: i32| {
            with_session(lua, |session| {
                session.apply_op(ChartOp::PatchEvent {
                    id: this.id,
                    patch: EventPatch {
                        color: Some(color),
                        ..EventPatch::default()
                    },
                })?;
                Ok(())
            })
        });

        fields.add_field_method_get("SfxFileName", |lua, this| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                match &located.event.kind {
                    EventKind::Arc(arc) => Ok(arc.spec.effect.clone()),
                    _ => Ok(String::new()),
                }
            })
        });
        fields.add_field_method_set("SfxFileName", |lua, this, effect: String| {
            with_session(lua, |session| {
                session.apply_op(ChartOp::PatchEvent {
                    id: this.id,
                    patch: EventPatch {
                        effect: Some(effect),
                        ..EventPatch::default()
                    },
                })?;
                Ok(())
            })
        });

        fields.add_field_method_get("IsTrace", |lua, this| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                match &located.event.kind {
                    EventKind::Arc(arc) => Ok(arc.spec.line_type != ArcLineType::Normal),
                    _ => Ok(false),
                }
            })
        });
        fields.add_field_method_set("IsTrace", |lua, this, is_trace: bool| {
            with_session(lua, |session| {
                session.apply_op(ChartOp::PatchEvent {
                    id: this.id,
                    patch: EventPatch {
                        line_type: Some(if is_trace {
                            ArcLineType::Void
                        } else {
                            ArcLineType::Normal
                        }),
                        ..EventPatch::default()
                    },
                })?;
                Ok(())
            })
        });

        fields.add_field_method_get("IsDesignant", |lua, this| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                match &located.event.kind {
                    EventKind::Arc(arc) => Ok(arc.spec.line_type == ArcLineType::Designant),
                    _ => Ok(false),
                }
            })
        });
        fields.add_field_method_set("IsDesignant", |lua, this, is_des: bool| {
            with_session(lua, |session| {
                session.apply_op(ChartOp::PatchEvent {
                    id: this.id,
                    patch: EventPatch {
                        line_type: Some(if is_des {
                            ArcLineType::Designant
                        } else {
                            ArcLineType::Void
                        }),
                        ..EventPatch::default()
                    },
                })?;
                Ok(())
            })
        });

        fields.add_field_method_get("ArcType", |lua, this| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                match &located.event.kind {
                    EventKind::Arc(arc) => Ok(arc_type_to_int(arc.spec.line_type)),
                    _ => Ok(0),
                }
            })
        });
        fields.add_field_method_set("ArcType", |lua, this, value: i32| {
            let line_type = int_to_arc_type(value)?;
            with_session(lua, |session| {
                session.apply_op(ChartOp::PatchEvent {
                    id: this.id,
                    patch: EventPatch {
                        line_type: Some(line_type),
                        ..EventPatch::default()
                    },
                })?;
                Ok(())
            })
        });

        fields.add_field_method_get("Smoothness", |lua, this| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                match &located.event.kind {
                    EventKind::Arc(arc) => Ok(arc.spec.smoothness.unwrap_or(1.0)),
                    _ => Ok(1.0),
                }
            })
        });
        fields.add_field_method_set("Smoothness", |lua, this, value: f32| {
            with_session(lua, |session| {
                session.apply_op(ChartOp::PatchEvent {
                    id: this.id,
                    patch: EventPatch {
                        smoothness: Some(Some(value)),
                        ..EventPatch::default()
                    },
                })?;
                Ok(())
            })
        });

        fields.add_field_method_get("ParentArc", |lua, this| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                if located.child.is_some() {
                    Ok(Some(LuaEventRef {
                        id: located.event.id,
                        tag: NoteTag::Arc,
                    }))
                } else {
                    Ok(None)
                }
            })
        });

        fields.add_field_method_get("Bpm", |lua, this| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                match &located.event.kind {
                    EventKind::Timing(t) => Ok(t.bpm),
                    _ => Ok(0.0),
                }
            })
        });
        fields.add_field_method_set("Bpm", |lua, this, bpm: f32| {
            with_session(lua, |session| {
                session.apply_op(ChartOp::PatchEvent {
                    id: this.id,
                    patch: EventPatch {
                        bpm: Some(bpm),
                        ..EventPatch::default()
                    },
                })?;
                Ok(())
            })
        });

        fields.add_field_method_get("BeatsPerLine", |lua, this| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                match &located.event.kind {
                    EventKind::Timing(t) => Ok(t.beats_per_line),
                    _ => Ok(4.0),
                }
            })
        });
        fields.add_field_method_set("BeatsPerLine", |lua, this, beats_per_line: f32| {
            with_session(lua, |session| {
                session.apply_op(ChartOp::PatchEvent {
                    id: this.id,
                    patch: EventPatch {
                        beats_per_line: Some(beats_per_line),
                        ..EventPatch::default()
                    },
                })?;
                Ok(())
            })
        });

        fields.add_field_method_get("Position", |lua, this| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                match &located.event.kind {
                    EventKind::Flick(f) => Ok(LuaVec2 {
                        x: f.position[0],
                        y: f.position[1],
                    }),
                    _ => Ok(LuaVec2::default()),
                }
            })
        });

        fields.add_field_method_get("Vector", |lua, this| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                match &located.event.kind {
                    EventKind::Flick(f) => Ok(LuaVec2 {
                        x: f.velocity[0],
                        y: f.velocity[1],
                    }),
                    _ => Ok(LuaVec2::default()),
                }
            })
        });

        fields.add_field_method_get("Move", |lua, this| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                match &located.event.kind {
                    EventKind::Camera(c) => Ok(LuaVec3 {
                        x: c.translation[0],
                        y: c.translation[1],
                        z: c.translation[2],
                    }),
                    _ => Ok(LuaVec3::default()),
                }
            })
        });

        fields.add_field_method_get("Rotate", |lua, this| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                match &located.event.kind {
                    EventKind::Camera(c) => Ok(LuaVec3 {
                        x: c.rotation[0],
                        y: c.rotation[1],
                        z: c.rotation[2],
                    }),
                    _ => Ok(LuaVec3::default()),
                }
            })
        });

        fields.add_field_method_get("Duration", |lua, this| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                match &located.event.kind {
                    EventKind::Camera(c) => Ok(c.duration),
                    _ => Ok(0.0),
                }
            })
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("GetXAtTiming", |lua, this, timing: i64| {
            with_session(lua, |session| {
                let pos = session
                    .engine
                    .query()
                    .arc_position_at(this.id, ChartTimeMs(timing))
                    .ok_or_else(|| mlua::Error::RuntimeError("该事件不是 Arc".into()))?;
                Ok(pos[0])
            })
        });
        methods.add_method("GetYAtTiming", |lua, this, timing: i64| {
            with_session(lua, |session| {
                let pos = session
                    .engine
                    .query()
                    .arc_position_at(this.id, ChartTimeMs(timing))
                    .ok_or_else(|| mlua::Error::RuntimeError("该事件不是 Arc".into()))?;
                Ok(pos[1])
            })
        });
        methods.add_method("GetXAt", |lua, this, progress: f32| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                let EventKind::Arc(arc) = &located.event.kind else {
                    return Err(mlua::Error::RuntimeError("该事件不是 Arc".into()));
                };
                Ok(arc.spec.coordinates_at(progress)[0])
            })
        });
        methods.add_method("GetYAt", |lua, this, progress: f32| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                let EventKind::Arc(arc) = &located.event.kind else {
                    return Err(mlua::Error::RuntimeError("该事件不是 Arc".into()));
                };
                Ok(arc.spec.coordinates_at(progress)[1])
            })
        });
        methods.add_method("GetArcTapTimings", |lua, this, ()| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                let EventKind::Arc(arc) = &located.event.kind else {
                    return Err(mlua::Error::RuntimeError("该事件不是 Arc".into()));
                };
                Ok(LuaList {
                    items: arc
                        .taps()
                        .iter()
                        .map(|tap| LuaListItem::Int(tap.timing.0))
                        .collect(),
                })
            })
        });
        methods.add_method("GetArcTapNotes", |lua, this, ()| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                let EventKind::Arc(arc) = &located.event.kind else {
                    return Err(mlua::Error::RuntimeError("该事件不是 Arc".into()));
                };
                Ok(LuaList::from_events(
                    arc.taps()
                        .iter()
                        .map(|tap| LuaEventRef {
                            id: tap.id,
                            tag: NoteTag::ArcTap,
                        })
                        .collect(),
                ))
            })
        });
        methods.add_method(
            "AddArcTapNote",
            |lua, this, (time, _width): (i64, Option<f32>)| {
                with_session(lua, |session| {
                    let change = session.apply_op(ChartOp::AddArcTap {
                        parent: this.id,
                        timing: ChartTimeMs(time),
                    })?;
                    Ok(LuaEventRef {
                        id: change.created_events[0],
                        tag: NoteTag::ArcTap,
                    })
                })
            },
        );
        methods.add_method("RemoveArcTapNote", |lua, _this, note: LuaEventRef| {
            with_session(lua, |session| {
                session.apply_op(ChartOp::DeleteArcTap { id: note.id })?;
                Ok(())
            })
        });
        methods.add_method("Clone", |lua, this, ()| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                let group = located.location.group;
                if let Some(child) = located.child {
                    let parent = located.event.id;
                    let timing = child.timing;
                    let change = session.apply_op(ChartOp::AddArcTap { parent, timing })?;
                    return Ok(LuaEventRef {
                        id: change.created_events[0],
                        tag: NoteTag::ArcTap,
                    });
                }
                let kind = located.event.kind.clone();
                let change = session.apply_op(ChartOp::CreateEvent { group, kind })?;
                Ok(LuaEventRef {
                    id: change.created_events[0],
                    tag: this.tag,
                })
            })
        });
        methods.add_method("ReferenceEquals", |_, this, other: LuaEventRef| {
            Ok(this.id == other.id)
        });
        methods.add_method("ValueEquals", |lua, this, other: LuaEventRef| {
            with_session(lua, |session| {
                let a = session.engine.chart().locate_note(this.id);
                let b = session.engine.chart().locate_note(other.id);
                Ok(match (a, b) {
                    (Some(a), Some(b)) => match (a.child, b.child) {
                        (Some(ca), Some(cb)) => ca.timing == cb.timing && a.event.id == b.event.id,
                        (None, None) => a.event.kind == b.event.kind,
                        _ => false,
                    },
                    _ => false,
                })
            })
        });
        methods.add_method("Serialize", |lua, this, ()| {
            with_session(lua, |session| {
                let located = session
                    .engine
                    .chart()
                    .locate_note(this.id)
                    .ok_or_else(|| mlua::Error::RuntimeError("事件已被删除".into()))?;
                let mut temp = Chart::default();
                temp.push_event(located.event.kind.clone());
                let bytes = arcade_aff::encode(&temp, SortMode::Timing)
                    .map_err(|err| mlua::Error::RuntimeError(err.to_string()))?;
                let text = String::from_utf8_lossy(&bytes);
                let line = text
                    .lines()
                    .rev()
                    .find(|l| !l.trim().is_empty() && l.trim() != "-")
                    .unwrap_or("")
                    .trim()
                    .to_owned();
                Ok(line)
            })
        });
        methods.add_meta_method(MetaMethod::Eq, |_, a, b: LuaEventRef| Ok(a.id == b.id));
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LuaTimingGroupRef {
    pub group: Option<TimingGroupId>,
}

impl UserData for LuaTimingGroupRef {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("ID", |lua, this| {
            with_session(lua, |session| Ok(session.group_number(this.group)))
        });
        fields.add_field_method_get("NoInput", |lua, this| {
            with_session(lua, |session| {
                Ok(this
                    .group
                    .and_then(|id| session.engine.chart().timing_group(id))
                    .is_some_and(|g| g.attributes.no_input()))
            })
        });
        fields.add_field_method_set("NoInput", |lua, this, enabled: bool| {
            update_group_flag(lua, this.group, "noinput", enabled)
        });
        fields.add_field_method_get("FadingHolds", |lua, this| {
            with_session(lua, |session| {
                Ok(this
                    .group
                    .and_then(|id| session.engine.chart().timing_group(id))
                    .is_some_and(|g| g.attributes.fading_holds()))
            })
        });
        fields.add_field_method_set("FadingHolds", |lua, this, enabled: bool| {
            update_group_flag(lua, this.group, "fadingholds", enabled)
        });
    }
}

fn update_group_flag(
    lua: &Lua,
    group: Option<TimingGroupId>,
    flag: &str,
    enabled: bool,
) -> LuaResult<()> {
    let Some(group_id) = group else {
        return Err(mlua::Error::RuntimeError(
            "不能修改默认 TimingGroup (0) 的属性".into(),
        ));
    };
    with_session(lua, |session| {
        let current = session
            .engine
            .chart()
            .timing_group(group_id)
            .ok_or_else(|| mlua::Error::RuntimeError("TimingGroup 不存在".into()))?
            .attributes
            .as_str()
            .to_owned();
        let mut parts: Vec<&str> = current
            .split('_')
            .filter(|part| !part.is_empty() && *part != flag)
            .collect();
        if enabled {
            parts.push(flag);
        }
        let next = TimingGroupAttributes::from_text(parts.join("_"));
        session.apply_op(ChartOp::UpdateTimingGroupAttributes {
            group: group_id,
            attributes: next,
        })?;
        Ok(())
    })
}

pub fn register_note_event_helpers(lua: &Lua) -> LuaResult<()> {
    let ne = lua.create_table()?;
    let check_tag = |expected: NoteTag| {
        move |_: &Lua, value: Value| -> LuaResult<bool> {
            Ok(matches!(
                value,
                Value::UserData(ref ud)
                    if ud.borrow::<LuaEventRef>().is_ok_and(|e| e.tag == expected)
            ))
        }
    };
    ne.set("IsTap", lua.create_function(check_tag(NoteTag::Tap))?)?;
    ne.set("IsHold", lua.create_function(check_tag(NoteTag::Hold))?)?;
    ne.set("IsArc", lua.create_function(check_tag(NoteTag::Arc))?)?;
    ne.set("IsArcTap", lua.create_function(check_tag(NoteTag::ArcTap))?)?;
    ne.set("IsFlick", lua.create_function(check_tag(NoteTag::Flick))?)?;
    ne.set("IsTiming", lua.create_function(check_tag(NoteTag::Timing))?)?;
    ne.set("IsCamera", lua.create_function(check_tag(NoteTag::Camera))?)?;
    ne.set(
        "IsLaneNote",
        lua.create_function(|_, value: Value| {
            Ok(matches!(
                value,
                Value::UserData(ref ud)
                    if ud.borrow::<LuaEventRef>().is_ok_and(|e| matches!(e.tag, NoteTag::Tap | NoteTag::Hold))
            ))
        })?,
    )?;
    ne.set(
        "IsNote",
        lua.create_function(|_, value: Value| {
            Ok(matches!(
                value,
                Value::UserData(ref ud)
                    if ud.borrow::<LuaEventRef>().is_ok_and(|e| matches!(
                        e.tag,
                        NoteTag::Tap | NoteTag::Hold | NoteTag::Arc | NoteTag::ArcTap | NoteTag::Flick
                    ))
            ))
        })?,
    )?;
    ne.set(
        "CalculateType",
        lua.create_function(|_, value: Value| {
            if let Value::UserData(ref ud) = value
                && let Ok(e) = ud.borrow::<LuaEventRef>()
            {
                return Ok(e.tag.type_id());
            }
            Ok(0)
        })?,
    )?;
    let cast_tag = |expected: NoteTag| {
        move |lua: &Lua, value: Value| -> LuaResult<Value> {
            if let Value::UserData(ref ud) = value
                && let Ok(e) = ud.borrow::<LuaEventRef>()
                && e.tag == expected
            {
                return (*e).into_lua(lua);
            }
            Ok(Value::Nil)
        }
    };
    ne.set(
        "CastToTapNote",
        lua.create_function(cast_tag(NoteTag::Tap))?,
    )?;
    ne.set(
        "CastToHoldNote",
        lua.create_function(cast_tag(NoteTag::Hold))?,
    )?;
    ne.set(
        "CastToArcNote",
        lua.create_function(cast_tag(NoteTag::Arc))?,
    )?;
    ne.set(
        "CastToArcTapNote",
        lua.create_function(cast_tag(NoteTag::ArcTap))?,
    )?;
    ne.set(
        "CastToFlickNote",
        lua.create_function(cast_tag(NoteTag::Flick))?,
    )?;
    ne.set(
        "CastToCameraControl",
        lua.create_function(cast_tag(NoteTag::Camera))?,
    )?;
    lua.globals().set("NoteEvent", ne)?;
    Ok(())
}
