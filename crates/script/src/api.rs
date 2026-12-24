use std::cell::RefCell;
use std::rc::Rc;

use arco_chart::{
    ArcLineType, ArcSpec, Camera, CameraEase, ChartTimeMs, EventKind, GroundLane, Hold,
    SceneAction, SceneControl, SceneParameter, Tap, Timing, TimingGroupAttributes,
};
use arco_editor::{ChartOp, ParamSpec, ParamType, ParamValue, PromptStep};
use mlua::{
    Function, Lua, MultiValue, RegistryKey, Result as LuaResult, Table, UserData, UserDataMethods,
    Value,
};

use crate::math::extract_vec3;
use crate::notes::{
    LuaEventRef, LuaList, LuaTimingGroupRef, NoteTag, parse_curve_value, with_session,
};
use crate::session::{ScriptMessage, ScriptMessageKind};

/// Pending tool registration captured during script load.
pub struct RegisteredToolDef {
    pub name: Option<String>,
    pub kind: RegisteredToolKind,
    pub callback: RegistryKey,
}

pub enum RegisteredToolKind {
    Quick,
    Parameterized(Vec<ParamSpec>),
    AsyncEditing(Vec<PromptStep>),
}

pub type RegistrationCollector = Rc<RefCell<Vec<RegisteredToolDef>>>;

/// Builder returned by `NoteEditor.CreateEditing(fn)` supporting Arcade-Alpha's `AsyncEditing`.
#[derive(Clone)]
pub struct LuaAsyncEditing {
    pub steps: Rc<RefCell<Vec<PromptStep>>>,
    pub callback: Rc<RegistryKey>,
}

impl UserData for LuaAsyncEditing {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // Support both `editing.AddSelectTimingCommand("t1")` (dot) and `editing:AddSelectTimingCommand("t1")` (colon).
        methods.add_function(
            "AddSelectTimingCommand",
            |_, args: MultiValue| -> LuaResult<()> {
                let mut iter = args.into_iter();
                let first = iter.next().ok_or_else(|| {
                    mlua::Error::RuntimeError("AddSelectTimingCommand 缺少参数".into())
                })?;
                let (ud, name) = match first {
                    Value::UserData(ud) => {
                        let name = match iter.next() {
                            Some(Value::String(s)) => s.to_str()?.to_owned(),
                            _ => "timing".into(),
                        };
                        (ud, name)
                    }
                    _ => {
                        return Err(mlua::Error::RuntimeError(
                            "请使用 editing:AddSelectTimingCommand(name)".into(),
                        ));
                    }
                };
                let editing = ud.borrow::<LuaAsyncEditing>()?;
                editing
                    .steps
                    .borrow_mut()
                    .push(PromptStep::timing(name.clone(), name));
                Ok(())
            },
        );
        methods.add_function(
            "AddSelectPositionCommand",
            |_, args: MultiValue| -> LuaResult<()> {
                let mut iter = args.into_iter();
                let first = iter.next().ok_or_else(|| {
                    mlua::Error::RuntimeError("AddSelectPositionCommand 缺少参数".into())
                })?;
                let (ud, name) = match first {
                    Value::UserData(ud) => {
                        let name = match iter.next() {
                            Some(Value::String(s)) => s.to_str()?.to_owned(),
                            _ => "position".into(),
                        };
                        (ud, name)
                    }
                    _ => {
                        return Err(mlua::Error::RuntimeError(
                            "请使用 editing:AddSelectPositionCommand(name)".into(),
                        ));
                    }
                };
                let editing = ud.borrow::<LuaAsyncEditing>()?;
                editing
                    .steps
                    .borrow_mut()
                    .push(PromptStep::position(name.clone(), name, None));
                Ok(())
            },
        );
    }
}

