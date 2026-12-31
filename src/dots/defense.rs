//! 守る 6 人: 誰を見るか・どこに立つか・受け渡し。

use std::array::from_fn;
use std::collections::VecDeque;

use super::attack::{Attack, PASS};
use super::hold::{GRIP, REACH};
use super::loose::{CLEAR, nearest_to_goal, outside};
use super::place::{
    Point, ahead, between, dot, entry, guard_spot, heading, is_pivot, length, to_court,
};
use super::restart::{BACK, STROLL, give_way};
use super::squad::{RUN, Rush, Squad};
use crate::court::GOAL_AREA;
use crate::formation::{Formations, PEOPLE};
use crate::gait::PASS_OPEN;

/// 相手の動きか、パスを出す人が腰と胸を開き切ったのを見てから、動き出すまで（秒。仮の値。キーパーの 0.21 秒と跳ぶ守りの 0.23 秒にそろえた）。
pub const AFTER: f64 = 0.2;
/// 行き先まで離れている分と、行き先との速さの違いを、どれだけ早く無くすか（1/秒。実測に合わせた値）。
const CATCH_UP: f64 = 3.0;
/// 一番強い踏み出し（m/秒²。シュートの前に、一番近い守りが出した最大の、実測の中央値）。
const PUSH: f64 = 5.4;
/// ぶつかった 2 人の、体の中心どうしの間（m）。これより近くには入れない
/// （打つ人と守る人が一番近づいたときの実測で、近い方から 4 分の 1）。
const BODY: f64 = 0.4;
/// ぶつかった人とゴールエリアにはさまれたとき、どちらにも掛からない所へ寄せ直す回数。
const SQUEEZE: usize = 8;

#[derive(Clone)]
pub struct Defense {
    pub squad: Squad,
    /// 直前の行き先。
    aims: [Point; PEOPLE],
    pairs: Option<Pairs>,
    /// すれ違ったら受け渡すか。場面によるので、図で選ぶ。
    pub exchange: bool,
    /// 相手がいた所と、それからの秒数。古い順で、先頭が、今動くために見ていた所。
    past: VecDeque<(f64, [Point; PEOPLE])>,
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

impl Defense {
    pub fn new(data: Formations) -> Self {
        let squad = Squad::new(data);
        Defense {
            aims: squad.at,
            squad,
            pairs: None,
            exchange: true,
            past: VecDeque::new(),
        }
    }

    /// 攻守が入れ替わったので、次に見るときに組み直す。
    pub fn forget_pairs(&mut self) {
        self.pairs = None;
        self.past.clear();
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
        pairs.hand_over(&rivals.squad, self.exchange);
        pairs.marks
    }

