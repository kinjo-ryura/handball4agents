//! 足から出た道筋（src/footing.rs）に、脚・胴・腕を付ける。

use super::throwing::{Arms, BY, leaning};
use super::vector::*;
use super::{
    Contact, DT, STRAIGHTEST, Sample, TIPTOE, Throw, Walk, ankle_on, hip_joint, hips, outward,
    tiptoe,
};
use crate::gait;
use crate::play::{FOOT_LENGTH, GRAVITY as G};
use crate::pose::going::{CHEST_TWIST, HIPS_TWIST, RUNNING, WALKING};
use crate::pose::waiting::{GUARDING, HANGING};
use crate::pose::{
    Ball, FOREARM, HALF_SHOULDERS, HEAD, Joints, SHANK, THIGH, TOE_TO_ANKLE, TRUNK, UPPER_ARM,
    ankle_from, backward, bent, fast, leg_shape, shares, side_lift,
};
use crate::running;

/// 速さに乗った歩きと走りで、左右の膝が前後に離れる長さ（m）。腕の振りは、これを 1 として測る。
const STRIDES: [f64; 2] = [0.28, 0.45];
/// 体の加速に、腕が取り残される長さ。重力と同じ加速のとき（腕の長さに対する比）。
const DRAG: f64 = 0.35;
/// 腕を上げる・取り残されるのが、体に追いつく速さ（1/秒）。
const ARMS: f64 = 9.0;
/// 表を作る刻み（秒）。
const EVERY: f64 = 0.01;

/// かかとから着いて、足の裏が平らになるまでと、かかとが上がり始めるとき（1 歩の間、着いている長さに対する比）。
const FLAT: [f64; 2] = [0.25, 0.4];
/// 跳んで降りる足の、着く時のつま先の下がり（度）と、かかとが着くまで（秒）。
const TOE_FIRST: f64 = 25.0;
const HEEL_DOWN: f64 = 0.09;
/// 跳んで打つ脚が、床を離れてから連動の形になるまでと、着く所へ寄り始めてから着くまでの短い限り（秒）。
const LEAPT: f64 = 0.2;
/// 横へ動く足の、着く時のつま先の下がりと、宙で足首をいちばん高く上げた時の下がり（度）。
const SIDE_TOE: [f64; 2] = [10.0, 17.0];
/// 1 歩の間、足が着いている長さの限り（秒）。これより長く着いている足は、その間は平らに立っている。
const LONGEST_STEP: f64 = 0.7;

/// 腕と構えの、ならした移り変わり。
#[derive(Clone, Copy)]
pub(super) struct Ease {
    /// 腕を走る形に上げている度合い（0〜1）。
    busy: f64,
    /// 相手を向いて構えている度合い（0〜1）。
    guard: f64,
    /// 床から受けている加速（m/秒²）。
    drag: Point2,
}

/// 腕と構えを、`EVERY` ごとに。
fn eased(samples: &[Sample]) -> Vec<Ease> {
    let (mut busy, mut drag) = ((0.0, 0.0), [(0.0, 0.0); 2]);
    let mut guard = samples
        .first()
        .map_or((0.0, 0.0), |s| (f64::from(s.square), 0.0));
    let step = (EVERY / DT).round() as usize;
    samples
        .iter()
        .step_by(step)
        .map(|s| {
            // 腕は、速いときだけでなく、強く押すときも上げる。構えて前へ倒している分は、押しているのではない。
            let ready = if s.square { GUARDING.lean.tan() } else { 0.0 };
            let pushing = length(sub(s.tilt, scale(heading(s.facing), ready)));
            let want = fast(flat(s.velocity, 0.0)).max(smooth(pushing / 0.4));
            follow(&mut busy.0, &mut busy.1, want, ARMS, EVERY);
            for (arm, gained) in drag.iter_mut().zip(s.gained) {
                follow(&mut arm.0, &mut arm.1, gained, ARMS, EVERY);
            }
            follow(&mut guard.0, &mut guard.1, f64::from(s.square), ARMS, EVERY);
            Ease {
                busy: busy.0,
                guard: guard.0,
                drag: drag.map(|arm| arm.0),
            }
        })
        .collect()
}