pub fn register_editor_api(lua: &Lua, collector: RegistrationCollector) -> LuaResult<()> {
    let globals = lua.globals();

    // --- Enums ---
    let arg_type = lua.create_table()?;
    arg_type.set("String", 0)?;
    arg_type.set("Float", 1)?;
    arg_type.set("Int", 2)?;
    arg_type.set("Bool", 3)?;
    arg_type.set("Timing", 4)?;
    arg_type.set("List", 5)?;
    globals.set("ArgumentType", arg_type)?;

    let arc_line_type = lua.create_table()?;
    arc_line_type.set("S", 0)?;
    arc_line_type.set("B", 1)?;
    arc_line_type.set("Si", 2)?;
    arc_line_type.set("So", 3)?;
    arc_line_type.set("SiSi", 4)?;
    arc_line_type.set("SiSo", 5)?;
    arc_line_type.set("SoSi", 6)?;
    arc_line_type.set("SoSo", 7)?;
    globals.set("ArcLineType", arc_line_type)?;

    let arc_type = lua.create_table()?;
    arc_type.set("Arc", 0)?;
    arc_type.set("Trace", 1)?;
    arc_type.set("Designant", 2)?;
    globals.set("ArcType", arc_type)?;

    let cam_ease = lua.create_table()?;
    cam_ease.set("L", 0)?;
    cam_ease.set("Qi", 1)?;
    cam_ease.set("Qo", 2)?;
    cam_ease.set("Reset", 3)?;
    cam_ease.set("S", 4)?;
    globals.set("CameraEasing", cam_ease)?;

    let sc_type = lua.create_table()?;
    sc_type.set("TrackHide", 0)?;
    sc_type.set("TrackShow", 1)?;
    sc_type.set("HideGroup", 2)?;
    sc_type.set("TrackDisplay", 3)?;
    sc_type.set("EnwidenCamera", 7)?;
    sc_type.set("EnwidenLanes", 8)?;
    sc_type.set("Unknown", -1)?;
    globals.set("SceneControlType", sc_type)?;

    // --- Tool.Register (all 4 overloads from DEFINE.lua) ---
    let tool = lua.create_table()?;
    tool.set(
        "Register",
        lua.create_function(move |lua, args: MultiValue| -> LuaResult<()> {
            let items: Vec<Value> = args.into_iter().collect();
            let def = match items.as_slice() {
                // Tool.Register(name, params_table, fn)
                [
                    Value::String(name),
                    Value::Table(params),
                    Value::Function(func),
                ] => RegisteredToolDef {
                    name: Some(name.to_str()?.to_owned()),
                    kind: RegisteredToolKind::Parameterized(parse_param_table(params)?),
                    callback: lua.create_registry_value(func.clone())?,
                },
                // Tool.Register(params_table, fn)
                [Value::Table(params), Value::Function(func)] => RegisteredToolDef {
                    name: None,
                    kind: RegisteredToolKind::Parameterized(parse_param_table(params)?),
                    callback: lua.create_registry_value(func.clone())?,
                },
                // Tool.Register(name, fn)
                [Value::String(name), Value::Function(func)] => RegisteredToolDef {
                    name: Some(name.to_str()?.to_owned()),
                    kind: RegisteredToolKind::Quick,
                    callback: lua.create_registry_value(func.clone())?,
                },
                // Tool.Register(name, async_editing)
                [Value::String(name), Value::UserData(ud)] => {
                    let editing = ud.borrow::<LuaAsyncEditing>()?;
                    let func: Function = lua.registry_value(&editing.callback)?;
                    RegisteredToolDef {
                        name: Some(name.to_str()?.to_owned()),
                        kind: RegisteredToolKind::AsyncEditing(editing.steps.borrow().clone()),
                        callback: lua.create_registry_value(func)?,
                    }
                }
                _ => {
                    return Err(mlua::Error::RuntimeError(
                        "Tool.Register 参数不匹配，请参考 DEFINE.lua 的 4 种重载".into(),
                    ));
                }
            };
            collector.borrow_mut().push(def);
            Ok(())
        })?,
    )?;
    globals.set("Tool", tool)?;

    // --- NoteEditor ---
    let ne = lua.create_table()?;

    ne.set(
        "CreateEditing",
        lua.create_function(|lua, func: Function| {
            let key = lua.create_registry_value(func)?;
            let steps = Rc::new(RefCell::new(Vec::new()));
            let editing = LuaAsyncEditing {
                steps: steps.clone(),
                callback: Rc::new(key),
            };
            // Return userdata; note Lua scripts also sometimes call dot-syntax `editing.AddSelectTimingCommand("x")`
            // so we wrap in a helper table forwarding both dot and colon calls seamlessly!
            let tbl = lua.create_table()?;
            let ud = lua.create_userdata(editing)?;
            {
                let steps_ref = steps.clone();
                tbl.set(
                    "AddSelectTimingCommand",
                    lua.create_function(move |_, args: MultiValue| {
                        let name = extract_step_name(args, "timing")?;
                        steps_ref
                            .borrow_mut()
                            .push(PromptStep::timing(name.clone(), name));
                        Ok(())
                    })?,
                )?;
            }
            {
                let steps_ref = steps;
                tbl.set(
                    "AddSelectPositionCommand",
                    lua.create_function(move |_, args: MultiValue| {
                        let name = extract_step_name(args, "position")?;
                        steps_ref
                            .borrow_mut()
                            .push(PromptStep::position(name.clone(), name, None));
                        Ok(())
                    })?,
                )?;
            }
            // Attach underlying userdata so Tool.Register(name, editing) recognizes both table & userdata!
            let meta = lua.create_table()?;
            meta.set("__arcade_async_editing", ud.clone())?;
            tbl.set_metatable(Some(meta));
            // Actually return ud directly if caller uses colon, OR let Tool.Register inspect table metatable too!
            // Let's return `tbl` and update Tool.Register above? Wait: even simpler, attach via table check!
            // Let's check: returning `ud` works with `editing:AddSelect...` AND `editing.AddSelect...`?
            // No, dot syntax `editing.AddSelectTimingCommand("t1")` does NOT pass `self`!
            // So returning a table with closures works with BOTH `editing.AddSelectTimingCommand("t1")`
            // AND `editing:AddSelectTimingCommand("t1")`!
            let _ = ud;
            Ok(tbl)
        })?,
    )?;

    // Also allow Tool.Register(name, async_editing_table)!
    // Re-wrap Tool.Register to accept both UserData and the async-editing table.
    // (Done cleanly by checking `__arcade_async_editing` in Tool.Register below.)

    ne.set(
        "CreateTimingGroup",
        lua.create_function(|lua, ()| {
            with_session(lua, |session| {
                let timings: Vec<Timing> = session
                    .engine
                    .query()
                    .timings_in_group(session.active_group)
                    .map(|rows| rows.into_iter().map(|(_, t)| t.clone()).collect())
                    .unwrap_or_else(|| {
                        vec![Timing {
                            timing: ChartTimeMs(0),
                            bpm: session.base_bpm,
                            beats_per_line: 4.0,
                        }]
                    });
                let change = session.apply_op(ChartOp::CreateTimingGroup {
                    attributes: TimingGroupAttributes::default(),
                    timings,
                })?;
                let group_id = change.created_groups[0];
                session.active_group = Some(group_id);
                Ok(LuaTimingGroupRef {
                    group: Some(group_id),
                })
            })
        })?,
    )?;

    ne.set(
        "SelectBaseGroup",
        lua.create_function(|lua, ()| {
            with_session(lua, |session| {
                session.active_group = None;
                Ok(())
            })
        })?,
    )?;

    ne.set(
        "SelectLastGroup",
        lua.create_function(|lua, ()| {
            with_session(lua, |session| {
                session.active_group = session.engine.chart().timing_groups().last().map(|g| g.id);
                Ok(())
            })
        })?,
    )?;

    ne.set(
        "SelectTimingGroup",
        lua.create_function(|lua, id: usize| {
            with_session(lua, |session| {
                session.active_group = session.group_id_from_number(id)?;
                Ok(())
            })
        })?,
    )?;

    ne.set(
        "GetCurrentTimingGroup",
        lua.create_function(|lua, ()| {
            with_session(lua, |session| {
                Ok(LuaTimingGroupRef {
                    group: session.active_group,
                })
            })
        })?,
    )?;

    ne.set(
        "GetBaseTimingGroup",
        lua.create_function(|_, ()| Ok(LuaTimingGroupRef { group: None }))?,
    )?;

    ne.set(
        "GetLastTimingGroup",
        lua.create_function(|lua, ()| {
            with_session(lua, |session| {
                Ok(LuaTimingGroupRef {
                    group: session.engine.chart().timing_groups().last().map(|g| g.id),
                })
            })
        })?,
    )?;

    ne.set(
        "GetTimingGroup",
        lua.create_function(|lua, id: usize| {
            with_session(lua, |session| {
                let group = session.group_id_from_number(id)?;
                Ok(LuaTimingGroupRef { group })
            })
        })?,
    )?;

    ne.set(
        "AddTimingEvent",
        lua.create_function(|lua, (timing, bpm, beats): (i64, f32, f32)| {
            with_session(lua, |session| {
                let change = session.apply_op(ChartOp::CreateEvent {
                    group: session.active_group,
                    kind: EventKind::Timing(Timing {
                        timing: ChartTimeMs(timing),
                        bpm,
                        beats_per_line: beats,
                    }),
                })?;
                Ok(LuaEventRef {
                    id: change.created_events[0],
                    tag: NoteTag::Timing,
                })
            })
        })?,
    )?;

    ne.set(
        "AddTapNote",
        lua.create_function(|lua, (timing, track): (i64, u8)| {
            with_session(lua, |session| {
                let change = session.apply_op(ChartOp::CreateEvent {
                    group: session.active_group,
                    kind: EventKind::Tap(Tap {
                        timing: ChartTimeMs(timing),
                        lane: GroundLane::Number(track),
                    }),
                })?;
                Ok(LuaEventRef {
                    id: change.created_events[0],
                    tag: NoteTag::Tap,
                })
            })
        })?,
    )?;

    ne.set(
        "AddTapNoteFloat",
        lua.create_function(|lua, (timing, lane): (i64, f32)| {
            with_session(lua, |session| {
                let change = session.apply_op(ChartOp::CreateEvent {
                    group: session.active_group,
                    kind: EventKind::Tap(Tap {
                        timing: ChartTimeMs(timing),
                        lane: GroundLane::Position(lane),
                    }),
                })?;
                Ok(LuaEventRef {
                    id: change.created_events[0],
                    tag: NoteTag::Tap,
                })
            })
        })?,
    )?;

    ne.set(
        "AddHoldNote",
        lua.create_function(|lua, (timing, end_timing, track): (i64, i64, u8)| {
            with_session(lua, |session| {
                let change = session.apply_op(ChartOp::CreateEvent {
                    group: session.active_group,
                    kind: EventKind::Hold(Hold {
                        timing: ChartTimeMs(timing),
                        end_timing: ChartTimeMs(end_timing),
                        lane: GroundLane::Number(track),
                    }),
                })?;
                Ok(LuaEventRef {
                    id: change.created_events[0],
                    tag: NoteTag::Hold,
                })
            })
        })?,
    )?;

    ne.set(
        "AddHoldNoteFloat",
        lua.create_function(|lua, (timing, end_timing, lane): (i64, i64, f32)| {
            with_session(lua, |session| {
                let change = session.apply_op(ChartOp::CreateEvent {
                    group: session.active_group,
                    kind: EventKind::Hold(Hold {
                        timing: ChartTimeMs(timing),
                        end_timing: ChartTimeMs(end_timing),
                        lane: GroundLane::Position(lane),
                    }),
                })?;
                Ok(LuaEventRef {
                    id: change.created_events[0],
                    tag: NoteTag::Hold,
                })
            })
        })?,
    )?;

    // All overloads of NoteEditor.AddArcNote (9, 10, or 11 args)
    ne.set(
        "AddArcNote",
        lua.create_function(|lua, args: MultiValue| {
            let items: Vec<Value> = args.into_iter().collect();
            if items.len() < 9 || items.len() > 11 {
                return Err(mlua::Error::RuntimeError(
                    "AddArcNote 需要 9~11 个参数".into(),
                ));
            }
            let timing = as_i64(&items[0])?;
            let end_timing = as_i64(&items[1])?;
            let start_x = as_f32(&items[2])?;
            let end_x = as_f32(&items[3])?;
            let curve = parse_curve_value(&items[4])?;
            let start_y = as_f32(&items[5])?;
            let end_y = as_f32(&items[6])?;
            let color = as_i64(&items[7])? as i32;

            let (effect, is_trace, arctaps) = if items.len() == 9 {
                ("none".to_owned(), as_bool(&items[8])?, Vec::new())
            } else if items.len() == 10 {
                (as_string(&items[8])?, as_bool(&items[9])?, Vec::new())
            } else {
                let taps = parse_arctap_times(&items[10])?;
                (as_string(&items[8])?, as_bool(&items[9])?, taps)
            };

            let spec = ArcSpec {
                timing: ChartTimeMs(timing),
                end_timing: ChartTimeMs(end_timing),
                start_position: [start_x, start_y],
                end_position: [end_x, end_y],
                curve,
                color,
                effect,
                line_type: if is_trace {
                    ArcLineType::Void
                } else {
                    ArcLineType::Normal
                },
                plugin_color: None,
                plugin_curve: None,
                smoothness: None,
            };
            with_session(lua, |session| {
                let change = session.apply_op(ChartOp::CreateArc {
                    group: session.active_group,
                    spec,
                    tap_times: arctaps,
                })?;
                Ok(LuaEventRef {
                    id: change.created_events[0],
                    tag: NoteTag::Arc,
                })
            })
        })?,
    )?;

    ne.set(
        "AddSingleArcTapNote",
        lua.create_function(|lua, (timing, x, y): (i64, f32, f32)| {
            let spec = ArcSpec {
                timing: ChartTimeMs(timing),
                end_timing: ChartTimeMs(timing.saturating_add(1)),
                start_position: [x, y],
                end_position: [x, y],
                curve: arco_chart::ArcCurve::S,
                color: 0,
                effect: "none".into(),
                line_type: ArcLineType::Void,
                plugin_color: None,
                plugin_curve: None,
                smoothness: None,
            };
            with_session(lua, |session| {
                let change = session.apply_op(ChartOp::CreateArc {
                    group: session.active_group,
                    spec,
                    tap_times: vec![ChartTimeMs(timing)],
                })?;
                Ok(LuaEventRef {
                    id: change.created_events[0],
                    tag: NoteTag::Arc,
                })
            })
        })?,
    )?;

    ne.set(
        "AddCameraControl",
        lua.create_function(
            |lua, (timing, mv, rot, ease, duration): (i64, Value, Value, i32, f64)| {
                let translation = extract_vec3(&mv)?;
                let rotation = extract_vec3(&rot)?;
                let easing = match ease {
                    0 => CameraEase::Linear,
                    1 => CameraEase::QuadraticIn,
                    2 => CameraEase::QuadraticOut,
                    3 => CameraEase::Reset,
                    _ => CameraEase::Smooth,
                };
                with_session(lua, |session| {
                    let change = session.apply_op(ChartOp::CreateEvent {
                        group: session.active_group,
                        kind: EventKind::Camera(Camera {
                            timing: ChartTimeMs(timing),
                            translation,
                            rotation,
                            easing,
                            duration,
                        }),
                    })?;
                    Ok(LuaEventRef {
                        id: change.created_events[0],
                        tag: NoteTag::Camera,
                    })
                })
            },
        )?,
    )?;

    ne.set(
        "AddSceneControl",
        lua.create_function(
            |lua, (timing, kind, float_arg, int_arg): (i64, String, Option<f32>, Option<i32>)| {
                let action = parse_scene_action(&kind, float_arg, int_arg);
                with_session(lua, |session| {
                    let change = session.apply_op(ChartOp::CreateEvent {
                        group: session.active_group,
                        kind: EventKind::SceneControl(SceneControl {
                            timing: ChartTimeMs(timing),
                            action,
                        }),
                    })?;
                    Ok(LuaEventRef {
                        id: change.created_events[0],
                        tag: NoteTag::SceneControl,
                    })
                })
            },
        )?,
    )?;

    ne.set(
        "SelectEventsInRange",
        lua.create_function(|lua, (start, end): (i64, i64)| {
            with_session(lua, |session| {
                let events = session
                    .engine
                    .query()
                    .events_in_range(ChartTimeMs(start), ChartTimeMs(end), None)
                    .into_iter()
                    .map(|item| LuaEventRef {
                        id: item.event.id,
                        tag: NoteTag::from_event(&item.event.kind, false),
                    })
                    .collect();
                Ok(LuaList::from_events(events))
            })
        })?,
    )?;

    ne.set(
        "SelectEventsInRangeWithinCurrentGroup",
        lua.create_function(|lua, (start, end): (i64, i64)| {
            with_session(lua, |session| {
                let events = session
                    .engine
                    .query()
                    .events_in_range(
                        ChartTimeMs(start),
                        ChartTimeMs(end),
                        Some(session.active_group),
                    )
                    .into_iter()
                    .map(|item| LuaEventRef {
                        id: item.event.id,
                        tag: NoteTag::from_event(&item.event.kind, false),
                    })
                    .collect();
                Ok(LuaList::from_events(events))
            })
        })?,
    )?;

    ne.set(
        "SelectEventsInRangeWithType",
        lua.create_function(|lua, (type_name, start, end): (String, i64, i64)| {
            with_session(lua, |session| {
                Ok(select_events_by_type(
                    session,
                    &type_name,
                    ChartTimeMs(start),
                    ChartTimeMs(end),
                    None,
                ))
            })
        })?,
    )?;

    ne.set(
        "SelectEventsInRangeWithTypeWithinCurrentGroup",
        lua.create_function(|lua, (type_name, start, end): (String, i64, i64)| {
            with_session(lua, |session| {
                Ok(select_events_by_type(
                    session,
                    &type_name,
                    ChartTimeMs(start),
                    ChartTimeMs(end),
                    Some(session.active_group),
                ))
            })
        })?,
    )?;

    ne.set(
        "SelectTimingEventsInRange",
        lua.create_function(|lua, (start, end, group_num): (i64, i64, usize)| {
            with_session(lua, |session| {
                let group = session.group_id_from_number(group_num)?;
                Ok(select_timings(
                    session,
                    ChartTimeMs(start),
                    ChartTimeMs(end),
                    group,
                ))
            })
        })?,
    )?;

    ne.set(
        "SelectTimingEventsInRangeWithinCurrentGroup",
        lua.create_function(|lua, (start, end): (i64, i64)| {
            with_session(lua, |session| {
                Ok(select_timings(
                    session,
                    ChartTimeMs(start),
                    ChartTimeMs(end),
                    session.active_group,
                ))
            })
        })?,
    )?;

    ne.set(
        "SelectTimingEvent",
        lua.create_function(|lua, (time, group_num): (i64, Option<usize>)| {
            with_session(lua, |session| {
                let group = match group_num {
                    Some(n) => session.group_id_from_number(n)?,
                    None => session.active_group,
                };
                let found = session
                    .engine
                    .query()
                    .timings_in_group(group)
                    .and_then(|rows| {
                        rows.into_iter()
                            .find(|(_, row)| row.timing.0 == time)
                            .map(|(id, _)| LuaEventRef {
                                id,
                                tag: NoteTag::Timing,
                            })
                    });
                Ok(found)
            })
        })?,
    )?;

    ne.set(
        "RemoveEvent",
        lua.create_function(|lua, note: LuaEventRef| {
            with_session(lua, |session| {
                if session.engine.chart().contains_id(note.id) {
                    session.apply_op(ChartOp::DeleteEvent { id: note.id })?;
                }
                Ok(())
            })
        })?,
    )?;

    ne.set(
        "RemoveEvents",
        lua.create_function(|lua, events: Value| {
            with_session(lua, |session| {
                let mut ids = Vec::new();
                match events {
                    Value::UserData(ud) => {
                        let list = ud.borrow::<LuaList>()?;
                        for item in &list.items {
                            if let crate::notes::LuaListItem::Event(e) = item {
                                ids.push(e.id);
                            }
                        }
                    }
                    Value::Table(tbl) => {
                        for pair in tbl.pairs::<Value, Value>() {
                            if let Value::UserData(ud) = pair?.1
                                && let Ok(e) = ud.borrow::<LuaEventRef>()
                            {
                                ids.push(e.id);
                            }
                        }
                    }
                    _ => {}
                }
                for id in ids {
                    if session.engine.chart().contains_id(id) {
                        session.apply_op(ChartOp::DeleteEvent { id })?;
                    }
                }
                Ok(())
            })
        })?,
    )?;

    ne.set(
        "GetSelectedNotes",
        lua.create_function(|lua, ()| {
            with_session(lua, |session| {
                let items: Vec<_> = session
                    .selected_ids
                    .iter()
                    .filter_map(|id| LuaEventRef::from_id(session, *id))
                    .collect();
                Ok(LuaList::from_events(items))
            })
        })?,
    )?;

    ne.set(
        "GetIntervalOfBeatlineAtTiming",
        lua.create_function(
            |lua, (timing, density_or_group, maybe_group): (i64, f32, Option<usize>)| {
                with_session(lua, |session| {
                    let (density, group) = match maybe_group {
                        Some(g) => (density_or_group, session.group_id_from_number(g)?),
                        None => (
                            session.grid_density,
                            session.group_id_from_number(density_or_group as usize)?,
                        ),
                    };
                    Ok(beatline_interval_ms(
                        session,
                        ChartTimeMs(timing),
                        density,
                        group,
                    ))
                })
            },
        )?,
    )?;

    ne.set(
        "GetIntervalOfBeatlineAtTimingInCurrentGroup",
        lua.create_function(|lua, (timing, density): (i64, Option<f32>)| {
            with_session(lua, |session| {
                let d = density.unwrap_or(session.grid_density);
                Ok(beatline_interval_ms(
                    session,
                    ChartTimeMs(timing),
                    d,
                    session.active_group,
                ))
            })
        })?,
    )?;

    // Dynamic properties on NoteEditor (TimingGroupCount, BeatlineDensity)
    let ne_meta = lua.create_table()?;
    ne_meta.set(
        "__index",
        lua.create_function(|lua, (_tbl, key): (Table, String)| -> LuaResult<Value> {
            match key.as_str() {
                "TimingGroupCount" => with_session(lua, |s| {
                    Ok(Value::Integer(
                        s.engine.chart().timing_groups().len() as i64 + 1,
                    ))
                }),
                "BeatlineDensity" | "SecondBeatlineDensity" => {
                    with_session(lua, |s| Ok(Value::Number(f64::from(s.grid_density))))
                }
                _ => Ok(Value::Nil),
            }
        })?,
    )?;
    ne.set_metatable(Some(ne_meta));
    globals.set("NoteEditor", ne)?;

    // Patch Tool.Register so the table returned by NoteEditor.CreateEditing is also accepted.
    let tool_tbl: Table = globals.get("Tool")?;
    let prev_register: Function = tool_tbl.get("Register")?;
    tool_tbl.set(
        "Register",
        lua.create_function(move |_lua, args: MultiValue| -> LuaResult<()> {
            let mut items: Vec<Value> = args.into_iter().collect();
            if let [Value::String(_), Value::Table(tbl)] = items.as_slice()
                && let Some(meta) = tbl.metatable()
                && let Ok(ud) = meta.get::<Value>("__arcade_async_editing")
                && !ud.is_nil()
            {
                items[1] = ud;
            }
            prev_register.call::<()>(MultiValue::from_vec(items))
        })?,
    )?;

    // --- TimingManager ---
    let tm = lua.create_table()?;
    tm.set(
        "CalculatePosition",
        lua.create_function(|lua, args: MultiValue| {
            let items: Vec<Value> = args.into_iter().collect();
            with_session(lua, |session| {
                let timeline = session.timeline();
                match items.as_slice() {
                    [a, b] => {
                        let timing = as_i64(a)?;
                        let group = session.group_id_from_number(as_i64(b)? as usize)?;
                        Ok(timeline
                            .scroll(group)
                            .distance(ChartTimeMs(0), ChartTimeMs(timing)))
                    }
                    [a, b, c] => {
                        let pivot = as_i64(a)?;
                        let target = as_i64(b)?;
                        let group = session.group_id_from_number(as_i64(c)? as usize)?;
                        Ok(timeline
                            .scroll(group)
                            .distance(ChartTimeMs(pivot), ChartTimeMs(target)))
                    }
                    _ => Err(mlua::Error::RuntimeError(
                        "CalculatePosition 需要 2 或 3 个参数".into(),
                    )),
                }
            })
        })?,
    )?;
    tm.set(
        "CalculateBpm",
        lua.create_function(|lua, (timing, group_num): (i64, usize)| {
            with_session(lua, |session| {
                let group = session.group_id_from_number(group_num)?;
                Ok(bpm_at(session, ChartTimeMs(timing), group))
            })
        })?,
    )?;
    tm.set(
        "SelectTimingEventsInRange",
        lua.create_function(|lua, (start, end, group_num): (i64, i64, usize)| {
            with_session(lua, |session| {
                let group = session.group_id_from_number(group_num)?;
                Ok(select_timings(
                    session,
                    ChartTimeMs(start),
                    ChartTimeMs(end),
                    group,
                ))
            })
        })?,
    )?;
    let tm_meta = lua.create_table()?;
    tm_meta.set(
        "__index",
        lua.create_function(|lua, (_tbl, key): (Table, String)| -> LuaResult<Value> {
            match key.as_str() {
                "CurrentTimingGroupID" => with_session(lua, |s| {
                    Ok(Value::Integer(s.group_number(s.active_group) as i64))
                }),
                "TimingGroupCount" => with_session(lua, |s| {
                    Ok(Value::Integer(
                        s.engine.chart().timing_groups().len() as i64 + 1,
                    ))
                }),
                _ => Ok(Value::Nil),
            }
        })?,
    )?;
    tm.set_metatable(Some(tm_meta));
    globals.set("TimingManager", tm)?;

    // --- GameplayManager (read-only) ---
    let gm = lua.create_table()?;
    gm.set(
        "SelectEventsInRange",
        lua.create_function(|lua, (start, end): (i64, i64)| {
            with_session(lua, |session| {
                let events = session
                    .engine
                    .query()
                    .events_in_range(ChartTimeMs(start), ChartTimeMs(end), None)
                    .into_iter()
                    .map(|item| LuaEventRef {
                        id: item.event.id,
                        tag: NoteTag::from_event(&item.event.kind, false),
                    })
                    .collect();
                Ok(LuaList::from_events(events))
            })
        })?,
    )?;
    let gm_meta = lua.create_table()?;
    gm_meta.set(
        "__index",
        lua.create_function(|lua, (_tbl, key): (Table, String)| -> LuaResult<Value> {
            match key.as_str() {
                "IsPlaying" => with_session(lua, |s| Ok(Value::Boolean(s.is_playing))),
                "ChartTiming" => with_session(lua, |s| Ok(Value::Integer(s.current_time.0))),
                _ => Ok(Value::Nil),
            }
        })?,
    )?;
    gm.set_metatable(Some(gm_meta));
    globals.set("GameplayManager", gm)?;

    // --- Toast & Debug & safe print ---
    let toast = lua.create_table()?;
    toast.set(
        "Show",
        lua.create_function(|lua, args: MultiValue| {
            let items: Vec<Value> = args.into_iter().collect();
            let text = match items.as_slice() {
                [_, msg] => value_to_string(msg),
                [msg] => value_to_string(msg),
                _ => String::new(),
            };
            with_session(lua, |s| {
                s.toasts.push(ScriptMessage {
                    kind: ScriptMessageKind::Info,
                    text,
                });
                Ok(())
            })
        })?,
    )?;
    toast.set(
        "ShowError",
        lua.create_function(|lua, msg: String| {
            with_session(lua, |s| {
                s.toasts.push(ScriptMessage {
                    kind: ScriptMessageKind::Error,
                    text: msg,
                });
                Ok(())
            })
        })?,
    )?;
    toast.set(
        "ShowTop",
        lua.create_function(|lua, msg: String| {
            with_session(lua, |s| {
                s.toasts.push(ScriptMessage {
                    kind: ScriptMessageKind::Top,
                    text: msg,
                });
                Ok(())
            })
        })?,
    )?;
    globals.set("Toast", toast)?;

    let debug = lua.create_table()?;
    for (name, prefix) in [
        ("Log", ""),
        ("LogWarning", "[WARN] "),
        ("LogError", "[ERR] "),
    ] {
        let prefix = prefix.to_owned();
        debug.set(
            name,
            lua.create_function(move |lua, msg: Value| {
                let text = format!("{prefix}{}", value_to_string(&msg));
                with_session(lua, |s| {
                    s.logs.push(text);
                    Ok(())
                })
            })?,
        )?;
    }
    globals.set("Debug", debug)?;

    globals.set(
        "print",
        lua.create_function(|lua, args: MultiValue| {
            let line = args
                .into_iter()
                .map(|v| value_to_string(&v))
                .collect::<Vec<_>>()
                .join("\t");
            if let Some(shared) = lua.app_data_ref::<crate::session::SharedSession>() {
                shared.borrow_mut().logs.push(line);
            }
            Ok(())
        })?,
    )?;

    // --- Modern `arcade` helper namespace ---
    let arcade = lua.create_table()?;
    arcade.set(
        "diagnose",
        lua.create_function(|lua, ()| {
            with_session(lua, |session| {
                let faults = session.engine.query().diagnose();
                let tbl = lua.create_table()?;
                for (i, fault) in faults.into_iter().enumerate() {
                    let row = lua.create_table()?;
                    row.set("kind", format!("{:?}", fault.kind))?;
                    row.set("event_id", fault.event_id.raw())?;
                    row.set("timing", fault.timing.0)?;
                    row.set("group", session.group_number(fault.group))?;
                    tbl.set(i + 1, row)?;
                }
                Ok(tbl)
            })
        })?,
    )?;
    arcade.set(
        "summary",
        lua.create_function(|lua, ()| {
            with_session(lua, |session| {
                let summary = session.engine.query().summary();
                let tbl = lua.create_table()?;
                tbl.set("revision", summary.revision)?;
                tbl.set("audio_offset", summary.audio_offset.0)?;
                tbl.set("timing_group_count", summary.timing_group_count)?;
                tbl.set("total_events", summary.total_events)?;
                tbl.set("tap_count", summary.tap_count)?;
                tbl.set("hold_count", summary.hold_count)?;
                tbl.set("arc_count", summary.arc_count)?;
                tbl.set("arctap_count", summary.arctap_count)?;
                tbl.set("fault_count", summary.fault_count)?;
                Ok(tbl)
            })
        })?,
    )?;
    globals.set("arcade", arcade)?;

    Ok(())
}

