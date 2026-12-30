//! 審判 2 人の立つ所と動き。1 人はゴールラインの後ろ、もう 1 人は攻めの後ろで、選手を間に挟んで対角線に立つ。
//! 攻守が入れ替わると、左右は替えずに、役だけが入れ替わる。数字の出どころは docs/formation.md の「審判」。

use super::feet::STILL;
use super::place::{
    Point, ahead, along, between, dot, edge_on, flip, graze, heading, length, mix, sign,
};
use super::restart::{NOTICE, Restart};
use super::squad::{CROSS, Pace, Rush, Squad};
use crate::court::LENGTH;
use crate::formation::PEOPLE;

/// ゴールラインの後ろの審判が立つ所。攻めているゴールの中央から。
const ON_LINE: Point = [6.2, -0.3];
/// 攻めの後ろの審判の横と、後ろにいる 3 人の平均から、さらに後ろへ離れる長さ（m）。
const ASIDE: f64 = -5.4;
const BEHIND: f64 = 3.2;
/// 反対のゴールへ走る速さは、続けて写っていた審判の一番速いときの中央値。速くなり方と緩め方は、選手と同じ。
const RUN: Pace = Pace { top: 5.9, ..CROSS };
/// フリースローを投げる所へ寄る速さと、寄る近さ（m）。
const COME: Pace = Pace { top: 1.5, ..CROSS };
const NEAR: f64 = 2.3;
/// 選手との間に空ける長さ（m。仮の値）。
const ROOM: f64 = 1.5;
/// ここまで先にいる選手をよける（m。仮の値）。もっと先まで見ると、一緒に走る選手の外側へ大きくふくらむ。
const SEES: f64 = 4.0;
/// 走ってくる選手が、これより近くを通るなら、脇へ寄る（m。仮の値）。
const PASSES: f64 = 1.0;
/// 選手がここまで先に通る所を見て、脇へ寄り始める（秒。仮の値）。
const SOON: f64 = 1.0;
/// 脇へ寄り終えた後、選手が通り過ぎるまで待つ幅（m。仮の値）。無いと、寄ると戻るをくり返す。
const HOLDS: f64 = 0.3;

/// ゴールラインの後ろの人、攻めの後ろの人の順。
#[derive(Clone)]
pub struct Referees {
    pub at: [Point; 2],
    rush: [Rush; 2],
    /// 1 つ前の刻みに、選手がいた所。
    was: Vec<Point>,
}

impl Referees {
    /// `six` は、攻める人が今いる所。
    pub fn new(six: &[Point; PEOPLE]) -> Self {
        Referees {
            at: [ON_LINE, behind(six)],
            rush: [Rush::default(); 2],
            was: vec![],
        }
    }

    /// `spot` に近い方の人。
    pub fn nearer(&self, spot: Point) -> usize {
        let [line, follows] = self.at;
        usize::from(between(spot, follows) < between(spot, line))
    }

    /// `squad` は攻める人、`players` は、キーパーも入れた全員が今いる所。
    pub fn step(&mut self, dt: f64, squad: &Squad, restart: Option<&Restart>, players: &[Point]) {
        let follows = self.at[1];
        // 反対のゴールへは、上がる選手を待たずに走る。スローオフは、投げる人たちの後ろで待つ。
        let runs = squad.still_crossing() && !restart.is_some_and(Restart::dead);
        let six = if runs { squad.goals() } else { squad.shown };
        let second = match restart.and_then(Restart::awaited) {
            Some((spot, 1)) => (ahead(spot, heading(spot, follows), NEAR), COME),
            _ => (behind(&six), RUN),
        };
        let speed = |(n, p): (usize, &Point)| {
            let was = self.was.get(n).unwrap_or(p);
            (*p, std::array::from_fn(|i| (p[i] - was[i]) / dt))
        };
        let running: Vec<(Point, Point)> = players.iter().enumerate().map(speed).collect();
        self.was = players.to_vec();
        for (n, (goal, pace)) in [(ON_LINE, RUN), second].into_iter().enumerate() {
            go(&mut self.at[n], &mut self.rush[n], goal, pace, &running, dt);
        }
    }

    /// 攻守が入れ替わって、反対のゴールから見た所と役にする。
    pub fn flipped(&self) -> Self {
        let [line, court] = self.at.map(flip);
        let [was_line, was_court] = self.rush.map(|rush| Rush {
            wait: NOTICE,
            ..rush.flipped()
        });
        Referees {
            at: [court, line],
            rush: [was_court, was_line],
            was: vec![],
        }
    }
}

fn behind(six: &[Point; PEOPLE]) -> Point {
    let mut deep = six.map(|p| p[1]);
    deep.sort_by(|a, b| b.total_cmp(a));
    let back = deep[..3].iter().sum::<f64>() / 3.0;
    [ASIDE, (back + BEHIND).min(LENGTH - ON_LINE[1])]
}

