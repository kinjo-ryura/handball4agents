//! 足を着く所と時刻から、体の道筋を出す（試し）。プレーと並びの動き（src/pose.rs・src/steps.rs）とは、つながっていない。
//!
//! 決まりは 1 つ。床は、着いている足から体へ向かってしか押し返さない。
//! だから体は、足から離れる向きにしか加速できず、宙では速さも向きも変えられない。
//! 行きたい向きと速さ（`Wish`）に対して、1 歩ごとに、次の足を着く所といつ離すかを選び、体の道筋はそこから出る。
//! 数字が測った値か仮の値かは docs/footing.md。

use crate::gait;
use crate::play::{GRAVITY as G, Point3};
use crate::pose::Joints;
use crate::running;

type Point2 = [f64; 2];

const DT: f64 = 0.001;
/// 足を離す時を探す刻み（秒）。
const TICK: f64 = 0.005;

// 身長に対する比（src/pose.rs と同じ）。
const THIGH: f64 = 0.245;
const SHANK: f64 = 0.246;
const TRUNK: f64 = 0.288;
const HEAD: f64 = 0.115;
const HALF_HIPS: f64 = 0.05;
const HALF_SHOULDERS: f64 = 0.11;
const UPPER_ARM: f64 = 0.186;
const FOREARM: f64 = 0.216;
const ANKLE: f64 = 0.07;
const TOE_TO_ANKLE: f64 = 0.22;
const HEEL_TO_ANKLE: f64 = 0.06;
const FOOT: f64 = TOE_TO_ANKLE + HEEL_TO_ANKLE;
/// 足首から、指の付け根まで。
const BALL_TO_ANKLE: f64 = 0.15;

/// 床を押す脚は、膝を伸ばし切らない。いちばん伸ばした時の長さ（膝を 20 度曲げた脚。伸ばし切った脚に対する比）。
const STRAIGHTEST: f64 = 0.985;

/// 立って構える人と、走る人が足を着く時の、腰の高さ（身長に対する比）。
const STAND_HIPS: f64 = 0.495;
const RUN_HIPS: f64 = 0.475;
/// 足を遠くへ着くために沈める限り。
const LOWEST_HIPS: f64 = 0.42;
/// 構えた両足の間（身長に対する比）。
const STANCE_WIDTH: f64 = 0.2;
/// 振り子の長さは、腰の高さの何倍か。
const PENDULUM: f64 = 1.22;
/// 走る・歩く足を、体の真下から外へずらす幅（身長に対する比）。
const HALF_STEP_WIDTH: f64 = 0.03;
/// 足を、体の真ん中を越えて逆の側へ着ける限り（m）。
const CROSS: f64 = 0.05;
/// かかとを上げて、脚が伸びる分（m）。
const HEEL_RISE: f64 = 0.12;
/// 足の裏の中で、床を押す点を動かせる幅（m）。
const SOLE: f64 = 0.08;
/// 動き出す前に、床を押す点を後ろへ移している長さ（秒）。
const LEAN: f64 = 0.3;
/// 離した足を、次に着けるまでの短い限り（秒）。
const MIN_SWING: f64 = 0.2;
/// 走る脚を、離してから次に着けるまでの短い限り（秒）。
const FAST_SWING: f64 = 0.33;
/// 止まる最後の 1 歩から、もう片方の足をそろえるまで（秒）。
const SETTLE: f64 = 0.45;
/// 胸が向きを変える速さの限り（度/秒）。
const TURN: f64 = 300.0;
/// 走っている間に、胸が進む向きより先に回る限り（度）。
const LEAD: f64 = 30.0;
/// 止まり切ったとみなす速さ（m/秒）。
const STILL: f64 = 0.8;
/// 走る足が着いている、いちばん短い長さ（秒）。
const SHORTEST_CONTACT: f64 = 0.1;
/// 床を押す力の限り（体重の何倍か）。
const MOST_PUSH: f64 = 3.0;
/// 腰の高さの予定を追う強さ（1/秒）。
const FOLLOW: f64 = 30.0;
/// 体の傾きが、加速に追いつくまで（秒）。
const TILT: f64 = 0.3;
/// 加速する脚が、伸ばしながら押す強さ（着いている間をならして、体重の何倍か）。
const DRIVE: f64 = 1.525;
/// 望む速さと同じとみなす違い（m/秒）。
const NEAR: f64 = 0.1;
/// 望む速さとの違いがここまで開くと、脚をいちばん速く振る（m/秒）。
const HURRY: f64 = 1.0;

/// その時刻から、行きたい向き（度）と速さ（m/秒）。速さ 0 は、止まって立つ。
#[derive(Debug, Clone, Copy)]
pub struct Wish {
    pub at: f64,
    pub speed: f64,
    pub deg: f64,
}

