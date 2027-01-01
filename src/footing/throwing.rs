//! 跳んで投げる人の、胴・腰・胸・腕・宙の脚と、ボール。実測の連動の表（src/pose.rs の `usual`）を、放す時刻に合わせてなぞる。

use std::sync::LazyLock;

use super::vector::*;
use super::{Contact, Sample, Shot, outward};
use crate::gait::{SHOT_SWING, jump};
use crate::play::{self, DrawPath, Leap, ReleasePose, Side, Target};
use crate::pose::waiting::CATCHING;
use crate::pose::{
    HOLD, Track, blend, leg_shape, open_leg, throwing_arms, throwing_slope, turn, usual, usual_open,
};
use crate::scene::{Id, Person, Team};

static PELVIS: LazyLock<Track> = LazyLock::new(|| Track::from_table(usual::PELVIS));
static CHEST: LazyLock<Track> = LazyLock::new(|| Track::from_table(usual::CHEST));
static TRUNK: LazyLock<Track> = LazyLock::new(|| Track::from_table(usual::TRUNK));
static FREE_LEG: LazyLock<Track> = LazyLock::new(|| Track::from_table(usual::FREE_LEG));
static TAKEOFF_LEG: LazyLock<Track> = LazyLock::new(|| Track::from_table(usual::TAKEOFF_LEG));

/// 放すときの姿勢。プレーの見本（plays/jump-shot.json）と同じ。
const POSE: ReleasePose = ReleasePose {
    arm_up: 35.0,
    trunk_forward: 15.0,
    trunk_side: 20.0,
    arm_ahead: 8.0,
    elbow_bend: 30.0,
    forearm_forward: 20.0,
};
/// プレーの形にするときの、投げる人。
pub(super) const BY: Person = Person {
    team: Team::White,
    id: Id::Player(1),
};
/// 受けてから踏み切る足が着くまでの歩数と、その始めの足が着いてから受けるまで（秒）。
const STEPS: usize = 3;
const CATCH: f64 = 0.07;
/// 投げるボールの速さと、受けるパスの速さ（m/秒）・パスが来る向き（度）と、放された所までの長さ（m）。
const SHOT: f64 = 23.0;
const PASS: f64 = 12.0;
const PASSER: (f64, f64) = (135.0, 5.0);
/// 連動の表が終わる時刻（放してから）。
const LAST: f64 = 0.07;

/// 跳んで投げる 1 本の、目印の時刻。
#[derive(Debug, Clone, Copy)]
pub struct Throw {
    pub hand: usize,
    pub aim: Point3,
    /// 投げる向き（度）。踏み切る足が着いた時に、`drawn` から決め直す。
    pub deg: f64,
    pub(super) drawn: f64,
    /// ボールを受ける時刻。
    pub caught: f64,
    /// 踏み切る前の 1 歩が着いて、腰を開き始める時刻。
    pub from: f64,
    /// 踏み切る足が着く時刻。決まるまでは無限大で、ここから後の時刻も同じ。
    pub plant: f64,
    pub takeoff: f64,
    pub release: f64,
    pub landing: f64,
}

impl Throw {
    /// 投げる手の側へ開くと負になる表の角度を、コートの向きに直す符号。
    fn sign(&self) -> f64 {
        -outward(self.hand)
    }

    /// 受けてから `STEPS` 歩で踏み切るように、受ける時刻を決める。
    pub(super) fn catching(self, contacts: &[Contact]) -> Throw {
        let steps = contacts.iter().filter(|c| c.down < self.plant);
        let first = steps.rev().nth(STEPS - 1).map_or(0.0, |c| c.down);
        Throw {
            caught: first + CATCH,
            ..self
        }
    }

    /// ボールの目印の時刻と所。順に、パスを放された・受けた・投げた・ゴールに入った。
    pub(super) fn ball(&self, caught: Point3, facing: f64, thrown: Point3) -> [(f64, Point3); 4] {
        let (deg, far) = PASSER;
        let way = scale(heading(facing + deg * self.sign()), far);
        let arrives = self.release + length3(sub3(self.aim, thrown)) / SHOT;
        [
            (self.caught - far / PASS, add3(caught, flat(way, 0.3))),
            (self.caught, caught),
            (self.release, thrown),
            (arrives, self.aim),
        ]
    }

    /// 踏み切る前の 1 歩で構える。
    pub(super) fn drawn(shot: &Shot, from: f64, deg: f64) -> Throw {
        Throw {
            hand: shot.hand,
            aim: shot.aim,
            deg,
            drawn: deg,
            caught: f64::INFINITY,
            from,
            plant: f64::INFINITY,
            takeoff: f64::INFINITY,
            release: f64::INFINITY,
            landing: f64::INFINITY,
        }
    }

    /// その時刻に見込んでいる、投げる向き（度）。
    fn way(&self, t: f64) -> f64 {
        self.drawn + wrap(self.deg - self.drawn) * smooth((t - self.plant) / 0.2)
    }

