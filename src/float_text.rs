// Translated from GT4 Revisited src/gt4r/script/float_text.{h,cpp}
// Copyright (c) 2026 Matthew Pulsipher and the GT4 Revisited contributors (MIT, see ../LICENSE).

//! A float written as text the way the program's own printf writes one: the digits are taken off one by one against a
//! table of powers of ten, cut and never rounded, so the scripts' texts of numbers (`%f` of 0.5 is "0.499999") are the
//! original's.

use std::sync::OnceLock;

const ONE: usize = 324; // the table's index of 10^0
const FRACTION: u64 = (1u64 << 52) - 1; // a double's 52 fraction bits
const LEAD: u64 = 1u64 << 52; // the leading bit a normal double leaves out

fn bits_of(d: f64) -> u64 {
    d.to_bits()
}

/// The program's powers of ten: index i is 10^(i - 324). 10^k for k >= 0 is 10^(k-1) times 10 and 10^-k is 10^-(k-1)
/// divided by 10, each rounded to the nearest double, so most of them are not the nearest double to the power.
pub fn program_powers_of_ten() -> &'static [f64; 633] {
    static TABLE: OnceLock<[f64; 633]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = [0.0f64; 633];
        let mut p = 1.0f64; // each step rounded on its own (Rust's f64 arithmetic always is)
        t[ONE] = p;
        for k in 1..=308 {
            p *= 10.0;
            t[ONE + k] = p;
        }
        p = 1.0;
        for k in 1..=324 {
            p /= 10.0;
            t[ONE - k] = p;
        }
        t
    })
}