/// 1 人が、構えてから何をしたいか。
#[derive(Debug, Clone)]
pub struct Script {
    pub height: f64,
    pub start: Point2,
    pub facing: f64,
    pub wishes: Vec<Wish>,
    pub duration: f64,
}

/// 足が床に着いている間。`spot` は足首の真下。
#[derive(Debug, Clone, Copy)]
pub struct Contact {
    /// 0 が左、1 が右。
    pub side: usize,
    pub spot: Point2,
    pub deg: f64,
    pub down: f64,
    pub up: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct Sample {
    pub at: Point2,
    pub velocity: Point2,
    pub height: f64,
    pub facing: f64,
    /// 体を傾けている向きと強さ（ならした加速。m/秒²）。
    pub lean: Point2,
}

/// 計算した道筋。
pub struct Walk {
    height: f64,
    pub samples: Vec<Sample>,
    pub contacts: Vec<Contact>,
}

#[derive(Clone, Copy)]
struct Leg {
    spot: Point2,
    deg: f64,
    down: bool,
    /// 着いた、または離れた時刻。
    since: f64,
    lift_at: f64,
}

/// 足が着いている間の、腰の高さの予定。始めと終わりの高さと速さをつなぐ。
#[derive(Clone, Copy)]
struct Rise {
    from: f64,
    to: f64,
    z: [f64; 2],
    vz: [f64; 2],
}

impl Rise {
    /// 高さ・速さ・加速。
    fn at(&self, t: f64) -> [f64; 3] {
        let long = self.to - self.from;
        if t >= self.to || long <= 0.0 {
            return [self.z[1], 0.0, 0.0];
        }
        let s = (t - self.from) / long;
        let [z0, z1] = self.z;
        let [v0, v1] = [self.vz[0] * long, self.vz[1] * long];
        let (s2, s3) = (s * s, s * s * s);
        let z = (2.0 * s3 - 3.0 * s2 + 1.0) * z0
            + (s3 - 2.0 * s2 + s) * v0
            + (3.0 * s2 - 2.0 * s3) * z1
            + (s3 - s2) * v1;
        let vz = (6.0 * s2 - 6.0 * s) * (z0 - z1)
            + (3.0 * s2 - 4.0 * s + 1.0) * v0
            + (3.0 * s2 - 2.0 * s) * v1;
        let az = (12.0 * s - 6.0) * (z0 - z1) + (6.0 * s - 4.0) * v0 + (6.0 * s - 2.0) * v1;
        [z, vz / long, az / (long * long)]
    }
}

enum Mode {
    /// 両足で立つ。動き出す前は、床を押す点を移し始めた時刻と、最初に上げる足を持つ。
    Stand(Option<(f64, usize)>),
    Go,
    /// 最後の 1 歩で止まり、もう片方の足をそろえる。
    Settle,
}

struct Runner<'a> {
    script: &'a Script,
    t: f64,
    at: Point2,
    v: Point2,
    z: f64,
    vz: f64,
    facing: f64,
    legs: [Leg; 2],
    next: Option<(usize, f64)>,
    rise: Rise,
    mode: Mode,
    /// 立つ時に、体を置く所。
    home: Point2,
    wished: Point2,
    lean: Point2,
    contacts: Vec<Contact>,
}

pub fn walk(script: &Script) -> Walk {
    let h = script.height;
    let left = left_of(script.facing);
    let half = STANCE_WIDTH * h / 2.0;
    let leg = |sign: f64| Leg {
        spot: add(script.start, scale(left, sign * half)),
        deg: script.facing,
        down: true,
        since: 0.0,
        lift_at: f64::INFINITY,
    };
    let z = STAND_HIPS * h;
    let mut r = Runner {
        script,
        t: 0.0,
        at: script.start,
        v: [0.0; 2],
        z,
        vz: 0.0,
        facing: script.facing,
        legs: [leg(1.0), leg(-1.0)],
        next: None,
        rise: Rise {
            from: 0.0,
            to: 0.0,
            z: [z, z],
            vz: [0.0; 2],
        },
        mode: Mode::Stand(None),
        home: script.start,
        wished: [0.0; 2],
        lean: [0.0; 2],
        contacts: vec![],
    };
    let count = (script.duration / DT).round() as usize;
    let mut samples = Vec::with_capacity(count + 1);
    for n in 0..=count {
        r.t = n as f64 * DT;
        r.decide();
        samples.push(Sample {
            at: r.at,
            velocity: r.v,
            height: r.z,
            facing: r.facing,
            lean: r.lean,
        });
        r.advance();
    }
    for side in 0..2 {
        if r.legs[side].down {
            r.close(side, f64::INFINITY);
        }
    }
    r.contacts.sort_by(|a, b| a.down.total_cmp(&b.down));
    Walk {
        height: h,
        samples,
        contacts: r.contacts,
    }
}

