// Translated from GT3 Revisited engine/gt3r/src/base/ee_float.{h,cpp}
// Copyright (c) 2026 Matthew Pulsipher and the GT3 Revisited contributors (MIT, see ../LICENSE).

//! PS2 single-precision arithmetic (the EE's FPU and VU0), for code that must reproduce the original game's float results
//! bit for bit.
//!
//! The PS2 FPUs are not IEEE 754:
//!  - no denormals: an input with exponent 0 reads as (signed) zero, a result below the smallest normal flushes to signed
//!    zero (underflow flag);
//!  - no Inf/NaN: exponent 255 is an ordinary exponent, so the largest value is 0x7FFFFFFF ~ 3.4e38 * 2; a result above it
//!    clamps to +-max (overflow);
//!  - add/sub round toward zero ("chop"). The adder aligns the smaller operand without a sticky bit: bits below one guard
//!    bit are dropped and an operand 25+ binary orders smaller is ignored (PCSX2's accurate model);
//!  - mul is the EE's multiplier: radix-4 Booth partial products summed by a tree of 4:2 compressors whose carry out of the
//!    low 16 columns is lost, so a product is the chopped one or, now and then, one below it;
//!  - div and sqrt are the EE's divider: a radix-2 SRT recurrence on a carry-save remainder, 25 digits and no correction, so
//!    a result is the chopped one or one above it (never above an exact one); rsqrt divides by the square root;
//!  - division by zero gives +-max (sign = xor of signs), sqrt/rsqrt use |x|.
//!
//! Two layers: functions on raw bit patterns, and [`F`], a value with those rules as operators, for ports that keep the
//! original's order of operations: `(b - a) * F::new(0.5)` is a subtraction then a multiplication, each chopped.

use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Round {
    Chop,
    Nearest,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    pub overflow: bool,
    pub underflow: bool,
    pub divzero: bool,
    pub invalid: bool,
}

pub const MAX_POS: u32 = 0x7FFF_FFFF;
pub const MAX_NEG: u32 = 0xFFFF_FFFF;

/// Exact value of a PS2 float (exponent 0 -> +-0, exponent 255 is normal).
pub fn to_double(bits: u32) -> f64 {
    let e = (bits >> 23) & 0xFF;
    let sign = ((bits & 0x8000_0000) as u64) << 32;
    if e == 0 {
        return f64::from_bits(sign);
    }
    f64::from_bits(sign | (((e + (1023 - 127)) as u64) << 52) | (((bits & 0x7F_FFFF) as u64) << 29))
}

/// Rounds and clamps a double into a PS2 float.
pub fn from_double(v: f64, r: Round, mut f: Option<&mut Flags>) -> u32 {
    let b = v.to_bits();
    let sign = ((b >> 32) as u32) & 0x8000_0000;
    let mut de = ((b >> 52) & 0x7FF) as i32;
    if de == 0x7FF {
        if b & 0xF_FFFF_FFFF_FFFF != 0 {
            // NaN
            if let Some(f) = f.as_mut() {
                f.invalid = true;
            }
            return MAX_POS;
        }
        if let Some(f) = f.as_mut() {
            f.overflow = true;
        }
        return sign | 0x7FFF_FFFF;
    }
    if de == 0 {
        // zero, or a double denormal: far below the smallest PS2 normal
        if (b << 1) != 0
            && let Some(f) = f.as_mut()
        {
            f.underflow = true;
        }
        return sign;
    }
    let m = b & 0xF_FFFF_FFFF_FFFF;
    let mut top = (m >> 29) as u32;
    if r == Round::Nearest {
        // ties to even
        let rest = m & ((1u64 << 29) - 1);
        let half = 1u64 << 28;
        if rest > half || (rest == half && (top & 1) != 0) {
            top += 1;
            if top == 0x80_0000 {
                top = 0;
                de += 1;
            }
        }
    }
    let field = de - 1023 + 127;
    if field <= 0 {
        if let Some(f) = f.as_mut() {
            f.underflow = true;
        }
        return sign;
    }
    if field > 255 {
        if let Some(f) = f.as_mut() {
            f.overflow = true;
        }
        return sign | 0x7FFF_FFFF;
    }
    sign | ((field as u32) << 23) | top
}

/// Host float -> PS2 float: denormals flush to zero, Inf -> +-max, NaN -> +max.
pub fn from_host(v: f32) -> u32 {
    let b = v.to_bits();
    let e = (b >> 23) & 0xFF;
    if e == 0 {
        return b & 0x8000_0000;
    }
    if e == 255 {
        return if b & 0x7F_FFFF != 0 { MAX_POS } else { (b & 0x8000_0000) | 0x7FFF_FFFF };
    }
    b
}

