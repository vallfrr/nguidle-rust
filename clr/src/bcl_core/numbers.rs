use super::*;
use std::io::Write;

pub(super) fn lookup(key: &str) -> Option<NativeFn> {
    let function: NativeFn = match key {
        // ---------------------------------------------------------- numbers -> string
        "System.Int32::ToString" | "System.Int64::ToString" | "System.Single::ToString" | "System.Double::ToString"
        | "System.Boolean::ToString" | "System.Byte::ToString" | "System.UInt64::ToString" | "System.UInt32::ToString"
        | "System.Char::ToString" | "System.Int16::ToString" | "System.Enum::ToString"
        | "System.Decimal::ToString" => |vm, a| {
            let v = rv(vm, &a[0]);
            if let (Value::I32(c), true) = (&v, a.is_empty()) { let _ = c; }
            if let Value::I32(i) = &v {
                // bool -> True/False not distinguishable here: handled by the method type
                let _ = i;
            }
            tostring_fn(vm, a)
        },
        "System.Int32::Parse" => |vm, a| Ok(Value::I32(parse_integer::<i32>(vm, &a[0])?)),
        "System.Int64::Parse" => |vm, a| Ok(Value::I64(parse_integer::<i64>(vm, &a[0])?)),
        "System.Int16::Parse" => |vm, a| Ok(Value::I32(parse_integer::<i16>(vm, &a[0])? as i32)),
        "System.Byte::Parse" => |vm, a| Ok(Value::I32(parse_integer::<u8>(vm, &a[0])? as i32)),
        "System.UInt32::Parse" => |vm, a| Ok(Value::I32(parse_integer::<u32>(vm, &a[0])? as i32)),
        "System.UInt64::Parse" => |vm, a| Ok(Value::I64(parse_integer::<u64>(vm, &a[0])? as i64)),
        "System.Single::Parse" => |vm, a| parse_float(vm, &a[0], true),
        "System.Double::Parse" => |vm, a| parse_float(vm, &a[0], false),
        "System.Single::IsNaN" | "System.Double::IsNaN" => |_vm, a| Ok(Value::bool(a[0].as_f64().is_nan())),
        "System.Single::IsInfinity" | "System.Double::IsInfinity" => |_vm, a| Ok(Value::bool(a[0].as_f64().is_infinite())),
        "System.Double::IsPositiveInfinity" => |_vm, a| Ok(Value::bool(a[0].as_f64() == f64::INFINITY)),
        "System.Double::IsNegativeInfinity" => |_vm, a| Ok(Value::bool(a[0].as_f64() == f64::NEG_INFINITY)),
        "System.Convert::ToInt32" => |vm, a| Ok(Value::I32(match &a[0] {
            Value::Str(_) => parse_integer::<i32>(vm, &a[0])?,
            Value::F32(_) | Value::F64(_) => rounded_integer(vm, a[0].as_f64(), 2_147_483_648.0)? as i32,
            Value::I64(v) => match i32::try_from(*v) { Ok(x) => x, Err(_) => return integer_overflow(vm) },
            v => v.as_i32(),
        })),
        "System.Convert::ToInt64" => |vm, a| Ok(Value::I64(match &a[0] {
            Value::Str(_) => parse_integer::<i64>(vm, &a[0])?,
            Value::F32(_) | Value::F64(_) => rounded_integer(vm, a[0].as_f64(), 9_223_372_036_854_775_808.0)?,
            v => v.as_i64(),
        })),
        "System.Convert::ToDouble" => |vm, a| match &a[0] {
            Value::Str(_) => parse_float(vm, &a[0], false),
            v => Ok(Value::F64(v.as_f64())),
        },
        "System.Convert::ToBase64String" => |vm, a| {
            let b = bytes_of_value(vm, &a[0])?;
            Ok(Value::str(&b64_enc(&b)))
        },
        "System.Convert::FromBase64String" => |vm, a| {
            Ok(byte_array(vm, b64_dec(&st(&a[0]))))
        },
        // The game only constructs Decimal from Int64. Keep that value exact through Floor.
        "System.Decimal::op_Implicit" => |vm, a| {
            let Value::I64(value) = a[0] else {
                return vm.throw("System.NotImplementedException", "Unsupported conversion to System.Decimal.");
            };
            let ty = vm.type_id("System.Decimal");
            Ok(Value::Struct(Box::new(Struct { ty, f: vec![Value::I64(value)] })))
        },
        "System.Decimal::op_Explicit" => |vm, a| {
            let value = rv(vm, &a[0]);
            if is_integral_decimal(vm, &value) {
                if let Value::Struct(s) = value {
                    return Ok(s.f[0].clone());
                }
            }
            vm.throw("System.NotImplementedException", "Unsupported conversion from System.Decimal.")
        },
        // ---------------------------------------------------------- Math
        "System.Math::Min" => |_vm, a| Ok(math_extreme(a, true, false)),
        "System.Math::Max" => |_vm, a| Ok(math_extreme(a, false, false)),
        "UnityEngine.Mathf::Min" => |vm, a| mathf_extreme(vm, a, true),
        "UnityEngine.Mathf::Max" => |vm, a| mathf_extreme(vm, a, false),
        "System.Math::Abs" | "UnityEngine.Mathf::Abs" => |vm, a| Ok(match &a[0] {
            Value::I32(x) => match x.checked_abs() { Some(v) => Value::I32(v), None => return integer_overflow(vm) },
            Value::I64(x) => match x.checked_abs() { Some(v) => Value::I64(v), None => return integer_overflow(vm) },
            Value::F32(x) => Value::F32(x.abs()),
            v => Value::F64(v.as_f64().abs()),
        }),
        "System.Math::Floor" => |vm, a| {
            let value = rv(vm, &a[0]);
            if is_integral_decimal(vm, &value) {
                return Ok(value);
            }
            Ok(Value::F64(value.as_f64().floor()))
        },
        "System.Math::Ceiling" => |_vm, a| Ok(Value::F64(a[0].as_f64().ceil())),
        "System.Math::Round" => |vm, a| {
            let value = a[0].as_f64();
            let Some(digits) = a.get(1).map(Value::as_i32) else {
                return Ok(Value::F64(value.round_ties_even()));
            };
            if !(0..=15).contains(&digits) {
                return vm.throw("System.ArgumentOutOfRangeException", "Rounding digits must be between 0 and 15.");
            }
            if value.abs() >= 1e16 || !value.is_finite() {
                return Ok(Value::F64(value));
            }
            let scale = 10_f64.powi(digits);
            Ok(Value::F64((value * scale).round_ties_even() / scale))
        },
        "System.Math::Sqrt" => |_vm, a| Ok(Value::F64(a[0].as_f64().sqrt())),
        "System.Math::Pow" => |_vm, a| Ok(Value::F64(mono_pow(a[0].as_f64(), a[1].as_f64()))),
        "System.Math::Log" => |_vm, a| Ok(Value::F64(if a.len() > 1 {
            mono_log(a[0].as_f64(), a[1].as_f64())
        } else {
            a[0].as_f64().ln()
        })),
        "System.Math::Log10" => |_vm, a| Ok(Value::F64(a[0].as_f64().log10())),
        "UnityEngine.Mathf::Floor" => |_vm, a| Ok(Value::F32(a[0].as_f32().floor())),
        "UnityEngine.Mathf::Ceil" => |_vm, a| Ok(Value::F32(a[0].as_f32().ceil())),
        "UnityEngine.Mathf::FloorToInt" => |_vm, a| Ok(Value::I32(mono_float_to_i32(f64::from(a[0].as_f32()).floor()))),
        "UnityEngine.Mathf::CeilToInt" => |_vm, a| Ok(Value::I32(mono_float_to_i32(a[0].as_f64().ceil()))),
        "UnityEngine.Mathf::Sqrt" => |_vm, a| Ok(Value::F32(a[0].as_f32().sqrt())),
        "UnityEngine.Mathf::Pow" => |_vm, a| Ok(Value::F32(mono_pow(a[0].as_f64(), a[1].as_f64()) as f32)),
        "UnityEngine.Mathf::Log10" => |_vm, a| Ok(Value::F32(a[0].as_f64().log10() as f32)),
        "UnityEngine.Mathf::Repeat" => |_vm, a| {
            let (t, l) = (a[0].as_f32(), a[1].as_f32());
            // Mathf.Floor receives a Single, but Mono retains the following intermediate product as a Double.
            let wrapped = f64::from(t) - f64::from((t / l).floor()) * f64::from(l);
            Ok(Value::F32(mathf_clamp(wrapped as f32, 0.0, l)))
        },
        "UnityEngine.Mathf::Clamp" => |_vm, a| Ok(match (&a[0], &a[1], &a[2]) {
            (Value::I32(x), Value::I32(lo), Value::I32(hi)) => Value::I32(mathf_clamp(*x, *lo, *hi)),
            _ => Value::F32(mathf_clamp(a[0].as_f32(), a[1].as_f32(), a[2].as_f32())),
        }),
        _ => return None,
    };
    Some(function)
}

