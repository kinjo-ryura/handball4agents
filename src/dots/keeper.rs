//! ゴールキーパーの立つ所と、止めに行く動き。

use super::attack::{Aim, Ended, How, Shot};
use super::loose::Met;
use super::place::{
    Point, between, facing, flip, from_court, from_goal, heading, mix, on_court, on_goal,
};
use super::squad::{CROSS, Pace, Rush};
use crate::court::{End, LENGTH};
use crate::play::Point3;
use crate::saving::{self, Dive};
use crate::scene::BodyPart;

/// 守っている間、ゴールラインから前へ出る長さ（m）と、ボールの向き（ゴールの中央から見て、正面が 0）が
/// 1 ラジアン横になるごとに、横へ寄る長さ（m）。どちらも、引いた守りの間の実測。
const FORWARD: f64 = 0.7;
const ASIDE: f64 = 1.1;
/// 味方が攻めている間、自分のゴールから前へ出ている長さ（m。実測の中央値）。
const SUPPORT: f64 = 9.4;

#[derive(Debug, Clone, Copy, Default)]
pub struct Keeper {
    pub at: Point,
    pub rush: Rush,
    /// 止めに行っている間だけある。
    pub save: Option<Save>,
}

/// 腰が `from` から `to` へ動き、手は `reach` へ出る。
#[derive(Debug, Clone, Copy)]
pub struct Save {
    /// 動き出してからの秒数。
    t: f64,
    from: Point,
    pub to: Point,
    pub reach: Point3,
}

impl Keeper {
    pub fn new(at: Point) -> Self {
        Keeper {
            at,
            ..Keeper::default()
        }
    }

    /// 今いる所。止めに行っていたら、止まる所。
    pub fn settles(&self) -> Point {
        self.save.map_or(self.at, |save| save.to)
    }

    pub fn go(&mut self, to: Point, dt: f64) {
        self.run(to, CROSS, dt);
    }

    /// 止めに行っている間は、伸び切って止まるまで続ける。
    pub fn run(&mut self, to: Point, pace: Pace, dt: f64) {
        if let Some(save) = &mut self.save {
            save.t += dt;
            self.at = save.hips();
            if save.t > saving::REACH + saving::HOLD {
                self.save = None;
            }
            return;
        }
        let (dir, long) = (heading(self.at, to), between(self.at, to));
        self.rush.on(&mut self.at, dir, long, pace, dt);
    }

    /// 打つ人が投げ始めるのを見て、`guard` へ手を出す。ボールが体に当たれば、そこで終わる。
    /// 前の守りに当たっていても、出した手は止めない。その後のボールは、loose.rs が見る。
    pub fn face(&mut self, shot: &mut Shot, guard: Aim, dt: f64) {
        let start = saving::start(shot.release);
        let t = shot.t - start;
        if t < 0.0 {
            return;
        }
        if self.save.is_none() {
            self.save = Some(Save::new(self.at, shot, guard));
        }
        let Some(save) = &mut self.save else { return };
        save.t = t;
        self.at = save.hips();
        if shot.off.is_some() {
            return;
        }
        let [from, until] = shot.flew(dt);
        let ball = |t: f64| on_goal(shot.ball(start + t));
        let touch = save.dive(shot).touch(ball, from - start, until - start);
        shot.ended = touch.map(|touch| Ended {
            at: start + touch.at,
            point: from_goal(touch.point),
            how: How::Save(touch.with),
        });
    }

    /// 前の守りに当たったボールが、出した手を止めないうちに体に当たるなら、当たってからの秒数と、体のどこか。
    pub fn stops(&self, shot: &Shot, met: &Met) -> Option<(f64, BodyPart)> {
        let from = met.at - saving::start(shot.release);
        let ball = |t: f64| on_goal(met.path.at(t - from));
        let until = saving::REACH + saving::HOLD;
        let touch = self
            .save?
            .dive(shot)
            .touch(ball, from, until.min(from + met.path.ends()))?;
        Some((touch.at - from, touch.with))
    }

    /// 攻守が入れ替わって、反対のゴールから見た所にする。
    pub fn flipped(self) -> Self {
        Keeper {
            at: flip(self.at),
            rush: Rush {
                v: self.rush.v.map(|v| -v),
                ..self.rush
            },
            save: self.save.map(|save| Save {
                from: flip(save.from),
                to: flip(save.to),
                ..save
            }),
        }
    }
}

impl Save {
    /// 手は、打つ人の手と `guard` を結ぶボールの道が、自分の横を通る所へ出す。
    fn new(at: Point, shot: &Shot, guard: Aim) -> Self {
        let to = guard.on_line(shot.far);
        let beside = (shot.from[1] - at[1]) / (shot.from[1] - to[1]);
        let flight = shot.arrives - shot.release;
        let mut save = Save {
            t: 0.0,
            from: at,
            to: at,
            reach: shot.towards(to, shot.release + beside * flight),
        };
        save.to = from_court(End::X0, save.dive(shot).to());
        save
    }

    fn dive(&self, shot: &Shot) -> Dive {
        Dive {
            from: on_court(End::X0, self.from),
            deg: facing(self.from, [shot.from[0], shot.from[1]]),
            reach: on_goal(self.reach),
        }
    }

    /// 腰は、床を押し終わる頃に動く。
    fn hips(&self) -> Point {
        let (push, reach) = (saving::LIFT, saving::REACH);
        let s = ((self.t - push) / (reach - push)).clamp(0.0, 1.0);
        mix(self.from, self.to, s * s * (3.0 - 2.0 * s))
    }
}

/// 守っているゴールの前で立つ所。
pub fn in_goal([x, y]: Point) -> Point {
    [ASIDE * x.atan2(y.max(0.0)), FORWARD]
}

/// 味方が攻めている間に立つ所。
pub fn behind_attack() -> Point {
    [0.0, LENGTH - SUPPORT]
}