impl Runner<'_> {
    fn wish(&self) -> Point2 {
        let now = self.script.wishes.iter().rfind(|w| w.at <= self.t);
        now.map_or([0.0; 2], |w| scale(heading(w.deg), w.speed))
    }

    fn close(&mut self, side: usize, up: f64) {
        let leg = self.legs[side];
        self.contacts.push(Contact {
            side,
            spot: leg.spot,
            deg: leg.deg,
            down: leg.since,
            up,
        });
    }

    fn lift(&mut self, side: usize) {
        self.close(side, self.t);
        self.legs[side].down = false;
        self.legs[side].since = self.t;
    }

    fn leg_length(&self) -> f64 {
        (THIGH + SHANK) * STRAIGHTEST * self.script.height
    }

    /// 腰がこの高さの時に、足を体から離して着ける限り。
    fn reach(&self, z: f64) -> f64 {
        self.reach_with(z, 0.0)
    }

    /// かかとを `rise` だけ上げた時の限り。
    fn reach_with(&self, z: f64, rise: f64) -> f64 {
        let up = z - ANKLE;
        ((self.leg_length() + rise).powi(2) - up * up)
            .max(0.0)
            .sqrt()
    }

    /// 足を離す・着く・立つ・動き出すを決める。
    fn decide(&mut self) {
        let wish = self.wish();
        if length(wish) > 0.1 {
            // 走っている間の胸は、進んでいる向きから、行きたい向きへ少しだけ先に回る。
            let mut to = wish[1].atan2(wish[0]).to_degrees();
            if length(self.v) > STILL {
                let going = self.v[1].atan2(self.v[0]).to_degrees();
                to = going + wrap(to - going).clamp(-LEAD, LEAD);
            }
            let turn = wrap(to - self.facing).clamp(-TURN * DT, TURN * DT);
            self.facing = wrap(self.facing + turn);
        }
        match self.mode {
            Mode::Stand(None) if length(wish) > 0.1 => {
                // 行きたい向きで前にある足を上げ、後ろの足で押す。
                let lead = dot(sub(self.legs[0].spot, self.legs[1].spot), unit(wish));
                let first = if lead > 0.05 { 0 } else { 1 };
                self.mode = Mode::Stand(Some((self.t, first)));
            }
            Mode::Stand(Some(_)) if length(wish) <= 0.1 => self.mode = Mode::Stand(None),
            Mode::Stand(Some((since, first))) => {
                // 体が倒れていく先が、残す足のつま先を越えたら、足を上げる。
                let falling = add(self.at, scale(self.v, 1.0 / self.stiff(1.0)));
                let past = dot(sub(falling, self.legs[1 - first].spot), unit(wish));
                if past >= BALL_TO_ANKLE || self.t - since >= LEAN {
                    self.set_off(first);
                }
            }
            _ => {}
        }
        if matches!(self.mode, Mode::Settle) && self.next.is_none() {
            let rear = if self.legs[0].since < self.legs[1].since {
                0
            } else {
                1
            };
            let w = (G / (PENDULUM * self.z)).sqrt();
            let falling = add(self.at, scale(self.v, 1.0 / w));
            let waited = self.t - self.legs[1 - rear].since;
            if length(sub(falling, self.home)) < SOLE / 2.0 || waited > 1.0 {
                self.lift(rear);
                self.next = Some((rear, self.t + SETTLE));
            }
        }
        if matches!(self.mode, Mode::Go) {
            if wish != self.wished
                && let Some(side) = self.resting()
            {
                self.rest_on(side, wish, self.rise.z[1]);
            }
            for side in 0..2 {
                let leg = self.legs[side];
                if !leg.down {
                    continue;
                }
                let other = self.legs[1 - side];
                let from_foot = sub(self.at, leg.spot);
                let stretched = length(from_foot).hypot(self.z - ANKLE);
                let stretched = stretched > self.leg_length() + HEEL_RISE;
                // 体を任せていない足は、押せば望む速さに近づく間、着けたまま残す。
                let done = if self.resting() == Some(side) {
                    self.t >= leg.lift_at
                } else {
                    dot(sub(wish, self.v), from_foot) <= 0.0
                };
                if !(stretched || done) {
                    continue;
                }
                self.lift(side);
                if other.down {
                    self.rest_on(1 - side, wish, self.rise.z[1]);
                } else if let Some((_, at)) = self.next.as_mut()
                    && self.t < leg.lift_at
                {
                    // 見込みより早く離れた分だけ、次の足も早める。浮く長さは変えない。
                    *at = (*at - (leg.lift_at - self.t)).max(other.since + MIN_SWING);
                }
            }
        }
        self.wished = wish;
        // 宙から、足を着く高さまで降りてきたら、予定より早くても着く。
        let fallen = self.legs.iter().all(|l| !l.down) && self.vz < 0.0 && self.z <= self.rise.z[1];
        if let Some((side, at)) = self.next
            && (self.t >= at || fallen && self.t >= self.legs[side].since + MIN_SWING)
        {
            if self.legs[side].down {
                self.lift(side);
                self.next = Some((side, self.t + MIN_SWING));
            } else {
                self.land(side, wish);
            }
        }
    }

    /// 体を任せている足。両足が着いていれば、後から着いたほう。
    fn resting(&self) -> Option<usize> {
        let [l, r] = self.legs;
        match (l.down, r.down) {
            (false, false) => None,
            (true, false) => Some(0),
            (false, true) => Some(1),
            (true, true) => Some(if l.since >= r.since { 0 } else { 1 }),
        }
    }

    fn stiff(&self, load: f64) -> f64 {
        (load * G / (PENDULUM * self.z)).sqrt()
    }

    /// この点から押し続けて、望む速さにいちばん近づくまでの長さ（秒）。脚が伸び切れば、そこまで。
    fn useful(&self, ankle: Point2, ahead: Point2, wish: Point2, load: f64, to: f64) -> f64 {
        let w = self.stiff(load);
        let from = sub(sub(self.at, ankle), ahead);
        // 離す時の腰の高さで、脚が伸び切るかを見る。
        let most = self.reach_with(self.z.max(to), HEEL_RISE);
        let mut offs = vec![length(sub(wish, self.v))];
        while offs.len() < 120 {
            let t = offs.len() as f64 * TICK;
            let (sh, ch) = ((w * t).sinh(), (w * t).cosh());
            // 脚が伸び切るかは足首から測る。押す点は、その少し前にある。
            let pushed = add(scale(from, ch), scale(self.v, sh / w));
            if length(add(pushed, ahead)) > most {
                break;
            }
            offs.push(length(sub(
                wish,
                add(scale(from, w * sh), scale(self.v, ch)),
            )));
        }
        // 同じくらい近づく時が 2 度あれば、後のほう。その間、足は体を支えている。
        let least = offs.iter().copied().fold(f64::INFINITY, f64::min);
        let turns = |n: usize| {
            let after = offs.get(n + 1).is_none_or(|next| offs[n] <= *next);
            (n == 0 || offs[n] <= offs[n - 1]) && after && offs[n] <= least + NEAR
        };
        (0..offs.len()).rfind(|n| turns(*n)).unwrap_or(0) as f64 * TICK
    }

    /// 着いている足に体を任せる。離す時刻・もう片方を着く時刻・腰の高さは、同じ 1 つの予定から出す。
    fn rest_on(&mut self, side: usize, wish: Point2, to: f64) {
        let leg = self.legs[side];
        let other = self.legs[1 - side];
        // 浮く長さは、床を押した強さで決まる。速さに乗った走りは実測の強さ、加速は伸ばして押す強さ、止まる脚は跳ね返さない。
        let push = self.strength(wish);
        let middle = scale(heading(leg.deg), (BALL_TO_ANKLE - HEEL_TO_ANKLE) / 2.0);
        let (mut single, mut flight, mut load) = (0.0, 0.0, 1.0);
        for _ in 0..3 {
            single = self
                .useful(leg.spot, middle, wish, load, to)
                .max(SHORTEST_CONTACT);
            flight = if other.down {
                0.0
            } else {
                single * (push - 1.0)
            };
            load = (single + flight) / single;
        }
        self.legs[side].lift_at = self.t + single;
        // 脚を振り終えるまでは、着けない。その分は、体が落ちる。
        let ready = other.since + FAST_SWING;
        self.next = (!other.down).then_some((1 - side, (self.t + single + flight).max(ready)));
        self.rise = Rise {
            from: self.t,
            to: self.t + single,
            z: [self.z, to],
            vz: [self.vz, G * flight / 2.0],
        };
    }

    /// 足が着いている間をならして、体重の何倍で床を押すか。
    fn strength(&self, wish: Point2) -> f64 {
        let pace = length(self.v).max(length(wish));
        let step = gait::tread(pace);
        let steady = step / (2.0 * step - gait::in_air(pace)).min(step);
        let faster = ((length(wish) - length(self.v)) / HURRY).clamp(0.0, 1.0);
        let slower = ((length(self.v) - length(wish)) / HURRY).clamp(0.0, 1.0);
        steady + (DRIVE - steady) * faster + (1.0 - steady) * slower
    }

    /// 立った所から、最初の足を上げる。
    fn set_off(&mut self, first: usize) {
        self.lift(first);
        self.next = Some((first, self.t + MIN_SWING));
        self.rise = Rise {
            from: self.t,
            to: self.t + MIN_SWING,
            z: [self.z, RUN_HIPS * self.script.height],
            vz: [self.vz, 0.0],
        };
        self.mode = Mode::Go;
    }

    fn land(&mut self, side: usize, wish: Point2) {
        let h = self.script.height;
        let left = left_of(self.facing);
        let out = if side == 0 { 1.0 } else { -1.0 };
        // 止まり切ったら、着いている足の横にそろえて立つ。
        let stopped = length(wish) < 0.1 && length(self.v) < STILL && self.legs[1 - side].down;
        if matches!(self.mode, Mode::Settle) || stopped {
            // 体が倒れていく先が、両足の真ん中に来るように着く。
            let other = self.legs[1 - side].spot;
            let ahead = heading(self.facing);
            let falling = add(self.at, scale(self.v, 1.0 / self.stiff(1.0)));
            let short = 2.0 * dot(sub(falling, other), ahead);
            let spot = add(other, scale(left, out * STANCE_WIDTH * h));
            let spot = add(spot, scale(ahead, short));
            self.home = lerp(other, spot, 0.5);
            self.legs[1 - side].lift_at = f64::INFINITY;
            self.rise = Rise {
                from: self.t,
                to: self.t + SETTLE,
                z: [self.z, STAND_HIPS * h],
                vz: [self.vz, 0.0],
            };
            self.put(side, spot, f64::INFINITY);
            self.next = None;
            self.mode = Mode::Stand(None);
            return;
        }
        // 止まって立つつもりで、この 1 歩で止まれる所に足が届くなら、そこに着いて終える。
        if length(wish) < 0.1 {
            let w = self.stiff(1.0);
            let stop = scale(self.v, 1.0 / (w * (w * SETTLE).tanh()));
            if length(stop) <= self.reach(self.z) {
                let spot = add(self.at, stop);
                // 体が前の足の上に来るまでは、後ろの足も着けたまま支える。
                self.home = add(spot, scale(left, -out * SOLE / 2.0));
                self.put(side, spot, f64::INFINITY);
                let rear = &mut self.legs[1 - side];
                rear.lift_at = f64::INFINITY;
                self.next = (!rear.down).then(|| (1 - side, rear.since + SETTLE));
                self.rise = Rise {
                    from: self.t,
                    to: self.t + SETTLE,
                    z: [self.z, STAND_HIPS * h],
                    vz: [self.vz, 0.0],
                };
                self.mode = Mode::Settle;
                return;
            }
        }
        let pace = length(self.v).max(length(wish));
        let step = gait::tread(pace);
        let single = (2.0 * step - gait::in_air(pace)).min(step);
        let w = self.stiff(self.strength(wish));
        let (sh, ch) = ((w * single).sinh(), (w * single).cosh());
        // この足を離す時に、望む速さになる所。
        let wanted = scale(sub(scale(self.v, ch), wish), 1.0 / (w * sh));
        let wanted = add(wanted, scale(left, out * HALF_STEP_WIDTH * h));
        // 脚は伸び切るまでしか押せない。離す時に体が足から離れすぎる所には、着かない。
        let leaving = sub(scale(self.v, sh / w), scale(wanted, ch));
        let most = self.reach_with(self.z, HEEL_RISE);
        let mut offset = if length(leaving) > most {
            let leaving = scale(leaving, most / length(leaving));
            scale(sub(scale(self.v, sh / w), leaving), 1.0 / ch)
        } else {
            wanted
        };
        // 傾いた体の真ん中は、床では加速の逆へずれている。脚が交わるかは、そこから測る。
        let under = scale(self.lean, -self.z / G);
        let aside = dot(sub(offset, under), left) * out;
        if aside < -CROSS {
            offset = sub(offset, scale(left, out * (aside + CROSS)));
        }
        let reach = self.reach(self.z);
        if length(offset) > reach {
            offset = scale(offset, reach / length(offset));
        }
        // 届かなかった分は、次の歩のために腰を沈める。
        let mut to = RUN_HIPS * h;
        while to > LOWEST_HIPS * h && self.reach(to) < length(wanted) {
            to -= 0.005;
        }
        // 押す点は、着いている間の真ん中で、足首より少し前にある。
        let middle = scale(heading(self.facing), (BALL_TO_ANKLE - HEEL_TO_ANKLE) / 2.0);
        self.put(side, sub(add(self.at, offset), middle), f64::INFINITY);
        self.rest_on(side, wish, to);
    }

    fn put(&mut self, side: usize, spot: Point2, lift_at: f64) {
        self.legs[side] = Leg {
            spot,
            deg: self.facing,
            down: true,
            since: self.t,
            lift_at,
        };
    }

    /// 足の裏で押している点。着いている間に、かかとから指の付け根へ移る。
    fn rolled(&self, leg: &Leg) -> Point2 {
        let s = (self.t - leg.since) / (leg.lift_at - leg.since).max(DT);
        let ahead = -HEEL_TO_ANKLE + (HEEL_TO_ANKLE + BALL_TO_ANKLE) * s.clamp(0.0, 1.0);
        add(leg.spot, scale(heading(leg.deg), ahead))
    }

    /// 床を押している点と、体重の何倍で押しているか。宙なら None。
    fn push(&self) -> Option<(Point2, f64)> {
        let down: Vec<&Leg> = self.legs.iter().filter(|l| l.down).collect();
        // 腰の高さの予定を追う。床を押す力には限りがある。
        let [z, vz, az] = self.rise.at(self.t);
        let az = az + 2.0 * FOLLOW * (vz - self.vz) + FOLLOW * FOLLOW * (z - self.z);
        let weight = (1.0 + az / G).clamp(0.0, MOST_PUSH);
        let spot = match (&self.mode, &down[..]) {
            (_, &[]) => return None,
            (Mode::Go, &[one]) => self.rolled(one),
            (Mode::Go, &[a, b]) => self.rolled(if a.since >= b.since { a } else { b }),
            (mode, &[first, ..]) => {
                let last = down[down.len() - 1];
                let w = (G / (PENDULUM * self.z)).sqrt();
                let falling = add(self.at, scale(self.v, 1.0 / w));
                let want = match mode {
                    // 動き出す前は、体が倒れていく先を、残す足の 1 足ぶん前へ送る。
                    Mode::Stand(Some((_, first))) => {
                        let stay = self.legs[1 - *first].spot;
                        let to = add(stay, scale(unit(self.wish()), FOOT));
                        add(falling, sub(falling, to))
                    }
                    _ => add(falling, sub(falling, self.home)),
                };
                // 両足を結ぶ線の上と、そこから足の裏の幅まで。
                let along = sub(last.spot, first.spot);
                let s = dot(sub(want, first.spot), along) / dot(along, along).max(1e-9);
                let on = lerp(first.spot, last.spot, s.clamp(0.0, 1.0));
                let off = sub(want, on);
                add(on, scale(unit(off), length(off).min(SOLE)))
            }
        };
        Some((spot, weight))
    }

    fn advance(&mut self) {
        let mut gained = [0.0; 2];
        match self.push() {
            Some((spot, weight)) => {
                gained = scale(sub(self.at, spot), weight * G / (PENDULUM * self.z));
                self.v = add(self.v, scale(gained, DT));
                self.vz += (weight - 1.0) * G * DT;
            }
            None => self.vz -= G * DT,
        }
        self.lean = add(self.lean, scale(sub(gained, self.lean), DT / TILT));
        self.z = (self.z + self.vz * DT).max(0.3 * self.script.height);
        self.at = add(self.at, scale(self.v, DT));
    }
}

