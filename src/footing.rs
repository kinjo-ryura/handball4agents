//! 足を着く所と時刻から、体の道筋を出す（試し）。プレーと並びの動き（src/pose.rs・src/steps.rs）とは、つながっていない。
//!
//! 決まりは 1 つ。床は、着いている足から体へ向かってしか押し返さない。
//! だから体は、足から離れる向きにしか加速できず、宙では速さも向きも変えられない。
//! 行きたい向きと速さ（`Wish`）に対して、1 歩ごとに、足を着く所と離す時を選ぶ。選ぶときは、動かすのと同じ計算で先を試す。
//! 姿は src/footing/figure.rs。数字が測った値か仮の値かは docs/footing.md。

mod figure;
mod guarding;
mod leap;
mod throwing;
mod vector;

use crate::gait;
use crate::play::{FOOT_LENGTH, GRAVITY as G};
use crate::pose::{Ball, HALF_HIPS, LOWEST, SHANK, THIGH, TOE_TO_ANKLE, ankle_from};
use crate::pose::{going, waiting};
pub use guarding::{Eyes, Guard, Seen};
pub use leap::Shot;
use leap::{Spring, airborne};
pub use throwing::Throw;
use vector::*;

const DT: f64 = 0.001;
/// 1 歩を選ぶときに、先を試す刻み（秒）。
const TICK: f64 = 0.005;

// 足の大きさ（m）。
const HEEL_TO_ANKLE: f64 = FOOT_LENGTH - TOE_TO_ANKLE;
/// 足首から、指の付け根まで。
const BALL_TO_ANKLE: f64 = 0.15;

/// 床を押す脚は、膝を伸ばし切らない。いちばん伸ばした時の長さ（膝を 20 度曲げた脚。伸ばし切った脚に対する比）。
const STRAIGHTEST: f64 = 0.985;
/// 足を離す時に、かかとを上げる限り（度）。
const TIPTOE: f64 = 60.0;
/// 胴を倒したときに、重心が腰より先へ出る長さ（身長に対する比。真横まで倒したとき）。
const TOP_HEAVY: f64 = 0.122;

/// 構えた両足の間（身長に対する比）。
const STANCE_WIDTH: f64 = 0.2;
/// 振り子の長さは、腰の高さの何倍か。
const PENDULUM: f64 = 1.22;
/// 走る・歩く足を、体の真下から外へずらす幅（身長に対する比）。
const HALF_STEP_WIDTH: f64 = 0.03;
/// 足を、傾いた体の真ん中を越えて逆の側へ着ける限り（m）。
const CROSS: f64 = 0.2;
/// 相手を向いたまま動く人が、着く足をもう片方の足から横に離す、短い限り（m）。左足は、いつも右足の左に着く。
/// 離れたばかりの足は体から遅れるので、その分も含む。
const BETWEEN: f64 = 0.12;
/// 床の足に脚が届かない長さが、ここを超えたら、足を離す（m）。
const SLACK: f64 = 0.01;
/// 押し終わるまでの残りがこれより短ければ、届かない足を先に離してよい（秒）。
const EARLY: f64 = 0.05;
/// 足の裏の中で、床を押す点を横へ動かせる幅（m）。
const SOLE: f64 = 0.04;
/// 足の裏の真ん中。足首から前への長さ（m）。
const MIDFOOT: f64 = (BALL_TO_ANKLE - HEEL_TO_ANKLE) / 2.0;

/// 立った人が歩き出す前に、床を押す点を移している長さ（秒）。
const LEAN: f64 = 0.3;
/// 急いで出る人が、足を上げるまで（秒）。
const UNLOAD: f64 = 0.12;
/// 立った所から最初に踏み直す足が、宙にある長さ（秒）。
const MIN_SWING: f64 = 0.2;
/// 脚を、離してから次に着けるまでの短い限り（秒）。
const FAST_SWING: f64 = 0.33;
/// 足が着いている長さの限り（秒）。
const CONTACT: [f64; 2] = [0.1, 0.55];
/// 体より、これだけ後ろに足があれば、踏み直さずに押して出る（m）。
const BEHIND: f64 = 0.2;
/// 相手を向いたまま横へ出る人の、同じ長さ（身長に対する比）。構えた足（`STANCE_WIDTH` の半分）で足りる。
const BESIDE: f64 = 0.08;
/// 両足が宙に浮く走りと、浮かない歩きの境（m/秒）。
const WALK: f64 = 2.1;

/// 歩く人が足を替える時の速さは、ならした速さの何倍か。
const STEPPING: f64 = 1.1;

/// 胸が向きを変える速さの限り（度/秒）。
const TURN: f64 = 300.0;
/// 胸が、進む向きより先に回る限り（度）。速いときと、止まりかけたとき。
const LEAD: [f64; 2] = [30.0, 90.0];
/// 真後ろとの違いがここまでなら、胸を今ある側からそのまま回す（度）。
const ABOUT: f64 = 15.0;
/// 胴が倒れる速さ（1/秒）。
const TILTING: f64 = 9.0;
/// 投げる人の胴が、投げる動きの傾きに追いつく速さ（1/秒）。
const LEANING: f64 = 20.0;
/// 相手を向いたまま真横へ動く人が、進む側のつま先を外へ開く角度（度）。
const TOE_OUT: f64 = 20.0;
/// 相手を向いて守る人の前傾（ラジアン）。
const GUARDING_LEAN: f64 = waiting::GUARDING.lean;
/// 走る人の前傾（度）。
const RUN_LEAN: f64 = 12.0;
/// 体を傾ける向きへ、胴もどれだけ傾けるか。前へ速くなる・横へ曲がる・止まる、のとき。
const TILTS: [f64; 3] = [1.0, 0.6, 0.35];

/// 床を押す強さ（着いている間をならして、体重の何倍か）。前へ速くなる・横へ曲がる・止まる、のとき。
const PUSHES: [f64; 3] = [1.525, 1.3, 1.05];
/// 床を押す力の限り（体重の何倍か）。
const MOST_PUSH: f64 = 3.0;
/// 行きたい向きと速さがこれより変わったら、次の足を着くのを待たずに、いまの足の押し方を決め直す（m/秒）。
const JOLT: f64 = 1.0;
/// 望む速さとの違いがここまで開くと、できるだけ早く近づこうとする（m/秒）。
const HURRY: f64 = 1.0;
/// 落ちてくる速さがこれを超えたら、走る 1 歩ではなく、降りる 1 歩（m/秒）。
const FALLING: f64 = 1.5;
/// 降りる 1 歩で、床を押す力の限り（体重の何倍か）と、腰を沈める限り（身長に対する比）。
const LANDING_PUSH: f64 = 4.0;
const LANDED: f64 = 0.38;
/// 急いで速さを変えるときの、見込みの強さ（m/秒²）。
const BRISK: f64 = 3.5;
/// 相手を向いたまま動ける速さの限り（m/秒）。横と、後ろ。
const SQUARE: [f64; 2] = [3.0, 3.5];
/// 走っている人が相手を向けるのと、向いている人が向いたままでいられるのは、速さが上の限りの何倍までか。
const SPARE: [f64; 2] = [1.3, 1.6];
/// 相手を向いたまま `LOWERED` より速く動く人の、腰の高さ（身長に対する比）。
const GUARD: f64 = 0.44;
const LOWERED: f64 = 2.0;
/// 最後の 1 歩で体が倒れていく先が、立つ所からここまで離れていても、もう片方の足で受け止められる（m）。
const NEAR: f64 = 0.25;
/// 立つ人の、体が倒れていく先が、足の裏からここまで外へ出たら、もう 1 歩踏む（m）。
const TOPPLE: f64 = 0.1;
/// 立つ人が、体を両足の真ん中へ戻す速さと、腰を上げる速さ（1/秒）。
const BALANCE: f64 = 5.5;
const RISE: f64 = 5.0;
/// 歩く人の腰が、上下の予定を追う速さ（1/秒）。
const FOLLOW: f64 = 12.0;

/// その時刻から、行きたい向き（度）と速さ（m/秒）。速さ 0 は、止まって立つ。
#[derive(Debug, Clone, Copy)]
pub struct Wish {
    pub at: f64,
    pub speed: f64,
    pub deg: f64,
    /// 胸を向けておく相手の所。無ければ、進む向きを向く。
    pub watch: Option<Point2>,
}

