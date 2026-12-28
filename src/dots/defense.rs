//! 守る 6 人: 誰を見るか・相手とボールへの寄り・前へ出る・受け渡し。

use std::array::from_fn;

use super::attack::Attack;
use super::hold::GRIP;
use super::loose::{CLEAR, outside};
use super::place::{
    Point, ahead, between, dot, guard_spot, heading, is_pivot, is_wide, length, lerp, out,
    to_court, to_spot,
};
use super::restart::{BACK, STROLL, give_way};
use super::squad::{DASH, RUN, Rush, Squad};
use crate::court::{GOAL_AREA, HALF_GOAL, WIDTH};
use crate::formation::{Follow, Formations, PEOPLE, Pull};

/// パスを出す人が腰と胸を開き切ったのを見てから、動き出すまで（秒。仮の値。キーパーの 0.21 秒と跳ぶ守りの 0.23 秒にそろえた）。
const AFTER: f64 = 0.2;
/// 行き先まで離れている分と、行き先との速さの違いを、どれだけ早く無くすか（1/秒。実測に合わせた値）。
const CATCH_UP: f64 = 3.0;
/// 一番強い踏み出し（m/秒²。シュートの前に、一番近い守りが出した最大の、実測の中央値）。
const PUSH: f64 = 5.4;
/// ゴールからこれより遠い相手は、まだ打てない（m。仮の値）。
const TOO_FAR: f64 = 13.0;
/// 並びを切り替えたとき、寄る割合が 0 から 1 まで変わる時間（秒。仮の値）。
const SETTLE: f64 = 1.5;
/// ぶつかった 2 人の、体の中心どうしの間（m）。これより近くには入れない
/// （打つ人と守る人が一番近づいたときの実測で、近い方から 4 分の 1）。
const BODY: f64 = 0.4;
/// ぶつかった人とゴールエリアにはさまれたとき、どちらにも掛からない所へ寄せ直す回数。
const SQUEEZE: usize = 8;

#[derive(Clone)]
pub struct Defense {
    pub squad: Squad,
    /// 今の寄る割合。並びを切り替えても、少しずつ変える。
    pull: Follow,
    /// 直前の行き先。
    aims: [Point; PEOPLE],
    pairs: Option<Pairs>,
    /// すれ違ったら受け渡すか。場面によるので、図で選ぶ。
    pub exchange: bool,
}

/// 守りが今、していること。
#[derive(Debug, Clone, Copy)]
pub enum Duty {
    /// 相手とボールに寄る。
    Guard,
    /// 寄りながら、`by` は、打つ人をつかんでいる。
    Hold(usize),
    /// スローオフの円を空けて、戻る。
    KeepOut,
    /// スローインを投げる所から離れる。
    GiveWay(Point),
    /// フリースローを投げる所から離れる。
    StepBack(Point),
}

type Layout = (usize, [[f64; 2]; PEOPLE]);

/// 誰が誰を見るか。どちらかの並びが変わったときだけ組み直し、動いている間は、受け渡しでだけ替わる。
#[derive(Clone)]
struct Pairs {
    /// 組んだときの、守りと攻めの並び。
    layouts: [Layout; 2],
    marks: [usize; PEOPLE],
    /// 攻めの人を、横の順に並べたもの。すれ違いは、この順の入れ替わりで見る。
    line: [usize; PEOPLE],
}

/// 寄った後の所。
struct Pulled {
    spot: [f64; 2],
    /// ボールを持つ人の前へ出ているか。
    stepped: bool,
}

impl Defense {
    pub fn new(data: Formations) -> Self {
        let squad = Squad::new(data);
        Defense {
            pull: squad.formation().follow.unwrap_or_default(),
            aims: squad.at,
            squad,
            pairs: None,
            exchange: true,
        }
    }

    /// 攻守が入れ替わったので、次に見るときに組み直す。
    pub fn forget_pairs(&mut self) {
        self.pairs = None;
    }

    pub fn follow(&self) -> Follow {
        self.squad.formation().follow.unwrap_or_default()
    }

