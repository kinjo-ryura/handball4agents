//! 助走から片足で踏み切り、宙を飛んで、降りる。
//!
//! 踏み切る脚は、硬さの決まったばね。体の前に着いた脚が、助走の勢いで縮み、伸び戻る時に体を上へ押す。
//! だから跳ぶ高さと遠さは、書かなくても、助走の速さと、足を着く所から決まる。

use super::throwing::Throw;
use super::vector::*;
use super::*;
use crate::gait::jump;

/// 踏み切る脚の硬さ。身長と同じ長さだけ縮めるのに要る力が、体重の何倍か。
const STIFF: f64 = 37.0;
/// 曲げて着いた脚を、ばねに加えて伸ばす速さ（m/秒）。
const EXTEND: f64 = 0.5;
/// 踏み切る脚は、着いた瞬間はまだ縮んでいなくて、押していない。離れたとみなし始めるまで（秒）。
pub(super) const SPRUNG: f64 = 0.05;
/// 踏み切る前の 1 歩で、沈めておく腰の高さ（身長に対する比）。
const SUNK: f64 = 0.44;
/// 踏み切る足は、つま先をこれだけ上げて、かかとから着く（度）。
const HEEL_FIRST: f64 = 20.0;
/// 降りる足が床に着く時の、腰の高さ（身長に対する比）。
const TOUCH: f64 = 0.51;
/// 投げる人が、飛んでいる間のどこで放すか（0 が踏み切り、1 が着地）。
const RELEASE: f64 = jump::TAKEOFF_TO_RELEASE / jump::TAKEOFF_TO_LANDING;
/// 高さ 1 m と、水平の速さ 1 m/秒 を、どれだけの重さで選ぶか。
const WORTH: [f64; 2] = [10.0, 0.3];

/// 踏み切る脚が、助走を弱める強さの見込み（m/秒²）。
pub(super) const BRAKING: f64 = 5.4;

/// いつから踏み切りにかかり、どちらの手で、どこへ投げるか。
#[derive(Debug, Clone, Copy)]
pub struct Shot {
    /// 踏み切ると決める時刻。この後に、投げる手の側の足で胴を起こし、次に同じ足が着いたら腰を沈めて、逆の足で踏み切る。
    pub at: f64,
    /// 0 が左、1 が右。
    pub hand: usize,
    /// ゴールの中の、狙う所。
    pub aim: Point3,
}

/// 踏み切る脚。
#[derive(Clone, Copy)]
pub(super) struct Spring {
    /// 着いた時の長さと、つま先立ちで伸ばし切った長さ（m）。床を押す点から腰まで。
    rest: f64,
    full: f64,
}

fn reach(b: &Body, spot: Point2, h: f64) -> f64 {
    length(sub(hips(b.at, b.tilt, h), spot)).hypot(b.z)
}

impl Spring {
    fn new(b: &Body, spot: Point2, h: f64) -> Spring {
        let tiptoe = ankle_from(TOE_TO_ANKLE, TIPTOE.to_radians())[1];
        Spring {
            rest: reach(b, spot, h),
            full: (THIGH + SHANK) * STRAIGHTEST * h + tiptoe,
        }
    }

    /// 着いてから `t` 秒たった時の、体重の何倍で上へ押すか。伸び切っていれば 0。
    pub(super) fn load(&self, b: &Body, spot: Point2, h: f64, t: f64) -> f64 {
        let long = reach(b, spot, h);
        let rest = (self.rest + EXTEND * t).min(self.full.max(self.rest));
        (STIFF / h * (rest - long) * b.z / long).max(0.0)
    }
}

/// 踏み切りを試した結果。
struct Takeoff {
    body: Body,
    long: f64,
    /// 体が、足の上を越えて浮くか。
    rises: bool,
}

/// その高さと速さで宙にある人が、降りる足を着くまで（秒）。
pub(super) fn airborne(b: &Body, h: f64) -> f64 {
    let drop = (b.z - TOUCH * h).max(0.0);
    (b.vz + (b.vz * b.vz + 2.0 * G * drop).sqrt()) / G
}

