//! 走る人の、左右の足が着く順。

use super::place::{Point, length};
use crate::gait::beat;
use crate::play::Side;

/// これより遅ければ、立ち止まっている（m/秒）。棒人形の足（src/steps.rs）と同じ。
const STILL: f64 = 0.4;
/// 横へ動き出したとみなす、速さのうちの横の割合。
const SIDEWAYS: f64 = 0.2;

#[derive(Debug, Clone, Copy)]
pub struct Feet {
    /// 次に着く足と、そこまでに済んだ割合。
    next: Side,
    part: f64,
    /// 今着いた足。
    pub landed: Option<Side>,
    still: bool,
}

impl Default for Feet {
    fn default() -> Self {
        Feet {
            next: Side::Left,
            part: 0.0,
            landed: None,
            still: true,
        }
    }
}

impl Feet {
    /// ゴールを向いている人の足を進める。立っている所から横へ動き出すときは、行く側の足から出す。
    pub fn tread(&mut self, v: Point, dt: f64) {
        let speed = length(v);
        self.landed = None;
        let was_still = self.still;
        self.still = speed < STILL;
        if self.still {
            self.part = 0.0;
            return;
        }
        if was_still && v[0].abs() > speed * SIDEWAYS {
            self.next = if v[0] < 0.0 { Side::Left } else { Side::Right };
        }
        self.part += dt / beat(speed);
        if self.part >= 1.0 {
            self.part -= 1.0;
            self.landed = Some(self.next);
            self.next = self.next.other();
        }
    }

    /// 右手で投げる人の踏み切る足が、今着いたか。立ち止まっていれば、いつでも出せる。
    pub fn can_take_off(&self) -> bool {
        self.still || self.landed == Some(Side::Left)
    }
}