fn mono_pow(a: f64, b: f64) -> f64 {
    // The original Mono runtime uses legacy exceptional-value semantics for Pow.
    if a.is_nan() || b.is_nan() || (a == -1.0 && b.is_infinite()) {
        return f64::NAN;
    }
    let base = if a == 0.0 || (a.is_infinite() && b < 0.0) { a.abs() } else { a };
    base.powf(b)
}
fn mono_log(a: f64, b: f64) -> f64 {
    if b == 1.0 || (a != 1.0 && (b == 0.0 || b == f64::INFINITY)) {
        return f64::NAN;
    }
    a.ln() / b.ln()
}
/// `conv.i4` from a float, like x86-64 (cvttsd2si): NaN / out of range -> `i32::MIN`.
fn mono_float_to_i32(x: f64) -> i32 {
    if x.is_nan() || x >= 2_147_483_648.0 || x <= -2_147_483_649.0 {
        i32::MIN
    } else {
        x as i32
    }
}

/// A number as the original runtime writes it: Mono's `NumberFormatter` first reduces a float to 15 significant digits
/// (7 for a `float`), then rounds these decimal digits, halves away from zero. 0.125 gives 0.13, not 0.12, and
/// 123,456,789,012,345,678 gives 123,456,789,012,346,000.
struct Digits {
    neg: bool,
    /// ASCII; the first `len` count, without zeros at the end (none for zero). On the stack: a page writes 60 numbers a frame.
    digits: [u8; 24],
    len: usize,
    /// how many of the digits are before the decimal point (negative: zeros after it)
    point: i32,
}

