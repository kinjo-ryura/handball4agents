//! ボールが、棒人形の体に当たったか。

use std::collections::BTreeMap;

use crate::play::{Action, BALL_RADIUS, Body, Contact, Kind, Play, Point3, Side};
use crate::pose::{Joints, Motion};
use crate::rebound::Surface;
use crate::scene::{BodyPart, Person, State};
use crate::steps::HEIGHT;

/// 当たったかを見る間隔（秒）。
const TICK: f64 = 0.002;
/// ひとりだけのプレーで、動き出すまで構えている長さ（秒）。
const BEFORE: f64 = 1.0;

/// ボールが体に当たった時刻と、そのときのボールの所。
#[derive(Debug, Clone, Copy)]
pub struct Touch {
    pub at: f64,
    pub point: Point3,
    pub with: BodyPart,
    pub surface: Surface,
}

/// 止めに動く人だけがいるプレー。時刻は、動き出してからの秒数で渡す。
pub struct Solo {
    who: Person,
    play: Play,
}

impl Solo {
    /// 始めから着いている足は、`down` を負にする。`kind` には、プレーの中で動き出す時刻が渡る。
    pub fn new(
        who: Person,
        feet: Vec<Contact>,
        deg: f64,
        end: f64,
        kind: impl Fn(f64) -> Kind,
    ) -> Self {
        let feet = feet.into_iter().map(|c| Contact {
            down: (BEFORE + c.down).max(0.0),
            up: BEFORE + c.up,
            ..c
        });
        let body = Body {
            name: None,
            turned_name: None,
            height: HEIGHT,
            throwing_hand: Side::Right,
            feet: feet.collect(),
            facing: vec![(0.0, deg)],
        };
        let play = Play {
            title: String::new(),
            state: State::default(),
            judgments: BTreeMap::new(),
            people: BTreeMap::from([(who, body)]),
            referees: vec![],
            signals: vec![],
            forewarnings: vec![],
            actions: vec![Action {
                id: "move".to_string(),
                kind: kind(BEFORE),
            }],
            ball_from: None,
            marks: vec![],
            duration: BEFORE + end,
        };
        Solo { who, play }
    }

    #[cfg(test)]
    pub fn hips(&self, t: f64) -> Point3 {
        Motion::new(&self.play).at(BEFORE + t).people[&self.who].hips
    }

    /// `from` から `to` までの間に、ボールが体に当たったか。`ball` は、その時刻のボールの所。
    pub fn touch(&self, ball: impl Fn(f64) -> Point3, from: f64, to: f64) -> Option<Touch> {
        let ticks = ((to - from) / TICK).ceil() as u32;
        if ticks == 0 {
            return None;
        }
        let motion = Motion::new(&self.play);
        (1..=ticks).find_map(|n| {
            let at = from + (to - from) * f64::from(n) / f64::from(ticks);
            let (body, point) = (&motion.at(BEFORE + at).people[&self.who], ball(at));
            let near = nearest(body, point);
            (near.gap <= 0.0).then_some(Touch {
                at,
                point,
                with: near.with,
                surface: near.surface,
            })
        })
    }
}

/// 骨をつなぐ線からの、体の太さ（半径・m。仮の値）。
mod thick {
    pub const HEAD: f64 = 0.12;
    pub const TRUNK: f64 = 0.13;
    pub const SHOULDERS: f64 = 0.07;
    pub const PELVIS: f64 = 0.10;
    pub const UPPER_ARM: f64 = 0.05;
    pub const FOREARM: f64 = 0.045;
    /// 開いた手のひらの、厚さの半分。
    pub const HAND: f64 = 0.015;
    pub const THIGH: f64 = 0.08;
    pub const SHANK: f64 = 0.055;
    pub const FOOT: f64 = 0.045;
}

/// 開いた手のひらを、胸の側を向いた円い板とみなしたときの半径（m。仮の値）。
const PALM: f64 = 0.075;

/// ボールに押されて一緒に動く重さ（kg）。体重 85 kg の人の、当たった所から先と、そこにつながる部分（仮の値）。
mod heavy {
    pub const BODY: f64 = 37.0;
    pub const HEAD: f64 = 5.9;
    pub const ARM: f64 = 4.2;
    /// 手と前腕。手のひらで打つ人の実測では、手だけより重く、手と前腕を足した重さになる。
    pub const HAND: f64 = 1.9;
    pub const LEG: f64 = 16.9;
    pub const SHANK: f64 = 4.8;
}