/// PS2 float -> host float for reporting (exponent 255 clamps to +-FLT_MAX).
pub fn to_host(bits: u32) -> f32 {
    let e = (bits >> 23) & 0xFF;
    if e == 0 {
        return if bits & 0x8000_0000 != 0 { -0.0 } else { 0.0 };
    }
    if e == 255 {
        return if bits & 0x8000_0000 != 0 { -f32::MAX } else { f32::MAX };
    }
    f32::from_bits(bits)
}

/// Drops the low bits of the smaller operand like the PS2 adder's alignment (one guard bit, no sticky bit). Operands with
/// exponent 0 are already zero.
fn align_operands(a: &mut u32, b: &mut u32) {
    let ea = ((*a >> 23) & 0xFF) as i32;
    let eb = ((*b >> 23) & 0xFF) as i32;
    let d = ea - eb;
    if d >= 25 {
        *b &= 0x8000_0000;
    } else if d > 1 {
        *b &= 0xFFFF_FFFFu32 << (d - 1);
    } else if d <= -25 {
        *a &= 0x8000_0000;
    } else if d < -1 {
        *a &= 0xFFFF_FFFFu32 << (-d - 1);
    }
}

fn zero_if_denormal(a: u32) -> u32 {
    if (a >> 23) & 0xFF != 0 { a } else { a & 0x8000_0000 }
}

pub fn add(a: u32, b: u32, r: Round, f: Option<&mut Flags>) -> u32 {
    let (mut a, mut b) = (zero_if_denormal(a), zero_if_denormal(b));
    align_operands(&mut a, &mut b);
    let s = to_double(a) + to_double(b); // exact after alignment
    if s == 0.0 {
        // IEEE: x + (-x) = +0 (round toward zero too); -0 + -0 = -0.
        return if (a & b & 0x8000_0000) != 0 { 0x8000_0000 } else { 0 };
    }
    from_double(s, r, f)
}

pub fn sub(a: u32, b: u32, r: Round, f: Option<&mut Flags>) -> u32 {
    add(a, neg(b), r, f)
}

// The EE's multiplier as measured: radix-4 Booth rows of a's mantissa by b's (a digit of -0 is a zero row; a negative row is
// the one's complement, its +1 placed in the next row at the row's own column), four 4:2 compressors and a 3:2 in three
// levels (rows 0-3, 4-7, 8-11 and 12 alone), then a carry-propagate add of the two vectors above column 16 only: the carry
// out of the low 16 columns is lost, so a product is now and then one below the chopped exact one.
fn full_add(a: u64, b: u64, c: u64) -> (u64, u64) {
    (a ^ b ^ c, ((a & b) | (a & c) | (b & c)) << 1)
}

fn compress42(a: u64, b: u64, c: u64, d: u64) -> (u64, u64) {
    let (s1, c1) = full_add(b, c, d);
    full_add(s1, a, c1)
}

fn booth_tree_product(x: u64, y: u64) -> u64 {
    let mut r = [0u64; 13];
    let mut plus_one = 0u64;
    for (i, row) in r.iter_mut().enumerate() {
        let lo = if i != 0 { ((y >> (2 * i - 1)) & 1) as i32 } else { 0 };
        let d = -2 * (((y >> (2 * i + 1)) & 1) as i32) + ((y >> (2 * i)) & 1) as i32 + lo;
        let m = x.wrapping_mul(d.unsigned_abs() as u64);
        *row = (if d < 0 { !m } else { m }) << (2 * i);
        if d < 0 {
            plus_one |= 1u64 << (2 * i);
        }
    }
    for i in 0..12 {
        r[i + 1] |= plus_one & (1u64 << (2 * i));
    }
    let (s0, c0) = compress42(r[0], r[1], r[2], r[3]);
    let (s1, c1) = compress42(r[4], r[5], r[6], r[7]);
    let (s2, c2) = compress42(r[8], r[9], r[10], r[11]);
    let (s3, c3) = compress42(s0, c0, s1, c1);
    let (s4, c4) = full_add(s2, c2, r[12]);
    let (s, c) = compress42(s3, c3, s4, c4);
    const MASK: u64 = (1u64 << 48) - 1;
    ((((s & MASK) >> 16) + ((c & MASK) >> 16)) << 16) & MASK
}

/// The EE's multiplier: the chopped product, now and then one below it (see the top of this file).
pub fn mul(a: u32, b: u32, f: Option<&mut Flags>) -> u32 {
    let sign = (a ^ b) & 0x8000_0000;
    let (ea, eb) = ((a >> 23) & 0xFF, (b >> 23) & 0xFF);
    if ea == 0 || eb == 0 {
        return sign;
    }
    let x = ((a & 0x7F_FFFF) | 0x80_0000) as u64;
    let y = ((b & 0x7F_FFFF) | 0x80_0000) as u64;
    let mut p = x * y;
    let hi = ((p >> 47) as u32) & 1;
    // The lost carry is one unit of column 16: it can only move the result when the bits below the result's last place are
    // under 2^16, so only then does the tree need working out.
    if (p & ((1u64 << (23 + hi)) - 1)) < (1u64 << 16) {
        p = booth_tree_product(x, y);
    }
    let top = ((p >> 47) as u32) & 1;
    let e = (ea + eb) as i32 - 127 + top as i32;
    if e <= 0 {
        if let Some(f) = f {
            f.underflow = true;
        }
        return sign;
    }
    if e > 255 {
        if let Some(f) = f {
            f.overflow = true;
        }
        return sign | 0x7FFF_FFFF;
    }
    sign | ((e as u32) << 23) | (((p >> (23 + top)) as u32) & 0x7F_FFFF)
}

