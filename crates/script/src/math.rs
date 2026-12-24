use mlua::{
    FromLua, Lua, MetaMethod, Result as LuaResult, Table, UserData, UserDataFields,
    UserDataMethods, Value,
};

macro_rules! impl_copy_from_lua {
    ($ty:ty) => {
        impl FromLua for $ty {
            fn from_lua(value: Value, _lua: &Lua) -> LuaResult<Self> {
                match value {
                    Value::UserData(ud) => Ok(*ud.borrow::<Self>()?),
                    other => Err(mlua::Error::FromLuaConversionError {
                        from: other.type_name(),
                        to: stringify!($ty).into(),
                        message: None,
                    }),
                }
            }
        }
    };
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LuaVec2 {
    pub x: f32,
    pub y: f32,
}
impl_copy_from_lua!(LuaVec2);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LuaVec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}
impl_copy_from_lua!(LuaVec3);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LuaVec4 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}
impl_copy_from_lua!(LuaVec4);

impl UserData for LuaVec2 {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("X", |_, this| Ok(this.x));
        fields.add_field_method_set("X", |_, this, v: f32| {
            this.x = v;
            Ok(())
        });
        fields.add_field_method_get("Y", |_, this| Ok(this.y));
        fields.add_field_method_set("Y", |_, this, v: f32| {
            this.y = v;
            Ok(())
        });
        fields.add_field_method_get("x", |_, this| Ok(this.x));
        fields.add_field_method_set("x", |_, this, v: f32| {
            this.x = v;
            Ok(())
        });
        fields.add_field_method_get("y", |_, this| Ok(this.y));
        fields.add_field_method_set("y", |_, this, v: f32| {
            this.y = v;
            Ok(())
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("ToString", |_, this, ()| {
            Ok(format!("({}, {})", this.x, this.y))
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| {
            Ok(format!("({}, {})", this.x, this.y))
        });
        methods.add_meta_method(MetaMethod::Add, |_, a, b: LuaVec2| {
            Ok(LuaVec2 {
                x: a.x + b.x,
                y: a.y + b.y,
            })
        });
        methods.add_meta_method(MetaMethod::Sub, |_, a, b: LuaVec2| {
            Ok(LuaVec2 {
                x: a.x - b.x,
                y: a.y - b.y,
            })
        });
        methods.add_meta_method(MetaMethod::Mul, |_, a, s: f32| {
            Ok(LuaVec2 {
                x: a.x * s,
                y: a.y * s,
            })
        });
        methods.add_meta_method(MetaMethod::Eq, |_, a, b: LuaVec2| Ok(*a == b));
    }
}

impl UserData for LuaVec3 {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("X", |_, this| Ok(this.x));
        fields.add_field_method_set("X", |_, this, v: f32| {
            this.x = v;
            Ok(())
        });
        fields.add_field_method_get("Y", |_, this| Ok(this.y));
        fields.add_field_method_set("Y", |_, this, v: f32| {
            this.y = v;
            Ok(())
        });
        fields.add_field_method_get("Z", |_, this| Ok(this.z));
        fields.add_field_method_set("Z", |_, this, v: f32| {
            this.z = v;
            Ok(())
        });
        fields.add_field_method_get("x", |_, this| Ok(this.x));
        fields.add_field_method_set("x", |_, this, v: f32| {
            this.x = v;
            Ok(())
        });
        fields.add_field_method_get("y", |_, this| Ok(this.y));
        fields.add_field_method_set("y", |_, this, v: f32| {
            this.y = v;
            Ok(())
        });
        fields.add_field_method_get("z", |_, this| Ok(this.z));
        fields.add_field_method_set("z", |_, this, v: f32| {
            this.z = v;
            Ok(())
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("ToString", |_, this, ()| {
            Ok(format!("({}, {}, {})", this.x, this.y, this.z))
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| {
            Ok(format!("({}, {}, {})", this.x, this.y, this.z))
        });
        methods.add_meta_method(MetaMethod::Add, |_, a, b: LuaVec3| {
            Ok(LuaVec3 {
                x: a.x + b.x,
                y: a.y + b.y,
                z: a.z + b.z,
            })
        });
        methods.add_meta_method(MetaMethod::Sub, |_, a, b: LuaVec3| {
            Ok(LuaVec3 {
                x: a.x - b.x,
                y: a.y - b.y,
                z: a.z - b.z,
            })
        });
        methods.add_meta_method(MetaMethod::Mul, |_, a, s: f32| {
            Ok(LuaVec3 {
                x: a.x * s,
                y: a.y * s,
                z: a.z * s,
            })
        });
        methods.add_meta_method(MetaMethod::Eq, |_, a, b: LuaVec3| Ok(*a == b));
    }
}

impl UserData for LuaVec4 {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("X", |_, this| Ok(this.x));
        fields.add_field_method_set("X", |_, this, v: f32| {
            this.x = v;
            Ok(())
        });
        fields.add_field_method_get("Y", |_, this| Ok(this.y));
        fields.add_field_method_set("Y", |_, this, v: f32| {
            this.y = v;
            Ok(())
        });
        fields.add_field_method_get("Z", |_, this| Ok(this.z));
        fields.add_field_method_set("Z", |_, this, v: f32| {
            this.z = v;
            Ok(())
        });
        fields.add_field_method_get("W", |_, this| Ok(this.w));
        fields.add_field_method_set("W", |_, this, v: f32| {
            this.w = v;
            Ok(())
        });
        fields.add_field_method_get("x", |_, this| Ok(this.x));
        fields.add_field_method_get("y", |_, this| Ok(this.y));
        fields.add_field_method_get("z", |_, this| Ok(this.z));
        fields.add_field_method_get("w", |_, this| Ok(this.w));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("ToString", |_, this, ()| {
            Ok(format!("({}, {}, {}, {})", this.x, this.y, this.z, this.w))
        });
        methods.add_meta_method(MetaMethod::Eq, |_, a, b: LuaVec4| Ok(*a == b));
    }
}

pub fn extract_vec2(value: &Value) -> LuaResult<[f32; 2]> {
    match value {
        Value::UserData(ud) => {
            let v = ud.borrow::<LuaVec2>()?;
            Ok([v.x, v.y])
        }
        Value::Table(t) => {
            let x = t
                .get::<f32>("x")
                .or_else(|_| t.get::<f32>("X"))
                .or_else(|_| t.get::<f32>(1))?;
            let y = t
                .get::<f32>("y")
                .or_else(|_| t.get::<f32>("Y"))
                .or_else(|_| t.get::<f32>(2))?;
            Ok([x, y])
        }
        _ => Err(mlua::Error::FromLuaConversionError {
            from: value.type_name(),
            to: "Vec2".into(),
            message: Some("expected Vec2 or {x, y}".into()),
        }),
    }
}

pub fn extract_vec3(value: &Value) -> LuaResult<[f32; 3]> {
    match value {
        Value::UserData(ud) => {
            let v = ud.borrow::<LuaVec3>()?;
            Ok([v.x, v.y, v.z])
        }
        Value::Table(t) => {
            let x = t
                .get::<f32>("x")
                .or_else(|_| t.get::<f32>("X"))
                .or_else(|_| t.get::<f32>(1))?;
            let y = t
                .get::<f32>("y")
                .or_else(|_| t.get::<f32>("Y"))
                .or_else(|_| t.get::<f32>(2))?;
            let z = t
                .get::<f32>("z")
                .or_else(|_| t.get::<f32>("Z"))
                .or_else(|_| t.get::<f32>(3))?;
            Ok([x, y, z])
        }
        _ => Err(mlua::Error::FromLuaConversionError {
            from: value.type_name(),
            to: "Vec3".into(),
            message: Some("expected Vec3 or {x, y, z}".into()),
        }),
    }
}

const EASE_NAMES: &[(&str, i32)] = &[
    ("Unset", 0),
    ("Linear", 1),
    ("InSine", 2),
    ("OutSine", 3),
    ("InOutSine", 4),
    ("InQuad", 5),
    ("OutQuad", 6),
    ("InOutQuad", 7),
    ("InCubic", 8),
    ("OutCubic", 9),
    ("InOutCubic", 10),
    ("InQuart", 11),
    ("OutQuart", 12),
    ("InOutQuart", 13),
    ("InQuint", 14),
    ("OutQuint", 15),
    ("InOutQuint", 16),
    ("InExpo", 17),
    ("OutExpo", 18),
    ("InOutExpo", 19),
    ("InCirc", 20),
    ("OutCirc", 21),
    ("InOutCirc", 22),
    ("InElastic", 23),
    ("OutElastic", 24),
    ("InOutElastic", 25),
    ("InBack", 26),
    ("OutBack", 27),
    ("InOutBack", 28),
    ("InBounce", 29),
    ("OutBounce", 30),
    ("InOutBounce", 31),
];

pub fn evaluate_ease(ease: i32, t: f64) -> f64 {
    use std::f64::consts::{FRAC_PI_2, PI};
    let t = t.clamp(0.0, 1.0);
    let bounce_out = |mut x: f64| -> f64 {
        let n1 = 7.5625;
        let d1 = 2.75;
        if x < 1.0 / d1 {
            n1 * x * x
        } else if x < 2.0 / d1 {
            x -= 1.5 / d1;
            n1 * x * x + 0.75
        } else if x < 2.5 / d1 {
            x -= 2.25 / d1;
            n1 * x * x + 0.9375
        } else {
            x -= 2.625 / d1;
            n1 * x * x + 0.984375
        }
    };
    let c1 = 1.70158;
    let c2 = c1 * 1.525;
    let c3 = c1 + 1.0;
    let c4 = (2.0 * PI) / 3.0;
    let c5 = (2.0 * PI) / 4.5;
    match ease {
        2 => 1.0 - (t * FRAC_PI_2).cos(),
        3 => (t * FRAC_PI_2).sin(),
        4 => -((PI * t).cos() - 1.0) / 2.0,
        5 => t * t,
        6 => 1.0 - (1.0 - t).powi(2),
        7 => {
            if t < 0.5 {
                2.0 * t * t
            } else {
                1.0 - (-2.0 * t + 2.0).powi(2) / 2.0
            }
        }
        8 => t.powi(3),
        9 => 1.0 - (1.0 - t).powi(3),
        10 => {
            if t < 0.5 {
                4.0 * t.powi(3)
            } else {
                1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
            }
        }
        11 => t.powi(4),
        12 => 1.0 - (1.0 - t).powi(4),
        13 => {
            if t < 0.5 {
                8.0 * t.powi(4)
            } else {
                1.0 - (-2.0 * t + 2.0).powi(4) / 2.0
            }
        }
        14 => t.powi(5),
        15 => 1.0 - (1.0 - t).powi(5),
        16 => {
            if t < 0.5 {
                16.0 * t.powi(5)
            } else {
                1.0 - (-2.0 * t + 2.0).powi(5) / 2.0
            }
        }
        17 => {
            if t == 0.0 {
                0.0
            } else {
                2.0_f64.powf(10.0 * t - 10.0)
            }
        }
        18 => {
            if t == 1.0 {
                1.0
            } else {
                1.0 - 2.0_f64.powf(-10.0 * t)
            }
        }
        19 => {
            if t == 0.0 {
                0.0
            } else if t == 1.0 {
                1.0
            } else if t < 0.5 {
                2.0_f64.powf(20.0 * t - 10.0) / 2.0
            } else {
                (2.0 - 2.0_f64.powf(-20.0 * t + 10.0)) / 2.0
            }
        }
        20 => 1.0 - (1.0 - t * t).sqrt(),
        21 => (1.0 - (t - 1.0).powi(2)).sqrt(),
        22 => {
            if t < 0.5 {
                (1.0 - (1.0 - (2.0 * t).powi(2)).sqrt()) / 2.0
            } else {
                ((1.0 - (-2.0 * t + 2.0).powi(2)).sqrt() + 1.0) / 2.0
            }
        }
        23 => {
            if t == 0.0 || t == 1.0 {
                t
            } else {
                -(2.0_f64.powf(10.0 * t - 10.0)) * ((t * 10.0 - 10.75) * c4).sin()
            }
        }
        24 => {
            if t == 0.0 || t == 1.0 {
                t
            } else {
                2.0_f64.powf(-10.0 * t) * ((t * 10.0 - 0.75) * c4).sin() + 1.0
            }
        }
        25 => {
            if t == 0.0 || t == 1.0 {
                t
            } else if t < 0.5 {
                -(2.0_f64.powf(20.0 * t - 10.0) * ((20.0 * t - 11.125) * c5).sin()) / 2.0
            } else {
                (2.0_f64.powf(-20.0 * t + 10.0) * ((20.0 * t - 11.125) * c5).sin()) / 2.0 + 1.0
            }
        }
        26 => c3 * t.powi(3) - c1 * t * t,
        27 => 1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2),
        28 => {
            if t < 0.5 {
                ((2.0 * t).powi(2) * ((c2 + 1.0) * 2.0 * t - c2)) / 2.0
            } else {
                ((2.0 * t - 2.0).powi(2) * ((c2 + 1.0) * (t * 2.0 - 2.0) + c2) + 2.0) / 2.0
            }
        }
        29 => 1.0 - bounce_out(1.0 - t),
        30 => bounce_out(t),
        31 => {
            if t < 0.5 {
                (1.0 - bounce_out(1.0 - 2.0 * t)) / 2.0
            } else {
                (1.0 + bounce_out(2.0 * t - 1.0)) / 2.0
            }
        }
        _ => t,
    }
}

pub fn register_math_and_util_globals(lua: &Lua) -> LuaResult<()> {
    let globals = lua.globals();

    // Ease enum
    let ease_table = lua.create_table()?;
    for &(name, id) in EASE_NAMES {
        ease_table.set(name, id)?;
    }
    globals.set("Ease", ease_table)?;

    // EaseManager
    let ease_mgr = lua.create_table()?;
    ease_mgr.set(
        "Evaluate",
        lua.create_function(|_, (ease, progress): (Value, f64)| {
            let id = match ease {
                Value::Integer(n) => n as i32,
                Value::Number(n) => n as i32,
                Value::String(s) => {
                    let name = s.to_str()?;
                    EASE_NAMES
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case(&name))
                        .map_or(1, |(_, v)| *v)
                }
                _ => 1,
            };
            Ok(evaluate_ease(id, progress))
        })?,
    )?;
    ease_mgr.set(
        "ParseEase",
        lua.create_function(|_, name: String| {
            let id = EASE_NAMES
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(&name))
                .map_or(0, |(_, v)| *v);
            Ok(id)
        })?,
    )?;
    ease_mgr.set(
        "GetEaseNames",
        lua.create_function(|lua, ()| {
            let list = lua.create_table()?;
            for (idx, &(name, _)) in EASE_NAMES.iter().enumerate() {
                list.set(idx + 1, name)?;
            }
            Ok(list)
        })?,
    )?;
    globals.set("EaseManager", ease_mgr)?;