impl Walk {
    pub fn duration(&self) -> f64 {
        (self.samples.len() - 1) as f64 * DT
    }

    pub fn sample(&self, t: f64) -> Sample {
        let n = (t / DT).round().max(0.0) as usize;
        self.samples[n.min(self.samples.len() - 1)]
    }

    /// その足の、今の接地か、前の接地と次の接地。
    fn foot(&self, side: usize, t: f64) -> (Option<&Contact>, Option<&Contact>) {
        let mut mine = self.contacts.iter().filter(|c| c.side == side);
        let mut before = None;
        for c in mine.by_ref() {
            if c.down > t {
                return (before, Some(c));
            }
            before = Some(c);
            if t < c.up {
                return (before, None);
            }
        }
        (before, None)
    }

    fn hip(&self, s: &Sample, side: usize) -> Point3 {
        let out = if side == 0 { 1.0 } else { -1.0 };
        let p = add(
            s.at,
            scale(left_of(s.facing), out * HALF_HIPS * self.height),
        );
        [p[0], p[1], s.height]
    }

    /// 足首と、足の裏の角度（ラジアン。つま先が上なら正）と、つま先の向き（度）。
    fn ankle(&self, side: usize, t: f64) -> (Point3, f64, f64) {
        let h = self.height;
        let now = self.sample(t);
        let planted = |c: &Contact, at: f64| {
            let hip = self.hip(&self.sample(at), side);
            let way = heading(c.deg);
            let toe = add(c.spot, scale(way, TOE_TO_ANKLE));
            // 脚が届かなければ、つま先を残してかかとを上げる。
            let mut pitch: f64 = 0.0;
            loop {
                let (sin, cos) = pitch.sin_cos();
                let back = TOE_TO_ANKLE * cos - ANKLE * sin;
                let flat = sub(toe, scale(way, back));
                let ankle = [flat[0], flat[1], TOE_TO_ANKLE * sin + ANKLE * cos];
                if length3(sub3(ankle, hip)) <= (THIGH + SHANK) * STRAIGHTEST * h || pitch > 1.2 {
                    return (ankle, -pitch, c.deg);
                }
                pitch += 0.02;
            }
        };
        match self.foot(side, t) {
            (Some(c), None) if t < c.up => planted(c, t),
            (Some(from), to) => {
                // 宙の脚は、実測の曲線をなぞり、離れた所と着く所に合うように寄せる。
                // 着く前に終わる時は、着く所が無いので、曲線のまま振る。
                let long = match to {
                    Some(to) => to.down - from.up,
                    None => gait::in_air(length(now.velocity)),
                };
                let s = ((t - from.up) / long.max(DT)).min(1.0);
                let shape = |at: f64, s: f64| {
                    let body = self.sample(at);
                    let speed = length(body.velocity).max(running::SLOWEST);
                    let [thigh, knee, sole] = running::swing(speed, s);
                    let (hs, hc) = thigh.to_radians().sin_cos();
                    let (ks, kc) = (thigh - knee).to_radians().sin_cos();
                    let ahead = scale(heading(body.facing), (THIGH * hs + SHANK * ks) * h);
                    let hip = self.hip(&body, side);
                    let down = (THIGH * hc + SHANK * kc) * h;
                    ([hip[0] + ahead[0], hip[1] + ahead[1], hip[2] - down], sole)
                };
                let (left, _, _) = planted(from, from.up);
                let landing = match to {
                    Some(to) => sub3(planted(to, to.down).0, shape(to.down, 1.0).0),
                    None => [0.0; 3],
                };
                let (here, sole) = shape(t, s);
                let gap = lerp3(sub3(left, shape(from.up, 0.0).0), landing, s);
                let mut ankle = add3(here, gap);
                // 寄せた分で、脚の長さを越えさせない。
                let hip = self.hip(&now, side);
                let far = length3(sub3(ankle, hip)) / ((THIGH + SHANK) * h);
                if far > 1.0 {
                    ankle = lerp3(hip, ankle, 1.0 / far);
                }
                // 離れる時と着く時は、床に着いていた時の足の裏の角度につなぐ。
                let free = (s.min(1.0 - s) * 5.0).clamp(0.0, 1.0);
                let deg = from.deg + wrap(to.map_or(now.facing, |to| to.deg) - from.deg) * s;
                // 足先もかかとも、床より下へは行かない。
                let pitch = sole.to_radians() * free;
                let (sin, cos) = pitch.sin_cos();
                let low = (TOE_TO_ANKLE * sin).min(-HEEL_TO_ANKLE * sin) - ANKLE * cos;
                ankle[2] = ankle[2].max(-low);
                (ankle, pitch, deg)
            }
            (None, Some(c)) => planted(c, t),
            (None, None) => (self.hip(&now, side), 0.0, now.facing),
        }
    }

