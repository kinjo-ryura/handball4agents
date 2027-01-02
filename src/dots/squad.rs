//! 片方のチームの 6 人。攻めと守りに共通の、並びの切り替えと、所から所への移り方。

use std::array::from_fn;

use super::loose::CLEAR;
use super::place::{
    BESIDE, Point, ahead, along, around, between, dot, edge, heading, length, mix, nearest, out,
    sign, skirt, to_court, toward,
};
use crate::court::GOAL_AREA;
use crate::formation::{Formation, Formations, PEOPLE};
use crate::gait::{QUICK, jump};

/// 並びを切り替えるときと、守る人が動くときの速さ（m/秒。仮の値）。
pub const RUN: f64 = 3.0;
/// 攻守が入れ替わって、反対のゴールへ戻る人の走り方。得点した側が戻る速さの、実測の中央値。
pub const CROSS: Pace = Pace {
    top: 5.0,
    speed_up: 3.0,
    ease: 1.0,
};
/// 逆へ走り出す前に、それまでの勢いを止める強さ（m/秒²。仮の値）。
pub const STOP: f64 = 8.5;
/// 決まった動きで、ボールを持たずに走る速さ（m/秒。仮の値）。
pub const DASH: f64 = 5.0;
/// 走り込んで受ける人の、一番速いとき（m/秒）と、その速さになるまでの加速（m/秒²）。走って受けて打った人の実測の中央値。
pub const RUN_IN: f64 = 4.0;
pub const SPEED_UP: f64 = 2.6;
/// 守りを離すときの、踏み出しの強さ（m/秒²）。攻めの人の一番強い踏み出しの、実測の中央値。
pub const SHARP: f64 = 5.7;
/// 打つ人が受けるときの、一番近い守りまでの間（m。実測の中央値）。守りが前にいるほど、走り込む長さが縮む。
const RECEIVE_AWAY: f64 = 3.6;
/// 受けてから、1 歩で踏み切って床を離れるまでに進む長さ（m）。
const LEAP: f64 = RUN_IN * (QUICK + jump::PLANT_TO_TAKEOFF);
/// 走っていた人が、着いたとみなす近さ（m）。
pub const ARRIVED: f64 = 0.1;
/// 順に切り替えるとき、並びに着いてから止まっている時間（秒）。
const PAUSE: f64 = 1.0;

/// 人は、左（守る人から見て）から並べた番号で指す。
#[derive(Clone)]
pub struct Squad {
    /// 図で直すと、ここが変わる。
    pub data: Formations,
    pub who: [String; PEOPLE],
    pub current: usize,
    /// 並びを順に切り替え続けるか。
    pub cycling: bool,
    rest: f64,
    pub dragged: Option<usize>,
    /// シュートが終わったか攻守が入れ替わって、並びの所へ走っている間か。着いた人から終わる。
    pub crossing: [bool; PEOPLE],
    /// 並びと決まった動きが決める所。
    pub at: [Point; PEOPLE],
    /// 今いる所。攻めは `at` のまま、守りは相手へ寄った後の所。
    pub shown: [Point; PEOPLE],
    /// 今動いている人の道のり。
    pub legs: [Option<Leg>; PEOPLE],
    /// その人が今、誰の所にいるか。決まった動きで入れ替わる。
    pub place: [usize; PEOPLE],
    /// 並びの所へ走る人と、相手へ寄る守りの勢い。
    pub rush: [Rush; PEOPLE],
}

impl Squad {
    /// `data` は、formation::parse を通したもの。
    pub fn new(data: Formations) -> Self {
        let spots = &data.formations[0].spots;
        let mut names: Vec<_> = spots.iter().collect();
        names.sort_by(|a, b| b.1[1].total_cmp(&a.1[1]));
        let at = from_fn(|w| to_court(*names[w].1));
        Squad {
            who: from_fn(|w| names[w].0.clone()),
            data,
            current: 0,
            cycling: false,
            rest: 0.0,
            dragged: None,
            crossing: [false; PEOPLE],
            at,
            shown: at,
            legs: from_fn(|_| None),
            place: from_fn(|w| w),
            rush: [Rush::default(); PEOPLE],
        }
    }

    pub fn index(&self, name: &str) -> Result<usize, String> {
        let found = self.who.iter().position(|w| w == name);
        found.ok_or_else(|| format!("{name} がいません"))
    }