/// いま行きたい向きの速さ（m/秒）と、胸を向けておく相手の所。速さ 0 は、止まって立つ。
#[derive(Debug, Clone, Copy, Default)]
pub struct Want {
    pub go: Point2,
    pub watch: Option<Point2>,
}

/// 1 人が、構えてから何をしたいか。
#[derive(Debug, Clone)]
pub struct Script {
    pub height: f64,
    pub start: Point2,
    pub facing: f64,
    pub wishes: Vec<Wish>,
    /// 走る途中で、跳んで打つ。降りたら止まる。
    pub shot: Option<Shot>,
    pub duration: f64,
}

/// 足が床に着いている間。`spot` は、足の裏を平らに着けたときの、足首の真下。
#[derive(Debug, Clone, Copy)]
pub struct Contact {
    /// 0 が左、1 が右。
    pub side: usize,
    pub spot: Point2,
    pub deg: f64,
    pub down: f64,
    pub up: f64,
    /// 跳んだ所から落ちてきて、着いたか。
    pub dropped: bool,
}

/// `at` は重心。`height` は腰の高さ。
#[derive(Debug, Clone, Copy)]
pub struct Sample {
    pub at: Point2,
    pub velocity: Point2,
    pub height: f64,
    pub facing: f64,
    /// 腰の向き。投げる間だけ、`facing` と違う。
    pub pelvis: f64,
    /// 胴を倒している向きと、倒した角度の正接。
    pub tilt: Point2,
    /// 床から受けている加速（m/秒²）。
    pub gained: Point2,
    /// 相手を向いたまま動いているか。
    pub square: bool,
}

/// 計算した道筋。
pub struct Walk {
    height: f64,
    pub samples: Vec<Sample>,
    pub contacts: Vec<Contact>,
    pub throw: Option<Throw>,
    eased: Vec<figure::Ease>,
    thrown: Option<throwing::Arms>,
    ball: Option<Ball>,
}

#[derive(Clone, Copy)]
struct Body {
    at: Point2,
    v: Point2,
    z: f64,
    vz: f64,
    tilt: Point2,
    tilting: Point2,
}

impl Body {
    /// 床を `spot` で、体重の `load` 倍で押す。宙なら `None`。受けた加速を返す。
    fn advance(&mut self, push: Option<(Point2, f64)>, tilt_to: Point2, dt: f64) -> Point2 {
        let mut gained = [0.0; 2];
        let mut load = 0.0;
        if let Some((spot, weight)) = push {
            gained = scale(sub(self.at, spot), weight * G / (PENDULUM * self.z));
            load = weight;
        }
        self.v = add(self.v, scale(gained, dt));
        self.vz += (load - 1.0) * G * dt;
        self.at = add(self.at, scale(self.v, dt));
        self.z += self.vz * dt;
        let axes = self.tilt.iter_mut().zip(&mut self.tilting).zip(tilt_to);
        for ((at, speed), want) in axes {
            follow(at, speed, want, TILTING, dt);
        }
        gained
    }

    fn stiff(&self) -> f64 {
        (G / (PENDULUM * self.z)).sqrt()
    }

    /// このまま足を替えなければ、体が倒れていく先。
    fn falling(&self) -> Point2 {
        add(self.at, scale(self.v, 1.0 / self.stiff()))
    }
}

/// 腰の真ん中。胴を倒した分だけ、重心より後ろに残る。
fn hips(at: Point2, tilt: Point2, height: f64) -> Point2 {
    let out = TOP_HEAVY * height / (1.0 + dot(tilt, tilt)).sqrt();
    sub(at, scale(tilt, out))
}

fn outward(side: usize) -> f64 {
    if side == 0 { 1.0 } else { -1.0 }
}

/// `side` の股関節。
fn hip_joint(hips: Point2, z: f64, facing: f64, side: usize, height: f64) -> Point3 {
    let p = add(
        hips,
        scale(left_of(facing), outward(side) * HALF_HIPS * height),
    );
    flat(p, z)
}

/// 足の裏を `pitch`（ラジアン。つま先が上なら正）傾けて着けた足首。つま先かかかとは、床に残る。
fn ankle_on(spot: Point2, deg: f64, pitch: f64) -> Point3 {
    let end = if pitch < 0.0 {
        TOE_TO_ANKLE
    } else {
        -HEEL_TO_ANKLE
    };
    let [ahead, up] = ankle_from(end, -pitch);
    flat(add(spot, scale(heading(deg), end + ahead)), up)
}

/// 脚が届くために、かかとを上げる角度（ラジアン）。`TIPTOE` でも届かなければ、そこで足りない長さ（m）も返す。
/// 足が体より前にあれば、かかとを上げても届かない。
fn tiptoe(hip: Point3, spot: Point2, deg: f64, height: f64) -> (f64, f64) {
    let leg = (THIGH + SHANK) * STRAIGHTEST * height;
    let over = |pitch: f64| length3(sub3(ankle_on(spot, deg, -pitch), hip)) - leg;
    let flat = over(0.0);
    if flat <= 0.0 {
        return (0.0, 0.0);
    }
    if dot(sub([hip[0], hip[1]], spot), heading(deg)) < 0.0 {
        return (0.0, flat);
    }
    let most = TIPTOE.to_radians();
    let short = over(most);
    if short > 0.0 {
        return (most, short);
    }
    let (mut low, mut high) = (0.0, most);
    for _ in 0..12 {
        let middle = (low + high) / 2.0;
        if over(middle) > 0.0 {
            low = middle;
        } else {
            high = middle;
        }
    }
    (high, 0.0)
}

#[derive(Clone, Copy)]
struct Leg {
    spot: Point2,
    deg: f64,
    down: bool,
    /// 着いた、または離れた時刻。
    since: f64,
    /// 宙にある足が離れた時の、体の所。
    lifted: Option<Point2>,
    /// 跳んだ所から落ちてきて、着いたか。
    dropped: bool,
}

/// 足の裏の上を、かかとから指の付け根へ、床を押す点が移る。足首から前への長さ（m）。
#[derive(Clone, Copy)]
struct Roll {
    from: f64,
    to: f64,
    /// 1 秒に移る長さ。
    speed: f64,
}

impl Roll {
    fn along(&self, t: f64) -> f64 {
        let at = self.from + self.speed * t;
        at.clamp(self.from.min(self.to), self.from.max(self.to))
    }

    fn spot(&self, leg: &Leg, t: f64) -> Point2 {
        add(leg.spot, scale(heading(leg.deg), self.along(t)))
    }
}

/// 着いている間に、床を押す強さの移り変わり。始めと終わりの強さの間に、山を 1 つ作る。
#[derive(Clone, Copy)]
struct Load {
    long: f64,
    ends: [f64; 2],
    bump: [f64; 2],
    /// 床を押す力の限り。
    most: f64,
}

impl Load {
    /// `long` 秒で、腰の高さと上向きの速さを `from` から `to` へ変える押し方。
    /// 引っぱることはできないので、高さは近い所までになる。上向きの速さは、必ず `to` になる。
    fn new(long: f64, ends: [f64; 2], from: [f64; 2], to: [f64; 2], most: f64) -> Load {
        let mean = 1.0 + (to[1] - from[1]) / (G * long);
        let early = 0.5 + (to[0] - from[0] - from[1] * long) / (G * long * long);
        let mean = (mean - (ends[0] + ends[1]) / 2.0).max(0.0);
        let early = early - ends[0] / 3.0 - ends[1] / 6.0;
        let steep = 11.0 * mean;
        let b = (60.0 * mean - 120.0 * early).clamp(-steep, steep);
        Load {
            long,
            ends,
            bump: [6.0 * mean - b / 2.0, b],
            most,
        }
    }

    fn at(&self, t: f64) -> f64 {
        let s = (t / self.long).clamp(0.0, 1.0);
        let [a, b] = self.bump;
        let between = self.ends[0] * (1.0 - s) + self.ends[1] * s;
        (between + s * (1.0 - s) * (a + b * s)).clamp(0.0, self.most)
    }

    /// 押し終わった時の、腰の高さ。
    fn height(&self, from: [f64; 2]) -> f64 {
        let [a, b] = self.bump;
        let early = self.ends[0] / 3.0 + self.ends[1] / 6.0 + a / 12.0 + b / 30.0;
        from[0] + from[1] * self.long + G * self.long * self.long * (early - 0.5)
    }
}

/// 1 本の足に体を任せている間の予定。
#[derive(Clone, Copy)]
struct Stance {
    side: usize,
    from: f64,
    roll: Roll,
    way: Way,
}