    pub fn joints(&self, t: f64) -> Joints {
        let h = self.height;
        let now = self.sample(t);
        let (ahead, left) = (heading(now.facing), left_of(now.facing));
        let speed = length(now.velocity);
        let hips = [now.at[0], now.at[1], now.height];
        let hip = [self.hip(&now, 0), self.hip(&now, 1)];
        let feet = [self.ankle(0, t), self.ankle(1, t)];
        let flat = |v: Point2, z: f64| [v[0], v[1], z];
        let foot = |side: usize, along: f64| {
            let (ankle, pitch, deg) = feet[side];
            let (sin, cos) = pitch.sin_cos();
            let way = heading(deg);
            let sole = flat(scale(way, cos), sin);
            let under = flat(scale(way, sin), -cos);
            add3(ankle, add3(scale3(sole, along), scale3(under, ANKLE)))
        };
        let knee = |side: usize| {
            // 膝は、胸の向きへ曲げる。脚が横へ開いていても、膝は横へ出さない。
            let way = unit3(sub3(feet[side].0, hip[side]));
            let along = dot3(flat(ahead, 0.0), way);
            let aside = dot3(flat(left, 0.0), way);
            let lift = 0.3 * along;
            let back = aside * (along + lift * way[2]) / (1.0 - aside * aside).max(1e-6);
            let forward = flat(add(ahead, scale(left, back)), lift);
            bent(hip[side], feet[side].0, THIGH * h, SHANK * h, forward)
        };
        // 胴は、加速の向きへ倒す。走る人は、その上に前へ倒れる。
        let lean = add(
            scale(now.lean, 1.0 / G),
            scale(ahead, 12f64.to_radians().tan() * (speed / 3.5).min(1.0)),
        );
        let up = unit3(flat(lean, 1.0));
        let neck = add3(hips, scale3(up, TRUNK * h));
        let head = add3(neck, scale3(up, HEAD * h));
        let shoulder =
            [1.0, -1.0].map(|out| add3(neck, flat(scale(left, out * HALF_SHOULDERS * h), 0.0)));
        // 腕は、逆の脚と一緒に振る。
        let stride = dot(
            sub([feet[0].0[0], feet[0].0[1]], [feet[1].0[0], feet[1].0[1]]),
            ahead,
        );
        let bend = (15.0 + 75.0 * gait::moving(speed)).to_radians();
        let arm = |side: usize| {
            let front = if side == 0 { -stride } else { stride };
            let swing = 40f64.to_radians() * (front / 0.9).clamp(-1.0, 1.0);
            let along = |angle: f64| flat(scale(ahead, angle.sin()), -angle.cos());
            let elbow = add3(shoulder[side], scale3(along(swing), UPPER_ARM * h));
            let hand = add3(elbow, scale3(along(swing + bend), FOREARM * h));
            (elbow, hand)
        };
        let arms = [arm(0), arm(1)];
        Joints {
            head,
            neck,
            hips,
            shoulder,
            elbow: [arms[0].0, arms[1].0],
            hand: [arms[0].1, arms[1].1],
            hip,
            knee: [knee(0), knee(1)],
            ankle: [feet[0].0, feet[1].0],
            heel: [foot(0, -HEEL_TO_ANKLE), foot(1, -HEEL_TO_ANKLE)],
            toe: [foot(0, TOE_TO_ANKLE), foot(1, TOE_TO_ANKLE)],
        }
    }
}