impl Digits {
    fn trim(&mut self) {
        while self.len > 0 && self.digits[self.len - 1] == b'0' {
            self.len -= 1;
        }
        if self.len == 0 {
            (self.neg, self.point) = (false, 1);
        }
    }

    fn float(x: f64, precision: usize) -> Digits {
        let whole = x.abs();
        if whole < 1e15 && whole.fract() == 0.0 {
            let mut d = Digits::int(whole as i64);
            d.neg = x < 0.0 && d.len > 0;
            d.round(precision as i32);
            return d;
        }
        // 17 digits first, like the original: d.dddddddddddddddde-ddd
        let mut digits = [0; 24];
        let mut free = &mut digits[..];
        let _ = write!(free, "{whole:.16e}");
        let used = 24 - free.len();
        let exponent = std::str::from_utf8(&digits[19..used]).ok().and_then(|e| e.parse::<i32>().ok()).unwrap_or(0);
        digits.copy_within(2..18, 1);
        let mut d = Digits { neg: x < 0.0, digits, len: 17, point: exponent + 1 };
        d.trim();
        d.round(precision as i32);
        d
    }

    fn int(i: i64) -> Digits {
        let mut digits = [0; 24];
        let mut free = &mut digits[..];
        let _ = write!(free, "{}", i.unsigned_abs());
        let len = 24 - free.len();
        let mut d = Digits { neg: i < 0, digits, len, point: len as i32 };
        d.trim();
        d
    }

    /// Keeps the first `keep` digits.
    fn round(&mut self, keep: i32) {
        if keep >= self.len as i32 {
            return;
        }
        let up = keep >= 0 && self.digits[keep as usize] >= b'5';
        self.len = keep.max(0) as usize;
        if up {
            while self.len > 0 && self.digits[self.len - 1] == b'9' {
                self.len -= 1;
            }
            if self.len > 0 {
                self.digits[self.len - 1] += 1;
            } else {
                (self.digits[0], self.len) = (b'1', 1);
                self.point += 1;
            }
        }
        self.trim();
    }

    fn round_decimals(&mut self, decimals: usize) {
        self.round(self.point + decimals as i32);
    }

    fn digit(&self, i: i32) -> char {
        if (0..self.len as i32).contains(&i) { self.digits[i as usize] as char } else { '0' }
    }

