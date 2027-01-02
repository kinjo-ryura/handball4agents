//! 動く相手を見ながら、相手とゴールの間に居続ける人。行き先と、そこへの付いていき方を決め、足の運びは src/footing.rs に任せる。
//! 立つ所と、見てから動くまでの遅れの数字は、並びの守り（src/dots/defense.rs）にそろえてある。

use std::collections::VecDeque;

use super::vector::*;
use super::{Mover, Walk, Want, strain};
use crate::court::HALF_GOAL;

/// 相手の動きを見てから、動き出すまで（秒）。
const LATE: f64 = 0.2;
/// 相手が今の速さのまま、どこまで進むと見込むか（秒）。
const AHEAD: f64 = 0.3;
/// 相手との間（m）。
const GAP: f64 = 1.0;
/// 立つ所の、ゴールからの長さの限り（m）。6m ラインの少し前から。
const DEPTHS: [f64; 2] = [6.4, 8.5];
/// 立つ所から離れている分を、どれだけ早く無くそうとするか（1/秒）。
const CATCH_UP: f64 = 1.2;
/// いちばん速い速さ（m/秒）。
const CHASE: f64 = 5.0;
/// 立つ所がこれより近ければ、相手に背を向けて走らない（m）。もう走っている人と、相手を向いている人。
/// 分けておかないと、境目で、走り出すのと向き直るのをくり返す。
const NEARBY: [f64; 2] = [0.8, 1.5];
/// 立った所から動き出す速さと、動いている所から止まる速さ（m/秒）。
const STIR: f64 = 0.6;
const SETTLE: f64 = 0.3;

pub struct Guard {
    mover: Mover,
    eyes: Eyes,
}

impl Guard {
    /// `at` に、ゴールの中央 `goal` を背にして立つ。
    pub fn new(height: f64, at: Point2, goal: Point2) -> Guard {
        let facing = degrees(sub(at, goal));
        Guard {
            mover: Mover::new(height, at, facing, None),
            eyes: Eyes::new(goal),
        }
    }

    /// 相手が `foe` にいる 1 刻みを動く。
    pub fn step(&mut self, foe: Point2) {
        let seen = self.eyes.see(foe, self.at());
        let go = self.follow(seen);
        let watch = Some(seen.foe);
        self.mover.step(Want { go, watch });
    }

    /// 相手が打ち終わったので、その場に止まる 1 刻みを動く。
    pub fn rest(&mut self, foe: Point2) {
        let watch = Some(self.eyes.see(foe, self.at()).foe);
        let go = [0.0; 2];
        self.mover.step(Want { go, watch });
    }

    /// 動いている立つ所に付いていく、向きの付いた速さ（m/秒）。
    fn follow(&self, seen: Seen) -> Point2 {
        let (runner, at) = (&self.mover.runner, self.at());
        // 勢いのある体はすぐには止まれない。今いる所から測ると、行き過ぎては戻るのをくり返す。
        let gap = sub(seen.place, runner.body.falling());
        let mut go = add(seen.drift, scale(gap, CATCH_UP));
        go = scale(go, CHASE / length(go).max(CHASE));
        // 近ければ、向きを変えて走っても早くは着かないので、相手を向いたまま行ける速さで行く。
        if length(gap) < NEARBY[usize::from(runner.square.is_some())] {
            go = scale(go, 1.0 / strain(go, degrees(sub(seen.foe, at))).max(1.0));
        }
        let moving = length(runner.wish) > 0.1;
        let least = if moving { SETTLE } else { STIR };
        if length(go) < least { [0.0; 2] } else { go }
    }

    fn at(&self) -> Point2 {
        self.mover.runner.body.at
    }

    pub fn finish(self) -> Walk {
        self.mover.finish()
    }
}

/// 相手を見て、立つ所を決める。
pub struct Eyes {
    goal: Point2,
    /// 相手がいた所。1 刻みに 1 つ、見えるまでの分だけ残す。
    past: VecDeque<Point2>,
}

/// 見えている相手の所と、立つ所と、立つ所が動く速さ（m/秒）。
#[derive(Debug, Clone, Copy)]
pub struct Seen {
    pub foe: Point2,
    pub place: Point2,
    pub drift: Point2,
}

impl Eyes {
    pub fn new(goal: Point2) -> Eyes {
        Eyes {
            goal,
            past: VecDeque::new(),
        }
    }

    /// `Mover::STEP` 秒ごとに、相手の今の所と、守る人の今の所を渡す。
    pub fn see(&mut self, foe: Point2, at: Point2) -> Seen {
        self.past.push_back(foe);
        if self.past.len() > (LATE / Mover::STEP).round() as usize + 2 {
            self.past.pop_front();
        }
        let foe = self.past[1.min(self.past.len() - 1)];
        let place = self.place(foe, at);
        // 今の立つ所の動きだけを見ると、これより下がれない所に着くまで勢いよく下がり、ゴールエリアへ踏み込む。
        let moved = scale(sub(foe, self.past[0]), AHEAD / Mover::STEP);
        let next = self.place(add(foe, moved), at);
        let drift = scale(sub(next, place), 1.0 / AHEAD);
        Seen { foe, place, drift }
    }

    /// 相手とゴールの中央を結ぶ線の上で、相手から `GAP` の所。
    /// 相手がゴールに近くて間に入れない分は、今いる側の横へ回る。
    fn place(&self, foe: Point2, at: Point2) -> Point2 {
        let line = sub(foe, self.goal);
        let way = unit(line);
        let [ahead, aside] = way.map(f64::abs);
        // 線の上で、ゴールの口から `depth` 離れた所の、ゴールの中央からの長さ。口の幅より外では、柱から測る。
        let out = |depth: f64| {
            let front = depth / ahead;
            if front * aside <= HALF_GOAL {
                return front;
            }
            let post = HALF_GOAL * aside;
            post + (depth * depth - HALF_GOAL * HALF_GOAL + post * post).sqrt()
        };
        let [near, far] = DEPTHS.map(out);
        let out = (length(line) - GAP).clamp(near, far);
        let back = length(line) - out;
        let round = (GAP * GAP - back * back).max(0.0).sqrt();
        let left = [-way[1], way[0]];
        let round = round.copysign(dot(sub(at, self.goal), left));
        add(self.goal, add(scale(way, out), scale(left, round)))
    }
}