fn extract_step_name(args: MultiValue, fallback: &str) -> LuaResult<String> {
    for arg in args {
        if let Value::String(s) = arg {
            return Ok(s.to_str()?.to_owned());
        }
    }
    Ok(fallback.to_owned())
}

fn parse_param_table(table: &Table) -> LuaResult<Vec<ParamSpec>> {
    let mut specs = Vec::new();
    for entry in table.sequence_values::<Table>() {
        let row = entry?;
        let name: String = row.get(1)?;
        let kind_num: i32 = row.get(2)?;
        let param_type = match kind_num {
            0 => ParamType::String,
            1 => ParamType::Float,
            2 => ParamType::Int,
            3 => ParamType::Bool,
            4 => ParamType::Timing,
            5 => ParamType::List,
            _ => ParamType::String,
        };
        let default = match row.get::<Value>(3)? {
            Value::Nil => None,
            Value::Boolean(b) => Some(ParamValue::Bool(b)),
            Value::Integer(n) => Some(if param_type == ParamType::Timing {
                ParamValue::Timing(ChartTimeMs(n))
            } else {
                ParamValue::Int(n)
            }),
            Value::Number(f) => Some(ParamValue::Float(f)),
            Value::String(s) => Some(ParamValue::String(s.to_str()?.to_owned())),
            _ => None,
        };
        specs.push(ParamSpec {
            label: name.clone(),
            name,
            param_type,
            required: default.is_none(),
            default,
        });
    }
    Ok(specs)
}

