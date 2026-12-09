//! Fixed-point numbers: an i32 with 8 fractional bits (1/256 of a pixel).

use std::ops::{Add, AddAssign, Neg, Sub, SubAssign};

pub const SHIFT: i32 = 8;
pub const ONE: i32 = 1 << SHIFT;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub struct Fx(pub i32);

impl Fx {
    pub const ZERO: Fx = Fx(0);
    pub const fn px(n: i32) -> Fx {
        Fx(n << SHIFT)
    }
    /// `num / den` pixels, exactly as integers (for constants like 0.35).
    pub const fn ratio(num: i32, den: i32) -> Fx {
        Fx(num * ONE / den)
    }
    /// Whole pixels, rounded toward negative infinity.
    pub const fn floor(self) -> i32 {
        self.0 >> SHIFT
    }
    pub fn mul_int(self, n: i32) -> Fx {
        Fx(self.0.wrapping_mul(n))
    }
    pub fn abs(self) -> Fx {
        Fx(self.0.abs())
    }
    pub fn signum(self) -> i32 {
        self.0.signum()
    }
    pub fn clamp(self, lo: Fx, hi: Fx) -> Fx {
        Fx(self.0.clamp(lo.0, hi.0))
    }
}

impl Add for Fx {
    type Output = Fx;
    fn add(self, o: Fx) -> Fx {
        Fx(self.0.wrapping_add(o.0))
    }
}
impl Sub for Fx {
    type Output = Fx;
    fn sub(self, o: Fx) -> Fx {
        Fx(self.0.wrapping_sub(o.0))
    }
}
impl Neg for Fx {
    type Output = Fx;
    fn neg(self) -> Fx {
        Fx(self.0.wrapping_neg())
    }
}
impl AddAssign for Fx {
    fn add_assign(&mut self, o: Fx) {
        *self = *self + o;
    }
}
impl SubAssign for Fx {
    fn sub_assign(&mut self, o: Fx) {
        *self = *self - o;
    }
}