/// 審判 1 人を、選手（所と速さ）をよけながら、`goal` へ 1 刻み進める。
fn go(
    at: &mut Point,
    rush: &mut Rush,
    goal: Point,
    pace: Pace,
    running: &[(Point, Point)],
    dt: f64,
) {
    let players: Vec<Point> = running.iter().map(|(p, _)| *p).collect();
    if between(*at, goal) < ROOM
        && let Some((dir, long)) = aside(*at, [0.0; 2], running)
        && clears(*at, dir, long, &players)
    {
        return rush.on(at, dir, long, RUN, dt);
    }
    let goal = beside(goal, &players);
    let long = between(*at, goal);
    let mut dir = apart(*at, way(*at, goal, &players), long, &players);
    // 前にいる人は `way` がよける。後ろから追いついてくる人の道からは、走りながら離れていく。
    let behind = |(p, _): &&(Point, Point)| dot(heading(*at, *p), rush.v) < 0.0;
    let catching: Vec<(Point, Point)> = running.iter().filter(behind).copied().collect();
    if let Some((away, left)) = aside(*at, rush.v, &catching)
        && left > 0.0
    {
        let to = heading([0.0; 2], ahead(dir, away, left / PASSES)).map(|d| d * length(dir));
        if clears(*at, to, SEES.min(long), &players) {
            dir = to;
        }
    }
    rush.on(at, dir, long, pace, dt);
}

/// `v` で動く自分のすぐ近くを選手が通るなら、一番近くを通る人の道から離れる向きと長さ。寄り終えていれば、長さは 0。
fn aside(at: Point, v: Point, running: &[(Point, Point)]) -> Option<(Point, f64)> {
    let passes = |(p, their): &(Point, Point)| {
        // 自分から見た速さ。同じ向きに走る人は、追いついてくる分だけを見る。
        let v: Point = std::array::from_fn(|i| their[i] - v[i]);
        let speed = length(v);
        let [front, side] = along(*p, ahead(*p, v, 1.0), at);
        let comes = speed > STILL && (0.0..SOON * speed).contains(&front);
        // 真正面から来るなら、どちらの脇でもよい。
        let left = sign(side).unwrap_or(1.0) / speed;
        comes.then_some((side.abs(), [-v[1] * left, v[0] * left]))
    };
    let near = running.iter().filter_map(passes);
    let (miss, away) = near.min_by(|a, b| a.0.total_cmp(&b.0))?;
    (miss < PASSES + HOLDS).then_some((away, (PASSES - miss).max(0.0)))
}

/// `dir` へ `long` 進む間、どの選手の `ROOM` にも入らないか。もう近くにいる人へは、それより近づかなければよい。
fn clears(at: Point, dir: Point, long: f64, players: &[Point]) -> bool {
    let to = ahead(at, dir, long);
    players.iter().all(|p| {
        let room = ROOM.min(between(at, *p)) - 1e-6;
        graze(at, to, dir, (*p, room), 1.0) == dir
    })
}

/// `to` に一番近い、どの選手からも `ROOM` 離れた所。
fn beside(to: Point, players: &[Point]) -> Point {
    let clear = |q: &Point| players.iter().all(|p| between(*p, *q) > ROOM - 1e-6);
    if clear(&to) {
        return to;
    }
    // 円をいくつか合わせた形の外で一番近いのは、どれかの円の縁か、2 つの円の縁が交わる所。
    let mut spots: Vec<Point> = players
        .iter()
        .map(|p| ahead(*p, heading(*p, to), ROOM))
        .collect();
    for (n, a) in players.iter().enumerate() {
        for b in &players[..n] {
            let half = between(*a, *b) / 2.0;
            if half < ROOM {
                let [x, y] = heading(*a, *b);
                let off = (ROOM * ROOM - half * half).sqrt();
                spots.extend([off, -off].map(|off| ahead(mix(*a, *b, 0.5), [-y, x], off)));
            }
        }
    }
    let far = |q: &Point| between(*q, to);
    let near = spots.into_iter().filter(clear);
    near.min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(to)
}

/// もう `ROOM` より近い選手がいれば、`dir` へ進みながら離れる。並んで走る選手が、少しずつ寄ってくるとき。
fn apart(at: Point, dir: Point, long: f64, players: &[Point]) -> Point {
    let near = players.iter().filter(|p| between(**p, at) < ROOM);
    if near.clone().next().is_none() {
        return dir;
    }
    let to = near.fold(dir, |to, p| {
        ahead(to, heading(*p, at), 1.0 - between(*p, at) / ROOM)
    });
    let straight = heading([0.0; 2], to);
    if !clears(at, straight, SEES.min(long), players) {
        return dir;
    }
    straight.map(|d| d * length(to).min(1.0))
}