#[derive(Clone, Copy)]
enum Way {
    /// 走る。床を押してから、宙に浮く。
    Run(Load),
    /// 歩く。次の足を着いてから、この足を離す。
    Stroll(Stroll),
    /// 踏み切る。
    Leap(Spring),
}

/// 歩く 1 歩。
#[derive(Clone, Copy)]
struct Stroll {
    /// 前の足が床を押していた点。
    before: Option<Point2>,
    /// 両足で支える長さ。
    both: f64,
    /// 前の足へ、体重を移し切るまで。
    shift: f64,
    /// 次の足を着くまで。
    next: f64,
    speed: f64,
    /// 両足の真ん中を越えるときの、腰の高さ（m）。
    top: f64,
}

impl Stance {
    /// 着いてから `t` 秒たった時に、床を押す点と、体重の何倍で押すか。
    fn push(&self, leg: &Leg, b: &Body, h: f64, t: f64) -> (Point2, f64) {
        let spot = self.roll.spot(leg, t);
        match &self.way {
            Way::Run(load) => (spot, load.at(t)),
            Way::Stroll(stroll) => stroll.push(spot, b, h, t),
            Way::Leap(spring) => (spot, spring.load(b, spot, h, t)),
        }
    }
}

impl Stroll {
    fn push(&self, mut spot: Point2, b: &Body, h: f64, t: f64) -> (Point2, f64) {
        if let Some(before) = self.before
            && t < self.shift
        {
            spot = lerp(before, spot, t / self.shift);
        }
        // 腰は、足の真上でいちばん高く、両足で支える間にいちばん低い。
        let wave = going::WAVE * self.speed * h / 2.0;
        let turn = std::f64::consts::TAU / self.next;
        let (sin, cos) = (turn * (t - self.both / 2.0)).sin_cos();
        let z = self.top - wave - wave * cos;
        let vz = wave * turn * sin;
        let az = wave * turn * turn * cos;
        let az = az + 2.0 * FOLLOW * (vz - b.vz) + FOLLOW * FOLLOW * (z - b.z);
        (spot, (1.0 + az / G).clamp(0.3, 2.0))
    }
}

enum Mode {
    /// 両足で立つ。動き出す前は、行きたくなった時刻と、最初に上げる足を持つ。
    Stand(Option<(f64, usize)>),
    Go(Stance),
    /// 両足が宙にある。
    Fly,
    /// 最後の 1 歩で止まる。もう片方の足は、後から横に着く。
    Stop(usize),
}

struct Runner {
    height: f64,
    shot: Option<Shot>,
    t: f64,
    body: Body,
    /// 床から受けた加速。
    gained: Point2,
    facing: f64,
    legs: [Leg; 2],
    /// 次に着く足と、その時刻。
    next: Option<(usize, f64)>,
    mode: Mode,
    /// 立つ時に、体を置く所。
    home: Point2,
    /// いちばん新しい、したいこと。
    want: Want,
    /// いまの 1 歩を決めた時の、行きたい向きと速さ。
    wish: Point2,
    /// 相手を向いたまま動いている間の、相手の向き（度）。
    square: Option<f64>,
    tilt_to: Point2,
    /// 相手を見て立っていた人が動き出して、まだ 1 歩も着いていないか。
    fresh: bool,
    /// 踏み切りに向けて、胴を起こしたか。
    ready: bool,
    throw: Option<Throw>,
    contacts: Vec<Contact>,
}

/// 決めてあるとおりに、終わりまで動かす。
pub fn walk(script: &Script) -> Walk {
    let mut mover = Mover::new(script.height, script.start, script.facing, script.shot);
    for _ in 0..(script.duration / DT).round() as usize {
        let t = mover.runner.t;
        let wish = script.wishes.iter().rfind(|w| w.at <= t);
        // 跳んだ人は、その後にしたいことが書かれていなければ、降りて止まる。
        let leapt = mover.runner.throw.map_or(f64::INFINITY, |s| s.takeoff);
        let wish = wish.filter(|w| t < leapt || leapt < w.at);
        mover.step(wish.map_or(Want::default(), |w| Want {
            go: scale(heading(w.deg), w.speed),
            watch: w.watch,
        }));
    }
    mover.finish()
}

/// 1 人を、`STEP` 秒ずつ動かす。したいことは、そのたびに渡すので、周りを見て変えられる。
pub struct Mover {
    runner: Runner,
    samples: Vec<Sample>,
}

impl Mover {
    /// 1 回の `step` で進む長さ（秒）。
    pub const STEP: f64 = DT;

    /// 構えて立っている人。
    pub fn new(height: f64, start: Point2, facing: f64, shot: Option<Shot>) -> Mover {
        let left = left_of(facing);
        let leg = |sign: f64| Leg {
            spot: add(
                sub(start, scale(heading(facing), MIDFOOT)),
                scale(left, sign * STANCE_WIDTH * height / 2.0),
            ),
            deg: facing,
            down: true,
            since: 0.0,
            lifted: None,
            dropped: false,
        };
        let runner = Runner {
            height,
            shot,
            t: 0.0,
            body: Body {
                at: start,
                v: [0.0; 2],
                z: waiting::HIPS * height,
                vz: 0.0,
                tilt: [0.0; 2],
                tilting: [0.0; 2],
            },
            gained: [0.0; 2],
            facing,
            legs: [leg(1.0), leg(-1.0)],
            next: None,
            mode: Mode::Stand(None),
            home: start,
            want: Want::default(),
            wish: [0.0; 2],
            square: None,
            tilt_to: [0.0; 2],
            fresh: false,
            ready: false,
            throw: None,
            contacts: vec![],
        };
        Mover {
            runner,
            samples: vec![],
        }
    }

    pub fn step(&mut self, want: Want) {
        let r = &mut self.runner;
        let changed = r.look(want);
        r.face();
        r.decide(changed);
        // 胸の向きと、相手を向いているかは、したいことを受けて変わった後のものを残す。
        self.samples.push(r.sample());
        let tilt = r.body.tilt;
        let push = r.push();
        r.gained = r.body.advance(push, r.tilt_to, DT);
        r.lean(tilt);
        r.t = self.samples.len() as f64 * DT;
    }

    pub fn finish(self) -> Walk {
        let Mover {
            runner: mut r,
            mut samples,
        } = self;
        samples.push(r.sample());
        for side in 0..2 {
            if r.legs[side].down {
                r.close(side, f64::INFINITY);
            }
        }
        r.contacts.sort_by(|a, b| a.down.total_cmp(&b.down));
        let throw = r.throw.filter(|s| s.plant.is_finite());
        if let Some(s) = &throw {
            for (n, sample) in samples.iter_mut().enumerate() {
                sample.pelvis = s.pelvis(sample.facing, n as f64 * DT);
            }
        }
        Walk::new(r.height, samples, r.contacts, throw)
    }
}

/// 走る 1 歩を試した結果。
struct Trial {
    /// 足を離した時の体と、胸の向き。
    body: Body,
    facing: f64,
    flight: f64,
    price: f64,
    /// `price` のうち、望む速さにまだ足りない分。
    lacking: f64,
}

/// 1 歩の、選べるもの。体から見た足の置き場と、着いている長さ。
type Choice = [f64; 3];

/// 走る足を着いている長さの当たり（秒）。
const LONGS: [f64; 5] = [0.12, 0.17, 0.23, 0.32, 0.45];

/// 選び方の当たり。体の周り 12 方向の、`far` だけ離れた所に、`long` 秒着く。
fn places<const R: usize, const L: usize>(
    far: [f64; R],
    long: [f64; L],
) -> impl Iterator<Item = Choice> {
    (0..12).flat_map(move |n| {
        far.into_iter().flat_map(move |far| {
            let way = scale(heading(f64::from(n) * 30.0), far);
            long.map(|long| [way[0], way[1], long])
        })
    })
}