// The EE's divider as measured: radix-2 SRT on a carry-save remainder of 25 fraction bits (the divisor's mantissa d in
// [1/2, 1), the dividend's x / 2 to start); the digit from the top three bits of the sum and carry vectors added in a 3-bit
// adder, D, and the OR of their fourth bits: 0 when D = -1/2, or D = 0 and the OR is 0, else 1 with D's sign. After a 0
// digit the selection sees the remainder only shifted while the register takes it through the adder with 0. 25 digits
// (weights 2^0 .. 2^-24), never corrected: the top 24 bits are the result, so a quotient is the chopped one or one above.
// In software every digit's three possible remainders are formed and the digit picks one with masks (no branches: the
// digits are random). No register mask either: bits only move up, and the selection reads fixed places.
fn srt_quotient(x: u32, y: u32) -> u32 {
    let d = (y as u64) << 1;
    let nd = !d; // 25 fraction bits; -d as ~d plus a carry-in
    let (mut s, mut c) = (x as u64, 0u64);
    let (mut vs, mut vc) = (s, 0u64); // x / 2
    let mut q: i64 = 0;
    for _ in 0..25 {
        let s2 = s << 1;
        let c2 = c << 1;
        let x2 = s2 ^ c2;
        let a2 = s2 & c2;
        let top = (((vs >> 23) + (vc >> 23)) as u32) & 7;
        let low = (((vs | vc) >> 22) as u32) & 1;
        let zero = 0u64.wrapping_sub(((0xC001u32 >> (top * 2 + low)) & 1) as u64); // 0: top 0 with low 0, or top 7
        let neg = 0u64.wrapping_sub((top >> 2) as u64);
        let plus = !zero & !neg;
        let minus = !zero & neg;
        s = (x2 & zero) | ((x2 ^ nd) & plus) | ((x2 ^ d) & minus);
        c = ((a2 << 1) & zero) | ((((a2 | (x2 & nd)) << 1) | 1) & plus) | (((a2 | (x2 & d)) << 1) & minus);
        vs = (s2 & zero) | (s & !zero);
        vc = (c2 & zero) | (c & !zero);
        q = q * 2 + (plus & 1) as i64 - (minus & 1) as i64;
    }
    (((q as u64) >> if (q >> 24) != 0 { 1 } else { 0 }) as u32) & 0xFF_FFFF
}

// The same unit's square root: the root s built from 0 by 25 digits (weights 2^-1 .. 2^-25) of the same selection, the
// remainder (x' - s^2) 2^j / 2 with x' = X / 4 (X the mantissa in [1, 2), doubled for an odd power) in a register of 26
// fraction bits; the root multiple s + q 2^-(j+2) enters the adder at 25 fraction bits (complemented there, its carry-in at
// that last place). Uncorrected; the top 24 bits of s are the result.
fn srt_root(x: u32, odd: bool) -> u32 {
    const ADDER: u64 = !1u64; // the multiple's bits at the adder (not its 26th fraction bit)
    let mut s = (x as u64) << (odd as u32);
    let mut c = 0u64;
    let (mut vs, mut vc) = (s, 0u64);
    let mut root = 0u64; // x' / 2 and s at 26 fraction bits
    for j in 0..25u32 {
        let s2 = s << 1;
        let c2 = c << 1;
        let x2 = s2 ^ c2;
        let a2 = s2 & c2;
        let step = 1u64 << (24 - j); // 2^-(j+2)
        let mp = !(root.wrapping_add(step)) & ADDER;
        let mn = root.wrapping_sub(step) & ADDER; // -(s + step): complement plus a carry-in
        let top = (((vs >> 24) + (vc >> 24)) as u32) & 7;
        let low = (((vs | vc) >> 23) as u32) & 1;
        let zero = 0u64.wrapping_sub(((0xC001u32 >> (top * 2 + low)) & 1) as u64);
        let neg = 0u64.wrapping_sub((top >> 2) as u64);
        let plus = !zero & !neg;
        let minus = !zero & neg;
        s = (x2 & zero) | ((x2 ^ mp) & plus) | ((x2 ^ mn) & minus);
        c = ((a2 << 1) & zero) | ((((a2 | (x2 & mp)) << 1) | 2) & plus) | (((a2 | (x2 & mn)) << 1) & minus);
        vs = (s2 & zero) | (s & !zero);
        vc = (c2 & zero) | (c & !zero);
        root = root.wrapping_add((2 * step) & plus);
        root = root.wrapping_sub((2 * step) & minus);
    }
    ((root >> 2) as u32) & 0xFF_FFFF
}

