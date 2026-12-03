/// The shipped Mono runtime formats Single through a seven-significant-digit
/// decimal buffer, then rounds the buffer again for fixed-precision output.
struct SingleDigits {
    significand: u32,
    exponent: i32,
    negative: bool,
}

impl SingleDigits {
    fn from_finite(value: f32) -> Self {
        if value == 0.0 {
            return Self {
                significand: 0,
                exponent: 0,
                negative: false,
            };
        }

        // A Single is exact in f64 and has a binary denominator of at most 2^149.
        // Printing the exact decimal digits avoids rounding the eighth digit
        // before it is used to round the first seven.
        let exact = format!("{:.149e}", f64::from(value.abs()));
        let (mantissa, exponent) = exact.split_once('e').expect("scientific number");
        let mut exponent = exponent.parse::<i32>().expect("scientific exponent");
        let mut digits = mantissa.bytes().filter(u8::is_ascii_digit);
        let mut significand = digits
            .by_ref()
            .take(7)
            .fold(0u32, |value, digit| value * 10 + u32::from(digit - b'0'));
        if digits.next().is_some_and(|digit| digit >= b'5') {
            significand += 1;
        }
        if significand == 10_000_000 {
            significand /= 10;
            exponent += 1;
        }
        Self {
            significand,
            exponent,
            negative: value.is_sign_negative(),
        }
    }

    fn fixed_two_places(&self) -> String {
        if self.significand == 0 {
            return "0.00".to_owned();
        }
        let shift = self.exponent - 4;
        let mut cents = if shift >= 0 {
            let mut cents = self.significand.to_string();
            cents.extend(std::iter::repeat_n('0', shift as usize));
            cents
        } else if shift >= -7 {
            let divisor = 10u32.pow(shift.unsigned_abs());
            let rounded = (self.significand + divisor / 2) / divisor;
            if rounded == 0 {
                return "0.00".to_owned();
            }
            format!("{rounded:03}")
        } else {
            return "0.00".to_owned();
        };
        cents.insert(cents.len() - 2, '.');
        if self.negative {
            cents.insert(0, '-');
        }
        cents
    }

    fn general(&self) -> String {
        if self.significand == 0 {
            return "0".to_owned();
        }
        let mut digits = self.significand.to_string();
        digits.truncate(digits.trim_end_matches('0').len());
        let exponent = self.exponent;
        let mut result = if !(-4..7).contains(&exponent) {
            if digits.len() > 1 {
                digits.insert(1, '.');
            }
            let sign = if exponent < 0 { '-' } else { '+' };
            format!("{digits}E{sign}{:02}", exponent.unsigned_abs())
        } else if exponent < 0 {
            let mut result = String::from("0.");
            result.extend(std::iter::repeat_n('0', (-exponent - 1) as usize));
            result.push_str(&digits);
            result
        } else {
            let point = (exponent + 1) as usize;
            if point < digits.len() {
                digits.insert(point, '.');
            } else {
                digits.extend(std::iter::repeat_n('0', point - digits.len()));
            }
            digits
        };
        if self.negative {
            result.insert(0, '-');
        }
        result
    }
}

pub(crate) fn fixed(value: f32) -> String {
    SingleDigits::from_finite(value).fixed_two_places()
}

pub(crate) fn general(value: f32) -> String {
    if value.is_infinite() {
        return "Infinity".to_owned();
    }
    SingleDigits::from_finite(value).general()
}
