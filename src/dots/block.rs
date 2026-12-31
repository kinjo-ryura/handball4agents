//! 打つ人の前の守りが、跳んで手を出す。

use std::array::from_fn;

use super::attack::Shot;
use super::loose::Met;
use super::place::{Point, between, facing, from_line, on_court, on_goal};
use crate::blocking::{self, Jump};
use crate::court::End;
use crate::formation::PEOPLE;
use crate::gait::jump;
use crate::rebound::{Path, Surface};

/// 打つ人とゴールの中央を結ぶ線から、横にこれより離れていれば、手が届かないので跳ばない
/// （m。跳んだ人の 4 人に 3 人が、この内側にいた）。
const ASIDE: f64 = 2.0;
/// 打つ人が踏み切ってから、腕を上げ始めるまで（秒）。
const RAISE: f64 = blocking::AFTER - jump::PLANT_TO_TAKEOFF;

/// 守りのひとりが、その場で跳ぶ。
#[derive(Debug, Clone, Copy)]
pub struct Block {
    /// 守りの何番目の人か。
    pub by: usize,
    jump: Jump,
}

/// 跳ぶのは、打つ人に 2 番目に近い人。1 番目に近い人は、体を寄せに行く。
/// 所は、打つ人の踏み切る足が着いたときのもの。
pub fn jumper(shooter: Point, foes: &[Point; PEOPLE]) -> Option<usize> {
    let mut near: [usize; PEOPLE] = from_fn(|w| w);
    near.sort_by(|a, b| between(shooter, foes[*a]).total_cmp(&between(shooter, foes[*b])));
    let by = near[1];
    let [front, aside] = from_line(shooter, foes[by]);
    (front > 0.0 && aside.abs() <= ASIDE).then_some(by)
}

impl Block {
    pub fn new(by: usize, at: Point, shooter: Point) -> Self {
        let jump = Jump {
            from: on_court(End::X0, at),
            deg: facing(at, shooter),
        };
        Block { by, jump }
    }

    /// 打つ人が踏み切って `t` 秒後に、まだ着地していないか。
    pub fn aloft(&self, t: f64) -> bool {
        t < RAISE + blocking::landing()
    }

    /// この `dt` 秒の間に、ボールが体に当たったか。
    pub fn meet(&self, shot: &Shot, dt: f64) -> Option<Met> {
        /// 当たる直前の速さを見る長さ（秒）。
        const BRIEF: f64 = 1e-4;
        let [from, until] = shot.flew(dt);
        let ball = |t: f64| on_goal(shot.ball(RAISE + t));
        let touch = self.jump.touch(ball, from - RAISE, until - RAISE)?;
        let at = RAISE + touch.at;
        let (was, now) = (shot.ball(at - BRIEF), shot.ball(at));
        let v = from_fn(|i| (now[i] - was[i]) / BRIEF);
        let [x, y, z] = touch.surface.off;
        let surface = Surface {
            off: [y, x, z],
            ..touch.surface
        };
        Some(Met {
            at,
            with: touch.with,
            path: Path::new(now, v, surface),
        })
    }
}