/// 始めの値・始めの傾き・終わりの値・終わりの傾きの重み（`s` は 0〜1）。
fn hermite(s: f64) -> [f64; 4] {
    let (s2, s3) = (s * s, s * s * s);
    [
        2.0 * s3 - 3.0 * s2 + 1.0,
        s3 - 2.0 * s2 + s,
        3.0 * s2 - 2.0 * s3,
        s3 - s2,
    ]
}

impl Walk {
    pub(super) fn new(
        height: f64,
        samples: Vec<Sample>,
        contacts: Vec<Contact>,
        throw: Option<Throw>,
    ) -> Walk {
        let throw = throw.map(|s| s.catching(&contacts));
        let mut walk = Walk {
            height,
            eased: eased(&samples),
            thrown: None,
            ball: None,
            samples,
            contacts,
            throw,
        };
        if let Some(s) = throw {
            walk.thrown = Some(Arms::new(&s, |t| {
                let now = walk.sample(t);
                leaning(&now, s.chest(now.facing, t))
            }));
            let held = |t: f64| walk.joints(t).hand[s.hand];
            let facing = walk.sample(s.caught).facing;
            let keys = s.ball(held(s.caught), facing, held(s.release));
            walk.ball = Some(Ball::shot(BY, keys));
        }
        walk
    }

    pub fn duration(&self) -> f64 {
        (self.samples.len() - 1) as f64 * DT
    }

    pub fn sample(&self, t: f64) -> Sample {
        let n = (t / DT).round().max(0.0) as usize;
        self.samples[n.min(self.samples.len() - 1)]
    }

    fn hip(&self, s: &Sample, side: usize) -> Point3 {
        let seat = hips(s.at, s.tilt, self.height);
        hip_joint(seat, s.height, s.pelvis, side, self.height)
    }

    fn ease(&self, t: f64) -> Ease {
        let n = (t / EVERY).round().max(0.0) as usize;
        self.eased[n.min(self.eased.len() - 1)]
    }

    /// 腰の向きから見て、前・後ろ・横へ動いている割合（足して 1）。相手を向いていなければ、いつも前。
    fn ways(&self, t: f64) -> [f64; 3] {
        let (s, guard) = (self.sample(t), self.ease(t).guard);
        let along = dot(unit(s.velocity), heading(s.pelvis));
        let [ahead, back, aside] = shares(length(s.velocity), along).map(|way| way * guard);
        [ahead + 1.0 - guard, back, aside]
    }

    /// 踏み切る足の接地と、次に降りた足の接地。
    pub fn leap(&self) -> Option<[Contact; 2]> {
        let takeoff = self.throw?.takeoff;
        let n = self.contacts.iter().position(|c| c.up == takeoff)?;
        Some([self.contacts[n], *self.contacts.get(n + 1)?])
    }

    /// 踏み切る足が床を離れてから、腰が上がった高さ（m）。
    pub fn jumped(&self) -> Option<f64> {
        let [leap, _] = self.leap()?;
        let top = self.samples.iter().map(|s| s.height).fold(0.0, f64::max);
        Some(top - self.sample(leap.up).height)
    }

    /// 着いた時と離れる時の、足の裏の角度（ラジアン。つま先が上なら正）。体より前に着けばつま先が上がり、体の後ろで離れればかかとが上がる。
    fn soles(&self, c: &Contact) -> [f64; 2] {
        let ahead = |t: f64| {
            let hip = self.hip(&self.sample(t), c.side);
            dot(sub(c.spot, [hip[0], hip[1]]), heading(c.deg))
        };
        let strike = if c.down <= 0.0 {
            0.0
        } else if c.dropped {
            -TOE_FIRST
        } else {
            let [_, _, aside] = self.ways(c.down);
            (60.0 * ahead(c.down)).clamp(-20.0, 20.0) - SIDE_TOE[0] * aside
        };
        let leave = if c.up.is_finite() {
            (100.0 * ahead(c.up)).clamp(-TIPTOE, 0.0)
        } else {
            0.0
        };
        [strike.to_radians(), leave.to_radians()]
    }