/// 骨 2 本の間の関節。`bend` の側へ曲げる。
fn bent(from: Point3, to: Point3, upper: f64, lower: f64, bend: Point3) -> Point3 {
    let gap = sub3(to, from);
    let d = length3(gap).clamp((upper - lower).abs() + 1e-6, upper + lower);
    let way = unit3(gap);
    let along = (upper * upper - lower * lower + d * d) / (2.0 * d);
    let off = (upper * upper - along * along).max(0.0).sqrt();
    let side = unit3(sub3(bend, scale3(way, dot3(bend, way))));
    add3(from, add3(scale3(way, along), scale3(side, off)))
}

fn heading(deg: f64) -> Point2 {
    let (s, c) = deg.to_radians().sin_cos();
    [c, s]
}

fn left_of(deg: f64) -> Point2 {
    heading(deg + 90.0)
}

fn wrap(deg: f64) -> f64 {
    (deg + 540.0).rem_euclid(360.0) - 180.0
}

fn add(a: Point2, b: Point2) -> Point2 {
    [a[0] + b[0], a[1] + b[1]]
}

fn sub(a: Point2, b: Point2) -> Point2 {
    [a[0] - b[0], a[1] - b[1]]
}

fn scale(a: Point2, k: f64) -> Point2 {
    [a[0] * k, a[1] * k]
}