/// The last quotients and roots by mantissa: a race step divides the same pairs again and again (about 60% of its
/// divisions and square roots repeat one of the last thousand). Direct-mapped, an entry in one word read and written whole
/// (relaxed atomics: other threads share it safely). A quotient's entry holds x's high 13 bits, y's 23 and the result's 23
/// (x's low 10 bits are the slot's, given y); a root's the 24-bit key and the result. Bit 63 marks it used.
struct Memo {
    e: [AtomicU64; 1024],
}

impl Memo {
    const fn new() -> Memo {
        Memo { e: [const { AtomicU64::new(0) }; 1024] }
    }
    fn find(&self, slot: u32, key: u64) -> Option<u32> {
        let e = self.e[slot as usize].load(Ordering::Relaxed);
        if (e >> 23) == key { Some((e as u32) & 0x7F_FFFF) } else { None }
    }
    fn put(&self, slot: u32, key: u64, r: u32) {
        self.e[slot as usize].store(key << 23 | (r & 0x7F_FFFF) as u64, Ordering::Relaxed);
    }
}

static QUOTIENTS: Memo = Memo::new();
static ROOTS: Memo = Memo::new();

fn quotient(x: u32, y: u32) -> u32 {
    // (24-bit mantissas)
    let x23 = x & 0x7F_FFFF;
    let y23 = y & 0x7F_FFFF;
    let slot = (x23 ^ (y23.wrapping_mul(0x9E37_79B1) >> 22)) & 1023;
    let key = 1u64 << 40 | ((x23 >> 10) as u64) << 23 | y23 as u64;
    if let Some(r) = QUOTIENTS.find(slot, key) {
        return r | 0x80_0000;
    }
    // The recurrence is the chopped quotient where it cannot end above it: an exact one, and for x >= y one whose dropped
    // half (the 25th digit, a guard) is under 1/2 (its remainder stays under d, so the 25 digits are within one of q).
    let big = x >= y;
    let n = (x as u64) << if big { 23 } else { 24 };
    let chop = n / y as u64;
    let rem = n - chop * y as u64;
    let r = if rem == 0 || (big && 2 * rem < y as u64) { chop as u32 } else { srt_quotient(x, y) };
    QUOTIENTS.put(slot, key, r);
    r
}

fn root(x: u32, odd: bool) -> u32 {
    let k = (x & 0x7F_FFFF) | (odd as u32) << 23;
    let slot = k.wrapping_mul(0x9E37_79B1) >> 22;
    let key = 1u64 << 40 | k as u64;
    if let Some(r) = ROOTS.find(slot, key) {
        return r | 0x80_0000;
    }
    // Likewise the chopped root wherever the exact root's 25th bit (the guard) is 0 (checked on every mantissa and parity).
    let n = (x as u64) << (27 + odd as u32); // X 2^50: its root is sqrt(X) 2^25
    let mut g = (n as f64).sqrt() as u64; // (exact to within one; made the floor below)
    while g * g > n {
        g -= 1;
    }
    while (g + 1) * (g + 1) <= n {
        g += 1;
    }
    let r = if (g & 2) == 0 { (g >> 2) as u32 } else { srt_root(x, odd) };
    ROOTS.put(slot, key, r);
    r
}

/// The EE's divider: the chopped quotient or one above, never above when exact.
pub fn div(a: u32, b: u32, f: Option<&mut Flags>) -> u32 {
    let sign = (a ^ b) & 0x8000_0000;
    let (ea, eb) = ((a >> 23) & 0xFF, (b >> 23) & 0xFF);
    if eb == 0 {
        if let Some(f) = f {
            if ea != 0 {
                f.divzero = true;
            } else {
                f.invalid = true;
            }
        }
        return sign | 0x7FFF_FFFF;
    }
    if ea == 0 {
        return sign;
    }
    let x = (a & 0x7F_FFFF) | 0x80_0000;
    let y = (b & 0x7F_FFFF) | 0x80_0000;
    let e = ea as i32 - eb as i32 + 126 + (x >= y) as i32;
    if e <= 0 {
        if let Some(f) = f {
            f.underflow = true;
        }
        return sign;
    }
    if e > 255 {
        if let Some(f) = f {
            f.overflow = true;
        }
        return sign | 0x7FFF_FFFF;
    }
    sign | ((e as u32) << 23) | (quotient(x, y) & 0x7F_FFFF)
}