/// いちばん安い選び方。粗く当たってから、良いものの周りを細かく探す。
/// `cost` に渡す 2 つ目は上限で、それより安くないと分かった時点で、計算をやめて無限大を返してよい。
fn cheapest(
    seeds: impl Iterator<Item = Choice>,
    cost: impl Fn(Choice, f64) -> f64,
) -> (Choice, f64) {
    let mut tried: Vec<_> = seeds.map(|c| (c, cost(c, f64::INFINITY))).collect();
    tried.sort_by(|a, b| a.1.total_cmp(&b.1));
    tried.truncate(3);
    for best in &mut tried {
        let mut reach = [0.1, 0.1, 0.04];
        for _ in 0..40 {
            let mut better = false;
            for axis in 0..3 {
                for sign in [-1.0, 1.0] {
                    let mut c = best.0;
                    c[axis] += sign * reach[axis];
                    let price = cost(c, best.1);
                    if price < best.1 {
                        *best = (c, price);
                        better = true;
                    }
                }
            }
            if !better {
                reach = reach.map(|r| r / 2.0);
                if reach[0] < 0.002 {
                    break;
                }
            }
        }
    }
    let first = tried.into_iter().min_by(|a, b| a.1.total_cmp(&b.1));
    first.expect("当たりが 1 つはある")
}

/// `deg` を向いたまま動ける速さの限りに対して、`v` が何倍か。
fn strain(v: Point2, deg: f64) -> f64 {
    let [x, y] = [dot(v, heading(deg)), dot(v, left_of(deg))];
    (x.min(0.0) / SQUARE[1]).hypot(y / SQUARE[0])
}

/// `long` 秒あとの胸の向き。進んでいる向きから、行きたい向きへ、先に回る。遅いほど、大きく先に回れる。
fn turned(facing: f64, v: Point2, wish: Point2, long: f64) -> f64 {
    if length(wish) <= 0.1 {
        return facing;
    }
    let mut to = degrees(wish);
    let speed = length(v);
    if speed > 0.5 {
        let going = degrees(v);
        let most = LEAD[1] + (LEAD[0] - LEAD[1]) * ((speed - 1.0) / 3.0).clamp(0.0, 1.0);
        let mut lead = wrap(to - going);
        let now = wrap(facing - going);
        // 真後ろへは、どちらからでも回れる。体の小さな揺れで、回る側を替えない。
        if lead.abs() > 180.0 - ABOUT && lead * now < 0.0 {
            lead = -lead;
        }
        to = going + lead.clamp(-most, most);
    }
    turned_to(facing, to, long)
}

/// `long` 秒で `to` へ回せるだけ回した、胸の向き。
fn turned_to(facing: f64, to: f64, long: f64) -> f64 {
    wrap(facing + wrap(to - facing).clamp(-TURN * long, TURN * long))
}

/// 前へ速くなる・横へ曲がる・止まる、の値を、`along`（1 なら前、-1 なら後ろ）でつなぐ。
fn by_way([faster, aside, slower]: [f64; 3], along: f64) -> f64 {
    if along >= 0.0 {
        aside + (faster - aside) * along
    } else {
        aside + (slower - aside) * -along
    }
}

impl Runner {
    fn sample(&self) -> Sample {
        let b = self.body;
        Sample {
            at: b.at,
            velocity: b.v,
            height: b.z,
            facing: self.facing,
            pelvis: self.facing,
            tilt: b.tilt,
            gained: self.gained,
            square: self.square.is_some(),
        }
    }

    /// したいことを、いまのものにする。床を押している途中の足も、予定を立て直すほど変わったら true。
    fn look(&mut self, want: Want) -> bool {
        self.want = want;
        let changed = length(sub(want.go, self.wish)) > JOLT;
        // 動いている間の小さな違いは、次の足を着く時に合わせる。
        if changed || matches!(self.mode, Mode::Stand(_)) {
            self.wish = want.go;
        }
        let watch = want.watch;
        self.square = watch.and_then(|at| self.squares(degrees(sub(at, self.body.at))));
        if length(self.wish) < 0.1 {
            self.give_up();
        }
        changed
    }

    /// `deg` を向いたまま間に合うなら、`deg`。間に合わない速さで行きたければ、向きを変えて走る。
    /// 走っている人が向き直るのは、遅くなってから。向いている人も、相手が回り込んで間に合わない向きになれば、走る向きへ向き直る。
    /// 1 歩ごとの速さの山では、向きを変えない。
    fn squares(&self, deg: f64) -> Option<f64> {
        let spare = SPARE[usize::from(self.square.is_some())];
        // 限りいっぱいの速さを望む人を、計算の端数で走らせない。
        let fits = strain(self.want.go, deg) <= 1.0 + 1e-9;
        (fits && strain(self.body.v, deg) <= spare).then_some(deg)
    }

    /// `long` 秒あとの胸の向き。
    fn turned(&self, facing: f64, v: Point2, long: f64) -> f64 {
        match self.square {
            Some(deg) => turned_to(facing, deg, long),
            None => turned(facing, v, self.wish, long),
        }
    }

    /// `side` の足で `long` 秒支える間に、体が横へ揺れる速さの、真ん中からの幅。足のある側が正。
    /// 脚を交わらせずに横へ動く人は、後ろ側の足で速くなり、前側の足で遅くなる。
    fn sway(&self, side: usize, long: f64) -> Point2 {
        let w = self.body.stiff();
        let left = left_of(self.facing);
        let aside = self.square.map_or(0.0, |_| dot(self.wish, left).abs());
        let half = HALF_STEP_WIDTH * self.height + aside * long / 2.0;
        scale(left, outward(side) * (w * half * (w * long / 2.0).tanh()))
    }

    /// 相手を向いたまま動く人の、行きたい向きが真横である割合と、真後ろである割合（0〜1）。
    fn ways(&self) -> [f64; 2] {
        if self.square.is_none() || length(self.wish) < 0.1 {
            return [0.0; 2];
        }
        let way = unit(self.wish);
        let back = dot(way, heading(self.facing)).min(0.0);
        [dot(way, left_of(self.facing)).powi(2), back.powi(2)]
    }

    /// 横が入る向き（前か後ろから 30 度より外）へ、相手を向いたまま動くか。
    fn sidles(&self) -> bool {
        self.ways()[0] > 0.25
    }

    /// その速さの 1 歩の長さ（秒）。横へは、速さによらず細かく踏み、後ろへは、その半分だけ細かくする。
    fn tread(&self, pace: f64) -> f64 {
        let usual = gait::tread(pace);
        let [aside, back] = self.ways();
        usual + (gait::QUICK - usual) * (aside + 0.5 * back)
    }

    /// その速さに乗った人の、足が着いている長さと、両足が宙に浮く長さ（秒）。
    fn cruising(&self, pace: f64) -> (f64, f64) {
        let (step, air) = (self.tread(pace), gait::in_air(pace));
        ((2.0 * step - air).min(step), (air - step).max(0.0))
    }

    /// `side` の足を着く向き（度）。相手を向いたまま横へ動く人は、進む側のつま先を外へ開く。
    fn toes(&self, side: usize) -> f64 {
        if self.square.is_none() {
            return self.facing;
        }
        let out = outward(side);
        let leads = dot(unit(self.wish), left_of(self.facing)) * out;
        self.facing + TOE_OUT * leads.max(0.0) * out
    }

    /// 両足が宙に浮かない歩き方で行くか。横へは、遅くても歩かずに、細かく踏む。
    fn strolls(&self) -> bool {
        (0.1..=WALK).contains(&length(self.wish)) && !self.sidles()
    }

    /// 相手を向いたまま進む向きが、胸の向きからどれだけ後ろか（0〜1）。
    fn backing(&self) -> f64 {
        if self.square.is_none() {
            return 0.0;
        }
        let way = if length(self.body.v) > 0.3 {
            self.body.v
        } else {
            self.wish
        };
        (-dot(unit(way), heading(self.facing))).max(0.0)
    }

    fn pelvis(&self) -> f64 {
        let throw = self.throw.as_ref();
        throw.map_or(self.facing, |s| s.pelvis(self.facing, self.t))
    }

    /// 胸の向きを変える。跳んでいる間は、投げる向きへ向ける。
    fn face(&mut self) {
        self.facing = match self.throw {
            Some(s) if (s.takeoff..s.landing).contains(&self.t) => {
                turned_to(self.facing, s.deg, DT)
            }
            _ => self.turned(self.facing, self.body.v, DT),
        };
    }

    /// 投げる間は、胴の倒れ方が、投げる動きで決まる。`before` は、1 刻み前の胴の傾き。
    fn lean(&mut self, before: Point2) {
        let lean = |t: f64| self.throw.and_then(|s| s.lean(self.facing, t));
        if let (Some((now, _)), Some((next, on))) = (lean(self.t), lean(self.t + DT)) {
            let late = scale(sub(next, before), LEANING * DT);
            let thrown = add(sub(next, now), late);
            let b = &mut self.body;
            let moved = lerp(sub(b.tilt, before), thrown, on);
            b.tilt = add(before, moved);
            b.tilting = scale(moved, 1.0 / DT);
        }
    }