    /// 守る人ごとの、見る相手。組と並び順は、攻めが向かう先（`at`）で決める。
    /// 反対のゴールから走ってくる間に、組が入れ替わらない。
    pub fn marks(&mut self, rivals: &Attack) -> [usize; PEOPLE] {
        if let Some(marks) = &self.squad.formation().marks {
            let whom = |w: &String| rivals.squad.index(&marks[w]);
            return from_fn(|w| whom(&self.squad.who[w]).expect("check_against で確かめた"));
        }
        let layout = |squad: &Squad| (squad.current, squad.spots());
        let layouts = [layout(&self.squad), layout(&rivals.squad)];
        let kept = self.pairs.take().filter(|p| p.layouts == layouts);
        let pairs = self.pairs.insert(kept.unwrap_or_else(|| {
            let goals = rivals.squad.goals();
            let mut line = from_fn(|w| w);
            line.sort_by(|a: &usize, b| goals[*b][0].total_cmp(&goals[*a][0]));
            Pairs {
                layouts,
                marks: pair_up(&self.squad, &goals),
                line,
            }
        }));
        pairs.hand_over(&rivals.squad.at, self.exchange);
        pairs.marks
    }

    pub fn step(&mut self, dt: f64, rivals: Option<&Attack>, duty: Duty) {
        if let Some(next) = self.squad.run(dt) {
            self.squad.go(next);
        }
        let Some(rivals) = rivals else {
            self.squad.head_for(self.squad.at, 2.0 * DASH, dt);
            return;
        };
        let wanted = self.follow();
        for (now, to) in [
            (&mut self.pull.mark, wanted.mark),
            (&mut self.pull.cover, wanted.cover),
        ] {
            let most = dt / SETTLE;
            now.side += (to.side - now.side).clamp(-most, most);
            now.out += (to.out - now.out).clamp(-most, most);
        }
        let spots = self.squad.at.map(to_spot);
        let mut goals = self.pulled(&spots, self.pull, rivals).map(|p| {
            let [out, side] = p.spot;
            let wide = (out + HALF_GOAL).min(WIDTH / 2.0);
            to_court([out, side.clamp(-wide, wide)])
        });
        let foe = rivals.squad.shown[rivals.holder];
        match duty {
            Duty::Guard | Duty::KeepOut => {}
            Duty::Hold(by) => {
                let shown = self.squad.shown[by];
                goals[by] = ahead(foe, heading(foe, shown), GRIP);
            }
            Duty::GiveWay(spot) => goals = goals.map(|goal| give_way(goal, spot)),
            // 自分のゴールエリアラインのすぐ外なら、投げる所に近くてもよい（13:8）。
            Duty::StepBack(spot) => {
                goals = goals.map(|goal| {
                    let far = between(spot, goal);
                    if far >= BACK {
                        return outside(goal, GOAL_AREA + CLEAR);
                    }
                    // 投げる人とゴールの間へ下がる。
                    let inside = [goal[0], goal[1].min(2.0 * spot[1] - goal[1])];
                    let back = ahead(spot, heading(spot, inside), BACK);
                    outside(back, GOAL_AREA + CLEAR)
                });
            }
        }
        // 跳ぶ人は、シュートが終わるまで、その場から動かない。
        let jumper = rivals.shot.as_ref().and_then(|s| s.block).map(|b| b.by);
        if let Some(by) = jumper {
            goals[by] = self.squad.shown[by];
        }
        let drift = from_fn(|w| from_fn(|i| (goals[w][i] - self.aims[w][i]) / dt));
        self.aims = goals;
        let was = self.squad.shown;
        if self.squad.still_crossing() {
            let keep_out = matches!(duty, Duty::KeepOut);
            self.squad.cross(goals, keep_out, None, dt);
        }
        // 並びの切り替えとドラッグには、遅れないよう速く追う。
        if self.squad.moving() || self.squad.dragged.is_some() {
            self.squad.head_for(goals, 2.0 * RUN, dt);
            self.stand();
        } else if dt > 0.0 {
            let top = match duty {
                Duty::StepBack(_) => STROLL.top,
                _ => RUN,
            };
            self.slide(goals, drift, jumper, top, dt);
        }
        let ran = self.squad.shown;
        // ボールを持つ人とぶつかったら、守る人が押される。戻る途中の人は、よけたことにする。
        // まっすぐ行くか押されるかして、ゴールエリアに入るなら、縁に沿って回る。
        for w in 0..PEOPLE {
            let least = out(was[w]).min(out(goals[w])).min(GOAL_AREA + CLEAR);
            let (shown, crossing) = (&mut self.squad.shown[w], self.squad.crossing[w]);
            for _ in 0..SQUEEZE {
                let was = *shown;
                if !crossing && between(foe, *shown) < BODY {
                    *shown = ahead(foe, heading(foe, *shown), BODY);
                }
                *shown = outside(*shown, least);
                if *shown == was {
                    break;
                }
            }
        }
        // さえぎられた向きの勢いは、無くなる。
        for (w, (ran, shown)) in ran.into_iter().zip(self.squad.shown).enumerate() {
            let (back, v) = (heading(ran, shown), self.squad.rush[w].v);
            let into = dot(v, back).min(0.0);
            if !self.squad.crossing[w] {
                self.squad.rush[w].v = from_fn(|i| v[i] - back[i] * into);
            }
        }
    }