fn parse_arctap_times(value: &Value) -> LuaResult<Vec<ChartTimeMs>> {
    let Value::Table(tbl) = value else {
        return Ok(Vec::new());
    };
    let mut times = Vec::new();
    for item in tbl.sequence_values::<Value>() {
        match item? {
            Value::Integer(t) => times.push(ChartTimeMs(t)),
            Value::Number(t) => times.push(ChartTimeMs(t.round() as i64)),
            Value::Table(sub) => {
                let t: i64 = sub.get(1)?;
                times.push(ChartTimeMs(t));
            }
            _ => {}
        }
    }
    Ok(times)
}

fn parse_scene_action(kind: &str, float_arg: Option<f32>, int_arg: Option<i32>) -> SceneAction {
    if let (Some(duration), Some(value)) = (float_arg, int_arg)
        && duration >= 0.0
    {
        match kind {
            "redline" => return SceneAction::Redline { duration, value },
            "arcahvdistort" => return SceneAction::ArcahvDistort { duration, value },
            "arcahvdebris" => return SceneAction::ArcahvDebris { duration, value },
            _ => {}
        }
    }
    match kind {
        "trackhide" => SceneAction::TrackHide,
        "trackshow" => SceneAction::TrackShow,
        "trackdisplay" => SceneAction::TrackDisplay {
            duration: float_arg.unwrap_or(0.0),
            value: int_arg.unwrap_or(0),
        },
        "hidegroup" => SceneAction::HideGroup {
            enabled: int_arg.unwrap_or(1) != 0,
        },
        "enwidencamera" => SceneAction::EnwidenCamera {
            duration: float_arg.unwrap_or(0.0),
            enabled: int_arg.unwrap_or(1) != 0,
        },
        "enwidenlanes" => SceneAction::EnwidenLanes {
            duration: float_arg.unwrap_or(0.0),
            enabled: int_arg.unwrap_or(1) != 0,
        },
        other => {
            let mut parameters = Vec::new();
            if let Some(f) = float_arg {
                parameters.push(SceneParameter::Decimal(f));
            }
            if let Some(i) = int_arg {
                parameters.push(SceneParameter::Integer(i));
            }
            SceneAction::Unknown {
                name: other.to_owned(),
                parameters,
            }
        }
    }
}

