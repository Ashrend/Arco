use std::borrow::Cow;

/// The reference reader detects Unicode BOMs and defaults to UTF-8.
pub(crate) fn read(bytes: &[u8]) -> Cow<'_, str> {
    for (marker, width, little_endian) in [
        (&b"\xff\xfe\x00\x00"[..], 4, true),
        (&b"\x00\x00\xfe\xff"[..], 4, false),
        (&b"\xff\xfe"[..], 2, true),
        (&b"\xfe\xff"[..], 2, false),
    ] {
        if let Some(bytes) = bytes.strip_prefix(marker) {
            return Cow::Owned(match width {
                2 => read_utf16(bytes, little_endian),
                _ => read_utf32(bytes, little_endian),
            });
        }
    }
    String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
}

fn read_utf16(bytes: &[u8], little_endian: bool) -> String {
    let (units, trailing) = bytes.as_chunks::<2>();
    let code_units = units.iter().map(|&unit| {
        if little_endian {
            u16::from_le_bytes(unit)
        } else {
            u16::from_be_bytes(unit)
        }
    });
    let mut text: String = char::decode_utf16(code_units)
        .map(|character| character.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect();
    if !trailing.is_empty() {
        text.push(char::REPLACEMENT_CHARACTER);
    }
    text
}

fn read_utf32(bytes: &[u8], little_endian: bool) -> String {
    let (units, trailing) = bytes.as_chunks::<4>();
    let mut text: String = units
        .iter()
        .map(|&unit| {
            let code_point = if little_endian {
                u32::from_le_bytes(unit)
            } else {
                u32::from_be_bytes(unit)
            };
            char::from_u32(code_point).unwrap_or(char::REPLACEMENT_CHARACTER)
        })
        .collect();
    if !trailing.is_empty() {
        text.push(char::REPLACEMENT_CHARACTER);
    }
    text
}

pub(crate) fn trim_number_input(input: &str) -> &str {
    // Invariant NumberStyles uses ASCII whitespace and permits trailing NULs.
    input
        .trim_end_matches('\0')
        .trim_matches(|character| matches!(character, ' ' | '\u{9}'..='\u{d}'))
}

pub(crate) fn parse_single(input: &str) -> Option<f32> {
    match input {
        "Infinity" => return Some(f32::INFINITY),
        "-Infinity" => return Some(f32::NEG_INFINITY),
        "NaN" => return Some(f32::NAN),
        _ => {}
    }
    // Mono parses a decimal through Double before narrowing it to Single.
    let value: f64 = input.parse().ok()?;
    let single = value as f32;
    if !single.is_finite() {
        return None;
    }
    if value == 0.0 {
        let significand = input.split(['e', 'E']).next().unwrap_or(input);
        if !significand.bytes().any(|byte| matches!(byte, b'1'..=b'9')) {
            return Some(0.0);
        }
    }
    Some(single)
}