impl Runner<'_> {
    /// いま着いた足で踏み切るなら、その歩をする。踏み切る前の 1 歩なら、腰を沈めておく。
    pub(super) fn takes_off(&mut self, side: usize) -> bool {
        let Some(shot) = self.script.shot.filter(|s| s.at <= self.t) else {
            return false;
        };
        if length(self.wish) < 0.1 {
            return false;
        }
        match self.throw {
            None if side == shot.hand => {
                if self.ready {
                    // 投げる手の側へ腰を開きながら踏み切ると、踏み切る足が、その分だけ前へ届く。
                    let aim = [shot.aim[0], shot.aim[1]];
                    let deg = degrees(sub(aim, self.body.at));
                    self.throw = Some(Throw::drawn(&shot, self.t, deg));
                }
                self.ready = true;
                self.aim_tilt();
                false
            }
            Some(throw) if throw.plant.is_infinite() => self.leap(side, throw),
            _ => false,
        }
    }

    /// この足で踏み切れなければ、いったんやめて、走る 1 歩に戻る。
    fn leap(&mut self, side: usize, throw: Throw) -> bool {
        let h = self.script.height;
        let price = |c: Choice| {
            let leg = self.leg_at(side, c);
            let up = self.spring_up(side, leg, TICK);
            if !up.rises {
                return f64::INFINITY;
            }
            let way = unit(self.wish);
            let v = up.body.v;
            let aside = dot(v, left_of(degrees(way)));
            let high = up.body.vz * up.body.vz / (2.0 * G);
            let out = dot(sub(leg.spot, self.body.at), left_of(self.facing)) * outward(side);
            aside * aside * 2.0 - high * WORTH[0] - dot(v, way) * WORTH[1]
                + self.beyond(side, leg.spot, HEEL_FIRST.to_radians(), STRAIGHTEST) * 200.0
                + (-CROSS / 2.0 - out).max(0.0) * 200.0
        };
        let seeds = places([0.2, 0.35, 0.5, 0.65], [0.0]);
        let (best, least) = cheapest(seeds, |c, _| price(c));
        if least.is_infinite() {
            self.give_up();
            self.aim_tilt();
            return false;
        }
        let leg = self.leg_at(side, best);
        let up = self.spring_up(side, leg, DT);
        // 歩きながら踏み切るなら、後ろの足はまだ床にある。ばねは、踏み切る脚だけで押す。
        if self.legs[1 - side].down {
            self.lift(1 - side);
        }
        self.put(side, leg.spot);
        let (roll, spring) = self.sprung(side, &leg);
        self.next = None;
        let takeoff = self.t + up.long;
        let flight = airborne(&up.body, h);
        let release = takeoff + RELEASE * flight;
        let from = add(up.body.at, scale(up.body.v, release - takeoff));
        self.throw = Some(Throw {
            deg: degrees(sub([throw.aim[0], throw.aim[1]], from)),
            plant: self.t,
            takeoff,
            release,
            landing: takeoff + flight,
            ..throw
        });
        self.mode = Mode::Go(Stance {
            side,
            from: self.t,
            roll,
            way: Way::Leap(spring),
        });
        true
    }

    /// まだ踏み切っていなければ、跳ぶ用意をやめる。
    pub(super) fn give_up(&mut self) {
        if self.throw.is_none_or(|s| s.plant.is_infinite()) {
            self.ready = false;
            self.throw = None;
        }
    }

    /// 胴を起こしてから、踏み切る足が着くまでか。
    pub(super) fn about_to_leap(&self) -> bool {
        self.ready && self.throw.is_none_or(|s| s.plant.is_infinite())
    }

    /// 踏み切る前の 1 歩にいれば、沈めておく腰の高さ。
    pub(super) fn sinking(&self) -> Option<f64> {
        let throw = self.throw.as_ref()?;
        throw.plant.is_infinite().then_some(SUNK)
    }

    fn sprung(&self, side: usize, leg: &Leg) -> (Roll, Spring) {
        let roll = self.roll(side, leg.spot, leg.deg, jump::PLANT_TO_TAKEOFF);
        let spring = Spring::new(&self.body, roll.spot(leg, 0.0), self.script.height);
        (roll, spring)
    }

    /// この足で、`tick` 秒ずつ踏み切ってみる。
    fn spring_up(&self, side: usize, leg: Leg, tick: f64) -> Takeoff {
        let h = self.script.height;
        let (roll, spring) = self.sprung(side, &leg);
        let mut b = self.body;
        let mut t = 0.0;
        loop {
            let spot = roll.spot(&leg, t);
            let load = spring.load(&b, spot, h, t);
            let lifted = t > SPRUNG && load <= 0.0;
            if lifted || t >= CONTACT[1] {
                let past = dot(sub(b.at, spot), self.body.v);
                return Takeoff {
                    body: b,
                    long: t,
                    rises: lifted && b.vz > 0.5 && past > 0.0,
                };
            }
            b.advance(Some((spot, load)), self.tilt_to, tick);
            t += tick;
        }
    }
}