    /// 並びの `name` の所に、今いる人。
    pub fn standing(&self, name: &str) -> Result<usize, String> {
        let whose = self.index(name)?;
        let found = self.place.iter().position(|p| *p == whose);
        found.ok_or_else(|| format!("{name} の所に誰もいません"))
    }

    pub fn formation(&self) -> &Formation {
        &self.data.formations[self.current]
    }

    pub fn formation_mut(&mut self) -> &mut Formation {
        &mut self.data.formations[self.current]
    }

    pub fn formation_named(&self, name: &str) -> Result<usize, String> {
        let all = &self.data.formations;
        let found = all.iter().position(|f| f.name == name);
        found.ok_or_else(|| format!("並び {name} がありません"))
    }

    /// 今の並びの、立つ所。
    pub fn spots(&self) -> [[f64; 2]; PEOPLE] {
        let spots = &self.formation().spots;
        from_fn(|w| spots[&self.who[w]])
    }

    /// 動いている人が着く所。
    pub fn goals(&self) -> [Point; PEOPLE] {
        let spots = self.spots();
        self.place.map(|whose| to_court(spots[whose]))
    }

    pub fn still_crossing(&self) -> bool {
        self.crossing.contains(&true)
    }

    pub fn moving(&self) -> bool {
        self.legs.iter().any(Option::is_some)
    }

    /// 走っている人が着くまでの秒数。
    pub fn left(&self, w: usize) -> f64 {
        self.legs[w].as_ref().map_or(0.0, Leg::left)
    }

    /// `w` を、今の並びで `whose` の立つ所へ動かす。
    pub fn send(&mut self, w: usize, whose: usize, gait: Gait) {
        self.place[w] = whose;
        let to = to_court(self.spots()[whose]);
        self.legs[w] = Some(Leg::new(self.at[w], to, gait));
    }

    /// `w` が、`from` の前で受けて打つための、走り込み。`foes` は、守る人が今いる所。
    pub fn run_in(&self, w: usize, from: Point, behind: f64, foes: &[Point; PEOPLE]) -> Leg {
        Leg::new(self.at[w], receives(from, foes), Gait::to_receive(behind))
    }

    /// `w` が、つられて出てくる守り `by` の脇を抜けて受けるための、走り込み。すれ違うとき、守りは `foe` にいる。
    /// 道をふさがれていれば、`from` にいる出す人から見える側を通る。
    pub fn cut_in(
        &self,
        w: usize,
        (by, foe): (usize, Point),
        from: Point,
        foes: &[Point; PEOPLE],
    ) -> Leg {
        // 抜いた守りは、もう間に入れない。
        let rest: Vec<Point> = (0..PEOPLE).filter(|f| *f != by).map(|f| foes[f]).collect();
        let (at, to) = (self.at[w], receives(self.goals()[w], &rest));
        let ([front, aside], long) = (along(at, to, foe), between(at, to));
        let mut gait = Gait {
            speed_up: SHARP,
            ..Gait::to_receive(0.0)
        };
        if front > 0.0 && front < long && aside.abs() < BESIDE {
            let side = sign(along(at, to, from)[1]).unwrap_or(1.0);
            let beside = aside + side * BESIDE;
            let (near, far) = (front.hypot(beside), (long - front).hypot(beside));
            let s = near / (near + far);
            // long / 4 を超えると、道が始めか終わりで逆へ戻る。
            let forth = ((front - s * long) / arc(s)).clamp(-long / 4.0, long / 4.0);
            let line = heading(at, to);
            let left = [-line[1], line[0]];
            gait.bulge = ahead(line.map(|d| d * forth), left, beside / arc(s));
        }
        Leg::new(at, to, gait)
    }

    /// 走り込む `w` を、今から早くて `wait` 秒後に `from` から速さ `speed` で放せるボールに合わせる。早く着きすぎるなら遅く走り、
    /// もう出す（`comes`）のに間に合わないなら、手前で受ける。
    pub fn meet(&mut self, w: usize, from: Point, wait: f64, speed: f64, comes: bool) {
        let Some(leg) = &mut self.legs[w] else { return };
        // 手前で受けると、パスの飛ぶ時間も縮む。
        for _ in 0..5 {
            let time = wait + between(from, leg.to) / speed;
            let left = leg.time - leg.t;
            if left <= time || !comes {
                leg.slow = (left / time).min(1.0);
                return;
            }
            *leg = leg.lasting(time);
        }
    }