    fn sign(&self) -> &'static str {
        if self.neg { "-" } else { "" }
    }

    /// The rounded number, with at least `int_min` digits before the point and exactly `decimals` after it.
    fn plain(&self, int_min: i32, decimals: i32, grouped: bool) -> String {
        let mut out = String::with_capacity(32);
        out.push_str(self.sign());
        let whole = if self.len == 0 { 0 } else { self.point.max(0) };
        for left in (0..whole.max(int_min)).rev() {
            out.push(if left < whole { self.digit(whole - 1 - left) } else { '0' });
            if grouped && left > 0 && left % 3 == 0 {
                out.push(',');
            }
        }
        if decimals > 0 {
            out.push('.');
            out.extend((0..decimals).map(|i| self.digit(self.point + i)));
        }
        out
    }

    fn decimals(&self) -> i32 {
        (self.len as i32 - self.point).max(0)
    }

    fn fixed(mut self, decimals: usize, grouped: bool) -> String {
        self.round_decimals(decimals);
        self.plain(1, decimals as i32, grouped)
    }

    fn exponential(&self, decimals: usize, exponent_digits: usize) -> String {
        let exponent = self.point - 1;
        let dot = if decimals > 0 { "." } else { "" };
        let rest: String = (1..=decimals as i32).map(|i| self.digit(i)).collect();
        let sign = if exponent < 0 { '-' } else { '+' };
        format!("{}{}{dot}{rest}E{sign}{:0exponent_digits$}", self.sign(), self.digit(0), exponent.abs())
    }

    fn general(mut self, precision: usize) -> String {
        self.round(precision as i32);
        if self.point > precision as i32 || self.point <= -4 {
            return self.exponential(self.len.saturating_sub(1), 2);
        }
        self.plain(1, self.decimals(), false)
    }

    /// `###,##0.##`: `0` always writes its digit, `#` only when there is one.
    fn custom(mut self, pattern: &str) -> String {
        let (int_pattern, frac_pattern) = pattern.split_once('.').unwrap_or((pattern, ""));
        let places = |text: &str| text.bytes().filter(|c| matches!(c, b'0' | b'#')).count();
        // the first `0` asks for every digit after it, the last decimal `0` for every one before it
        let int_min = int_pattern.find('0').map_or(0, |first| places(&int_pattern[first..]));
        let frac_min = frac_pattern.rfind('0').map_or(0, |last| places(&frac_pattern[..=last]));
        self.round_decimals(places(frac_pattern));
        self.plain(int_min as i32, self.decimals().max(frac_min as i32), int_pattern.contains(','))
    }

    /// Formats F, N, E and the custom ones, the same for every number.
    fn format(self, fmt: &str) -> String {
        match standard(fmt) {
            Some(('F', precision)) => self.fixed(precision.unwrap_or(2), false),
            Some(('N', precision)) => self.fixed(precision.unwrap_or(2), true),
            Some(('E', precision)) => {
                let (mut d, precision) = (self, precision.unwrap_or(6));
                d.round(precision as i32 + 1);
                d.exponential(precision, 3)
            }
            _ => self.custom(fmt),
        }
    }
}

/// A standard format: one letter and a number of digits.
fn standard(fmt: &str) -> Option<(char, Option<usize>)> {
    let letter = fmt.chars().next().filter(char::is_ascii_alphabetic)?;
    let digits = &fmt[1..];
    digits.bytes().all(|c| c.is_ascii_digit()).then(|| (letter.to_ascii_uppercase(), digits.parse().ok()))
}

/// A `double` (`precision` 15) or a `float` (7).
pub(super) fn float_text(x: f64, precision: usize, fmt: &str) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    let wide = |asked: usize| asked.clamp(precision, precision + 2);
    match standard(fmt) {
        _ if fmt.is_empty() => Digits::float(x, precision).general(precision),
        Some(('G', asked)) => {
            let asked = asked.filter(|p| *p > 0).unwrap_or(precision);
            Digits::float(x, wide(asked)).general(asked)
        }
        Some(('E', Some(asked))) => Digits::float(x, wide(asked + 1)).format(fmt),
        _ => Digits::float(x, precision).format(fmt),
    }
}