/// sqrt(|a|): the chopped root or one above.
pub fn sqrt(a: u32, f: Option<&mut Flags>) -> u32 {
    let e = (a >> 23) & 0xFF;
    if e == 0 {
        return 0;
    }
    if (a & 0x8000_0000) != 0
        && let Some(f) = f
    {
        f.invalid = true;
    }
    ((e + 127) >> 1) << 23 | (root((a & 0x7F_FFFF) | 0x80_0000, (e & 1) == 0) & 0x7F_FFFF)
}

/// a / sqrt(|b|): the square root, then the division (the same unit twice).
pub fn rsqrt(a: u32, b: u32, mut f: Option<&mut Flags>) -> u32 {
    let s = sqrt(b, f.as_deref_mut());
    div(a, s, f)
}

/// a + b * c with the product rounded first (the PS2's multiply-add); a product that overflows is the result (+-max,
/// negated for msub) whatever the accumulator.
pub fn madd(acc: u32, b: u32, c: u32, f: Option<&mut Flags>) -> u32 {
    let mut m = Flags::default();
    let p = mul(b, c, Some(&mut m));
    let mut f = f;
    if let Some(f) = f.as_mut() {
        f.overflow |= m.overflow;
        f.underflow |= m.underflow;
    }
    if m.overflow { p } else { add(acc, p, Round::Chop, f) }
}

pub fn msub(acc: u32, b: u32, c: u32, f: Option<&mut Flags>) -> u32 {
    let mut m = Flags::default();
    let p = mul(b, c, Some(&mut m));
    let mut f = f;
    if let Some(f) = f.as_mut() {
        f.overflow |= m.overflow;
        f.underflow |= m.underflow;
    }
    if m.overflow { p ^ 0x8000_0000 } else { sub(acc, p, Round::Chop, f) }
}

pub fn neg(a: u32) -> u32 {
    a ^ 0x8000_0000
}

pub fn abs(a: u32) -> u32 {
    a & 0x7FFF_FFFF
}

/// -1 / 0 / 1; +0 == -0 and denormals compare as zero.
pub fn compare(a: u32, b: u32) -> i32 {
    let (x, y) = (to_double(a), to_double(b));
    if x < y {
        -1
    } else if x > y {
        1
    } else {
        0
    }
}

pub fn max(a: u32, b: u32) -> u32 {
    if compare(a, b) >= 0 { a } else { b }
}

pub fn min(a: u32, b: u32) -> u32 {
    if compare(a, b) <= 0 { a } else { b }
}

/// Float to int: truncates toward zero, saturates to INT32_MIN/MAX.
pub fn to_int(a: u32) -> i32 {
    let v = to_double(a).trunc();
    if v >= 2147483647.0 {
        return 0x7FFF_FFFF;
    }
    if v <= -2147483648.0 {
        return i32::MIN;
    }
    v as i32
}

/// Int to float (the FPU's and VU0's conversion).
pub fn from_int(v: i32, r: Round) -> u32 {
    from_double(v as f64, r, None)
}

/// VU0's fixed-point conversions with n fractional bits (0, 4, 12, 15).
pub fn to_fixed(a: u32, frac_bits: i32) -> i32 {
    let v = (to_double(a) * 2f64.powi(frac_bits)).trunc();
    if v >= 2147483647.0 {
        return 0x7FFF_FFFF;
    }
    if v <= -2147483648.0 {
        return i32::MIN;
    }
    v as i32
}

pub fn from_fixed(v: i32, frac_bits: i32) -> u32 {
    from_double(v as f64 * 2f64.powi(-frac_bits), Round::Chop, None)
}

/// Inline fast paths of add / sub / mul (no flags), divide, square root, compare and the int conversions, for ports that
/// run every frame: the same results as the functions above (the tests check them against each other).
pub mod fast {
    pub fn host(bits: u32) -> f32 {
        f32::from_bits(bits)
    }

    pub fn bits(f: f32) -> u32 {
        f.to_bits()
    }

    #[inline(always)]
    pub fn add(mut a: u32, mut b: u32) -> u32 {
        // An exponent-0 operand reads as zero. The smaller magnitude keeps one guard bit below the larger's last bit (the
        // adder's alignment); the exact sum of the aligned values is chopped.
        let ea = (a >> 23) & 0xFF;
        let eb = (b >> 23) & 0xFF;
        a = if ea != 0 { a } else { a & 0x8000_0000 };
        b = if eb != 0 { b } else { b & 0x8000_0000 };
        let swap = (b & 0x7FFF_FFFF) > (a & 0x7FFF_FFFF);
        let (x, y) = if swap { (b, a) } else { (a, b) }; // |x| >= |y|
        let (ex, ey) = if swap { (eb, ea) } else { (ea, eb) };
        if ey == 0 {
            return if ex != 0 { x } else { a & b & 0x8000_0000 };
        }
        let big = ((x & 0x7F_FFFF) | 0x80_0000) << 1; // in half ulps of x
        let d = ex - ey;
        let small = if d > 25 { 0 } else { (((y & 0x7F_FFFF) | 0x80_0000) << 1) >> d };
        let sum = if ((x ^ y) >> 31) != 0 { big.wrapping_sub(small) } else { big + small };
        if sum == 0 {
            return 0;
        }
        let top = 31 - sum.leading_zeros() as i32; // 0..25
        let e = ex as i32 + top - 24;
        let m = if top >= 23 { sum >> (top - 23) } else { sum << (23 - top) };
        let sign = x & 0x8000_0000;
        if e <= 0 {
            return sign;
        }
        if e > 255 {
            return sign | 0x7FFF_FFFF;
        }
        sign | ((e as u32) << 23) | (m & 0x7F_FFFF)
    }