fn select_events_by_type(
    session: &crate::session::ScriptSession,
    type_name: &str,
    start: ChartTimeMs,
    end: ChartTimeMs,
    group: Option<Option<arco_chart::TimingGroupId>>,
) -> LuaList {
    let mut out = Vec::new();
    let range = start.min(end)..=start.max(end);
    for item in session.engine.query().events_in_range(start, end, group) {
        match (type_name, &item.event.kind) {
            ("LuaTapNote", EventKind::Tap(_)) => out.push(LuaEventRef {
                id: item.event.id,
                tag: NoteTag::Tap,
            }),
            ("LuaHoldNote", EventKind::Hold(_)) => out.push(LuaEventRef {
                id: item.event.id,
                tag: NoteTag::Hold,
            }),
            ("LuaArcNote", EventKind::Arc(_)) => out.push(LuaEventRef {
                id: item.event.id,
                tag: NoteTag::Arc,
            }),
            ("LuaArcTapNote", EventKind::Arc(arc)) => {
                for tap in arc.taps() {
                    if range.contains(&tap.timing) {
                        out.push(LuaEventRef {
                            id: tap.id,
                            tag: NoteTag::ArcTap,
                        });
                    }
                }
            }
            ("LuaFlickNote", EventKind::Flick(_)) => out.push(LuaEventRef {
                id: item.event.id,
                tag: NoteTag::Flick,
            }),
            ("LuaCameraControl", EventKind::Camera(_)) => out.push(LuaEventRef {
                id: item.event.id,
                tag: NoteTag::Camera,
            }),
            _ => {}
        }
    }
    LuaList::from_events(out)
}