/// 体のうち、ボールにいちばん近い所。
#[derive(Debug, Clone, Copy)]
pub struct Near {
    /// ボールとの間の長さ（m。めり込んでいれば負）。
    pub gap: f64,
    pub with: BodyPart,
    pub surface: Surface,
}

pub fn nearest(body: &Joints, ball: Point3) -> Near {
    use BodyPart::{Allowed, LowerLeg};
    let off = |bone: [Point3; 2]| away(ball, bone);
    let mut parts = vec![
        (off([body.head; 2]), thick::HEAD, heavy::HEAD, Allowed),
        (
            off([body.neck, body.hips]),
            thick::TRUNK,
            heavy::BODY,
            Allowed,
        ),
        (off(body.shoulder), thick::SHOULDERS, heavy::BODY, Allowed),
        (off(body.hip), thick::PELVIS, heavy::BODY, Allowed),
    ];
    let front = front(body);
    for i in 0..2 {
        let (shoulder, elbow, hand) = (body.shoulder[i], body.elbow[i], body.hand[i]);
        let (hip, knee, ankle) = (body.hip[i], body.knee[i], body.ankle[i]);
        parts.extend([
            (
                off([shoulder, elbow]),
                thick::UPPER_ARM,
                heavy::ARM,
                Allowed,
            ),
            (off([elbow, hand]), thick::FOREARM, heavy::HAND, Allowed),
            (
                off_palm(ball, hand, sub(hand, elbow), front),
                thick::HAND,
                heavy::HAND,
                Allowed,
            ),
            (off([hip, knee]), thick::THIGH, heavy::LEG, Allowed),
            (off([knee, ankle]), thick::SHANK, heavy::SHANK, LowerLeg),
            (
                off([body.heel[i], body.toe[i]]),
                thick::FOOT,
                heavy::SHANK,
                LowerLeg,
            ),
        ]);
    }
    let all = parts.into_iter().map(|(off, radius, mass, with)| {
        let far = dot(off, off).sqrt();
        Near {
            gap: far - radius - BALL_RADIUS,
            with,
            surface: Surface {
                off: off.map(|v| v / far.max(1e-9)),
                mass,
            },
        }
    });
    all.min_by(|a, b| a.gap.total_cmp(&b.gap))
        .expect("体の部分は、いつもある")
}

/// 胸の向き。
fn front(body: &Joints) -> Point3 {
    let [left, right] = body.shoulder;
    let (a, b) = (sub(left, right), sub(body.neck, body.hips));
    unit(std::array::from_fn(|i| {
        let (j, k) = ((i + 1) % 3, (i + 2) % 3);
        a[j] * b[k] - a[k] * b[j]
    }))
}

/// 手のひらの板の、いちばん近い所から、ボールへ。手のひらは前腕に沿い、`front` の側を向く。
fn off_palm(ball: Point3, hand: Point3, forearm: Point3, front: Point3) -> Point3 {
    let along = unit(forearm);
    let lean = dot(front, along);
    let faces = unit(std::array::from_fn(|i| front[i] - lean * along[i]));
    let from = sub(ball, hand);
    let high = dot(from, faces);
    let aside: Point3 = std::array::from_fn(|i| from[i] - high * faces[i]);
    let on = (PALM / dot(aside, aside).sqrt().max(1e-9)).min(1.0);
    std::array::from_fn(|i| from[i] - on * aside[i])
}

fn dot(u: Point3, v: Point3) -> f64 {
    u[0] * v[0] + u[1] * v[1] + u[2] * v[2]
}

fn sub(a: Point3, b: Point3) -> Point3 {
    std::array::from_fn(|i| a[i] - b[i])
}

fn unit(v: Point3) -> Point3 {
    let long = dot(v, v).sqrt().max(1e-9);
    v.map(|a| a / long)
}

/// 2 点を結ぶ線分の、いちばん近い所から、点へ。
fn away(p: Point3, [a, b]: [Point3; 2]) -> Point3 {
    let along: Point3 = std::array::from_fn(|i| b[i] - a[i]);
    let from: Point3 = std::array::from_fn(|i| p[i] - a[i]);
    let s = (dot(from, along) / dot(along, along).max(1e-12)).clamp(0.0, 1.0);
    std::array::from_fn(|i| from[i] - s * along[i])
}
