//! 打つ人の前の守りが、跳んで手を出す動き。点の動き（src/dots）・足と体の向き（src/steps.rs）・姿勢（src/pose.rs）が、同じものを使う。

use std::array::from_fn;

use crate::play::{Contact, FOOT_LENGTH, GRAVITY, Kind, Point3, Side};
use crate::scene::{Id, Person, Team};
use crate::touch::{Solo, Touch};

/// 打つ人の踏み切る足が着くのを見てから、腕を上げ始めるまで（秒）。
pub const AFTER: f64 = 0.23;
/// 腕を上げ始めてから、床を離れるまでと、下ろし始めるまで（秒）。
pub const TAKEOFF: f64 = 0.21;
pub const LOWER: f64 = 0.66;
/// 重心が上がる高さ（m。仮の値）。
pub const HEIGHT: f64 = 0.20;
/// 体の真ん中から足までの、横の長さ（m）。
pub const STANCE: f64 = 0.16;

/// 腕を上げ始めてから、着地するまで（秒）。
pub fn landing() -> f64 {
    TAKEOFF + 2.0 * (2.0 * HEIGHT / GRAVITY).sqrt()
}

/// その場で 1 回跳ぶ動き。所はコートの座標。
#[derive(Debug, Clone, Copy)]
pub struct Jump {
    pub from: [f64; 2],
    /// 胸の向き（度）。
    pub deg: f64,
}

impl Jump {
    /// `from` から `to` までの間に、ボールが体に当たったか。時刻は、腕を上げ始めてからの秒数。
    pub fn touch(&self, ball: impl Fn(f64) -> Point3, from: f64, to: f64) -> Option<Touch> {
        self.solo().touch(ball, from, to)
    }

    fn solo(&self) -> Solo {
        let by = Person {
            team: Team::White,
            id: Id::Player(2),
        };
        let (sin, cos) = self.deg.to_radians().sin_cos();
        let toe = |foot: Side| -> [f64; 2] {
            let (out, on) = (STANCE * foot.sign(), FOOT_LENGTH / 2.0);
            from_fn(|i| self.from[i] + out * [sin, -cos][i] + on * [cos, sin][i])
        };
        let end = landing() + 1.0;
        let feet = [(f64::MIN, TAKEOFF), (landing(), end)]
            .into_iter()
            .flat_map(|(down, up)| {
                [Side::Left, Side::Right].map(|foot| Contact {
                    foot,
                    toe: toe(foot),
                    deg: None,
                    down,
                    up,
                })
            });
        Solo::new(by, feet.collect(), self.deg, end, |start| Kind::Block {
            by,
            raise: start,
            lower: start + LOWER,
            jump_height: HEIGHT,
        })
    }
}