    /// 並びを切り替える。全員が、自分の名前の所へ戻る。
    pub fn go(&mut self, formation: usize) {
        self.current = formation;
        for w in 0..PEOPLE {
            self.send(w, w, Gait::to_stop(RUN));
        }
    }

    pub fn cycle(&mut self) {
        self.cycling = !self.cycling;
        self.rest = 0.0;
    }

    /// 攻守が入れ替わって、相手だった 6 人が、今いる所（`from`）と勢い（`rush`）から、この並びへ走る。
    pub fn enter(&mut self, from: [Point; PEOPLE], rush: [Rush; PEOPLE]) {
        self.shown = from;
        self.place = from_fn(|w| w);
        self.regroup(rush);
    }

    /// 今いる所と勢い（`rush`）から、それぞれの所へ走る。入れ替わった人は、入れ替わった所へ。
    pub fn regroup(&mut self, rush: [Rush; PEOPLE]) {
        self.rush = rush;
        self.dragged = None;
        self.legs = from_fn(|_| None);
        self.rest = 0.0;
        self.crossing = [true; PEOPLE];
        self.at = self.goals();
    }

    /// 道のりを進める。順に切り替えていて、次の並びへ移る時なら、それを返す。
    pub fn run(&mut self, dt: f64) -> Option<usize> {
        if self.moving() {
            for (slot, at) in self.legs.iter_mut().zip(&mut self.at) {
                let Some(leg) = slot else { continue };
                *at = leg.step(dt);
                if leg.left() <= 0.0 {
                    *slot = None;
                }
            }
            if !self.moving() {
                self.rest = 0.0;
            }
            return None;
        }
        if !self.cycling || self.still_crossing() {
            return None;
        }
        self.rest += dt;
        (self.rest > PAUSE).then(|| (self.current + 1) % self.data.formations.len())
    }

    /// 道のりの上の所（`at`）が飛んでも、今いる所からまっすぐ追いつく。
    pub fn catch_up(&mut self, dt: f64) {
        for (w, (shown, at)) in self.shown.iter_mut().zip(self.at).enumerate() {
            let long = between(*shown, at);
            if !self.crossing[w] && long > 0.0 {
                *shown = mix(*shown, at, (2.0 * DASH * dt / long).min(1.0));
            }
        }
    }

    /// 反対のゴールの前の `goals` へ走る。`keep_out` なら、スローオフの円の中を通らない。
    /// ボールを持つ `carrier` は、ゴールエリアを回り、勢いで線を越えそうなら、向きを変える前に止まる。
    pub fn cross(
        &mut self,
        goals: [Point; PEOPLE],
        keep_out: bool,
        carrier: Option<usize>,
        dt: f64,
    ) {
        for (w, goal) in goals.into_iter().enumerate() {
            if !self.crossing[w] {
                continue;
            }
            let shown = &mut self.shown[w];
            let carries = carrier == Some(w);
            let dir = if keep_out {
                skirt(*shown, goal)
            } else if carries {
                around(*shown, goal, GOAL_AREA + CLEAR)
            } else {
                heading(*shown, goal)
            };
            let rush = &mut self.rush[w];
            if carries && !stops_inside(*shown, rush.v, goal) {
                rush.brake(shown, dt);
            } else {
                rush.on(shown, dir, between(*shown, goal), CROSS, dt);
            }
            self.crossing[w] = between(*shown, goal) > ARRIVED;
        }
    }
}

/// 長く走るときの走り方（m と秒）。
#[derive(Debug, Clone, Copy)]
pub struct Pace {
    pub top: f64,
    /// 速くなる強さと、着く前に緩める強さ。
    pub speed_up: f64,
    pub ease: f64,
}

/// 走る人の勢い。
#[derive(Debug, Clone, Copy, Default)]
pub struct Rush {
    pub v: Point,
    /// 走り出すまでの残り（秒）。宙にいる間なら、それまでの勢いのまま進む。
    pub wait: f64,
    /// その間に、止まろうとするか。
    pub halts: bool,
}

impl Rush {
    pub fn going(v: Point) -> Self {
        Rush {
            v,
            ..Rush::default()
        }
    }