    /// その足の、今か前の接地と、次の接地。
    fn foot(&self, side: usize, t: f64) -> (&Contact, Option<&Contact>) {
        let mut mine = self.contacts.iter().filter(|c| c.side == side);
        let mut now = mine.next().expect("どちらの足も、初めは着いている");
        for c in mine {
            if c.down > t {
                return (now, Some(c));
            }
            now = c;
        }
        (now, None)
    }

    /// 床に着いている足の、足首と、足の裏の角度。
    fn planted(&self, c: &Contact, t: f64) -> (Point3, f64) {
        let [strike, leave] = self.soles(c);
        let long = (c.up - c.down).min(LONGEST_STEP);
        let s = ((t - c.down) / long).clamp(0.0, 1.0);
        let left = ((c.up - t) / long).clamp(0.0, 1.0);
        let leaving = leave * smooth(1.0 - left / (1.0 - FLAT[1]));
        let pitch = if strike > 0.0 {
            strike * (1.0 - smooth(s / FLAT[0])) + leaving
        } else if c.dropped {
            // つま先から降りた足は、すぐにかかとまで着く。
            (strike * (1.0 - smooth((t - c.down) / HEEL_DOWN))).min(leaving)
        } else {
            // 指の付け根から着いて押す足は、かかとを下ろし切らない。
            let held = if c.up.is_finite() {
                1.0 - s
            } else {
                1.0 - smooth(s)
            };
            (strike * held).min(leaving)
        };
        // 脚が届かなければ、かかとをもっと上げる。
        let hip = self.hip(&self.sample(t), c.side);
        let (needed, _) = tiptoe(hip, c.spot, c.deg, self.height);
        let pitch = if needed > 0.0 {
            pitch.min(-needed)
        } else {
            pitch
        };
        (ankle_on(c.spot, c.deg, pitch), pitch)
    }

    /// 足首と、足の裏の角度と、つま先の向き（度）。
    fn ankle(&self, side: usize, t: f64) -> (Point3, f64, f64) {
        let h = self.height;
        let (from, to) = self.foot(side, t);
        if t < from.up {
            let (ankle, pitch) = self.planted(from, t);
            return (ankle, pitch, from.deg);
        }
        // 宙の脚は、実測の曲線をなぞり、離れた所と着く所に合うように寄せる。
        // 着く前に終わる時は、着く所が無いので、曲線のまま振る。
        let now = self.sample(t);
        let down = to.map_or(from.up + gait::in_air(length(now.velocity)), |to| to.down);
        let long = (down - from.up).max(DT);
        let leapt = self.throw.filter(|s| s.leaps(from.up, down));
        let shape = |t: f64| {
            let s = ((t - from.up) / long).clamp(0.0, 1.0);
            let body = self.sample(t);
            let speed = length(body.velocity).max(running::SLOWEST);
            let [thigh, knee, sole] = running::swing(speed, s);
            let run = (leg_shape(thigh, knee), sole);
            let run = self.swung(run, speed, s, t);
            let (leg, sole) = leapt.map_or(run, |s| s.leg(side, t, run));
            let [ahead, out, up] = scale3(leg, h);
            let way = add(
                scale(heading(body.pelvis), ahead),
                scale(left_of(body.pelvis), out * outward(side)),
            );
            (
                add3(self.hip(&body, side), flat(way, up)),
                sole.to_radians(),
            )
        };
        // 跳んで打つ脚は、放すころの形を保つように、離れた後と着く前だけで寄せる。
        let [early, late] = leapt.map_or([long; 2], |s| {
            [LEAPT, (down - s.release).max(LEAPT).min(long)]
        });
        let begun = ((t - from.up) / early).min(1.0);
        let ending = (1.0 - (down - t) / late).clamp(0.0, 1.0);
        // 始めと終わりの、場所と速さの違いを、なめらかに消す。
        const SHORT: f64 = 0.01;
        let (left, left_pitch) = self.planted(from, from.up);
        let (first, first_sole) = shape(from.up);
        let gap0 = sub3(left, first);
        let moving = sub3(left, self.planted(from, from.up - SHORT).0);
        let slope0 = sub3(moving, sub3(shape(from.up + SHORT).0, first));
        let (gap1, slope1, last_pitch) = match to {
            Some(to) => {
                let (landed, pitch) = self.planted(to, down);
                let (last, sole) = shape(down);
                let slope = sub3(shape(down - SHORT).0, last);
                (sub3(landed, last), slope, pitch - sole)
            }
            None => ([0.0; 3], [0.0; 3], 0.0),
        };
        let [leave, leaving, _, _] = hermite(begun);
        let [_, _, land, landing] = hermite(ending);
        let part = [
            (leave, gap0),
            (leaving * early / SHORT, slope0),
            (land, gap1),
            (landing * late / SHORT, slope1),
        ];
        let (here, sole) = shape(t);
        let mut ankle = part
            .into_iter()
            .fold(here, |sum, (k, v)| add3(sum, scale3(v, k)));
        // 寄せた分で、脚の長さを越えさせない。
        let hip = self.hip(&now, side);
        let far = length3(sub3(ankle, hip)) / ((THIGH + SHANK) * STRAIGHTEST * h);
        if far > 1.0 {
            ankle = lerp3(hip, ankle, 1.0 / far);
        }
        let pitch = sole + (left_pitch - first_sole) * (1.0 - begun) + last_pitch * ending;
        // 足先もかかとも、床より下へは行かない。
        let low = [TOE_TO_ANKLE, TOE_TO_ANKLE - FOOT_LENGTH].map(|end| ankle_from(end, -pitch)[1]);
        ankle[2] = ankle[2].max(low[0]).max(low[1]);
        let end = to.map_or(now.facing, |to| to.deg);
        let turned = smooth((t - from.up) / long);
        (ankle, pitch, from.deg + wrap(end - from.deg) * turned)
    }

