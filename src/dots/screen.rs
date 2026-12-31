//! ポストが、打つ人を見る守りの横へ入って、体で道をふさぐ（スクリーン）。打つ人が打ちに入ったら離れて、空いた所で受けられるようにする。
//! 長さと秒数の出どころは docs/formation.md。

use super::attack::{IN_REACH, LURE};
use super::loose::{nearest_to_goal, outside};
use super::place::{
    BESIDE, Point, ahead, between, from_line, heading, nearest, out, sign, to_court,
};
use super::squad::{ARRIVED, Rush};
use crate::formation::PEOPLE;

/// 道をふさぐ人と、ふさがれる守りの、体の中心どうしの間（m。実測の中央値）。
const SIDE: f64 = 0.6;
/// 離れて受ける所を、今いる所からこの長さまでの中で、この間隔ずつ探す（m）。
const SLIP: f64 = 2.0;
const EVERY: f64 = 0.25;

#[derive(Clone)]
pub struct Screen {
    pub who: usize,
    pub shooter: usize,
    /// 待つ所と、離れて受ける所の、ゴールからの長さ（m）。
    home: f64,
    /// 守りからゴールを見て、左の横へ入るなら正、右なら負。
    side: f64,
    stage: Stage,
    /// 向かう所までの長さ（m）。
    left: f64,
    /// 守りの横に着くまでの秒数。
    needs: f64,
}

#[derive(Clone, Copy)]
enum Stage {
    /// 早く出ると守りによけられるので、守りの背後で待つ。
    Behind,
    Comes,
    /// 体が当たるときは、止まっていなければならない（8:1）。
    Stands,
    /// 空いた所へ離れる。
    Slips(Point),
}

/// 打つ人が、どこまで来たか。
pub enum Shooter {
    Waits,
    /// 受けるまでの秒数。
    Runs(f64),
    Holds,
    /// 踏み切る足が着いた。
    Leaves,
}

impl Screen {
    /// `spots` は 6 人の立つ所。`at` は、ふさぐ人が今いる所で、近い側へ入る。
    pub fn new(who: usize, shooter: usize, spots: &[Point; PEOPLE], at: Point) -> Self {
        let spot = spots[shooter];
        Screen {
            who,
            shooter,
            home: out(spots[who]),
            side: sign(from_line(spot, at)[1]).unwrap_or(1.0),
            stage: Stage::Behind,
            left: f64::INFINITY,
            needs: f64::INFINITY,
        }
    }

    /// `foe` は、打つ人を見る守り。
    pub fn step(
        &mut self,
        dt: f64,
        at: &mut Point,
        v: Point,
        shooter: Shooter,
        foe: Point,
        foes: &[Point],
    ) {
        let beside = beside(foe, self.side * SIDE);
        let long = between(*at, beside);
        self.needs = 2.0 * (long / LURE.ease).sqrt();
        self.stage = match (self.stage, shooter) {
            (Stage::Slips(to), _) => Stage::Slips(to),
            (_, Shooter::Leaves) => Stage::Slips(self.open(*at, foes)),
            // 打つ人が受けるのと同じ頃に着くように出る。
            (Stage::Behind, Shooter::Runs(left)) if left > self.needs => Stage::Behind,
            (stage, Shooter::Waits) => stage,
            (_, Shooter::Holds) if long < ARRIVED || between(*at, foe) < SIDE => Stage::Stands,
            (Stage::Stands, _) => Stage::Stands,
            _ => Stage::Comes,
        };
        let to = match self.stage {
            Stage::Behind => to_court([self.home, beside[0]]),
            Stage::Comes => beside,
            Stage::Stands => *at,
            Stage::Slips(to) => to,
        };
        self.left = between(*at, to);
        let least = nearest_to_goal(*at, to);
        let mut rush = Rush { v, wait: 0.0 };
        rush.on(at, heading(*at, to), self.left, LURE, dt);
        *at = outside(*at, least);
    }

    /// 打つ人が今走り出せば、受けるまで `left` 秒なら、それまでに着けるか。着けなければ、先に出る。
    pub fn in_time(&mut self, left: f64) -> bool {
        let late = self.needs > left;
        if late {
            self.stage = Stage::Comes;
        }
        !late
    }

    /// 守りの背後に着いたか。
    pub fn hides(&self) -> bool {
        !matches!(self.stage, Stage::Behind) || self.left < SIDE
    }

    /// 打つ人が、ふさぐ人（`at`）の脇を抜けるために向かう所。守りのいない側。離れ始めていれば、もう無い。
    pub fn gate(&self, at: Point) -> Option<Point> {
        let stays = !matches!(self.stage, Stage::Slips(_));
        stays.then(|| beside(at, self.side * BESIDE))
    }

    /// `at` から離れれば、守りの手が届かない所で受けられるか。
    pub fn frees(&self, at: Point, foes: &[Point]) -> bool {
        nearest(self.open(at, foes), foes) > IN_REACH
    }

    /// 6m ラインの前で、守りから一番遠い所。
    fn open(&self, at: Point, foes: &[Point]) -> Point {
        let most = (SLIP / EVERY) as i32;
        let spots = (-most..=most).map(|n| [self.home, at[0] + EVERY * f64::from(n)]);
        let spots = spots
            .map(to_court)
            .filter(|spot| between(at, *spot) <= SLIP);
        let away = |spot: &Point| nearest(*spot, foes);
        let best = spots.max_by(|a, b| away(a).total_cmp(&away(b)));
        best.unwrap_or(to_court([self.home, at[0]]))
    }
}

/// `p` からゴールを見て、左へ `aside` の所。
fn beside(p: Point, aside: f64) -> Point {
    let line = heading(p, [0.0; 2]);
    ahead(p, [-line[1], line[0]], aside)
}