    /// 反対のゴールから見た勢い。
    pub fn flipped(self) -> Self {
        Rush {
            v: self.v.map(|v| -v),
            ..self
        }
    }

    /// `dir` へ向かって、残り `long` を走る。逆へ動いていたか、着いていたら、まず止まる。
    pub fn on(&mut self, at: &mut Point, dir: Point, long: f64, pace: Pace, dt: f64) {
        if self.wait > 0.0 {
            self.wait -= dt;
            if self.halts {
                return self.brake(at, dt);
            }
        } else {
            let speed = pace.top.min((2.0 * pace.ease * long).sqrt());
            let most = if long == 0.0 || dot(self.v, dir) < 0.0 {
                STOP
            } else {
                pace.speed_up.max(pace.ease)
            };
            self.v = toward(self.v, dir.map(|d| d * speed), most * dt);
        }
        *at = ahead(*at, self.v, dt);
    }

    /// 向きを変えずに止まる。
    pub fn brake(&mut self, at: &mut Point, dt: f64) {
        self.v = toward(self.v, [0.0; 2], STOP * dt);
        *at = ahead(*at, self.v, dt);
    }
}

/// `at` を `v` で走る人が、今から止まろうとして、止まる所。
pub fn halted(at: Point, v: Point) -> Point {
    ahead(at, v, length(v) / (2.0 * STOP))
}

/// `to` へ向かって `at` を `v` で走る人が、今から止まれば、足がコートの線もゴールエリアの縁も越えないか。
/// もう縁のすぐそばにいるか、すぐそばへ行く人は、それより近づかなければよい。
pub fn stops_inside(at: Point, v: Point, to: Point) -> bool {
    let there = halted(at, v);
    edge(there) >= edge(at).min(edge(to)).min(CLEAR) - 1e-6
}

/// 所から所への移り方。
#[derive(Debug, Clone, Copy)]
pub struct Gait {
    speed: f64,
    /// 着く前に速くなる強さ（m/秒²）。`receiving` のときだけ使う。
    speed_up: f64,
    /// 道の真ん中が、まっすぐの線から弧でふくらむ向きと長さ（m）。
    bulge: Point,
    /// 着くときに止まらず、走ってきた速さのまま受ける。
    receiving: bool,
}

impl Gait {
    /// 平均 `speed` で走り、着くと止まる。
    pub fn to_stop(speed: f64) -> Self {
        Gait {
            speed,
            speed_up: SPEED_UP,
            bulge: [0.0; 2],
            receiving: false,
        }
    }

    /// RUN_IN になるまで速くなり続けて、そのまま着く。`behind` は、ゴールから遠い側へふくらむ長さ（m）。
    pub fn to_receive(behind: f64) -> Self {
        Gait {
            speed: RUN_IN,
            speed_up: SPEED_UP,
            bulge: [0.0, behind],
            receiving: true,
        }
    }
}

/// 道を刻む数。
const PARTS: usize = 20;

/// 1 人の道のり。
#[derive(Debug, Clone)]
pub struct Leg {
    pub from: Point,
    pub to: Point,
    gait: Gait,
    /// 刻んだ所までの、始めからの長さ（m）。
    marks: [f64; PARTS + 1],
    time: f64,
    t: f64,
    /// ボールを待って遅く走るときの、速さの割合。
    slow: f64,
    /// 着くときの向き。
    pub dir: Point,
}

impl Leg {
    fn new(from: Point, to: Point, gait: Gait) -> Self {
        let mut leg = Leg {
            from,
            to,
            gait,
            marks: [0.0; PARTS + 1],
            time: 0.0,
            t: 0.0,
            slow: 1.0,
            dir: [0.0; 2],
        };
        for n in 1..=PARTS {
            leg.marks[n] = leg.marks[n - 1] + between(leg.on(n as f64 - 1.0), leg.on(n as f64));
        }
        let long = leg.marks[PARTS];
        leg.time = if gait.receiving {
            rush_time(gait.speed_up, long)
        } else {
            long / gait.speed
        };
        leg.dir = heading(leg.on(PARTS as f64 - 1.0), to);
        leg
    }

    /// 道の、`part` 番目に刻んだ所。
    fn on(&self, part: f64) -> Point {
        let s = part / PARTS as f64;
        ahead(mix(self.from, self.to, s), self.gait.bulge, arc(s))
    }