    pub fn step(&mut self, dt: f64, rivals: Option<&Attack>, duty: Duty) {
        if let Some(next) = self.squad.run(dt) {
            self.squad.go(next);
        }
        let Some(rivals) = rivals else {
            self.squad.catch_up(dt);
            return;
        };
        self.watch(rivals.squad.shown, dt);
        let mut goals = self.places(rivals);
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
        // 跳ぶ人は、シュートが終わるまで、その場から動かない。引っぱっている人は、指の下にいる。
        // 引っぱっても、跳んだ体とつかんだ手は離れず、相手のスローから離れる間と、戻る間は、そちらが先。
        let jumper = rivals.shot.as_ref().and_then(|s| s.block);
        let faked = rivals.jump_pass.as_ref().and_then(|pass| pass.jumper());
        let jumper = jumper.or(faked).map(|b| b.by);
        let dragged = self.squad.dragged.filter(|w| {
            let free = match duty {
                Duty::Guard => true,
                Duty::Hold(by) => by != *w,
                _ => false,
            };
            free && jumper != Some(*w) && !self.squad.crossing[*w]
        });
        if let Some(w) = dragged {
            self.squad.shown[w] = self.squad.at[w];
        }
        for w in [jumper, dragged].into_iter().flatten() {
            goals[w] = self.squad.shown[w];
            self.aims[w] = goals[w];
            self.squad.rush[w] = Rush::default();
        }
        let drift = from_fn(|w| from_fn(|i| (goals[w][i] - self.aims[w][i]) / dt));
        self.aims = goals;
        let was = self.squad.shown;
        if self.squad.still_crossing() {
            let keep_out = matches!(duty, Duty::KeepOut);
            self.squad.cross(goals, keep_out, None, dt);
        }
        if dt > 0.0 {
            let top = match duty {
                Duty::StepBack(_) => STROLL.top,
                _ => RUN,
            };
            self.slide(goals, drift, top, dt);
        }
        let ran = self.squad.shown;
        // ポストと、道をふさぐ人の体は、よけて回る。
        let (spots, screener) = (rivals.squad.goals(), rivals.screen.as_ref().map(|s| s.who));
        let stands = (0..PEOPLE).filter(|r| is_pivot(spots[*r]) || screener == Some(*r));
        let bodies: Vec<Point> = stands.map(|r| rivals.squad.shown[r]).chain([foe]).collect();
        // ボールを持つ人とぶつかったら、守る人が押される。戻る途中の人は、よけたことにする。
        // 跳んだ人を押すと、跳んだ所で決めたボールの当たり方と、見える体がずれる。
        // まっすぐ行くか押されるかして、ゴールエリアに入るなら、縁に沿って回る。
        for w in 0..PEOPLE {
            let least = nearest_to_goal(was[w], goals[w]);
            let (shown, crossing) = (&mut self.squad.shown[w], self.squad.crossing[w]);
            for _ in 0..SQUEEZE {
                let was = *shown;
                for body in bodies.iter().filter(|_| !crossing && jumper != Some(w)) {
                    if between(*body, *shown) < BODY {
                        *shown = ahead(*body, heading(*body, *shown), BODY);
                    }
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

    /// 相手の今の所を覚え、もう見なくてよい所を忘れる。
    fn watch(&mut self, rivals: [Point; PEOPLE], dt: f64) {
        for (ago, _) in &mut self.past {
            *ago += dt;
        }
        self.past.push_back((0.0, rivals));
        while self.past.get(1).is_some_and(|(ago, _)| *ago >= AFTER) {
            self.past.pop_front();
        }
    }

    /// 相手が走れば合わせて走り、離れているほど強く踏み出す。`drift` は、行き先が動く速さ。
    /// 見る相手が替わると `drift` は一瞬だけ跳ね上がるが、踏み出しに上限があるので効かない。
    fn slide(&mut self, goals: [Point; PEOPLE], drift: [Point; PEOPLE], top: f64, dt: f64) {
        for w in 0..PEOPLE {
            if self.squad.crossing[w] {
                continue;
            }
            let (shown, rush) = (&mut self.squad.shown[w], &mut self.squad.rush[w]);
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

    /// 6 人の行き先。自分の相手に間に合う範囲で、一番危ない所（ボールを持つ人を止める所）へ寄る。
    fn places(&mut self, rivals: &Attack) -> [Point; PEOPLE] {
        let marks = self.marks(rivals);
        let squad = &rivals.squad;
        // 走っている間は、着く所を見る。今いる所を見ると、行き先が動いて、戻る道が曲がる。
        let seen = if squad.still_crossing() {
            &squad.at
        } else {
            &self.past[0].1
        };
        if self.squad.formation().marks.is_some() {
            return marks.map(|m| guard_spot(seen[m], f64::INFINITY));
        }
        let ball = match &rivals.throw {
            Some(throw) if throw.since >= AFTER => throw.to,
            _ => rivals.holder,
        };
        // 構えを見て動き出してから、ボールが `p` へ届くまでに走れる長さ。
        // 戻る途中の人は 0 にする。パスのたびに行き先が動くと、着かない。
        let in_time = |w: usize, p: Point| {
            let time = PASS_OPEN - AFTER + between(seen[ball], p) / PASS;
            if self.squad.crossing[w] {
                0.0
            } else {
                reach(time)
            }
        };
        let rows = rows(&self.squad.spots());
        // 自分の相手を止める所。背後へパスが出ても、戻って手が届くだけ、前へ出る。
        let stops: [Point; PEOPLE] = from_fn(|w| {
            let rival = entry(seen[marks[w]]);
            // 後ろの列の味方の手が届く所は、任せる。
            let behind = GOAL_AREA + CLEAR + REACH * rows[w] as f64;
            let back = in_time(w, guard_spot(rival, behind));
            guard_spot(rival, behind + REACH + back)
        });
        let on = marks.iter().position(|m| *m == ball);
        let danger = stops[on.expect("全員が見られている")];
        from_fn(|w| {
            // ボールを持つ人を見る味方の手が届く所は、任せる。
            let far = (between(stops[w], danger) - REACH).max(0.0);
            let near = in_time(w, seen[marks[w]]).min(far);
            let goal = ahead(stops[w], heading(stops[w], danger), near);
            outside(goal, GOAL_AREA + CLEAR)
        })
    }
}

/// `time` 秒で、止まった所から走って、そこに止まるまでに進める長さ（m）。
fn reach(time: f64) -> f64 {
    let rush = RUN / PUSH;
    if time < 2.0 * rush {
        PUSH * time * time / 4.0
    } else {
        RUN * (time - rush)
    }
}

/// 後ろから何列目か。0 が、6m ラインの前の列。
fn rows(spots: &[[f64; 2]; PEOPLE]) -> [usize; PEOPLE] {
    let mut deep = spots.map(|s| s[0]);
    deep.sort_by(f64::total_cmp);
    let mut lines: Vec<f64> = vec![];
    for d in deep {
        if lines.last().is_none_or(|l| d > l + REACH) {
            lines.push(d);
        }
    }
    spots.map(|s| lines.partition_point(|l| *l <= s[0]) - 1)
}

/// 向きはそのままで、長さを `most` までにする。
fn within(v: Point, most: f64) -> Point {
    let part = (most / length(v)).min(1.0);
    v.map(|v| v * part)
}

impl Pairs {
    /// 攻めの 2 人がすれ違ったら、その 2 人を見ていた守りどうしが、相手を交換する（受け渡し）。
    /// ほかの 4 人は替わらない。6m ラインの前の人とのすれ違いでは、交換しない。
    fn hand_over(&mut self, rivals: &Squad, exchange: bool) {
        for last in (1..PEOPLE).rev() {
            for i in 0..last {
                let (a, b) = (self.line[i], self.line[i + 1]);
                if rivals.at[a][0] >= rivals.at[b][0] {
                    continue;
                }
                self.line.swap(i, i + 1);
                let goals = rivals.goals();
                if exchange && !is_pivot(goals[a]) && !is_pivot(goals[b]) {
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