    #[inline(always)]
    pub fn mul(a: u32, b: u32) -> u32 {
        let sign = (a ^ b) & 0x8000_0000;
        let (ea, eb) = ((a >> 23) & 0xFF, (b >> 23) & 0xFF);
        if ea == 0 || eb == 0 {
            return sign;
        }
        let p = ((a & 0x7F_FFFF) | 0x80_0000) as u64 * ((b & 0x7F_FFFF) | 0x80_0000) as u64; // [2^46, 2^48), exact
        let hi = (p >> 47) as u32;
        // The multiplier's lost carry can only move a product whose bits below its last place are under 2^16.
        if (p & ((1u64 << (23 + hi)) - 1)) < (1u64 << 16) {
            return super::mul(a, b, None);
        }
        let e = (ea + eb) as i32 - 127 + hi as i32;
        let m = ((p >> (23 + hi)) as u32) & 0x7F_FFFF; // chopped
        if e <= 0 {
            return sign;
        }
        if e > 255 {
            return sign | 0x7FFF_FFFF;
        }
        sign | ((e as u32) << 23) | m
    }

    /// Divide and square root: the divider's recurrence, out of line.
    #[inline(always)]
    pub fn div(a: u32, b: u32) -> u32 {
        super::div(a, b, None)
    }

    #[inline(always)]
    pub fn sqrt(a: u32) -> u32 {
        super::sqrt(a, None)
    }

    /// Float to int (truncates toward zero, saturates) in integer arithmetic.
    #[inline(always)]
    pub fn to_int(a: u32) -> i32 {
        let e = (a >> 23) & 0xFF;
        if e < 127 {
            return 0; // below 1 (exponent 0 included)
        }
        if e >= 127 + 31 {
            return if (a & 0x8000_0000) != 0 { i32::MIN } else { i32::MAX };
        }
        let m = (a & 0x7F_FFFF) | 0x80_0000;
        let mag = if e >= 150 { m << (e - 150) } else { m >> (150 - e) };
        if (a & 0x8000_0000) != 0 { mag.wrapping_neg() as i32 } else { mag as i32 }
    }

    /// Int to float (chopped to 24 bits) in integer arithmetic.
    #[inline(always)]
    pub fn from_int(v: i32) -> u32 {
        if v == 0 {
            return 0;
        }
        let sign = if v < 0 { 0x8000_0000 } else { 0 };
        let mag = v.unsigned_abs();
        let top = 31 - mag.leading_zeros();
        let m = if top > 23 { mag >> (top - 23) } else { mag << (23 - top) };
        sign | ((127 + top) << 23) | (m & 0x7F_FFFF)
    }

    /// The order of sign-magnitude values with exponent-0 values as zero.
    #[inline(always)]
    pub fn key(x: u32) -> i32 {
        if (x >> 23) & 0xFF == 0 {
            return 0;
        }
        let m = (x & 0x7FFF_FFFF) as i32;
        if (x & 0x8000_0000) != 0 { -m } else { m }
    }
}

/// An EE single: the EE's addition, subtraction, multiplication, division and square root (the rules above), comparisons
/// as the FPU compares (+0 == -0).
#[derive(Clone, Copy, Debug, Default)]
pub struct F {
    pub bits: u32,
}

impl F {
    pub fn new(host: f32) -> F {
        F { bits: from_host(host) }
    }
    pub const fn raw(bits: u32) -> F {
        F { bits }
    }
    pub fn host(self) -> f32 {
        to_host(self.bits)
    }
    pub fn value(self) -> f64 {
        to_double(self.bits)
    }
}

