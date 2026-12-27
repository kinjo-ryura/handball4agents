//! ゴールキーパーが止めに行く動き。点の動き（src/dots）と、足と体の向き（src/steps.rs）が、同じものを使う。

use std::array::from_fn;

use crate::gait::SHOT_SWING;
use crate::play::{Contact, FOOT_LENGTH, Kind, Point3, Side};
use crate::pose::usual_open;
use crate::scene::{Id, Person, Team};
use crate::touch::{Solo, Touch};

/// 打つ人が腰と胸を開き切るのを見てから、動き出すまで（秒）。
pub const AFTER: f64 = 0.21;
/// 動き出してから、手が伸び切るまで（秒）。
pub const REACH: f64 = 0.49;
/// 動き出してから、踏み出す足が離れるまで・着くまでと、押した足が付いてくるまで（秒）。
pub const LIFT: f64 = 0.17;
pub const STEP: f64 = 0.35;
pub const FOLLOW: f64 = 0.57;
/// 伸び切ったまま止まっている長さ（秒）。
pub const HOLD: f64 = 0.15;
/// 伸び切ったとき、押した足から踏み出した足へ、腰が移っている割合。
pub const ONTO_STEP: f64 = 0.55;
/// 伸び切るまでに、腰が横へ動く長さ（m）。
const SHIFT: f64 = 0.23;
/// 構えているときの、体の真ん中から足までの横の長さ（m）。
const STANCE: f64 = 0.16;

/// 放す時刻から、キーパーが動き出す時刻。
pub fn start(release: f64) -> f64 {
    usual_open(release - SHOT_SWING, release) + AFTER
}

/// 1 回止めに行く動き。所はコートの座標で、時刻は動き出してからの秒数。
#[derive(Debug, Clone, Copy)]
pub struct Dive {
    /// 動き出すときの、腰の所と胸の向き（度）。
    pub from: [f64; 2],
    pub deg: f64,
    /// 手を出す所。
    pub reach: Point3,
}

impl Dive {
    /// 胸の左の向き。
    fn left(&self) -> [f64; 2] {
        let (sin, cos) = self.deg.to_radians().sin_cos();
        [-sin, cos]
    }

    /// 手を出す所までの、横の長さ。左が正。
    fn across(&self) -> f64 {
        let left = self.left();
        (self.reach[0] - self.from[0]) * left[0] + (self.reach[1] - self.from[1]) * left[1]
    }

    /// 踏み出す足。
    pub fn side(&self) -> Side {
        if self.across() > 0.0 {
            Side::Left
        } else {
            Side::Right
        }
    }

    /// 伸び切ったときの、腰の所。
    pub fn to(&self) -> [f64; 2] {
        let most = self.across() / 2.0;
        let left = self.left();
        from_fn(|i| self.from[i] + most.clamp(-SHIFT, SHIFT) * left[i])
    }

    /// 踏み出した足が着く所。`push` は押す足の所で、どちらも足の真ん中。
    pub fn step(&self, push: [f64; 2]) -> [f64; 2] {
        let to = self.to();
        from_fn(|i| push[i] + (to[i] - push[i]) / ONTO_STEP)
    }

    /// `from` から `to` までの間に、ボールが体に当たったか。`ball` は、その時刻のボールの所。
    pub fn touch(&self, ball: impl Fn(f64) -> Point3, from: f64, to: f64) -> Option<Touch> {
        self.solo().touch(ball, from, to)
    }

    fn solo(&self) -> Solo {
        let by = Person {
            team: Team::White,
            id: Id::Player(1),
        };
        let (left, toe) = (
            self.left(),
            [self.deg.to_radians().cos(), self.deg.to_radians().sin()],
        );
        let step = self.side();
        let beside = |foot: Side, hips: [f64; 2]| -> [f64; 2] {
            let out = if foot == Side::Left { STANCE } else { -STANCE };
            from_fn(|i| hips[i] + out * left[i])
        };
        let push = beside(step.other(), self.from);
        let contact = |foot: Side, middle: [f64; 2], down: f64, up: f64| Contact {
            foot,
            toe: from_fn(|i| middle[i] + FOOT_LENGTH / 2.0 * toe[i]),
            deg: None,
            down,
            up,
        };
        let end = REACH + 1.0;
        let feet = vec![
            contact(step, beside(step, self.from), f64::MIN, LIFT),
            contact(step.other(), push, f64::MIN, STEP),
            contact(step, self.step(push), STEP, end),
            contact(step.other(), beside(step.other(), self.to()), FOLLOW, end),
        ];
        Solo::new(by, feet, self.deg, end, |start| Kind::Save {
            by,
            start,
            reach: start + REACH,
            reach_point: self.reach,
        })
    }
}