    /// `side` の股関節。
    fn hip(&self, side: usize) -> Point3 {
        let (b, h) = (self.body, self.height);
        hip_joint(hips(b.at, b.tilt, h), b.z, self.pelvis(), side, h)
    }

    /// `side` の足をここへ、足の裏を `pitch`（ラジアン）傾けて着くのに、脚が `most`（伸ばし切った脚に対する比）では足りない長さ。
    fn beyond(&self, side: usize, spot: Point2, pitch: f64, most: f64) -> f64 {
        let far = length3(sub3(ankle_on(spot, self.facing, pitch), self.hip(side)));
        (far - (THIGH + SHANK) * most * self.height).max(0.0)
    }

    fn close(&mut self, side: usize, up: f64) {
        let leg = self.legs[side];
        self.contacts.push(Contact {
            side,
            spot: leg.spot,
            deg: leg.deg,
            down: leg.since,
            up,
            dropped: leg.dropped,
        });
    }

    fn lift(&mut self, side: usize) {
        self.close(side, self.t);
        self.legs[side].down = false;
        self.legs[side].since = self.t;
        self.legs[side].lifted = Some(self.body.at);
    }

    fn put(&mut self, side: usize, spot: Point2) {
        self.legs[side] = Leg {
            spot,
            ..self.leg_at(side, [0.0; 3])
        };
    }

    /// 速さの違い `gap` を埋めるとき、どちらへ押すか。1 なら進む向き、-1 なら逆。
    fn along(&self, gap: Point2) -> f64 {
        if length(self.body.v) < 0.5 {
            return 1.0;
        }
        dot(unit(gap), unit(self.body.v))
    }

    /// 速さをどれだけ変えたいか（0〜1）。
    fn effort(&self, side: usize) -> f64 {
        (length(self.gap(side)) / HURRY).clamp(0.0, 1.0)
    }

    /// `side` の足を着く時の、望む速さとの違い。
    fn gap(&self, side: usize) -> Point2 {
        let gap = sub(self.wish, self.body.v);
        if self.square.is_none() {
            return gap;
        }
        let (usual, _) = self.cruising(length(self.wish));
        add(gap, self.sway(side, usual))
    }

    /// これからの加速に合わせて、胴を倒す向き。
    fn aim_tilt(&mut self) {
        // 踏み切る脚は、体を止めながら押し上げる。
        if self.about_to_leap() {
            self.tilt_to = scale(unit(self.body.v), -TILTS[2] * leap::BRAKING / G);
            return;
        }
        let (wish, v) = (self.wish, self.body.v);
        let gap = sub(wish, v);
        let want = scale(unit(gap), (length(gap) / 0.7).min(5.0));
        if self.square.is_some() {
            // 相手を向いた胸は、どちらへ動いても、構えた分だけは前へ倒しておく。
            let ahead = heading(self.facing);
            let tilt = scale(want, by_way(TILTS, dot(unit(gap), ahead)) / G);
            let guard = GUARDING_LEAN.tan();
            let short = guard - dot(tilt, ahead).clamp(0.0, guard);
            self.tilt_to = add(tilt, scale(ahead, short));
            return;
        }
        let run = (length(v).min(length(wish)) / 3.5).min(1.0);
        self.tilt_to = add(
            scale(want, by_way(TILTS, self.along(gap)) / G),
            scale(heading(self.facing), RUN_LEAN.to_radians().tan() * run),
        );
    }

    /// 足を離す・着く・立つ・動き出すを決める。
    fn decide(&mut self, changed: bool) {
        let wish = self.wish;
        let going = length(wish) > 0.1;
        if changed || matches!(self.mode, Mode::Stand(_) | Mode::Stop(_)) {
            self.aim_tilt();
        }
        match self.mode {
            Mode::Stand(None) if going => {
                let lead = dot(sub(self.legs[0].spot, self.legs[1].spot), unit(wish));
                // 急ぐ人は、後ろの足を引いて、そこから押す。歩き出す人は、後ろの足から出す。
                let right_first = if self.strolls() {
                    lead <= 0.05
                } else {
                    lead > -0.05
                };
                self.mode = Mode::Stand(Some((self.t, usize::from(right_first))));
            }
            // 動き出す前に気が変われば、上げる足から選び直す。
            Mode::Stand(Some(_)) if !going || changed => self.mode = Mode::Stand(None),
            Mode::Stand(Some((since, first))) => self.set_off(since, first),
            Mode::Stand(None) if self.toppling(&self.legs) => self.catch(),
            Mode::Go(stance) => self.go(stance, changed),
            Mode::Stop(front) if self.legs[1 - front].down => {
                let back = 1 - front;
                let past = dot(sub(self.body.at, self.legs[back].spot), unit(self.body.v));
                if going {
                    self.mode = Mode::Stand(None);
                } else if past > BEHIND || length(self.body.v) < 0.5 {
                    // 体が前の足に乗ったら、後ろの足を上げる。
                    self.lift(back);
                    self.next = Some((back, self.t + FAST_SWING));
                }
            }
            Mode::Stand(None) | Mode::Fly | Mode::Stop(_) => {}
        }
        if let Some((side, at)) = self.next
            && self.t >= at
        {
            self.land(side);
        }
    }

    /// この足で立つと、体が倒れていく先が足の外へ出すぎて、戻せないか。
    fn toppling(&self, legs: &[Leg]) -> bool {
        let falling = self.body.falling();
        length(sub(falling, nearest(falling, legs))) > TOPPLE
    }

    /// 立っていても倒れていくなら、体重の乗っていない足を上げて、もう 1 歩で受け止める。
    fn catch(&mut self) {
        let falling = self.body.falling();
        let [l, r] = self.legs.map(|leg| length(sub(falling, leg.spot)));
        let far = usize::from(r > l);
        self.lift(far);
        self.next = Some((far, self.t + MIN_SWING));
        self.home = self.beside(1 - far, self.legs[1 - far].spot);
        self.mode = Mode::Stop(1 - far);
    }

    /// 両足で立った所から、`first` の足を上げる。
    fn set_off(&mut self, since: f64, first: usize) {
        self.fresh = self.want.watch.is_some();
        let wish = self.wish;
        let waited = self.t - since;
        // 着いたばかりの足は、すぐには上げられない。
        if self.t - self.legs[first].since < CONTACT[0] {
            return;
        }
        if !self.strolls() {
            if waited < UNLOAD {
                return;
            }
            let behind = dot(sub(self.body.at, self.legs[first].spot), unit(wish));
            let enough = match self.square {
                Some(_) => BESIDE * self.height,
                None => BEHIND,
            };
            if behind > enough {
                self.rest_on(first);
            } else {
                self.lift(first);
                self.next = Some((first, self.t + MIN_SWING));
                // 足を引く間に体を落とし、着いた足で受け止めて、強く押す。
                self.hold(1 - first, MIN_SWING, LOWEST, 0.0);
            }
            return;
        }
        // 体が倒れていく先が、残す足のつま先を越えたら、足を上げる。
        let stay = self.legs[1 - first].spot;
        let past = dot(sub(self.body.falling(), stay), unit(wish));
        if past >= BALL_TO_ANKLE * (length(wish) / 1.3).min(1.0) || waited >= 2.0 * LEAN {
            self.lift(first);
            let swing = gait::in_air(length(wish));
            self.next = Some((first, self.t + swing));
            // 遅く歩き出すほど、早くつま先へ移って、倒れすぎない。
            let roll = (BALL_TO_ANKLE + HEEL_TO_ANKLE) / swing;
            self.hold(1 - first, swing, waiting::HIPS, roll);
        }
    }