    /// 走る向きから連動の表へ移り、降りてから戻る度合い。
    pub(super) fn on(&self, t: f64) -> f64 {
        smooth((t - self.from) / 0.3) * smooth((self.landing + 0.3 - t) / 0.3)
    }

    fn turned(&self, table: &Track, facing: f64, t: f64) -> f64 {
        let on = self.on(t);
        if on == 0.0 {
            return facing;
        }
        let deg = table.at(t - self.release)[0];
        facing + on * wrap(self.way(t) + self.sign() * deg - facing)
    }

    /// 腕の計算に渡す、プレーの形での 1 本。
    pub fn as_play(&self) -> play::Throw {
        let swing = self.release - SHOT_SWING;
        play::Throw {
            by: BY,
            to: Target::Goal,
            aim_deg: self.deg,
            foot: if self.hand == 1 {
                Side::Left
            } else {
                Side::Right
            },
            plant: self.plant,
            leap: Some(Leap {
                takeoff: self.takeoff,
                landing: self.landing,
                height: 0.0,
            }),
            draw: self.plant - jump::DRAW_TO_PLANT,
            open: usual_open(swing, self.release),
            swing,
            release: self.release,
            draw_path: DrawPath::Circle,
            turn: 1.0,
            release_pose: POSE,
        }
    }

    /// 床を離れてから着くまでに、踏み切りをまたぐか。
    pub(super) fn leaps(&self, up: f64, down: f64) -> bool {
        up <= self.takeoff && self.takeoff < down
    }

    /// 宙の脚の、腰から見た足首（前、外、上。身長に対する比）と、足の裏の角度（度）。表より前は、走る脚の `run` から移る。
    pub(super) fn leg(&self, side: usize, t: f64, run: (Point3, f64)) -> (Point3, f64) {
        let free = side == self.hand;
        let (table, drop) = if free {
            (&FREE_LEG, usual::FREE_FOOT)
        } else {
            (&TAKEOFF_LEG, usual::TAKEOFF_FOOT)
        };
        let [thigh, knee, open] = table.at(t - self.release);
        let leg = open_leg(leg_shape(thigh, knee), open.to_radians());
        if !free {
            return (leg, -drop);
        }
        let on = smooth((t - self.plant) / (self.takeoff - self.plant));
        (lerp3(run.0, leg, on), run.1 + on * (-drop - run.1))
    }

    pub(super) fn pelvis(&self, facing: f64, t: f64) -> f64 {
        self.turned(&PELVIS, facing, t)
    }

    pub(super) fn chest(&self, facing: f64, t: f64) -> f64 {
        self.turned(&CHEST, facing, t)
    }

    /// 胴を倒す向きと、表に従う度合い。振り切った後は、体に任せる。
    pub(super) fn lean(&self, facing: f64, t: f64) -> Option<(Point2, f64)> {
        let at = t - self.release;
        if t < self.plant || at > LAST {
            return None;
        }
        let [forward, aside] = throwing_slope(at, TRUNK.at(at), TRUNK.at(0.0)[0], &POSE);
        let chest = self.chest(facing, t);
        let tilt = add(
            scale(heading(chest), forward),
            scale(left_of(chest), self.sign() * aside),
        );
        Some((tilt, smooth((t - self.plant) / 0.15)))
    }
}

/// 投げる間の両手と、投げる腕の肘の側（肩から。前、外、上。腕の長さに対する比）。受ける時から、振り切った後まで。
pub(super) struct Arms {
    hands: [Track; 2],
    elbow: Track,
}

impl Arms {
    /// `tilt` は、その時刻の、胸から見た胴の傾き（前、右。角度はラジアン）。
    pub(super) fn new(s: &Throw, tilt: impl Fn(f64) -> Point3) -> Arms {
        let thrown = throwing_arms(&s.as_play(), s.sign(), tilt);
        let raised = CATCHING.map(|(before, hand)| (s.caught - before, hand));
        let hands = [0, 1].map(|side| {
            let keys = if side == s.hand {
                &thrown.throwing
            } else {
                &thrown.other
            };
            let held = [(s.caught, HOLD)];
            Track::of(raised.into_iter().chain(held).chain(keys.iter().copied()))
        });
        Arms {
            hands,
            elbow: Track::of(thrown.elbow),
        }
    }

    pub(super) fn hand(&self, side: usize, rest: Point3, t: f64) -> Point3 {
        blend(rest, std::slice::from_ref(&self.hands[side]), t)
    }

    pub(super) fn elbow(&self, rest: Point3, t: f64) -> Point3 {
        blend(rest, std::slice::from_ref(&self.elbow), t)
    }
}

/// 胸から見た胴の傾き（前、右。角度はラジアン）。
pub(super) fn leaning(s: &Sample, chest: f64) -> Point3 {
    let steep = length(s.tilt).atan();
    turn(chest, flat(scale(unit(s.tilt), steep), 0.0))
}