    /// 相手が走れば合わせて走り、離れているほど強く踏み出す。`drift` は、行き先が動く速さ。
    /// 見る相手が替わると `drift` は一瞬だけ跳ね上がるが、踏み出しに上限があるので効かない。
    fn slide(
        &mut self,
        goals: [Point; PEOPLE],
        drift: [Point; PEOPLE],
        jumper: Option<usize>,
        top: f64,
        dt: f64,
    ) {
        for w in 0..PEOPLE {
            if self.squad.crossing[w] {
                continue;
            }
            let (shown, rush) = (&mut self.squad.shown[w], &mut self.squad.rush[w]);
            if jumper == Some(w) {
                *rush = Rush::default();
                continue;
            }
            let push: Point = from_fn(|i| {
                let (gap, slower) = (goals[w][i] - shown[i], drift[w][i] - rush.v[i]);
                CATCH_UP * CATCH_UP * gap + 2.0 * CATCH_UP * slower
            });
            let v = ahead(rush.v, within(push, PUSH), dt);
            // 走っていた人は、少しずつ遅くなる。
            rush.v = within(v, top.max(length(rush.v) - PUSH * dt));
            *shown = ahead(*shown, rush.v, dt);
        }
    }

    /// 走っていない人の勢いを止める。
    pub fn stand(&mut self) {
        for (rush, crossing) in self.squad.rush.iter_mut().zip(self.squad.crossing) {
            if !crossing {
                *rush = Rush::default();
            }
        }
    }

    /// `w` を `spot` へ引っぱったとき、並びに書く所。
    /// 見えている所は寄った後なので、寄る前の所へ戻す。寄りきる向きと、前へ出ている間の深さは動かせない。
    pub fn unpulled(&mut self, w: usize, spot: [f64; 2], rivals: &Attack) -> [f64; 2] {
        let (spots, follow) = (self.squad.spots(), self.follow());
        let now = &self.pulled(&spots, follow, rivals)[w];
        let free = |a: f64, b: f64| (1.0 - a) * (1.0 - b);
        let base = |i: usize, free: f64, fixed: bool| {
            if free < 0.05 || fixed {
                spots[w][i]
            } else {
                spots[w][i] + (spot[i] - now.spot[i]) / free
            }
        };
        [
            base(0, free(follow.mark.out, follow.cover.out), now.stepped),
            base(1, free(follow.mark.side, follow.cover.side), false),
        ]
    }

    /// `spots` から、相手とボールに合わせて寄った後の所。横は、その人が立つ深さで見た線の上へ寄せる。
    ///
    /// 考慮するものを足すときは、書類の `follow` と、ここに足す。
    fn pulled(
        &mut self,
        spots: &[[f64; 2]; PEOPLE],
        follow: Follow,
        rivals: &Attack,
    ) -> [Pulled; PEOPLE] {
        let marks = self.marks(rivals);
        let step_out = self.squad.formation().step_out;
        let squad = &rivals.squad;
        // 走っている間は、着く所を見る。今いる所を見ると、行き先が動いて、戻る道が曲がる。
        let seen = if squad.still_crossing() {
            &squad.at
        } else {
            &squad.shown
        };
        // 見る相手の横の順に並べ、ボール側の隣の人の相手を、代わりに見る。ボールを持つ人を見る人は、自分の相手のまま。
        let mut line: [usize; PEOPLE] = from_fn(|w| w);
        line.sort_by(|a, b| squad.at[marks[*b]][0].total_cmp(&squad.at[marks[*a]][0]));
        let order = |w: usize| line.iter().position(|l| *l == w).expect("全員いる");
        let ball = match &rivals.throw {
            Some(throw) if throw.since >= AFTER => throw.to,
            _ => rivals.holder,
        };
        let on = marks.iter().position(|m| *m == ball);
        let on = order(on.expect("全員が見られている"));
        from_fn(|w| {
            let i = order(w);
            let beside = match i.cmp(&on) {
                std::cmp::Ordering::Less => i + 1,
                std::cmp::Ordering::Equal => i,
                std::cmp::Ordering::Greater => i - 1,
            };
            // ボールへ寄るのは、戻ってから。戻る途中に寄せると、パスのたびに行き先が動いて、着かない。
            let back = !self.squad.crossing[w];
            // 上から順に寄せる。自分の相手へ寄った所から、隣の相手へ寄る。
            let targets = [
                (seen[marks[w]], follow.mark),
                (
                    seen[marks[line[beside]]],
                    if back { follow.cover } else { Pull::default() },
                ),
            ];
            let pull = |from: f64, axis: usize, depth: f64, share: fn(Pull) -> f64| {
                targets.iter().fold(from, |v, (rival, pull)| {
                    lerp(v, guard_spot(*rival, depth)[axis], share(*pull))
                })
            };
            let base = pull(spots[w][0], 0, f64::INFINITY, |p| p.out);
            // 持つ人を見る人だけが前へ出て、次の人へ投げる構えを見たら戻る。
            let deep = match step_out {
                Some(limit) if i == on && back => {
                    step_out_to(seen[marks[w]], base, limit, squad.shown[marks[w]])
                }
                _ => base,
            };
            Pulled {
                spot: [deep, pull(spots[w][1], 1, deep, |p| p.side)],
                stepped: deep > base,
            }
        })
    }
}

