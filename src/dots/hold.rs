//! 守りが、打つ人をつかんで止める。手が届いてから、笛が鳴るまで。その後は restart.rs が続ける。
//! 秒数と長さの出どころは docs/formation.md。

use super::attack::Shoots;
use super::loose::CLEAR;
use super::place::{Point, ahead, out};
use crate::court::GOAL_AREA;
use crate::moves;

/// 体の中心どうしがこれより近ければ、手が届いて、つかめる（m）。
pub const REACH: f64 = 0.9;
/// つかんでいる間の、体の中心どうしの間（m）。
pub const GRIP: f64 = 0.5;
/// つかんでから、笛が鳴るまでと、2 人とも止まるまで（秒）。
const WHISTLE: f64 = 1.15;
const HALT: f64 = 2.9;

#[derive(Clone)]
pub struct Hold {
    /// つかんだ守り。
    pub by: usize,
    t: f64,
    /// つかんだときの、2 人の勢い。
    v: Point,
    /// していた動きと、打つか出すか。フリースローの後に、もう一度する。
    pub again: Option<(moves::CastMove, Shoots)>,
}

impl Hold {
    /// 同じ重さの 2 人がつながるので、勢いは 2 人の平均になる。
    pub fn new(by: usize, [on, foe]: [Point; 2], again: Option<(moves::CastMove, Shoots)>) -> Self {
        Hold {
            by,
            t: 0.0,
            v: std::array::from_fn(|i| (on[i] + foe[i]) / 2.0),
            again,
        }
    }

    /// つかまれた人を進める。ゴールエリアには入らない。
    pub fn step(&mut self, dt: f64, at: &mut Point) {
        self.t += dt;
        let slow = (1.0 - self.t / HALT).max(0.0);
        let next = ahead(*at, self.v, dt * slow);
        if out(next) >= out(*at).min(GOAL_AREA + CLEAR) {
            *at = next;
        }
    }

    pub fn whistled(&self) -> bool {
        self.t >= WHISTLE
    }
}
