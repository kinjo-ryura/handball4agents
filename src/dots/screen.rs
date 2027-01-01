//! ポストが、打つ人を見る守りの横へ入って、体で道をふさぐ（スクリーン）。打つ人が放すか、味方へ出すと決めたら離れて、空いた所で受けられるようにする。
//! 長さと秒数の出どころは docs/formation.md。

use super::attack::{IN_REACH, LURE};
use super::loose::{nearest_to_goal, outside};
use super::place::{
    BESIDE, Point, ahead, apart, between, from_line, heading, nearest, out, sign, to_court,
};
use super::squad::Rush;
use crate::formation::PEOPLE;

/// 道をふさぐ人の背中が、守りに当たるときの、体の中心どうしの間（m。実測の、近い方から 4 分の 1）。
const TOUCH: f64 = 0.5;
/// 打つ人が抜ける道の、ふさぐ人から横への長さ（m。実測の中央値）。
const LANE: f64 = 1.3;
/// 待つ所の、守りから横への長さ（m。受ける 1 秒前の実測の中央値）。
const WAIT: f64 = 0.8;
/// 待つ所にこれだけ近ければ、背後にいる（m。仮の値）。
const HIDDEN: f64 = 0.6;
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
    /// 打つ人を見る守り。
    foe: usize,
}

#[derive(Clone, Copy)]
enum Stage {
    /// 早く出ると守りによけられるので、守りの背後で待つ。
    Behind,
    /// 守りの横へ入り、守りが動けば、横を保って付いていく。
    Comes,
    /// 空いた所へ離れる。
    Slips(Point),
}

/// 打つ人が、どこまで来たか。
pub enum Shooter {
    Waits,
    /// 受けるまでの秒数。
    Runs(f64),
    Holds,
    /// 打つなら放した。味方へ出すなら、そう決めた。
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
            foe: 0,
        }
    }

    /// `foe` は、`foes` の何番目が、打つ人を見る守りか。
    pub fn step(
        &mut self,
        dt: f64,
        at: &mut Point,
        v: Point,
        shooter: Shooter,
        foe: usize,
        foes: &[Point],
    ) {
        self.foe = foe;
        let foe = foes[foe];
        let beside = beside_of(foe, self.side * TOUCH);
        let long = between(*at, beside);
        self.needs = 2.0 * (long / LURE.ease).sqrt();
        self.stage = match (self.stage, shooter) {
            (Stage::Slips(to), _) => Stage::Slips(to),
            (_, Shooter::Leaves) => Stage::Slips(self.open(*at, foes)),
            // 打つ人が受けるのと同じ頃に着くように出る。
            (Stage::Behind, Shooter::Runs(left)) if left > self.needs => Stage::Behind,
            (stage, Shooter::Waits) => stage,
            _ => Stage::Comes,
        };
        let to = match self.stage {
            Stage::Behind => {
                let aside = beside_of(foe, self.side * WAIT);
                ahead(aside, heading(aside, [0.0; 2]), out(aside) - self.home)
            }
            Stage::Comes => beside,
            Stage::Slips(to) => to,
        };
        self.left = between(*at, to);
        let least = nearest_to_goal(*at, to);
        let gap = between(*at, foe).min(TOUCH);
        let mut rush = Rush { v, wait: 0.0 };
        rush.on(at, heading(*at, to), self.left, LURE, dt);
        // 当たっている守りへ、さらに寄ると、攻めの反則になる（8:1）。
        *at = apart(*at, foe, gap);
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

    /// ふさぎに出てから離れるまでの、ふさがれる守り。
    pub fn blocks(&self) -> Option<usize> {
        matches!(self.stage, Stage::Comes).then_some(self.foe)
    }

    /// 背中が、守りに当たっているか。
    pub fn touches(&self, at: Point, foes: &[Point]) -> bool {
        between(at, foes[self.foe]) < TOUCH
    }

    /// 守りの背後に着いたか。
    pub fn hides(&self) -> bool {
        !matches!(self.stage, Stage::Behind) || self.left < HIDDEN
    }

    /// 守りの横に着いたふさぐ人の脇で、打つ人が抜ける所。
    pub fn lane(&self, foes: &[Point]) -> Point {
        self.through(beside_of(foes[self.foe], self.side * TOUCH), foes)
    }

    /// 打つ人が、ふさぐ人（`at`）の脇を抜けるために向かう所。守りのいない側。離れ始めていれば、もう無い。
    pub fn gate(&self, at: Point, foes: &[Point]) -> Option<Point> {
        let stays = !matches!(self.stage, Stage::Slips(_));
        stays.then(|| self.through(at, foes))
    }

    /// `at` でふさぐ人の脇。隣の守りが近ければ、その守りとの真ん中。
    fn through(&self, at: Point, foes: &[Point]) -> Point {
        let others = (0..foes.len()).filter(|f| *f != self.foe);
        let next = others.map(|f| from_line(at, foes[f]));
        let next = next.filter(|[front, _]| front.abs() < BESIDE);
        let next = next.map(|[_, aside]| self.side * aside);
        let next = next
            .filter(|aside| *aside > 0.0)
            .fold(f64::INFINITY, f64::min);
        beside_of(at, self.side * LANE.min(next / 2.0))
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
fn beside_of(p: Point, aside: f64) -> Point {
    let line = heading(p, [0.0; 2]);
    ahead(p, [-line[1], line[0]], aside)
}