/// `spec` is the conversion before its letter ("%", "%.2", "%-8.3"): flags (- + space # 0), a width, a precision.
/// `conversion` is one of f F e E g G.
pub fn print_double(spec: &str, conversion: char, value: f64) -> String {
    let spec = spec.as_bytes();
    // The conversion: flags, then a width, then a point and a precision (none given: -1; a point alone: 0).
    let (mut left, mut plus, mut space, mut alt, mut zero) = (false, false, false, false, false);
    let mut i = if spec.is_empty() || spec[0] != b'%' { 0 } else { 1 };
    while i < spec.len() {
        match spec[i] {
            b'-' => left = true,
            b'+' => plus = true,
            b' ' => space = true,
            b'#' => alt = true,
            b'0' => zero = true,
            _ => break,
        }
        i += 1;
    }
    let mut width: i32 = 0;
    let mut precision: i32 = -1;
    while i < spec.len() && spec[i].is_ascii_digit() {
        width = width * 10 + (spec[i] - b'0') as i32;
        i += 1;
    }
    if i < spec.len() && spec[i] == b'.' {
        precision = 0;
        i += 1;
        while i < spec.len() && spec[i].is_ascii_digit() {
            precision = precision * 10 + (spec[i] - b'0') as i32;
            i += 1;
        }
    }

    // The style: 0 for a whole part, a point and the fraction; else the exponent's letter. %g decides below.
    let general = conversion == 'g' || conversion == 'G';
    let mut style: u8 = if conversion == 'e' || conversion == 'E' { conversion as u8 } else { 0 };
    if general {
        precision = if precision > 0 { precision } else { 1 };
    } else if precision < 0 {
        precision = 6;
    }

    let mut bits = bits_of(value);
    let mut sign: u8 = 0;
    if bits >> 63 != 0 {
        sign = b'-';
        bits &= !(1u64 << 63);
    } else if plus {
        sign = b'+';
    } else if space {
        sign = b' ';
    }

    // The power of ten the first digit stands for: the table's largest entry not above the value, by halving the table
    // (the doubles' bits compared as whole numbers). Zero: 10^0.
    let table = program_powers_of_ten();
    let mut exponent: i32 = 0;
    if bits != 0 {
        let (mut low, mut high, mut middle) = (0usize, table.len(), table.len() / 2);
        if bits != bits_of(table[middle]) {
            loop {
                if bits < bits_of(table[middle]) {
                    high = middle;
                } else {
                    low = middle;
                }
                middle = (low + high) >> 1;
                if bits == bits_of(table[middle]) || low == middle {
                    break;
                }
            }
        }
        exponent = middle as i32 - ONE as i32;
    }
    if general {
        style = if exponent < -4 || exponent >= precision { (conversion as u8) - 2 } else { 0 };
    }

    let mut point: i32 = 1;
    let mut digits: i32 = precision + 1;
    if style == 0 {
        exponent = exponent.max(0);
        point = exponent + 1;
        digits += exponent;
    }
    let first = exponent + ONE as i32;
    digits = digits.min(first);

    // The digits: each the times the power goes into what is left, the value and the powers kept as 53-bit whole numbers
    // with their binary exponents, so what is left stays exact.
    let mut rest = bits & FRACTION;
    let mut rest_exponent = (bits >> 52) as i32;
    if rest_exponent != 0 {
        rest |= LEAD;
    }
    let mut text: Vec<u8> = Vec::new();
    let mut kept: usize = 0; // the text up to the last digit that is not 0 (or up to the point)
    let mut index = first;
    for _ in 0..digits.max(0) {
        let power_bits = bits_of(table[index as usize]);
        let power_exponent = (power_bits >> 52) as i32;
        let power = (power_bits & FRACTION) | if power_exponent != 0 { LEAD } else { 0 };
        let mut digit = 0u8;
        let shift = rest_exponent - power_exponent;
        if shift >= 0 {
            rest <<= (shift & 63) as u32;
            rest_exponent -= shift;
            while rest >= power {
                rest -= power;
                digit += 1;
            }
            if rest != 0 && rest <= FRACTION {
                loop {
                    rest <<= 1;
                    rest_exponent -= 1;
                    if rest > FRACTION {
                        break;
                    }
                }
            }
        }
        if text.len() as i32 == point {
            kept = text.len();
            text.push(b'.');
        }
        text.push(b'0' + digit);
        if digit != 0 {
            kept = text.len();
        }
        index -= 1;
    }

    // Zeros after the digits: as many as fill the precision. The %g of an exponent keeps none.
    let mut zeros: i32 = 0;
    let mut exponent_width: i32 = 0;
    if style == 0 {
        if (precision != 0 || alt) && kept as i32 == point {
            kept = point as usize + 1;
        }
        zeros = exponent + precision + 2 - kept as i32;
    } else {
        if !general {
            zeros = precision + 2 - kept as i32;
        } else if alt && kept == 1 {
            kept = 2;
        }
        exponent_width = if ((exponent + 99) as u32) < 199 { 4 } else { 5 };
    }
    if text.len() < kept {
        text.resize(kept, b'.');
    }
    let length = (if sign != 0 { 1 } else { 0 }) + exponent_width + zeros + kept as i32;
    let pad = if length < width { (width - length) as usize } else { 0 };

    let mut out: Vec<u8> = Vec::new();
    if !zero && !left {
        out.resize(out.len() + pad, b' ');
    }
    if sign != 0 {
        out.push(sign);
    }
    if zero {
        out.resize(out.len() + pad, b'0');
    }
    out.extend_from_slice(&text[..kept]);
    if zeros > 0 {
        out.resize(out.len() + zeros as usize, b'0');
    }
    if style != 0 {
        let mut e = exponent;
        out.push(style);
        out.push(if e < 0 { b'-' } else { b'+' });
        if e < 0 {
            e = -e;
        }
        if e / 100 != 0 {
            out.push(b'0' + (e / 100) as u8);
        }
        e %= 100;
        out.push(b'0' + (e / 10) as u8);
        out.push(b'0' + (e % 10) as u8);
    }
    if !zero && left {
        out.resize(out.len() + pad, b' ');
    }
    String::from_utf8(out).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    // The original's own checks (tests/test_vm.cpp, the floats the scripts print).
    #[test]
    fn f_cuts_and_never_rounds() {
        assert_eq!(print_double("%", 'f', 0.5), "0.499999");
        assert_eq!(print_double("%", 'f', 1.0), "1.000000");
        assert_eq!(print_double("%", 'f', 0.1f32 as f64), "0.100000");
        assert_eq!(print_double("%.2", 'f', 1.25), "1.24");
        assert_eq!(print_double("%.1", 'f', 0.75), "0.7");
        assert_eq!(print_double("%.2", 'f', 1234.5677490234375), "1234.56");
        assert_eq!(print_double("%", 'f', -0.5), "-0.499999");
        assert_eq!(print_double("%", 'f', 0.0), "0.000000");
        assert_eq!(print_double("%", 'f', 100.0), "100.000000");
    }

    #[test]
    fn g_and_widths() {
        assert_eq!(print_double("%", 'g', 100.0), "1e+02");
        assert_eq!(print_double("%", 'g', 22.0), "2.2e+01");
        assert_eq!(print_double("%", 'g', 1.5), "1.4");
        assert_eq!(print_double("%", 'g', 0.004999999888241291), "0.0");
        assert_eq!(print_double("%", 'g', 0.125), "0.1");
        assert_eq!(print_double("%8.2", 'f', 2.5), "    2.49");
        assert_eq!(print_double("%-8.2", 'f', 2.5), "2.49    ");
        assert_eq!(print_double("%08.2", 'f', -2.5), "-0002.49");
    }

    #[test]
    fn the_table_is_ten_steps_each_rounded() {
        let t = program_powers_of_ten();
        assert_eq!(t[ONE], 1.0);
        assert_eq!(t[ONE + 2], 100.0);
        assert_eq!(t[ONE - 1], 0.1);
    }
}