    /// 体を任せている足を離すか、予定を立て直す。
    fn go(&mut self, stance: Stance, changed: bool) {
        let Stance {
            side, from, way, ..
        } = stance;
        let other = 1 - side;
        match way {
            Way::Run(load) => {
                let spent = self.legs[other].down && self.spent(other);
                if spent {
                    self.lift(other);
                }
                if spent || changed && !self.stretched(side) {
                    self.rest_on(side);
                } else if self.t - from >= load.long
                    || load.long - (self.t - from) < EARLY
                        && self.t - self.legs[side].since >= CONTACT[0]
                        && self.stretched(side)
                {
                    self.lift(side);
                    if self.legs[other].down {
                        self.rest_on(other);
                    } else {
                        self.mode = Mode::Fly;
                    }
                }
            }
            Way::Leap(_) => {
                let t = self.t - from;
                if t > leap::SPRUNG && self.load() <= 0.0 {
                    self.lift(side);
                    self.mode = Mode::Fly;
                    let landing = self.t + airborne(&self.body, self.height);
                    if let Some(throw) = &mut self.throw {
                        (throw.takeoff, throw.landing) = (self.t, landing);
                    }
                    self.next = Some((side, landing));
                }
            }
            Way::Stroll(stroll) => {
                let apart = self.t - from >= stroll.both || self.stretched(other);
                if self.legs[other].down && apart {
                    self.lift(other);
                }
                // 体が先へ行きすぎたら、振っている足をすぐ着いて受ける。
                let swinging = self.legs[other];
                let ready = !swinging.down && self.t - swinging.since >= MIN_SWING;
                if ready && self.stretched(side) {
                    self.next = Some((other, self.t));
                }
                // 歩いている人は、前の足へ体重を移し切ってから走り出す。
                let moved = stroll.before.is_some() && self.t - from >= stroll.shift;
                let settled = stroll.before.is_none() && changed;
                if length(self.wish) > 0.1 && !self.strolls() && (moved || settled) {
                    self.rest_on(side);
                }
            }
        }
    }

    /// かかとを上げても、脚が床の足に届かないか。
    fn stretched(&self, side: usize) -> bool {
        let leg = self.legs[side];
        tiptoe(self.hip(side), leg.spot, leg.deg, self.height).1 > SLACK
    }

    /// 体を任せていない足が、もう役に立たないか。脚が伸び切るか、押しても望む速さから遠ざかるとき。
    fn spent(&self, side: usize) -> bool {
        let (b, leg) = (self.body, self.legs[side]);
        let soon = add(b.at, scale(b.v, 0.3));
        let (pitch, short) = tiptoe(self.hip(side), leg.spot, leg.deg, self.height);
        let stretched = short > 0.0 || pitch >= TIPTOE.to_radians() * 0.95;
        stretched || dot(sub(self.wish, b.v), sub(soon, leg.spot)) <= 0.0
    }

    /// 片足で立って、もう片方の足が着くのを待つ。
    fn hold(&mut self, side: usize, until: f64, top: f64, speed: f64) {
        self.mode = Mode::Go(Stance {
            side,
            from: self.t,
            roll: Roll {
                from: -HEEL_TO_ANKLE,
                to: BALL_TO_ANKLE,
                speed,
            },
            way: Way::Stroll(Stroll {
                before: None,
                both: 0.0,
                shift: 0.0,
                next: until,
                speed: length(self.body.v),
                top: top * self.height,
            }),
        });
    }

    /// 走る 1 歩を、`long` 秒押すときの、押し方と宙に浮く長さ。
    fn shove(&self, side: usize, dropped: bool, long: f64) -> (Load, f64) {
        let (b, h) = (self.body, self.height);
        let other = self.legs[1 - side];
        let pace = length(b.v).max(length(self.wish));
        let (contact, usual) = self.cruising(pace);
        let gap = self.gap(side);
        let steady = 1.0 + usual / contact;
        let push = steady + (by_way(PUSHES, self.along(gap)) - steady) * self.effort(side);
        // 強く押した分だけ浮く。脚を振るのに要る分より長くは浮かない。振り終えていなければ、それまで落ちる。
        let bounce = (long * (push - 1.0)).min(usual);
        let flight = if other.down {
            0.0
        } else {
            // 踏み出す最初の 1 歩は、脚を振り抜かない。
            let swing = if self.fresh { MIN_SWING } else { FAST_SWING };
            bounce.max(swing - (self.t - other.since) - long)
        };
        let ends = [self.load(), if other.down { 1.0 } else { 0.0 }];
        let (from, to) = ([b.z, b.vz], self.lowered(dropped) * h);
        let mut up = G * bounce.min(flight) / 2.0;
        let most = if dropped { LANDING_PUSH } else { MOST_PUSH };
        let mut load = Load::new(long, ends, from, [to, up], most);
        if flight > 0.0 {
            // 宙にある間に、次の歩の高さより下へは落ちない。沈んでいれば、その高さのまま浮く。
            for _ in 0..3 {
                let end = load.height(from);
                let low = end.min(to).max(self.deepest(dropped) * h);
                up = up.max((low - end) / flight + G * flight / 2.0);
                load = Load::new(long, ends, from, [to, up], most);
            }
        }
        (load, flight)
    }

    /// 跳んだ所から落ちてきたか。
    fn dropping(&self) -> bool {
        self.body.vz < -FALLING
    }

    /// この 1 歩で、腰を沈めてよい限り（身長に対する比）。降りて沈んだ人は、そこから起き上がる。
    fn deepest(&self, dropped: bool) -> f64 {
        if dropped {
            LANDED
        } else if self.throw.is_some_and(|s| s.landing <= self.t) {
            LOWEST.min(self.body.z / self.height)
        } else {
            LOWEST
        }
    }

    /// いま床を押している強さ。
    fn load(&self) -> f64 {
        self.push().map_or(0.0, |(_, load)| load)
    }

    /// 足を着いた時と離す時に、床を押す点。体より前に着けばかかとから、下か後ろなら指の付け根だけで押す。
    /// 落ちてきた足は、つま先から着く。後ろへ下がる人は、指の付け根から着いて、かかとから離れる。
    fn rolls(&self, spot: Point2, deg: f64) -> [f64; 2] {
        const FOOT: f64 = BALL_TO_ANKLE + HEEL_TO_ANKLE;
        let back = self.backing();
        let to = BALL_TO_ANKLE - FOOT * back;
        if self.dropping() || back > 0.5 {
            return [BALL_TO_ANKLE, to];
        }
        let ahead = dot(sub(spot, self.body.at), heading(deg));
        if self.fresh && self.sidles() {
            // 立った所から横へ押す人は、足の裏のうち、体の真横を押す。
            return [(-ahead).clamp(-HEEL_TO_ANKLE, BALL_TO_ANKLE); 2];
        }
        [BALL_TO_ANKLE - FOOT * (ahead / 0.25).clamp(0.0, 1.0), to]
    }

    fn roll(&self, side: usize, spot: Point2, deg: f64, long: f64) -> Roll {
        // 着いている途中で予定を立て直すときは、今の点から続ける。
        let [from, to] = match &self.mode {
            Mode::Go(now) if now.side == side => [now.roll.along(self.t - now.from), now.roll.to],
            _ => self.rolls(spot, deg),
        };
        Roll {
            from,
            to,
            speed: (to - from) / long,
        }
    }

    /// 走る 1 歩の、選び方の良し悪し。小さいほど良い。
    fn price(&self, side: usize, leg: Leg, long: f64, fixed: bool, limit: f64) -> f64 {
        self.trial(side, leg, long, fixed, limit)
            .map_or(f64::INFINITY, |t| t.price)
    }

    /// 次の 1 歩まで試したときの、選び方の良し悪し。
    fn farsighted(&self, side: usize, leg: Leg, long: f64, limit: f64) -> f64 {
        let Some(trial) = self.trial(side, leg, long, false, f64::INFINITY) else {
            return f64::INFINITY;
        };
        let mut next = Runner {
            t: self.t + long,
            body: trial.body,
            mode: Mode::Fly,
            contacts: vec![],
            ..*self
        };
        next.legs[side] = Leg {
            down: false,
            since: next.t,
            lifted: Some(trial.body.at),
            ..leg
        };
        let mut t = 0.0;
        while t < trial.flight {
            next.body.advance(None, self.tilt_to, TICK);
            t += TICK;
        }
        next.t += trial.flight;
        next.facing = self.turned(trial.facing, trial.body.v, trial.flight);
        next.aim_tilt();
        let now = trial.price - trial.lacking;
        // 引き算の端数で、上限ちょうどの選び方を落とさない。
        let limit = limit - now + 1e-9;
        now + places([0.05, 0.35, 0.65], LONGS).fold(f64::INFINITY, |best, c| {
            let leg = next.leg_at(1 - side, c);
            best.min(next.price(1 - side, leg, c[2], false, best.min(limit)))
        })
    }