impl std::ops::Add for F {
    type Output = F;
    fn add(self, b: F) -> F {
        F::raw(fast::add(self.bits, b.bits))
    }
}
impl std::ops::Sub for F {
    type Output = F;
    fn sub(self, b: F) -> F {
        F::raw(fast::add(self.bits, neg(b.bits)))
    }
}
impl std::ops::Mul for F {
    type Output = F;
    fn mul(self, b: F) -> F {
        F::raw(fast::mul(self.bits, b.bits))
    }
}
impl std::ops::Div for F {
    type Output = F;
    fn div(self, b: F) -> F {
        F::raw(fast::div(self.bits, b.bits))
    }
}
impl std::ops::Neg for F {
    type Output = F;
    fn neg(self) -> F {
        F::raw(neg(self.bits))
    }
}
impl std::ops::AddAssign for F {
    fn add_assign(&mut self, b: F) {
        *self = *self + b;
    }
}
impl std::ops::SubAssign for F {
    fn sub_assign(&mut self, b: F) {
        *self = *self - b;
    }
}
impl std::ops::MulAssign for F {
    fn mul_assign(&mut self, b: F) {
        *self = *self * b;
    }
}
impl PartialEq for F {
    fn eq(&self, o: &F) -> bool {
        fast::key(self.bits) == fast::key(o.bits)
    }
}
impl PartialOrd for F {
    fn partial_cmp(&self, o: &F) -> Option<std::cmp::Ordering> {
        Some(fast::key(self.bits).cmp(&fast::key(o.bits)))
    }
}

pub fn f_abs(a: F) -> F {
    F::raw(abs(a.bits))
}

/// sqrt(|a|)
pub fn f_sqrt(a: F) -> F {
    F::raw(fast::sqrt(a.bits))
}

/// a / sqrt(|b|)
pub fn f_rsqrt(a: F, b: F) -> F {
    F::raw(rsqrt(a.bits, b.bits, None))
}

/// The PS2's multiply-add: the product rounded first (an overflowed one, +-max, is the result).
pub fn f_madd(acc: F, b: F, c: F) -> F {
    let p = b * c;
    if (p.bits & 0x7FFF_FFFF) == 0x7FFF_FFFF { F::raw(madd(acc.bits, b.bits, c.bits, None)) } else { acc + p }
}

pub fn f_msub(acc: F, b: F, c: F) -> F {
    let p = b * c;
    if (p.bits & 0x7FFF_FFFF) == 0x7FFF_FFFF { F::raw(msub(acc.bits, b.bits, c.bits, None)) } else { acc - p }
}

pub fn f_max(a: F, b: F) -> F {
    if a >= b { a } else { b }
}

pub fn f_min(a: F, b: F) -> F {
    if a <= b { a } else { b }
}

/// Truncates, saturates.
pub fn f_to_int(a: F) -> i32 {
    fast::to_int(a.bits)
}

/// Chopped to 24 bits.
pub fn int_to_f(v: i32) -> F {
    F::raw(fast::from_int(v))
}

// The sign of a side test (a (b - c)) - (d (e - f)), computed in this order (subtract, multiply, multiply, subtract), told
// without computing it where it is certain, so a port can leave out a test that cannot pass (the outcome is the same; where
// the sign is not certain the caller computes the test as before):
//   +1: the chopped result is >= 0 (positive, or a zero), -1: it is <= 0 (negative, or a zero), 0: not certain.
// Chopping keeps every operation within a bound of its exact result: a subtraction is off by less than 2.5 ulp of its larger
// operand (the adder drops the smaller one's bits below one guard bit, then chops), a multiplication by less than 1 ulp, so
// the result is within 2^-19 (|a| max(|b|, |c|) + |d| max(|e|, |f|)) of the exact value (plus underflows below 2^-126). The
// test evaluates the exact value in host floats (off by less than 2^-21 of the same terms) and counts the sign as certain
// only beyond 2^-14 of them (32 times the bound). The operands must be below 2^60 (no overflow anywhere) and exponent-0
// values are zeros, as the EE reads them: side_operand gives an operand's value or false.
pub fn side_range(x: u32) -> bool {
    ((x >> 23) & 0xFF) < 127 + 60
}

pub fn exact_value(x: u32) -> f64 {
    if (x >> 23) & 0xFF != 0 { fast::host(x) as f64 } else { 0.0 }
}

pub fn side_operand(x: F) -> Option<f32> {
    let v = if (x.bits >> 23) & 0xFF != 0 { fast::host(x.bits) } else { 0.0 };
    side_range(x.bits).then_some(v)
}

pub fn side_sign_floats(a: f32, b: f32, c: f32, d: f32, e: f32, f: f32) -> i32 {
    let v = (a * (b - c)) - (d * (e - f));
    let m = a.abs() * b.abs().max(c.abs()) + d.abs() * e.abs().max(f.abs());
    let tol = m * (1.0 / 16384.0) + f32::from_bits(27u32 << 23); // 2^-14 and 2^-100
    (v > tol) as i32 - (v < -tol) as i32
}