fn select_timings(
    session: &crate::session::ScriptSession,
    start: ChartTimeMs,
    end: ChartTimeMs,
    group: Option<arco_chart::TimingGroupId>,
) -> LuaList {
    let range = start.min(end)..=start.max(end);
    let items = session
        .engine
        .query()
        .timings_in_group(group)
        .map(|rows| {
            rows.into_iter()
                .filter(|(_, row)| range.contains(&row.timing))
                .map(|(id, _)| LuaEventRef {
                    id,
                    tag: NoteTag::Timing,
                })
                .collect()
        })
        .unwrap_or_default();
    LuaList::from_events(items)
}

fn bpm_at(
    session: &crate::session::ScriptSession,
    time: ChartTimeMs,
    group: Option<arco_chart::TimingGroupId>,
) -> f32 {
    session
        .engine
        .query()
        .timings_in_group(group)
        .and_then(|rows| {
            rows.into_iter()
                .rfind(|(_, row)| row.timing <= time)
                .or_else(|| {
                    session
                        .engine
                        .query()
                        .timings_in_group(group)
                        .and_then(|r| r.into_iter().next())
                })
                .map(|(_, row)| row.bpm)
        })
        .unwrap_or(session.base_bpm)
}

fn beatline_interval_ms(
    session: &crate::session::ScriptSession,
    time: ChartTimeMs,
    density: f32,
    group: Option<arco_chart::TimingGroupId>,
) -> f64 {
    let bpm = f64::from(bpm_at(session, time, group)).abs();
    let d = f64::from(density).max(0.001);
    if bpm <= f64::EPSILON {
        0.0
    } else {
        60_000.0 / (bpm * d)
    }
}