/// C's `%.<precision>g` (what the menu's own code writes numbers with, not the program's printf above): the shorter of the fixed and
/// the exponent forms, trailing zeros dropped.
pub fn c_g(v: f64, precision: usize) -> String {
    if v.is_nan() {
        return "nan".into();
    }
    if v.is_infinite() {
        return if v < 0.0 { "-inf".into() } else { "inf".into() };
    }
    if v == 0.0 {
        return if v.is_sign_negative() { "-0".into() } else { "0".into() };
    }
    let p = precision.max(1);
    let sci = format!("{v:.*e}", p - 1);
    let (mantissa, exp) = sci.split_once('e').expect("an exponent");
    let x: i32 = exp.parse().expect("an exponent");
    let strip = |s: &str| -> String {
        if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s.to_string() }
    };
    if x < -4 || x >= p as i32 {
        format!("{}e{}{:02}", strip(mantissa), if x < 0 { '-' } else { '+' }, x.abs())
    } else {
        strip(&format!("{:.*}", (p as i32 - 1 - x) as usize, v))
    }
}

#[cfg(test)]
mod c_g_tests {
    use super::c_g;

    #[test]
    fn c_g_as_the_c_library() {
        assert_eq!(c_g(0.0, 6), "0");
        assert_eq!(c_g(0.3f32 as f64, 9), "0.300000012");
        assert_eq!(c_g(0.3f32 as f64, 6), "0.3");
        assert_eq!(c_g(1.5, 6), "1.5");
        assert_eq!(c_g(100000.0, 6), "100000");
        assert_eq!(c_g(1000000.0, 6), "1e+06");
        assert_eq!(c_g(1234567.0, 6), "1.23457e+06");
        assert_eq!(c_g(0.0001, 6), "0.0001");
        assert_eq!(c_g(0.00001, 6), "1e-05");
        assert_eq!(c_g(-2.5, 9), "-2.5");
        assert_eq!(c_g(1e9, 9), "1e+09");
        assert_eq!(c_g(123456789.0, 9), "123456789");
    }
}