/// 向きはそのままで、長さを `most` までにする。
fn within(v: Point, most: f64) -> Point {
    let part = (most / length(v)).min(1.0);
    v.map(|v| v * part)
}

/// ロングシュートを打たせないために前へ出る人が立つ深さ。相手の手前 GUARD か、`limit` まで。
/// 6m ラインのすぐ前のポストには、手前に出る所が無いので出ない。角度の無いサイドには出ない。
fn step_out_to(rival: Point, depth: f64, limit: f64, now: Point) -> f64 {
    if is_wide(rival) || out(now) > TOO_FAR {
        return depth;
    }
    depth.max(limit.min(guard_spot(rival, f64::INFINITY)[0]))
}

impl Pairs {
    /// 攻めの 2 人がすれ違ったら、その 2 人を見ていた守りどうしが、相手を交換する（受け渡し）。
    /// ほかの 4 人は替わらない。6m ラインの近くにいる人とのすれ違いでは、交換しない。
    fn hand_over(&mut self, rivals: &[Point; PEOPLE], exchange: bool) {
        for last in (1..PEOPLE).rev() {
            for i in 0..last {
                let (a, b) = (self.line[i], self.line[i + 1]);
                if rivals[a][0] >= rivals[b][0] {
                    continue;
                }
                self.line.swap(i, i + 1);
                if exchange && !is_pivot(rivals[a]) && !is_pivot(rivals[b]) {
                    for m in &mut self.marks {
                        *m = match *m {
                            m if m == a => b,
                            m if m == b => a,
                            m => m,
                        };
                    }
                }
            }
        }
    }
}

/// 歩く距離の合計が一番短くなるように、1 人ずつ組む。同じ長さなら、名前の順で先に見つけた組にする。
fn pair_up(squad: &Squad, rivals: &[Point; PEOPLE]) -> [usize; PEOPLE] {
    struct Search {
        mine: [usize; PEOPLE],
        cost: [[f64; PEOPLE]; PEOPLE],
        picked: Vec<usize>,
        best: f64,
        found: [usize; PEOPLE],
    }
    impl Search {
        fn next(&mut self, sum: f64) {
            if sum >= self.best - 1e-9 {
                return;
            }
            let Some(&w) = self.mine.get(self.picked.len()) else {
                self.best = sum;
                for (w, r) in self.mine.iter().zip(&self.picked) {
                    self.found[*w] = *r;
                }
                return;
            };
            for r in 0..PEOPLE {
                if !self.picked.contains(&r) {
                    self.picked.push(r);
                    self.next(sum + self.cost[w][r]);
                    self.picked.pop();
                }
            }
        }
    }
    let spots = squad.spots().map(to_court);
    let mut mine = from_fn(|w| w);
    mine.sort_by_key(|w: &usize| &squad.who[*w]);
    let mut search = Search {
        mine,
        cost: spots.map(|spot| rivals.map(|r| between(spot, r))),
        picked: vec![],
        best: f64::INFINITY,
        found: [0; PEOPLE],
    };
    search.next(0.0);
    search.found
}
