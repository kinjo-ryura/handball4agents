//! 足から出た道筋（src/footing.rs）に、脚・胴・腕を付ける。

use super::vector::*;
use super::{
    Contact, DT, STRAIGHTEST, Sample, TIPTOE, Walk, ankle_on, hip_joint, hips, outward, tiptoe,
};
use crate::gait;
use crate::play::{FOOT_LENGTH, GRAVITY as G};
use crate::pose::going::{CHEST_TWIST, HIPS_TWIST, RUNNING, WALKING};
use crate::pose::waiting::HANGING;
use crate::pose::{
    FOREARM, HALF_SHOULDERS, HEAD, Joints, SHANK, THIGH, TOE_TO_ANKLE, TRUNK, UPPER_ARM,
    ankle_from, bent, fast, leg_shape,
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
/// 1 歩の間、足が着いている長さの限り（秒）。これより長く着いている足は、その間は平らに立っている。
const LONGEST_STEP: f64 = 0.7;

/// 腕を走る形に上げている度合い（0〜1）と、床から受けている加速をならしたもの（m/秒²）を、`EVERY` ごとに。
fn arms(samples: &[Sample]) -> Vec<(f64, Point2)> {
    let (mut busy, mut drag) = ((0.0, 0.0), [(0.0, 0.0); 2]);
    let step = (EVERY / DT).round() as usize;
    samples
        .iter()
        .step_by(step)
        .map(|s| {
            // 腕は、速いときだけでなく、強く押すときも上げる。
            let want = fast(flat(s.velocity, 0.0)).max(smooth(length(s.tilt) / 0.4));
            follow(&mut busy.0, &mut busy.1, want, ARMS, EVERY);
            for (arm, gained) in drag.iter_mut().zip(s.gained) {
                follow(&mut arm.0, &mut arm.1, gained, ARMS, EVERY);
            }
            (busy.0, drag.map(|arm| arm.0))
        })
        .collect()
}

impl Walk {
    pub(super) fn new(height: f64, samples: Vec<Sample>, contacts: Vec<Contact>) -> Walk {
        Walk {
            height,
            arms: arms(&samples),
            samples,
            contacts,
        }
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
        hip_joint(seat, s.height, s.facing, side, self.height)
    }

    /// 着いた時と離れる時の、足の裏の角度（ラジアン。つま先が上なら正）。体より前に着けばつま先が上がり、体の後ろで離れればかかとが上がる。
    fn soles(&self, c: &Contact) -> [f64; 2] {
        let ahead = |t: f64| {
            let hip = self.hip(&self.sample(t), c.side);
            dot(sub(c.spot, [hip[0], hip[1]]), heading(c.deg))
        };
        let strike = if c.down <= 0.0 {
            0.0
        } else {
            (60.0 * ahead(c.down)).clamp(-20.0, 20.0)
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
        let shape = |t: f64| {
            let s = ((t - from.up) / long).clamp(0.0, 1.0);
            let body = self.sample(t);
            let speed = length(body.velocity).max(running::SLOWEST);
            let [thigh, knee, sole] = running::swing(speed, s);
            let [ahead, _, up] = leg_shape(thigh, knee);
            let ahead = scale(heading(body.facing), ahead * h);
            let hip = self.hip(&body, side);
            (add3(hip, flat(ahead, up * h)), sole.to_radians())
        };
        let s = ((t - from.up) / long).min(1.0);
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
        let (s2, s3) = (s * s, s * s * s);
        let rate = long / SHORT;
        let part = [
            (2.0 * s3 - 3.0 * s2 + 1.0, gap0),
            ((s3 - 2.0 * s2 + s) * rate, slope0),
            (3.0 * s2 - 2.0 * s3, gap1),
            ((s3 - s2) * rate, slope1),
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
        let pitch = sole + (left_pitch - first_sole) * (1.0 - s) + last_pitch * s;
        // 足先もかかとも、床より下へは行かない。
        let low = [TOE_TO_ANKLE, TOE_TO_ANKLE - FOOT_LENGTH].map(|end| ankle_from(end, -pitch)[1]);
        ankle[2] = ankle[2].max(low[0]).max(low[1]);
        let end = to.map_or(now.facing, |to| to.deg);
        (ankle, pitch, from.deg + wrap(end - from.deg) * smooth(s))
    }

    pub fn joints(&self, t: f64) -> Joints {
        let h = self.height;
        let now = self.sample(t);
        let feet = [self.ankle(0, t), self.ankle(1, t)];
        let seat = hips(now.at, now.tilt, h);
        let (ahead, left) = (heading(now.facing), left_of(now.facing));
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
        let n = ((t / EVERY).round() as usize).min(self.arms.len() - 1);
        let (busy, drag) = self.arms[n];
        let stride = STRIDES[0] + (STRIDES[1] - STRIDES[0]) * busy;
        let phase = 1.5 * (apart / stride / 1.5).tanh();
        let pelvis = now.facing + HIPS_TWIST * phase * busy;
        let hip = [0, 1].map(|side| hip_joint(seat, now.height, pelvis, side, h));

        let up = unit3(flat(now.tilt, 1.0));
        let hips = flat(seat, now.height);
        let neck = add3(hips, scale3(up, TRUNK * h));
        // 頭は、胴の半分だけ倒す。
        let head = add3(
            neck,
            scale3(unit3(flat(scale(now.tilt, 0.5), 1.0)), HEAD * h),
        );
        let chest = now.facing - CHEST_TWIST * phase * busy;
        let across = flat(left_of(chest), 0.0);
        let across = unit3(sub3(across, scale3(up, dot3(across, up))));
        let shoulder =
            [0, 1].map(|side| add3(neck, scale3(across, outward(side) * HALF_SHOULDERS * h)));
        let moving = gait::moving(length(now.velocity));
        let hang = lerp3(lerp3(HANGING, WALKING[0], moving), RUNNING[0], busy);
        let swing = lerp3(scale3(WALKING[1], moving), RUNNING[1], busy);
        let (fore, side_way) = (heading(chest), left_of(chest));
        let hand = [0, 1].map(|side| {
            let out = outward(side);
            let [x, y, z] = add3(hang, scale3(swing, phase * out));
            let way = add(scale(fore, x), scale(side_way, y * out));
            let v = flat(sub(way, scale(drag, DRAG / G)), z);
            let v = scale3(v, (0.98 / length3(v)).min(1.0) * (UPPER_ARM + FOREARM) * h);
            add3(shoulder[side], v)
        });
        let elbow = [0, 1].map(|side| {
            let bend = flat(
                add(scale(fore, -1.0), scale(side_way, 0.35 * outward(side))),
                -0.3,
            );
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