    /// 同じ走り方のまま、あと `left` 秒で着く道。まっすぐ走り込む人だけに使う。
    fn lasting(&self, left: f64) -> Leg {
        let time = self.t + left;
        let to = ahead(self.from, self.dir, rushed(self.gait.speed_up, time));
        let mut leg = Leg::new(self.from, to, self.gait);
        leg.t = self.t;
        leg
    }

    pub fn receiving(&self) -> bool {
        self.gait.receiving
    }

    /// 走り込んで受けるときの速さ（m/秒）。
    pub fn pace(&self) -> f64 {
        self.slow * RUN_IN.min(self.gait.speed_up * self.time)
    }

    /// `dt` 秒進めて、着いた所。
    pub fn step(&mut self, dt: f64) -> Point {
        self.t += dt * self.slow;
        self.at()
    }

    /// 着くまでの秒数。
    pub fn left(&self) -> f64 {
        if self.t < self.time {
            (self.time - self.t) / self.slow
        } else {
            0.0
        }
    }

    /// 今いる所。
    pub fn at(&self) -> Point {
        let (t, long) = (self.t, self.marks[PARTS]);
        if t >= self.time {
            return self.to;
        }
        let gone = if !self.gait.receiving {
            long * ease(t / self.time)
        } else {
            rushed(self.gait.speed_up, t)
        };
        let Some(n) = self.marks.iter().position(|m| *m > gone) else {
            return self.to;
        };
        let (a, b) = (self.marks[n - 1], self.marks[n]);
        self.on(n as f64 - 1.0 + (gone - a) / (b - a))
    }
}

/// 道の `s`（0〜1）の所の、弧のふくらみ。真ん中で 1。
fn arc(s: f64) -> f64 {
    4.0 * s * (1.0 - s)
}

/// 止まった所から `speed_up` で RUN_IN まで速くなる人が、`t` 秒で走る長さ。
pub fn rushed(speed_up: f64, t: f64) -> f64 {
    let time = RUN_IN / speed_up;
    if t < time {
        speed_up * t * t / 2.0
    } else {
        RUN_IN * time / 2.0 + RUN_IN * (t - time)
    }
}

/// `rushed` の逆。`long` を走るのにかかる秒数。
fn rush_time(speed_up: f64, long: f64) -> f64 {
    let time = RUN_IN / speed_up;
    let rush = RUN_IN * time / 2.0;
    if long < rush {
        (2.0 * long / speed_up).sqrt()
    } else {
        time + (long - rush) / RUN_IN
    }
}

/// ゆっくり動き出して、ゆっくり止まる。
fn ease(s: f64) -> f64 {
    s * s * (3.0 - 2.0 * s)
}

/// `to` からゴールへ走り込んで受ける所。
fn receives(mut to: Point, foes: &[Point]) -> Point {
    loop {
        let room = nearest(to, foes) - RECEIVE_AWAY;
        let room = room.min(out(to) - GOAL_AREA - LEAP);
        if room < ARRIVED {
            return to;
        }
        to = ahead(to, heading(to, [0.0; 2]), room);
    }
}

#[cfg(test)]
mod tests {
    use super::super::TICK;
    use super::super::feet::Feet;
    use super::super::place::flip;
    use super::*;
    use crate::formation;
    use crate::play::Side;

    /// もう受ける所にいる人は、ボールを待つ間に、走り終わっている。
    #[test]
    fn a_receiver_already_there_has_arrived() {
        let data = include_str!("../../formations/attack.json");
        let mut squad = Squad::new(formation::parse(data).unwrap());
        let at = squad.at[2];
        squad.legs[2] = Some(Leg::new(at, at, Gait::to_receive(0.0)));
        squad.meet(2, squad.at[1], 0.3, 14.0, false);
        squad.run(TICK);
        assert!(squad.legs[2].is_none());
        assert_eq!(squad.at[2], at);
    }