    // Data constructors
    let data = lua.create_table()?;
    data.set(
        "Vec2",
        lua.create_function(|_, (x, y): (Option<f32>, Option<f32>)| {
            Ok(LuaVec2 {
                x: x.unwrap_or(0.0),
                y: y.unwrap_or(0.0),
            })
        })?,
    )?;
    data.set(
        "Vec3",
        lua.create_function(|_, (x, y, z): (Option<f32>, Option<f32>, Option<f32>)| {
            Ok(LuaVec3 {
                x: x.unwrap_or(0.0),
                y: y.unwrap_or(0.0),
                z: z.unwrap_or(0.0),
            })
        })?,
    )?;
    data.set(
        "Vec4",
        lua.create_function(
            |_, (x, y, z, w): (Option<f32>, Option<f32>, Option<f32>, Option<f32>)| {
                Ok(LuaVec4 {
                    x: x.unwrap_or(0.0),
                    y: y.unwrap_or(0.0),
                    z: z.unwrap_or(0.0),
                    w: w.unwrap_or(0.0),
                })
            },
        )?,
    )?;
    globals.set("Data", data)?;

    // Vec3 static helpers
    let vec3_static = lua.create_table()?;
    vec3_static.set(
        "Zero",
        LuaVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
    )?;
    vec3_static.set(
        "One",
        LuaVec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
    )?;
    vec3_static.set(
        "Lerp",
        lua.create_function(|_, (a, b, t): (Value, Value, f32)| {
            let a = extract_vec3(&a)?;
            let b = extract_vec3(&b)?;
            Ok(LuaVec3 {
                x: a[0] + (b[0] - a[0]) * t,
                y: a[1] + (b[1] - a[1]) * t,
                z: a[2] + (b[2] - a[2]) * t,
            })
        })?,
    )?;
    vec3_static.set(
        "Distance",
        lua.create_function(|_, (a, b): (Value, Value)| {
            let a = extract_vec3(&a)?;
            let b = extract_vec3(&b)?;
            let dx = a[0] - b[0];
            let dy = a[1] - b[1];
            let dz = a[2] - b[2];
            Ok((dx * dx + dy * dy + dz * dz).sqrt())
        })?,
    )?;
    globals.set("Vec3", vec3_static)?;