    /// 相手を向いたまま動く人の、宙の脚（股関節から足首まで）と足の裏の角度。`run` は、前へ走る脚。
    /// 後ろへは前へ走る脚を逆に回し、横へは床の近くを運ぶ。
    fn swung(&self, run: (Point3, f64), speed: f64, s: f64, t: f64) -> (Point3, f64) {
        let [ahead, back, aside] = self.ways(t);
        if ahead >= 1.0 {
            return run;
        }
        let high = (std::f64::consts::PI * s).sin();
        let low = [0.0, 0.0, side_lift(s) - STRAIGHTEST * (THIGH + SHANK)];
        let ways = [
            (ahead, run),
            (back, backward(speed, s)),
            (aside, (low, -SIDE_TOE[1] * high)),
        ];
        ways.into_iter().fold(([0.0; 3], 0.0), |sum, (on, way)| {
            (add3(sum.0, scale3(way.0, on)), sum.1 + on * way.1)
        })
    }

    /// 投げる人のボール。パスが放されるまでと、投げない人には無い。
    pub fn ball(&self, t: f64) -> Option<Point3> {
        let (ball, throw) = (self.ball.as_ref()?, self.throw?);
        ball.at(t, |_| self.joints(t).hand[throw.hand])
    }

    pub fn joints(&self, t: f64) -> Joints {
        let h = self.height;
        let now = self.sample(t);
        let feet = [self.ankle(0, t), self.ankle(1, t)];
        let seat = hips(now.at, now.tilt, h);
        let (ahead, left) = (heading(now.pelvis), left_of(now.pelvis));
        // 投げる間は、走る腕の振りと腰のねじりをやめる。
        let throwing = self.throw.map_or(0.0, |s| s.on(t));
        let knee = |side: usize, hip: Point3| {
            // 膝は、腰の向きへ曲げる。脚が横へ開いていても、膝は横へ出さない。
            let way = unit3(sub3(feet[side].0, hip));
            let along = dot3(flat(ahead, 0.0), way);
            let aside = dot3(flat(left, 0.0), way);
            let lift = 0.3 * along;
            let back = aside * (along + lift * way[2]) / (1.0 - aside * aside).max(1e-6);
            let forward = flat(add(ahead, scale(left, back)), lift);
            bent(hip, feet[side].0, THIGH * h, SHANK * h, forward)
        };
        // 腕と胸は、脚が前後に分かれて作る回りを、打ち消すだけ振る。
        let apart = {
            let [l, r] = [0, 1].map(|side| knee(side, self.hip(&now, side)));
            dot(sub([r[0], r[1]], [l[0], l[1]]), ahead)
        };
        let Ease { busy, guard, drag } = self.ease(t);
        let stride = STRIDES[0] + (STRIDES[1] - STRIDES[0]) * busy;
        let phase = 1.5 * (apart / stride / 1.5).tanh() * (1.0 - throwing);
        let pelvis = now.pelvis + HIPS_TWIST * phase * busy;
        let hip = [0, 1].map(|side| hip_joint(seat, now.height, pelvis, side, h));

        let up = unit3(flat(now.tilt, 1.0));
        let hips = flat(seat, now.height);
        let neck = add3(hips, scale3(up, TRUNK * h));
        // 頭は、胴の半分だけ倒す。
        let head = add3(
            neck,
            scale3(unit3(flat(scale(now.tilt, 0.5), 1.0)), HEAD * h),
        );
        let chest = self.throw.map_or(now.facing, |s| s.chest(now.facing, t));
        let chest = chest - CHEST_TWIST * phase * busy;
        let across = flat(left_of(chest), 0.0);
        let across = unit3(sub3(across, scale3(up, dot3(across, up))));
        let shoulder =
            [0, 1].map(|side| add3(neck, scale3(across, outward(side) * HALF_SHOULDERS * h)));
        let moving = gait::moving(length(now.velocity));
        let hang = lerp3(lerp3(HANGING, WALKING[0], moving), RUNNING[0], busy);
        let guarding = lerp3(GUARDING.hands[0], GUARDING.hands[1], busy);
        let hang = lerp3(hang, guarding, guard);
        let swing = lerp3(scale3(WALKING[1], moving), RUNNING[1], busy);
        let (fore, side_way) = (heading(chest), left_of(chest));
        let hand = [0, 1].map(|side| {
            let out = outward(side);
            let run = add3(hang, scale3(swing, phase * out));
            // 体が急に速さを変えると、腕は取り残される。
            let behind = scale(drag, DRAG / G);
            let run = [
                run[0] - dot(behind, fore),
                run[1] - dot(behind, side_way) * out,
                run[2],
            ];
            let thrown = self.thrown.as_ref();
            let [x, y, z] = thrown.map_or(run, |arms| arms.hand(side, run, t));
            let v = flat(add(scale(fore, x), scale(side_way, y * out)), z);
            let v = scale3(v, (0.98 / length3(v)).min(1.0) * (UPPER_ARM + FOREARM) * h);
            add3(shoulder[side], v)
        });
        let elbow = [0, 1].map(|side| {
            let usual = [-1.0, 0.35, -0.3];
            let thrower = self.throw.is_some_and(|s| s.hand == side);
            let [x, y, z] = match &self.thrown {
                Some(arms) if thrower => arms.elbow(usual, t),
                _ => usual,
            };
            let bend = flat(add(scale(fore, x), scale(side_way, y * outward(side))), z);
            bent(shoulder[side], hand[side], UPPER_ARM * h, FOREARM * h, bend)
        });
        let sole = |side: usize, along: f64| {
            let (ankle, pitch, deg) = feet[side];
            let [ahead, up] = ankle_from(along, -pitch);
            sub3(ankle, flat(scale(heading(deg), ahead), up))
        };
        Joints {
            head,
            neck,
            hips,
            shoulder,
            elbow,
            hand,
            hip,
            knee: [knee(0, hip[0]), knee(1, hip[1])],
            ankle: [feet[0].0, feet[1].0],
            heel: [
                sole(0, TOE_TO_ANKLE - FOOT_LENGTH),
                sole(1, TOE_TO_ANKLE - FOOT_LENGTH),
            ],
            toe: [sole(0, TOE_TO_ANKLE), sole(1, TOE_TO_ANKLE)],
        }
    }
}