    /// 守りがどこへ出てきても、抜く道は、受ける所へ、ゴールの側を向いて着く。道をふさがれていれば、脇を通る。
    #[test]
    fn a_cut_past_the_guard_never_turns_back() {
        let data = include_str!("../../formations/attack.json");
        let squad = Squad::new(formation::parse(data).unwrap());
        let far = [[20.0, 20.0]; PEOPLE];
        for w in 0..PEOPLE {
            let at = squad.at[w];
            let to = squad.cut_in(w, (0, far[0]), squad.at[2], &far).to;
            let line = heading(at, to);
            for (front, aside) in (0..20).flat_map(|f| (-8..9).map(move |a| (f, a))) {
                let (front, aside) = (0.3 * f64::from(front), 0.25 * f64::from(aside));
                let foe = ahead(ahead(at, line, front), [-line[1], line[0]], aside);
                let mut leg = squad.cut_in(w, (0, foe), squad.at[2], &far);
                let (mut near, mut was) = (f64::MAX, at);
                while leg.left() > 0.0 {
                    let now = leg.step(TICK);
                    let on = dot(heading(was, now), line);
                    assert!(on > -1e-6, "{w}: {foe:?} で戻る");
                    (near, was) = (near.min(between(now, foe)), now);
                }
                let long = between(at, to);
                if (0.8..long - 0.8).contains(&front) {
                    assert!(near > 0.45, "{w}: {foe:?} まで {near:.2} m");
                }
            }
        }
    }

    /// 走る途中でボールに合わせて遅くなっても、受けた次の 1 歩で踏み切れる。
    #[test]
    fn a_slowed_runner_still_takes_off_on_the_next_step() {
        let data = include_str!("../../formations/attack.json");
        let data = formation::parse(data).unwrap();
        for wait in (4..40).map(|n| f64::from(n) * 0.05) {
            let (mut squad, mut feet) = (Squad::new(data.clone()), Feet::of(Side::Right));
            let (from, hand) = (squad.at[2], squad.at[1]);
            let to = ahead(from, heading(from, [0.0; 2]), 2.5);
            let leg = Leg::new(from, to, Gait::to_receive(0.0));
            feet.time_to(&leg);
            squad.legs[2] = Some(leg);
            let mut t = 0.0;
            while let Some(leg) = &squad.legs[2] {
                // 半分走ってから、ボールがいつ来るかが分かる。
                if leg.left() < leg.time / 2.0 || t > 0.6 {
                    squad.meet(2, hand, wait - t, 14.0, true);
                    let leg = squad.legs[2].as_ref().unwrap();
                    feet.time_again(leg);
                }
                let was = squad.at[2];
                squad.run(TICK);
                feet.tread(
                    heading(was, squad.at[2]).map(|d| d * between(was, squad.at[2]) / TICK),
                    TICK,
                );
                t += TICK;
            }
            let v = [0.0, -3.0];
            let mut after = 0.0;
            while feet.landed.is_none() || after < 0.1 {
                feet.tread(v, TICK);
                after += TICK;
            }
            assert!(
                feet.can_take_off(false) && after < 0.45,
                "{wait}: {after} {feet:?}"
            );
        }
    }

    /// ボールを持つ人は、ゴールエリアが間にあっても、走っていた向きがそちらでも、足を入れずに回って、行き先に着く。
    #[test]
    fn the_carrier_goes_around_the_goal_area() {
        let data = include_str!("../../formations/attack.json");
        let data = formation::parse(data).unwrap();
        let (left, right) = ([-9.0, 0.5], [8.1, 1.5]);
        let (pivot, back) = ([2.5, 6.22], [-5.5, 9.7]);
        let ways = [
            (left, right),
            (right, left),
            (left, pivot),
            (pivot, left),
            (back, right),
            (right, pivot),
        ];
        let ways = ways.into_iter().flat_map(|(from, to)| {
            let there = [(from, to), (flip(from), flip(to))];
            there.into_iter().flat_map(|w| [(w, 0.0), (w, 2.0)])
        });
        for ((from, to), speed) in ways {
            let mut squad = Squad::new(data.clone());
            squad.shown[0] = from;
            let v = heading(from, to).map(|d| d * speed);
            if stops_inside(from, v, to) {
                squad.rush[0].v = v;
            }
            squad.crossing[0] = true;
            let least = edge(from).min(edge(to)).min(CLEAR);
            let mut t = 0.0;
            while squad.crossing[0] {
                squad.cross([to; PEOPLE], false, Some(0), TICK);
                let at = squad.shown[0];
                assert!(edge(at) > least - 0.02, "{from:?} から {to:?}: {at:?}");
                t += TICK;
                assert!(t < 12.0, "{from:?} から {to:?}: {at:?} で止まる");
            }
        }
    }
}