/// `to` へ、どの選手からも `ROOM` 離れて進む向きのうち、一番まっすぐなもの。囲まれていれば、空くまで止まる。
fn way(at: Point, to: Point, players: &[Point]) -> Point {
    let straight = heading(at, to);
    let long = SEES.min(between(at, to));
    if clears(at, straight, long, players) {
        return straight;
    }
    let ways = players
        .iter()
        .flat_map(|p| [1.0, -1.0].map(|side| edge_on(at, (*p, ROOM), side)));
    ways.filter(|dir| clears(at, *dir, long, players))
        .max_by(|a, b| dot(*a, straight).total_cmp(&dot(*b, straight)))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2 人の間を通る所でも、片方をよけた先が、もう片方のすぐ隣にならない。選手の順にもよらない。
    #[test]
    fn a_spot_between_two_players_is_clear_of_both() {
        let to = [-5.4, 15.3];
        let mut two = [[-5.4, 16.0], [-5.4, 14.2]];
        for _ in 0..2 {
            let spot = beside(to, &two);
            assert!(
                two.iter().all(|p| between(*p, spot) > ROOM - 0.01),
                "{spot:?}"
            );
            assert!(between(spot, to) < 1.5, "{spot:?}");
            let mut referees = Referees {
                at: [ON_LINE, [-9.0, 24.0]],
                rush: Default::default(),
                was: vec![],
            };
            for _ in 0..600 {
                let [_, at] = &mut referees.at;
                let dir = way(*at, spot, &two);
                referees.rush[1].on(at, dir, between(*at, spot), RUN, 1.0 / 60.0);
                assert!(two.iter().all(|p| between(*p, *at) > ROOM - 0.2), "{at:?}");
            }
            assert!(between(referees.at[1], spot) < 0.05, "{:?}", referees.at[1]);
            two.reverse();
        }
    }

    /// 立っている審判の所を、どこからどの速さで走り抜けられても、体に当たらず、1 度だけ寄って、元の所へ戻る。
    #[test]
    fn a_waiting_referee_lets_runners_pass() {
        let dt = 1.0 / 60.0;
        for speed in [1.5, 3.0, 6.0] {
            for off in [-0.9, -0.3, 0.0, 0.1, 0.6] {
                let (mut at, mut rush) = (ON_LINE, Rush::default());
                let (mut nearest, mut turns, mut was) = (f64::MAX, 0, 0.0);
                for n in 0..(12.0 / speed / dt) as usize + 240 {
                    let runner = [ON_LINE[0] - 6.0 + speed * n as f64 * dt, ON_LINE[1] + off];
                    go(
                        &mut at,
                        &mut rush,
                        ON_LINE,
                        RUN,
                        &[(runner, [speed, 0.0])],
                        dt,
                    );
                    nearest = f64::min(nearest, between(at, runner));
                    // 立つ所に着いた後の、目に見えない揺れは数えない。
                    if rush.v[1].abs() > 0.05 {
                        turns += usize::from(rush.v[1] * was < 0.0);
                        was = rush.v[1];
                    }
                }
                let how = format!("{speed} m/秒・横 {off} m: {nearest:.2} m・{turns} 回");
                assert!(nearest > 0.7, "{how}");
                assert!(turns <= 3, "{how}");
                assert!(between(at, ON_LINE) < 0.05, "{how}: {at:?}");
            }
        }
    }

    /// 走っている審判に、選手が後ろから追いついて追い越しても、体に当たらない。前に立っている人がいても同じ。
    #[test]
    fn a_running_referee_lets_a_faster_runner_by() {
        let dt = 1.0 / 60.0;
        for off in [-0.8, -0.4, 0.0, 0.4, 0.8] {
            for stands in [None, Some([2.0, 16.0]), Some([-2.0, 16.0])] {
                let (mut at, mut rush) = ([0.0, 0.0], Rush::default());
                let mut runner = [off, -6.0];
                let mut nearest = f64::MAX;
                for _ in 0..360 {
                    runner[1] += 7.0 * dt;
                    let running: Vec<(Point, Point)> = [(runner, [0.0, 7.0])]
                        .into_iter()
                        .chain(stands.map(|p| (p, [0.0; 2])))
                        .collect();
                    go(&mut at, &mut rush, [0.0, 40.0], RUN, &running, dt);
                    nearest = nearest.min(between(at, runner));
                }
                assert!(nearest > 0.7, "横 {off} m・{stands:?}: {nearest:.2} m");
            }
        }
    }

    /// 脇へ寄る側に立っている人がいれば、そちらへは寄らない。
    #[test]
    fn stepping_aside_does_not_run_into_another_player() {
        let dt = 1.0 / 60.0;
        let (mut at, mut rush) = (ON_LINE, Rush::default());
        let stands = [ON_LINE[0], ON_LINE[1] - 1.0];
        for n in 0..240 {
            let runner = [ON_LINE[0] - 6.0 + 4.0 * n as f64 * dt, ON_LINE[1] + 0.2];
            let running = [(stands, [0.0; 2]), (runner, [4.0, 0.0])];
            go(&mut at, &mut rush, ON_LINE, RUN, &running, dt);
            assert!(between(at, stands) > 0.9, "{at:?}");
        }
    }
}
