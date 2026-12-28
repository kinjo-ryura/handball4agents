//! 走る人の、左右の足が着く順。

use super::TICK;
use super::place::{Point, between, length};
use super::squad::Leg;
use crate::gait::beat;
use crate::play::Side;

/// これより遅ければ、立ち止まっている（m/秒）。棒人形の足（src/steps.rs）と同じ。
const STILL: f64 = 0.4;
/// 横へ動き出したとみなす、速さのうちの横の割合。
const SIDEWAYS: f64 = 0.2;

/// 右手で投げる人の、踏み切る足。
const TAKE_OFF: Side = Side::Left;

#[derive(Debug, Clone, Copy)]
pub struct Feet {
    /// 次に着く足と、そこまでに済んだ割合。
    next: Side,
    part: f64,
    /// 今着いた足。
    pub landed: Option<Side>,
    still: bool,
    /// 走り込むとき、先に出すと決めた足。
    lead: Option<Side>,
    /// 走り込む間、1 歩を何倍の速さで踏むかと、そうする残りの歩数。
    fit: f64,
    to_fit: u32,
}

impl Default for Feet {
    fn default() -> Self {
        Feet {
            next: Side::Left,
            part: 0.0,
            landed: None,
            still: true,
            lead: None,
            fit: 1.0,
            to_fit: 0,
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
        if let Some(lead) = self.lead.take() {
            self.next = lead;
        } else if was_still && v[0].abs() > speed * SIDEWAYS {
            self.next = if v[0] < 0.0 { Side::Left } else { Side::Right };
        }
        let fit = if self.to_fit > 0 { self.fit } else { 1.0 };
        self.part += fit * progress(speed, dt);
        if self.part >= 1.0 {
            self.to_fit = self.to_fit.saturating_sub(1);
            self.part -= 1.0;
            self.landed = Some(self.next);
            self.next = self.next.other();
        }
    }

    /// これから `leg` を走って受ける人が、踏み切る足の逆の足が着くのと同時に受け、次の 1 歩で踏み切れるように、
    /// 先に出す足と、着くまでの 1 歩の時間を合わせる。
    pub fn time_to(&mut self, leg: &Leg) {
        let (mut leg, mut at, mut steps) = (leg.clone(), leg.from, 0.0);
        while leg.left() > 0.0 {
            let next = leg.step(TICK);
            steps += progress(between(at, next) / TICK, TICK);
            at = next;
        }
        // 半歩も無ければ 0 歩で、合わせない。
        let whole = steps.round();
        if whole > 0.0 {
            self.fit = whole / steps;
        }
        self.to_fit = whole as u32;
        let odd = self.to_fit % 2 == 1;
        self.lead = Some(if odd { TAKE_OFF.other() } else { TAKE_OFF });
    }

    /// 踏み切る足が、今着いたか。立ち止まっていれば、いつでも出せる。`floor` なら、床から打てるので、立ち止まった所からは跳ばない。
    pub fn can_take_off(&self, floor: bool) -> bool {
        self.landed == Some(TAKE_OFF) || self.still && !floor
    }
}

/// `dt` 秒で済む、1 歩のうちの割合。
fn progress(speed: f64, dt: f64) -> f64 {
    if speed < STILL { 0.0 } else { dt / beat(speed) }
}
