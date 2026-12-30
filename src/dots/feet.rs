//! 走る人の、左右の足が着く順。

use super::TICK;
use super::place::{Point, between, length};
use super::squad::Leg;
use crate::gait::beat;
use crate::play::Side;

/// これより遅ければ、立ち止まっている（m/秒）。棒人形の足（src/steps.rs）と同じ。
pub const STILL: f64 = 0.4;
/// 横へ動き出したとみなす、速さのうちの横の割合。
const SIDEWAYS: f64 = 0.2;

#[derive(Debug, Clone, Copy)]
pub struct Feet {
    /// 投げる手。踏み切るのは、反対の足。
    pub hand: Side,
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

impl Feet {
    pub fn of(hand: Side) -> Self {
        Feet {
            hand,
            next: hand.other(),
            part: 0.0,
            landed: None,
            still: true,
            lead: None,
            fit: 1.0,
            to_fit: 0,
        }
    }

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
        let steps = steps(leg);
        // 半歩も無ければ 0 歩で、合わせない。
        let whole = steps.round();
        if whole > 0.0 {
            self.fit = whole / steps;
        }
        self.to_fit = whole as u32;
        let odd = self.to_fit % 2 == 1;
        let take_off = self.hand.other();
        self.lead = Some(if odd { self.hand } else { take_off });
    }

    /// 走る途中で `leg` が変わったら、もう出ている足のまま、残りの 1 歩の時間だけを合わせ直す。
    pub fn time_again(&mut self, leg: &Leg) {
        if self.lead.is_some() {
            return self.time_to(leg);
        }
        let steps = steps(leg);
        // 着く間際では、もう変えられない。
        if steps < 0.5 {
            return;
        }
        let odd = f64::from(u8::from(self.next == self.hand));
        let whole = 2.0 * ((self.part + steps - odd) / 2.0).round() + odd;
        self.fit = (whole - self.part).max(0.0) / steps;
        self.to_fit = whole as u32;
    }

    /// 踏み切る足が、今着いたか。立ち止まっていれば、いつでも出せる。`floor` なら、床から打てるので、立ち止まった所からは跳ばない。
    pub fn can_take_off(&self, floor: bool) -> bool {
        self.landed == Some(self.hand.other()) || self.still && !floor
    }
}

/// `leg` の残りを走るのに要る歩数。
fn steps(leg: &Leg) -> f64 {
    let (mut leg, mut steps) = (leg.clone(), 0.0);
    let mut at = leg.at();
    while leg.left() > 0.0 {
        let next = leg.step(TICK);
        steps += progress(between(at, next) / TICK, TICK);
        at = next;
    }
    steps
}

/// `dt` 秒で済む、1 歩のうちの割合。
fn progress(speed: f64, dt: f64) -> f64 {
    if speed < STILL { 0.0 } else { dt / beat(speed) }
}