    /// 走る 1 歩を試す。着いていられない長さか、`limit` より安くないなら `None`。
    fn trial(&self, side: usize, leg: Leg, long: f64, fixed: bool, limit: f64) -> Option<Trial> {
        let (h, wish) = (self.height, self.wish);
        let spent = self.t - leg.since;
        if long < (CONTACT[0] - spent).max(0.03) || long > CONTACT[1] {
            return None;
        }
        // 着けない所は、体を動かして試すまでもない。
        let [short, crossed] = if fixed {
            [0.0; 2]
        } else {
            [
                self.beyond(side, leg.spot, 0.0, STRAIGHTEST) * 200.0,
                self.crossed(side, leg.spot) * 200.0,
            ]
        };
        if short + crossed >= limit {
            return None;
        }
        let (load, flight) = self.shove(side, leg.dropped, long);
        let roll = self.roll(side, leg.spot, leg.deg, long);
        let mut b = self.body;
        let mut going = Vec::with_capacity((long / TICK) as usize + 2);
        let mut low = b.z;
        let mut t = 0.0;
        while t < long {
            let spot = roll.spot(&leg, t);
            b.advance(Some((spot, load.at(t))), self.tilt_to, TICK);
            going.push(b.v);
            low = low.min(b.z);
            t += TICK;
        }
        // まっすぐ走る足は、真ん中より少し外に着く。その分だけ、体は逆へ揺れる。
        let target = sub(wish, self.sway(side, long));
        let off = length(sub(target, b.v));
        let effort = self.effort(side);
        let (usual, air) = self.cruising(length(self.body.v).max(length(wish)));
        let calm = ((long - usual) / 0.05).powi(2) + off * off * 10.0;
        let quick = (off / BRISK + long + flight) * 10.0;
        // 押している間も、次に着く時も、腰が落ちすぎていない。
        let lands = b.z + b.vz * flight - G * flight * flight / 2.0;
        let sunk = (self.deepest(leg.dropped) * h - lands.min(low)).max(0.0);
        // 長く浮くほど、次の足で大きく受け止めることになる。
        let falls = (flight - air).max(0.0);
        let risk = falls * falls * 150.0 + sunk * sunk * 1500.0 + short + crossed;
        let price = calm * (1.0 - effort) + quick * effort + risk;
        if price >= limit {
            return None;
        }
        // 離す時に脚が伸び切るかは、胸の向きで変わる。向きを追うのは重いので、残った選び方だけで見る。
        let facing = going
            .iter()
            .fold(self.facing, |facing, v| self.turned(facing, *v, TICK));
        let end = hip_joint(hips(b.at, b.tilt, h), b.z, facing, side, h);
        let (_, short) = tiptoe(end, leg.spot, leg.deg, h);
        let price = price + short * 400.0;
        Some(Trial {
            body: b,
            facing,
            flight,
            price,
            lacking: off / BRISK * 10.0 * effort,
        })
    }

    /// 相手を向いたまま動く人が、`side` の足をここに着くと、もう片方の足へ近づきすぎる長さ。
    fn crowded(&self, side: usize, spot: Point2) -> Option<f64> {
        self.square?;
        let other = self.legs[1 - side];
        // 宙にある足は、少なくとも体と一緒に運ばれている。
        let carried = other
            .lifted
            .map_or([0.0; 2], |from| sub(self.body.at, from));
        let apart = sub(spot, add(other.spot, carried));
        Some((BETWEEN - dot(apart, left_of(self.facing)) * outward(side)).max(0.0))
    }

    /// `side` の足をここに着くと、脚が限りより深く交わる長さ。
    fn crossed(&self, side: usize, spot: Point2) -> f64 {
        self.crowded(side, spot).unwrap_or_else(|| {
            // 傾いた体の真ん中は、床では傾きの逆へずれている。脚が交わるかは、そこから測る。
            let b = &self.body;
            let under = sub(hips(b.at, b.tilt, self.height), scale(b.tilt, b.z));
            (-CROSS - dot(sub(spot, under), scale(left_of(self.facing), outward(side)))).max(0.0)
        })
    }

    /// 体から見て `c` の所に、いま着いた足。
    fn leg_at(&self, side: usize, [x, y, _]: Choice) -> Leg {
        Leg {
            spot: add(self.body.at, [x, y]),
            deg: self.toes(side),
            down: true,
            since: self.t,
            lifted: None,
            dropped: self.dropping(),
        }
    }

    /// 走る 1 歩を離す時の、腰の高さ（身長に対する比）。足を遠くへ着きたいほど、沈める。
    fn lowered(&self, dropped: bool) -> f64 {
        if let Some(sunk) = self.sinking() {
            return sunk;
        }
        if dropped {
            return (LANDED + LOWEST) / 2.0;
        }
        if self.square.is_some() {
            return self.guarded(going::RUNNING_HIPS);
        }
        let gap = sub(self.wish, self.body.v);
        let braking = (1.0 - self.along(gap)) / 2.0;
        let need = (length(gap) / 3.0).min(1.0) * braking;
        going::RUNNING_HIPS + (LOWEST - going::RUNNING_HIPS) * need
    }

    /// 腰の高さ（身長に対する比）。相手を向いたまま動く人は、速いほど、いつもの `from` から沈める。
    fn guarded(&self, from: f64) -> f64 {
        let fast = length(self.wish).max(length(self.body.v)) / LOWERED;
        self.square
            .map_or(from, |_| from + (GUARD - from) * fast.min(1.0))
    }

    /// 着いている足に体を任せる。離す時だけを選ぶ。
    fn rest_on(&mut self, side: usize) {
        self.aim_tilt();
        let leg = self.legs[side];
        let seeds = (1..18).map(|n| [0.0, 0.0, 0.03 * f64::from(n)]);
        let (best, _) = cheapest(seeds, |[_, _, long], limit| {
            self.price(side, leg, long, true, limit)
        });
        self.start(side, best[2]);
    }

    fn start(&mut self, side: usize, long: f64) {
        let leg = self.legs[side];
        let (load, flight) = self.shove(side, leg.dropped, long);
        let roll = self.roll(side, leg.spot, leg.deg, long);
        self.next = (!self.legs[1 - side].down).then_some((1 - side, self.t + long + flight));
        self.mode = Mode::Go(Stance {
            side,
            from: self.t,
            roll,
            way: Way::Run(load),
        });
    }

    fn land(&mut self, side: usize) {
        self.fresh = false;
        self.wish = self.want.go;
        let wish = self.wish;
        self.next = None;
        self.aim_tilt();
        if let Mode::Stop(front) = self.mode
            && self.stand_beside(side, front)
        {
            return;
        }
        if self.takes_off(side) {
            return;
        }
        if length(wish) < 0.1
            && !self.dropping()
            && let Some(spot) = self.last_step(side)
        {
            self.put(side, spot);
            self.home = self.beside(side, spot);
            self.mode = Mode::Stop(side);
            let other = self.legs[1 - side];
            self.next = (!other.down).then(|| {
                let ready = other.since + FAST_SWING;
                (1 - side, ready.max(self.t + MIN_SWING))
            });
            return;
        }
        // 止まりたい人は、歩かずに、踏ん張る 1 歩で遅くなる。
        if self.strolls() && length(self.body.v) <= WALK * 1.2 && !self.dropping() {
            self.stroll(side);
            return;
        }
        if self.legs[1 - side].down && self.spent(1 - side) {
            self.lift(1 - side);
        }
        let near = |c: Choice, limit| self.price(side, self.leg_at(side, c), c[2], false, limit);
        let around = places([0.05, 0.25, 0.45, 0.65], LONGS);
        // 速さを変えるときは、次の 1 歩まで試して選ぶ。
        let (best, _) = if self.effort(side) > 0.5 && !self.legs[1 - side].down {
            let mut seeds: Vec<_> = around.map(|c| (c, near(c, f64::INFINITY))).collect();
            seeds.sort_by(|a, b| a.1.total_cmp(&b.1));
            let seeds = seeds.into_iter().take(16).map(|(c, _)| c);
            cheapest(seeds, |c, limit| {
                self.farsighted(side, self.leg_at(side, c), c[2], limit)
            })
        } else {
            cheapest(around, near)
        };
        let spot = self.leg_at(side, best).spot;
        self.put(side, spot);
        self.start(side, best[2]);
    }