fn as_i64(value: &Value) -> LuaResult<i64> {
    match value {
        Value::Integer(n) => Ok(*n),
        Value::Number(n) => Ok(n.round() as i64),
        _ => Err(mlua::Error::RuntimeError("期望整数参数".into())),
    }
}

fn as_f32(value: &Value) -> LuaResult<f32> {
    match value {
        Value::Integer(n) => Ok(*n as f32),
        Value::Number(n) => Ok(*n as f32),
        _ => Err(mlua::Error::RuntimeError("期望数值参数".into())),
    }
}

fn as_bool(value: &Value) -> LuaResult<bool> {
    match value {
        Value::Boolean(b) => Ok(*b),
        _ => Err(mlua::Error::RuntimeError("期望布尔参数".into())),
    }
}

fn as_string(value: &Value) -> LuaResult<String> {
    match value {
        Value::String(s) => Ok(s.to_str()?.to_owned()),
        _ => Err(mlua::Error::RuntimeError("期望字符串参数".into())),
    }
}

fn value_to_string(value: &Value) -> String {
    match value {
        Value::Nil => "nil".into(),
        Value::Boolean(b) => b.to_string(),
        Value::Integer(n) => n.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.to_string_lossy(),
        _ => format!("<{}>", value.type_name()),
    }
}
