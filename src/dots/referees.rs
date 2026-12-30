//! 審判 2 人の立つ所と動き。1 人はゴールラインの後ろ、もう 1 人は攻めの後ろで、選手を間に挟んで対角線に立つ。
//! 攻守が入れ替わると、左右は替えずに、役だけが入れ替わる。数字の出どころは docs/formation.md の「審判」。

use super::place::{Point, ahead, between, dot, edge_on, flip, graze, heading, mix};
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

/// ゴールラインの後ろの人、攻めの後ろの人の順。
#[derive(Clone)]
pub struct Referees {
    pub at: [Point; 2],
    rush: [Rush; 2],
}

impl Referees {
    /// `six` は、攻める人が今いる所。
    pub fn new(six: &[Point; PEOPLE]) -> Self {
        Referees {
            at: [ON_LINE, behind(six)],
            rush: [Rush::default(); 2],
        }
    }

    /// `squad` は攻める人、`players` は、キーパーも入れた全員が今いる所。
    pub fn step(&mut self, dt: f64, squad: &Squad, restart: Option<&Restart>, players: &[Point]) {
        let [line, follows] = self.at;
        // 反対のゴールへは、上がる選手を待たずに走る。スローオフは、投げる人たちの後ろで待つ。
        let runs = squad.still_crossing() && !restart.is_some_and(Restart::dead);
        let six = if runs { squad.goals() } else { squad.shown };
        let spot = restart.and_then(Restart::awaited);
        // ゴールラインの後ろの人に近い所は、その人に任せる。
        let second = match spot.filter(|s| between(*s, follows) < between(*s, line)) {
            Some(spot) => (ahead(spot, heading(spot, follows), NEAR), COME),
            None => (behind(&six), RUN),
        };
        for (n, (goal, pace)) in [(ON_LINE, RUN), second].into_iter().enumerate() {
            let (at, rush) = (&mut self.at[n], &mut self.rush[n]);
            let goal = beside(goal, players);
            let dir = way(*at, goal, players);
            rush.on(at, dir, between(*at, goal), pace, dt);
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
        }
    }
}

fn behind(six: &[Point; PEOPLE]) -> Point {
    let mut deep = six.map(|p| p[1]);
    deep.sort_by(|a, b| b.total_cmp(a));
    let back = deep[..3].iter().sum::<f64>() / 3.0;
    [ASIDE, (back + BEHIND).min(LENGTH - ON_LINE[1])]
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

/// `to` へ、どの選手からも `ROOM` 離れて進む向きのうち、一番まっすぐなもの。囲まれていれば、空くまで止まる。
fn way(at: Point, to: Point, players: &[Point]) -> Point {
    let straight = heading(at, to);
    let to = ahead(at, straight, SEES.min(between(at, to)));
    let clear = |dir: &Point| {
        players.iter().all(|p| {
            let room = ROOM.min(between(at, *p)) - 1e-6;
            graze(at, to, *dir, (*p, room), 1.0) == *dir
        })
    };
    if clear(&straight) {
        return straight;
    }
    let ways = players
        .iter()
        .flat_map(|p| [1.0, -1.0].map(|side| edge_on(at, (*p, ROOM), side)));
    ways.filter(clear)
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
}