    /// 歩く 1 歩。両足が着いている間に、床を押す点が、後ろの足から前の足へ移る。
    fn stroll(&mut self, side: usize) {
        let (h, wish) = (self.height, self.wish);
        let speed = length(wish).max(length(self.body.v)).max(0.4);
        let usual = self.tread(speed);
        let before = self.push().map(|(spot, _)| spot);
        let both = before.map_or(0.0, |_| (usual - gait::in_air(speed)).max(0.05));
        // 遅くなりたい人は、後ろの足で押さずに、早く前の足へ移る。
        let left = left_of(self.facing);
        let over = dot(sub(self.body.v, scale(wish, STEPPING)), unit(self.body.v));
        let shift = both * (1.0 - over / 0.4).clamp(0.2, 1.0);
        let top = self.guarded(waiting::HIPS) * h;
        let stance = |c: Choice| {
            let (leg, next) = (self.leg_at(side, c), c[2]);
            let [from, to] = self.rolls(leg.spot, leg.deg);
            let along = match self.square {
                Some(_) => to - from,
                None => BALL_TO_ANKLE + HEEL_TO_ANKLE,
            };
            let roll = Roll {
                from,
                to,
                speed: along / (next + both),
            };
            let way = Way::Stroll(Stroll {
                before,
                both,
                shift,
                next,
                speed,
                top,
            });
            let from = self.t;
            let stance = Stance {
                side,
                from,
                roll,
                way,
            };
            (leg, stance)
        };
        let price = |c: Choice| {
            let next = c[2];
            if !(MIN_SWING..=1.0).contains(&next) {
                return f64::INFINITY;
            }
            let (leg, stance) = stance(c);
            let mut b = self.body;
            let mut t = 0.0;
            // 次の足が着いても、体重が移るまでは、この足が押している。
            while t < next + both / 3.0 {
                b.advance(Some(stance.push(&leg, &b, h, t)), self.tilt_to, TICK);
                t += TICK;
            }
            // 足の上を越える間は遅くなるので、足を替える時は、ならした速さより速い。
            let target = sub(scale(wish, STEPPING), self.sway(side, next));
            let over = self.beyond(side, leg.spot, 0.0, 1.0);
            let crossed = self.crowded(side, leg.spot);
            let crossed = crossed
                .unwrap_or_else(|| (-CROSS - dot([c[0], c[1]], left) * outward(side)).max(0.0));
            length(sub(target, b.v)) + ((next - usual) / 0.15).powi(2) + (over + crossed) * 200.0
        };
        let seeds = places([0.05, 0.2, 0.35, 0.5], [usual]);
        let (best, _) = cheapest(seeds, |c, _| price(c));
        let (leg, stance) = stance(best);
        self.put(side, leg.spot);
        self.next = Some((1 - side, self.t + best[2]));
        self.mode = Mode::Go(stance);
    }

    /// `side` の足をここに着いて止まるときに、体を置く所。もう片方の足との真ん中。
    fn beside(&self, side: usize, spot: Point2) -> Point2 {
        let h = self.height;
        let inward = -outward(side) * STANCE_WIDTH * h / 2.0;
        add(
            add(spot, scale(heading(self.facing), MIDFOOT)),
            scale(left_of(self.facing), inward),
        )
    }

    /// この 1 歩で止まれるなら、足を着く所。
    fn last_step(&self, side: usize) -> Option<Point2> {
        let h = self.height;
        let other = self.legs[1 - side];
        let wait = if other.down {
            FAST_SWING + 0.1
        } else {
            (FAST_SWING - (self.t - other.since)).max(MIN_SWING)
        };
        let price = |c: Choice| {
            let leg = self.leg_at(side, c);
            let home = self.beside(side, leg.spot);
            let crossed = self.crowded(side, leg.spot).unwrap_or(0.0);
            let over = self.beyond(side, leg.spot, 0.0, STRAIGHTEST) + crossed;
            let mut b = self.body;
            let mut t = 0.0;
            while t < wait {
                b.advance(Some(balance(&b, home, &[leg], h)), self.tilt_to, TICK);
                t += TICK;
            }
            // もう片方の足が着いた時に、体が倒れていく先が、両足の真ん中に近いほど良い。
            // この足の外へ倒れていくと、もう片方の足では受け止められない。
            let off = sub(b.falling(), home);
            let past = dot(off, left_of(self.facing)) * outward(side) - STANCE_WIDTH * h / 4.0;
            length(off) + (over + past.max(0.0)) * 200.0
        };
        let seeds = places([0.05, 0.25, 0.45, 0.65], [0.0]);
        let (best, price) = cheapest(seeds, |c, _| price(c));
        (price < NEAR).then(|| self.leg_at(side, best).spot)
    }

    /// 止まる人が、もう片方の足を横に着いて、両足で立つ。それでは止まれないなら、着かずに false。
    fn stand_beside(&mut self, side: usize, front: usize) -> bool {
        let h = self.height;
        let ahead = heading(self.facing);
        let other = self.legs[front].spot;
        // 体が倒れていく先が、両足の真ん中に来るように着く。
        let falling = sub(self.body.falling(), scale(ahead, MIDFOOT));
        let along = (2.0 * dot(sub(falling, other), ahead)).clamp(-0.4, 0.3);
        let out = scale(left_of(self.facing), outward(side));
        let usual = STANCE_WIDTH * h;
        let apart = (2.0 * dot(sub(falling, other), out)).clamp(0.7 * usual, 1.6 * usual);
        let spot = add(other, add(scale(out, apart), scale(ahead, along)));
        let leg = Leg {
            spot,
            ..self.leg_at(side, [0.0; 3])
        };
        if self.toppling(&[self.legs[front], leg]) {
            return false;
        }
        self.put(side, spot);
        self.home = add(lerp(other, spot, 0.5), scale(ahead, MIDFOOT));
        self.mode = Mode::Stand(None);
        true
    }

    /// 床を押している点と、体重の何倍で押しているか。宙なら None。
    fn push(&self) -> Option<(Point2, f64)> {
        let h = self.height;
        match &self.mode {
            Mode::Fly => None,
            Mode::Go(stance) => {
                let leg = &self.legs[stance.side];
                Some(stance.push(leg, &self.body, h, self.t - stance.from))
            }
            Mode::Stand(going) => {
                let mut home = self.home;
                if let Some((_, first)) = going {
                    // 動き出す前は、体が倒れていく先を、残す足の 1 足ぶん前へ送る。
                    let past = scale(unit(self.wish), FOOT_LENGTH);
                    home = add(self.legs[1 - *first].spot, past);
                }
                Some(balance(&self.body, home, &self.legs, h))
            }
            Mode::Stop(front) => {
                let both = self.legs.iter().all(|l| l.down);
                let on = if both {
                    &self.legs[..]
                } else {
                    std::slice::from_ref(&self.legs[*front])
                };
                Some(balance(&self.body, self.home, on, h))
            }
        }
    }
}

/// 着いている足（1 本か 2 本）の裏と、その間のうち、`want` にいちばん近い点。
fn nearest(want: Point2, legs: &[Leg]) -> Point2 {
    let on = |leg: &Leg, want: Point2| {
        let (ahead, left) = (heading(leg.deg), left_of(leg.deg));
        let from = sub(want, leg.spot);
        let along = dot(from, ahead).clamp(-HEEL_TO_ANKLE, BALL_TO_ANKLE);
        let aside = dot(from, left).clamp(-SOLE, SOLE);
        add(leg.spot, add(scale(ahead, along), scale(left, aside)))
    };
    let mut a = on(&legs[0], want);
    let Some(other) = legs.get(1) else {
        return a;
    };
    let mut b = on(other, want);
    let mut best = a;
    // 両足の裏の点を結ぶ線の上でいちばん近い点を取り、残りの分だけ、それぞれの点を足の裏の中で寄せる。
    for _ in 0..6 {
        let line = sub(b, a);
        let s = dot(sub(want, a), line) / dot(line, line).max(1e-9);
        best = lerp(a, b, s.clamp(0.0, 1.0));
        let rest = sub(want, best);
        (a, b) = (on(&legs[0], add(a, rest)), on(other, add(b, rest)));
    }
    best
}

/// 立つ人が、体を `home` の上へ戻すために床を押す点と強さ。点は、着いている足（1 本か 2 本）の裏と、その間だけ。
fn balance(b: &Body, home: Point2, legs: &[Leg], h: f64) -> (Point2, f64) {
    let w2 = G / (PENDULUM * b.z);
    let off = sub(b.at, home);
    let want = add(
        home,
        add(
            scale(off, 1.0 + BALANCE * BALANCE / w2),
            scale(b.v, 2.0 * BALANCE / w2),
        ),
    );
    let spot = nearest(want, legs);
    let az = -2.0 * RISE * b.vz + RISE * RISE * (waiting::HIPS * h - b.z);
    (spot, (1.0 + az / G).clamp(0.3, MOST_PUSH))
}