pub fn side_sign(a: F, b: F, c: F, d: F, e: F, f: F) -> i32 {
    match (side_operand(a), side_operand(b), side_operand(c), side_operand(d), side_operand(e), side_operand(f)) {
        (Some(a), Some(b), Some(c), Some(d), Some(e), Some(f)) => side_sign_floats(a, b, c, d, e, f),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small xorshift: the tests need random operands, not a library.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 16) as u32
        }
    }

    // Random operands: any bit pattern, exponents near each other (the adder's alignment), near the ends of the range, zeros.
    fn operand(rng: &mut Rng, near: u32) -> u32 {
        let r = rng.next();
        match rng.next() % 6 {
            0 => r,
            1 => (r & 0x807F_FFFF) | (((((near >> 23) & 0xFF) + (rng.next() % 60)).wrapping_sub(30)) % 256) << 23,
            2 => (r & 0x807F_FFFF) | ((rng.next() % 8) << 23),
            3 => (r & 0x807F_FFFF) | ((248 + rng.next() % 8) << 23),
            4 => r & 0x807F_FFFF, // exponent 0
            _ => (r & 0x8000_0000) | (near & 0x7FFF_FFFF) | (rng.next() & 1),
        }
    }

    #[test]
    fn fast_paths_match_the_functions() {
        let mut rng = Rng(0x2545F4914F6CDD1D);
        for _ in 0..300_000 {
            let near = rng.next();
            let a = operand(&mut rng, near);
            let b = operand(&mut rng, a);
            assert_eq!(fast::add(a, b), add(a, b, Round::Chop, None), "add {a:08x} {b:08x}");
            assert_eq!(fast::mul(a, b), mul(a, b, None), "mul {a:08x} {b:08x}");
            assert_eq!(fast::to_int(a), to_int(a), "to_int {a:08x}");
            let i = rng.next() as i32;
            assert_eq!(fast::from_int(i), from_int(i, Round::Chop), "from_int {i}");
            assert_eq!(
                compare(a, b),
                match fast::key(a).cmp(&fast::key(b)) {
                    std::cmp::Ordering::Less => -1,
                    std::cmp::Ordering::Equal => 0,
                    _ => 1,
                }
            );
        }
    }

    #[test]
    fn multiplier_is_the_chopped_product_or_one_below() {
        let mut rng = Rng(0x9E3779B97F4A7C15);
        for _ in 0..300_000 {
            let near = rng.next();
            let a = operand(&mut rng, near);
            let b = operand(&mut rng, a);
            let p = to_double(a) * to_double(b);
            let mut f = Flags::default();
            let pm = if p == 0.0 { (a ^ b) & 0x8000_0000 } else { from_double(p, Round::Chop, Some(&mut f)) };
            let p48 = (((a & 0x7F_FFFF) | 0x80_0000) as u64) * (((b & 0x7F_FFFF) | 0x80_0000) as u64);
            let below = p48 & ((1u64 << (23 + (p48 >> 47))) - 1);
            let r = mul(a, b, None);
            assert!(
                r == pm || (r == pm.wrapping_sub(1) && below < 65536 && (pm & 0x7FFF_FFFF) > 0x80_0000),
                "mul {a:08x} {b:08x}: {r:08x} against {pm:08x}"
            );
        }
    }

    #[test]
    fn divider_is_the_chopped_quotient_or_one_above() {
        let mut rng = Rng(0xD1B54A32D192ED03);
        for _ in 0..300_000 {
            let near = rng.next();
            let a = operand(&mut rng, near);
            let b = operand(&mut rng, a);
            if (b >> 23) & 0xFF == 0 {
                continue;
            }
            let q = to_double(a) / to_double(b);
            let mut f = Flags::default();
            let qm = if q == 0.0 { (a ^ b) & 0x8000_0000 } else { from_double(q, Round::Chop, Some(&mut f)) };
            let e = (qm >> 23) & 0xFF;
            let r = div(a, b, None);
            let exact = q == to_double(qm);
            let inside = e > 0 && e < 255 && (qm & 0x7F_FFFF) != 0x7F_FFFF;
            if inside {
                assert!(r == qm || (!exact && r == qm + 1), "div {a:08x} {b:08x}: {r:08x} against {qm:08x}");
            }
        }
    }

    #[test]
    fn known_values() {
        assert_eq!(div(from_host(1.0), from_host(4.0), None), from_host(0.25));
        assert_eq!(sqrt(from_host(4.0), None), from_host(2.0));
        assert_eq!(mul(from_host(3.0), from_host(5.0), None), from_host(15.0));
        // 1/3: the chopped quotient is 0x3EAAAAAA; the divider's own recurrence ends one above it (never corrected)
        let third = div(from_host(1.0), from_host(3.0), None);
        assert!(third == 0x3EAA_AAAA || third == 0x3EAA_AAAB);
        assert_eq!(div(from_host(1.0), 0, None), 0x7FFF_FFFF);
        assert_eq!(to_int(from_host(-2.9)), -2);
        assert_eq!(from_int(7, Round::Chop), from_host(7.0));
    }

    #[test]
    fn f_operators_keep_the_written_order() {
        let (a, b) = (F::new(1.5), F::new(0.5));
        assert_eq!((a - b).host(), 1.0);
        assert!(F::raw(0) == F::raw(0x8000_0000)); // +0 == -0
        assert!(F::new(2.0) > F::new(-3.0));
    }
}