pub(super) fn int_text(i: i64, fmt: &str) -> String {
    match standard(fmt) {
        _ if fmt.is_empty() => i.to_string(),
        Some(('X', width)) => {
            let text = if fmt.starts_with('x') { format!("{i:x}") } else { format!("{i:X}") };
            format!("{:0>1$}", text, width.unwrap_or(1))
        }
        Some(('D', width)) => format!("{}{:02$}", if i < 0 { "-" } else { "" }, i.unsigned_abs(), width.unwrap_or(1)),
        Some(('G', None | Some(0))) => i.to_string(),
        Some(('G', Some(precision))) => Digits::int(i).general(precision),
        _ => Digits::int(i).format(fmt),
    }
}

#[cfg(test)]
mod tests {
    use super::{float_text, int_text, mono_float_to_i32, mono_log, mono_pow};

    /// Texts written by the `NumberFormatter` of the game's own Mono library.
    #[test]
    fn numbers_are_written_like_the_original() {
        let double = |x, fmt| float_text(x, 15, fmt);
        for (x, fmt, text) in [
            (0.125, "#0.##", "0.13"), (1.005, "#0.00", "1.01"), (-0.004, "#0.##", "0"), (-0.0, "", "0"),
            (123_456_789_012_345_678.0, "###,##0", "123,456,789,012,346,000"), (0.0, "###,###", ""), (0.5, "###.#", ".5"),
            (0.0001, "", "0.0001"), (0.000_012_34, "", "1.234E-05"), (1e15, "", "1E+15"), (1e14, "", "100000000000000"),
            (999_999.5, "###,##0", "1,000,000"), (1234.5, "E3", "1.235E+003"), (0.05, "##.0#", ".05"), (-1.5, "n0", "-2"),
        ] {
            assert_eq!(double(x, fmt), text, "{x} {fmt}");
        }
        assert_eq!(float_text(f64::from(1_234_567.9_f32), 7, "###,##0.##"), "1,234,568");
        assert_eq!(float_text(f64::from(0.1_f32), 7, ""), "0.1");
        assert_eq!(int_text(9_007_199_254_740_993, "###,##0"), "9,007,199,254,740,993");
        assert_eq!(int_text(-7, "00"), "-07");
        assert_eq!((int_text(10, "x2"), int_text(10, "X2")), ("0a".into(), "0A".into()));
    }

    /// NGU_FORMAT_VECTORS: lines "type, format, value, text" written by the original library.
    #[test]
    #[ignore = "needs a file of texts written by the original library"]
    fn numbers_against_a_file_of_the_original() {
        let text = std::fs::read_to_string(std::env::var("NGU_FORMAT_VECTORS").unwrap()).unwrap();
        let (mut wrong, mut all) = (0, 0);
        for line in text.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            let bits: i64 = f[2].parse().unwrap();
            let ours = match f[0] {
                "l" => int_text(bits, f[1]),
                "f" => float_text(f64::from_bits(bits as u64), 7, f[1]),
                _ => float_text(f64::from_bits(bits as u64), 15, f[1]),
            };
            all += 1;
            if ours != f[3] {
                wrong += 1;
                if wrong <= 40 { println!("{} [{}] {:e} / {bits}: original {:?}, ours {ours:?}", f[0], f[1], f64::from_bits(bits as u64), f[3]); }
            }
        }
        assert_eq!(wrong, 0, "of {all}");
    }

    #[test]
    fn mono_math_exceptional_values() {
        assert!(mono_pow(f64::NAN, 0.0).is_nan());
        assert!(mono_pow(-1.0, f64::INFINITY).is_nan());
        assert!(!mono_pow(-0.0, 3.0).is_sign_negative());
        assert!(!mono_pow(f64::NEG_INFINITY, -3.0).is_sign_negative());
        assert_eq!(mono_pow(2.0, 3.0), 8.0);
        assert!(mono_log(2.0, 1.0).is_nan());
        assert!(mono_log(2.0, 0.0).is_nan());
        assert!(mono_log(2.0, f64::INFINITY).is_nan());
        assert_eq!(mono_log(8.0, 2.0), 3.0);
    }

    #[test]
    fn mono_unchecked_float_conversion() {
        assert_eq!(mono_float_to_i32(2_147_483_647.9), i32::MAX);
        assert_eq!(mono_float_to_i32(2_147_483_648.0), i32::MIN);
        assert_eq!(mono_float_to_i32(-2_147_483_649.0), i32::MIN);
        assert_eq!(mono_float_to_i32(f64::NAN), i32::MIN);
        assert_eq!(mono_float_to_i32(f64::INFINITY), i32::MIN);
        assert_eq!(mono_float_to_i32(-3.9), -3);
    }
}