    // MathUtil
    let math_util = lua.create_table()?;
    math_util.set(
        "Lerp",
        lua.create_function(|_, (a, b, t): (f64, f64, f64)| Ok(a + (b - a) * t))?,
    )?;
    math_util.set(
        "InverseLerp",
        lua.create_function(|_, (a, b, value): (f64, f64, f64)| {
            if (b - a).abs() < f64::EPSILON {
                Ok(0.0)
            } else {
                Ok((value - a) / (b - a))
            }
        })?,
    )?;
    math_util.set(
        "Distance",
        lua.create_function(|_, (a, b): (Value, Value)| {
            if let (Ok(a), Ok(b)) = (extract_vec2(&a), extract_vec2(&b)) {
                Ok((a[0] - b[0]).hypot(a[1] - b[1]))
            } else {
                let a = extract_vec3(&a)?;
                let b = extract_vec3(&b)?;
                let dx = a[0] - b[0];
                let dy = a[1] - b[1];
                let dz = a[2] - b[2];
                Ok((dx * dx + dy * dy + dz * dz).sqrt())
            }
        })?,
    )?;
    globals.set("MathUtil", math_util)?;

    // Collection
    let collection = lua.create_table()?;
    collection.set(
        "Sum",
        lua.create_function(|_, table: Table| {
            let mut sum = 0.0;
            for pair in table.pairs::<Value, f64>() {
                sum += pair?.1;
            }
            Ok(sum)
        })?,
    )?;
    collection.set(
        "Average",
        lua.create_function(|_, table: Table| {
            let mut sum = 0.0;
            let mut count = 0usize;
            for pair in table.pairs::<Value, f64>() {
                sum += pair?.1;
                count += 1;
            }
            Ok(if count == 0 { 0.0 } else { sum / count as f64 })
        })?,
    )?;
    collection.set(
        "Min",
        lua.create_function(|_, table: Table| {
            let mut min = f64::INFINITY;
            for pair in table.pairs::<Value, f64>() {
                min = min.min(pair?.1);
            }
            Ok(if min.is_infinite() { 0.0 } else { min })
        })?,
    )?;
    collection.set(
        "Max",
        lua.create_function(|_, table: Table| {
            let mut max = f64::NEG_INFINITY;
            for pair in table.pairs::<Value, f64>() {
                max = max.max(pair?.1);
            }
            Ok(if max.is_infinite() { 0.0 } else { max })
        })?,
    )?;
    globals.set("Collection", collection)?;