fn dot(a: Point2, b: Point2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn length(a: Point2) -> f64 {
    a[0].hypot(a[1])
}

fn unit(a: Point2) -> Point2 {
    let l = length(a);
    if l < 1e-9 {
        [0.0; 2]
    } else {
        scale(a, 1.0 / l)
    }
}

fn lerp(a: Point2, b: Point2, s: f64) -> Point2 {
    add(scale(a, 1.0 - s), scale(b, s))
}

fn add3(a: Point3, b: Point3) -> Point3 {
    std::array::from_fn(|i| a[i] + b[i])
}

fn sub3(a: Point3, b: Point3) -> Point3 {
    std::array::from_fn(|i| a[i] - b[i])
}

fn scale3(a: Point3, k: f64) -> Point3 {
    a.map(|x| x * k)
}

fn dot3(a: Point3, b: Point3) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn length3(a: Point3) -> f64 {
    dot3(a, a).sqrt()
}

fn unit3(a: Point3) -> Point3 {
    let l = length3(a);
    if l < 1e-9 {
        [0.0; 3]
    } else {
        scale3(a, 1.0 / l)
    }
}

fn lerp3(a: Point3, b: Point3, s: f64) -> Point3 {
    add3(scale3(a, 1.0 - s), scale3(b, s))
}