    // Convert
    let convert = lua.create_table()?;
    convert.set(
        "ToInt32",
        lua.create_function(|_, value: String| {
            value
                .trim()
                .parse::<i32>()
                .map_err(|_| mlua::Error::RuntimeError(format!("无法转换为整数: {value}")))
        })?,
    )?;
    convert.set(
        "ToSingle",
        lua.create_function(|_, value: String| {
            value
                .trim()
                .parse::<f32>()
                .map_err(|_| mlua::Error::RuntimeError(format!("无法转换为浮点数: {value}")))
        })?,
    )?;
    globals.set("Convert", convert)?;

    // String utility
    let string_util = lua.create_table()?;
    string_util.set(
        "Split",
        lua.create_function(
            |lua, (s, sep, remove_empty): (String, String, Option<bool>)| {
                let remove_empty = remove_empty.unwrap_or(false);
                let out = lua.create_table()?;
                let mut idx = 1usize;
                for part in s.split(&sep) {
                    if !remove_empty || !part.is_empty() {
                        out.set(idx, part)?;
                        idx += 1;
                    }
                }
                Ok(out)
            },
        )?,
    )?;
    string_util.set(
        "StartsWith",
        lua.create_function(|_, (s, prefix): (String, String)| Ok(s.starts_with(&prefix)))?,
    )?;
    string_util.set(
        "EndsWith",
        lua.create_function(|_, (s, suffix): (String, String)| Ok(s.ends_with(&suffix)))?,
    )?;
    string_util.set(
        "Replace",
        lua.create_function(
            |_, (s, old, new): (String, String, String)| Ok(s.replace(&old, &new)),
        )?,
    )?;
    string_util.set(
        "Trim",
        lua.create_function(|_, s: String| Ok(s.trim().to_owned()))?,
    )?;
    string_util.set(
        "TrimStart",
        lua.create_function(|_, s: String| Ok(s.trim_start().to_owned()))?,
    )?;
    string_util.set(
        "TrimEnd",
        lua.create_function(|_, s: String| Ok(s.trim_end().to_owned()))?,
    )?;
    string_util.set(
        "Join",
        lua.create_function(|_, (sep, values): (String, Table)| {
            let mut items = Vec::new();
            for pair in values.sequence_values::<String>() {
                items.push(pair?);
            }
            Ok(items.join(&sep))
        })?,
    )?;
    globals.set("String", string_util)?;

    // Deterministic lightweight PRNG for Random.*
    let rng_state = std::rc::Rc::new(std::cell::Cell::new(0x9E37_79B9_7F4A_7C15_u64));
    let next_u64 = move |cell: &std::cell::Cell<u64>| -> u64 {
        let mut x = cell.get();
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        cell.set(x);
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    };
    let random = lua.create_table()?;
    {
        let state = rng_state.clone();
        random.set(
            "RandInt",
            lua.create_function(move |_, (min, max): (Option<i64>, Option<i64>)| {
                let raw = next_u64(&state);
                match (min, max) {
                    (Some(a), Some(b)) if b > a => {
                        let span = (b - a) as u64;
                        Ok(a + (raw % span) as i64)
                    }
                    (Some(a), Some(_)) => Ok(a),
                    _ => Ok((raw & 0x7FFF_FFFF) as i64),
                }
            })?,
        )?;
    }
    {
        let state = rng_state.clone();
        random.set(
            "RandFloat",
            lua.create_function(move |_, (a, b): (Option<f64>, Option<f64>)| {
                let unit = ((next_u64(&state) >> 11) as f64) * (1.0 / ((1u64 << 53) as f64));
                match (a, b) {
                    (Some(lo), Some(hi)) => Ok(lo + (hi - lo) * unit),
                    _ => Ok(unit),
                }
            })?,
        )?;
    }
    random.set(
        "RandF",
        lua.create_function(|_, seed: f64| {
            let v = (seed.sin() * 43758.5453123).fract().abs();
            Ok(v)
        })?,
    )?;
    globals.set("Random", random)?;

    Ok(())
}
