//! 前の守りに当たって跳ね返ったボールが、この後どうなるか。競技は止まらないので、両チームの全員が追いかける。
//! 線を越えるか、キーパーに当たるか、誰かが拾うかのうち、いちばん早いものに決まる。秒数の出どころは docs/formation.md。
//!
//! 所は、どれも打った側から見る。

use super::attack::{Ended, How};
use super::keeper::Keeper;
use super::place::{Point, ahead, between, dot, flip, heading, length, out};
use super::restart::{BEHIND, CLIMB, NEAR, NOTICE, REACH, seen};
use super::squad::{Rush, stops_inside};
use crate::court::{GOAL_AREA, HALF_GOAL};
use crate::formation::PEOPLE;
use crate::play::Point3;
use crate::rebound::{Line, Path};
use crate::scene::BodyPart;

/// 跳ばずに手が届く、ボールの高さ（m。仮の値）。
const HIGH: f64 = 1.8;
/// 走る人の体の中心から、ゴールエリアラインまで空ける長さ（m）。足が線を踏まない。
pub const CLEAR: f64 = 0.4;
/// 拾える時刻を探す間隔と、走りを計算する刻み（秒）。
const EVERY: f64 = 0.05;
const TICK: f64 = 1.0 / 60.0;
/// ここまでに、必ず誰かが拾う（秒）。
const LONGEST: f64 = 60.0;

/// 守りに当たったところ。
#[derive(Debug, Clone)]
pub struct Met {
    /// シュートの時刻で。
    pub at: f64,
    pub with: BodyPart,
    pub path: Path,
}

#[derive(Debug, Clone)]
pub struct Loose {
    pub met: Met,
    /// 当たってから、`then` までの秒数。
    pub until: f64,
    pub then: Then,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Then {
    /// 線を越える。
    Cross(Line),
    /// 止めに行っているキーパーの体に当たる。
    Save(BodyPart),
    /// キーパーが `stand` に立って拾う。`again` なら打った側。
    Kept { again: bool, stand: Point },
    /// `who` が `stand` で拾う。`again` なら打った側。`pace` は、そのときの速さで、0 なら立ち止まっている。
    Taken {
        who: usize,
        again: bool,
        stand: Point,
        pace: f64,
    },
}

/// 追いかける人たち。
pub struct Chasers<'a> {
    pub shooters: &'a [Point; PEOPLE],
    /// 打った側の勢い。
    pub rush: [Rush; PEOPLE],
    pub foes: &'a [Point; PEOPLE],
    pub keeper: Keeper,
    /// 打った側のキーパー。
    pub support: Keeper,
}

impl Loose {
    /// `saved` は、止めに行っているキーパーの体に当たるなら、当たってからの秒数と、体のどこか。
    pub fn new(met: Met, saved: Option<(f64, BodyPart)>, chasers: &Chasers) -> Self {
        let crossed = met.path.cross.map(|c| (c.at, Then::Cross(c.line)));
        let saved = saved.map(|(at, with)| (at, Then::Save(with)));
        let ends = crossed.into_iter().chain(saved);
        let ends = ends.min_by(|a, b| a.0.total_cmp(&b.0));
        let before = ends.map_or(LONGEST, |(at, _)| at);
        let taken = chasers.first(|t| met.path.at(t), before);
        let (until, then) = taken.or(ends).expect("止まったボールには、誰かが届く");
        Loose { met, until, then }
    }

    /// 入るかキーパーに当たるまでは、シュートが続く。ほかは、当たったところで終わる。
    pub fn ended(&self, t: f64) -> Option<Ended> {
        let how = match self.then {
            Then::Cross(Line::Goal) => How::Goal,
            Then::Save(with) => How::Save(with),
            _ => {
                return Some(Ended {
                    at: self.met.at,
                    point: self.met.path.at(0.0),
                    how: How::Block(self.met.with),
                });
            }
        };
        let at = self.met.at + self.until;
        (t >= at).then(|| Ended {
            at,
            point: self.met.path.at(self.until),
            how,
        })
    }
}

impl Chasers<'_> {
    /// `before` より前に、最初に拾う人と、その時刻。
    fn first(&self, ball: impl Fn(f64) -> Point3, before: f64) -> Option<(f64, Then)> {
        let times = (0..).map(|n| NOTICE + f64::from(n) * EVERY);
        times.take_while(|t| *t < before).find_map(|t| {
            let [x, y, high] = ball(t);
            if high > HIGH {
                return None;
            }
            let was = ball(t - TICK);
            let v = [x - was[0], y - was[1]].map(|d| d / TICK);
            let ball = [x, y];
            // ゴールエリアの中は、そこを守るキーパーだけが拾える。
            let then = if out(ball) < GOAL_AREA {
                let stand = within(ball, self.keeper.settles());
                comes(self.keeper, stand, t).then_some(Then::Kept {
                    again: false,
                    stand,
                })
            } else if out(flip(ball)) < GOAL_AREA {
                let stand = flip(within(flip(ball), flip(self.support.settles())));
                comes(self.support, stand, t).then_some(Then::Kept { again: true, stand })
            } else {
                self.taken(ball, v, t)
            };
            Some((t, then?))
        })
    }

    /// 同じ時刻に届くなら、近くにいた人。打った側のキーパーも、ゴールエリアの外では、ほかの人と同じに拾える（5:3）。
    /// `v` は、ボールの速さ。
    fn taken(&self, ball: Point, v: Point, t: f64) -> Option<Then> {
        let ours = (0..PEOPLE).map(|who| (who, true, self.shooters[who], self.rush[who]));
        let theirs = (0..PEOPLE).map(|who| (who, false, self.foes[who], Rush::default()));
        let there = ours.chain(theirs).filter_map(|(who, again, from, rush)| {
            let stand = outside(beside(ball, from), GOAL_AREA + CLEAR);
            let pace = Chase { from, rush, stand }.pace(v, t)?;
            let then = Then::Taken {
                who,
                again,
                stand,
                pace,
            };
            Some((between(from, stand), then))
        });
        let from = self.support.settles();
        let stand = flip(outside(flip(beside(ball, from)), GOAL_AREA + CLEAR));
        let support = comes(self.support, stand, t)
            .then_some((between(from, stand), Then::Kept { again: true, stand }));
        let there = there.chain(support);
        let first = there.min_by(|a, b| a.0.total_cmp(&b.0));
        first.map(|(_, then)| then)
    }
}

/// ひとりが、`stand` へ拾いに走る。
struct Chase {
    from: Point,
    rush: Rush,
    stand: Point,
}

impl Chase {
    /// `t` 秒後に拾うときの速さ。間に合うなら立ち止まり、間に合わなければ、要る分だけ速いまま拾う。
    /// 手がボールに置いていかれないのは、`v` でボールが離れていく速さまで。拾った後に線の手前で止まれないなら、拾わない。
    fn pace(&self, v: Point, t: f64) -> Option<f64> {
        if self.stops(t) {
            return Some(0.0);
        }
        let dir = heading(self.from, self.stand);
        let (mut low, mut high) = (0.0, dot(v, dir).min(CLIMB.top));
        if high <= 0.0 || self.arrives(high, t).is_none() {
            return None;
        }
        for _ in 0..12 {
            let mid = (low + high) / 2.0;
            if self.arrives(mid, t).is_some() {
                high = mid;
            } else {
                low = mid;
            }
        }
        let on_time = self.arrives(high, t).is_some_and(|at| t - at < EVERY);
        let v = dir.map(|d| d * high);
        (on_time && stops_inside(self.stand, v, self.stand)).then_some(high)
    }

    fn stops(&self, t: f64) -> bool {
        let (mut at, mut rush, mut since) = (self.from, self.rush, 0.0);
        while since < t {
            chase(&mut at, &mut rush, self.stand, 0.0, since, TICK);
            since += TICK;
        }
        between(at, self.stand) < NEAR
    }

    /// 速さを `pace` まで緩めながら走って、`t` 秒後までに着くなら、着く時刻。
    fn arrives(&self, pace: f64, t: f64) -> Option<f64> {
        let (mut at, mut rush, mut since) = (self.from, self.rush, 0.0);
        while since < t {
            chase(&mut at, &mut rush, self.stand, pace, since, TICK);
            since += TICK;
            if since > NOTICE && between(at, self.stand) <= length(rush.v) * TICK {
                return Some(since);
            }
        }
        None
    }
}

/// キーパーが、`t` 秒後までに `stand` へ着くか。止めに行っていたら、止まってから拾いに行く。
fn comes(mut keeper: Keeper, stand: Point, t: f64) -> bool {
    keeper.rush = seen();
    let mut since = 0.0;
    while since < t {
        keeper.run(stand, CLIMB, TICK);
        since += TICK;
    }
    keeper.picks(stand)
}

/// `from` にいる人が、`ball` を拾うときに立つ所。手が届くなら、そのまま。
pub fn beside(ball: Point, from: Point) -> Point {
    let reach = REACH + BEHIND;
    if between(ball, from) < reach {
        return from;
    }
    ahead(ball, heading(ball, from), reach)
}

/// `from` から来るキーパーが、ゴールエリアの中の `ball` を拾うときに立つ所。足もゴールエリアの中に置く。
/// 手前では足が外に出るなら、ボールよりゴールの側に立つ。
fn within(ball: Point, from: Point) -> Point {
    let stand = beside(ball, from);
    if out(stand) <= GOAL_AREA - CLEAR {
        stand
    } else {
        put_at(ball, out(ball) - REACH - BEHIND)
    }
}

/// 気づくまではその場で止まり、それから拾いに走る。コートプレーヤーなので、ゴールエリアには入らず、脇を回る。
/// `pace` は、着くときに残す速さ。`since` は、当たってからの秒数。
pub fn chase(at: &mut Point, rush: &mut Rush, stand: Point, pace: f64, since: f64, dt: f64) {
    let least = out(*at).min(GOAL_AREA + CLEAR);
    if since < NOTICE {
        rush.on(at, [0.0; 2], 0.0, CLIMB, dt);
    } else {
        // 止まるまでにあと `over` 要るつもりで緩めると、着いたときに `pace` が残る。
        let over = pace * pace / (2.0 * CLIMB.ease);
        rush.on(
            at,
            heading(*at, stand),
            between(*at, stand) + over,
            CLIMB,
            dt,
        );
    }
    *at = outside(*at, least);
}

/// `from` から `to` へ行く人が、ゴールへこれより近づかない距離（m）。どちらかがもうゴールエリアの中なら、そこまでは入ってよい。
pub fn nearest_to_goal(from: Point, to: Point) -> f64 {
    out(from).min(out(to)).min(GOAL_AREA + CLEAR)
}

/// ゴールからの距離が `least` より近ければ、その距離まで離した所。
pub fn outside(p: Point, least: f64) -> Point {
    if out(p) >= least { p } else { put_at(p, least) }
}

/// ゴールからの距離が `most` より遠ければ、その距離まで寄せた所。
pub fn inside(p: Point, most: f64) -> Point {
    if out(p) <= most { p } else { put_at(p, most) }
}

/// ゴールから見た向きはそのままで、ゴールからの距離を `far` にした所。
fn put_at(p: Point, far: f64) -> Point {
    let post = p[0].clamp(-HALF_GOAL, HALF_GOAL);
    let more = far / out(p).max(1e-9);
    [post + (p[0] - post) * more, p[1] * more]
}

#[cfg(test)]
mod tests {
    use super::super::keeper::behind_attack;
    use super::*;
    use crate::court::{LENGTH, WIDTH};
    use crate::play::BALL_RADIUS;
    use crate::rebound::Surface;

    const FAR: [Point; PEOPLE] = [[0.0, 30.0]; PEOPLE];

    fn chasers<'a>(shooters: &'a [Point; PEOPLE], foes: &'a [Point; PEOPLE]) -> Chasers<'a> {
        Chasers {
            shooters,
            rush: [Rush::default(); PEOPLE],
            foes,
            keeper: Keeper::new([0.0, 0.7]),
            support: Keeper::new(behind_attack()),
        }
    }

    /// 近い人が先に届く。同じ遠さなら、ボールへ走っていた人が先で、まだ宙にいる人は後になる。
    #[test]
    fn the_first_to_the_ball_takes_it() {
        let first = |ours: f64, rush: Rush, foes: f64| {
            let (mut shooters, mut defenders) = (FAR, FAR);
            (shooters[2], defenders[4]) = ([0.0, 10.0 + ours], [0.0, 10.0 - foes]);
            let mut all = chasers(&shooters, &defenders);
            all.rush[2] = rush;
            match all.first(|_| [0.0, 10.0, BALL_RADIUS], LONGEST) {
                Some((_, Then::Taken { who, again, .. })) => (who, again),
                other => panic!("{other:?}"),
            }
        };
        let still = Rush::default();
        let toward = Rush {
            v: [0.0, -3.0],
            wait: 0.4,
            ..Rush::default()
        };
        let landing = Rush {
            v: [0.0, 0.0],
            wait: 0.8,
            ..Rush::default()
        };
        assert_eq!(first(2.0, still, 3.0), (2, true));
        assert_eq!(first(3.0, still, 2.0), (4, false));
        assert_eq!(first(3.0, toward, 3.0), (2, true));
        assert_eq!(first(3.0, landing, 3.0), (4, false));
    }

    /// 離れていくボールは、ボールより速くならずに、走りながら拾う。線の手前で止まれないか、人より速いボールなら、拾えない。
    #[test]
    fn a_ball_running_away_is_taken_on_the_run() {
        let first = |from: f64, v: f64, before: f64| {
            let mut shooters = FAR;
            shooters[2] = [from, 12.0];
            let all = chasers(&shooters, &FAR);
            let taken = all.first(|t| [from + 1.0 + v * t, 12.0, BALL_RADIUS], before);
            taken.map(|(t, then)| match then {
                Then::Taken { stand, pace, .. } => (t, stand, pace),
                other => panic!("{other:?}"),
            })
        };
        let (t, stand, pace) = first(-8.0, 2.0, 5.0).unwrap();
        assert!(1.0 < pace && pace <= 2.0, "{pace}");
        let (mut at, mut rush, mut since) = ([-8.0, 12.0], Rush::default(), 0.0);
        while since < t - 1e-6 {
            chase(&mut at, &mut rush, stand, pace, since, TICK);
            since += TICK;
        }
        let speed = length(rush.v);
        assert!(between(at, stand) < 0.2, "{at:?} と {stand:?}");
        assert!((speed - pace).abs() < 0.4, "{speed} と {pace}");

        // 同じ時刻に、ボールがサイドラインの上に来る。
        let near_line = WIDTH / 2.0 - 1.0 - 2.0 * t;
        assert!(first(near_line, 2.0, t + 0.01).is_none());
        assert!(first(-9.0, 6.0, 3.0).is_none());
    }

    /// 高すぎるボールは、手が届く高さに下りてくるまで拾えない。
    #[test]
    fn nobody_reaches_a_high_ball() {
        let mut shooters = FAR;
        shooters[0] = [0.0, 10.3];
        let all = chasers(&shooters, &FAR);
        let falling = |t: f64| [0.0, 10.0, (4.0 - 2.0 * t).max(BALL_RADIUS)];
        let (at, _) = all.first(falling, LONGEST).unwrap();
        assert!((at - 1.1).abs() < 0.06, "{at}");
    }

    /// どこで止まったボールにも、誰かが届く。ゴールエリアの中なら、そこを守るキーパーが、足も中に置いて拾う。
    #[test]
    fn a_ball_at_rest_is_picked_up_anywhere() {
        let (shooters, foes) = ([[-3.0, 9.5]; PEOPLE], [[2.0, 7.0]; PEOPLE]);
        let all = chasers(&shooters, &foes);
        let rim = (0..=12).flat_map(|n| {
            let (sin, cos) = (f64::from(n) * 15.0).to_radians().sin_cos();
            [5.0, 5.5, 5.9, 5.99, 6.01, 6.3].map(|far| {
                let x = HALF_GOAL.copysign(cos) + far * cos;
                [x, (far * sin).max(0.1)]
            })
        });
        let floor = (-9..=9).step_by(3).flat_map(|x| {
            let along = (1..40).step_by(6);
            along.map(move |y| [f64::from(x), f64::from(y)])
        });
        for ball in rim.flat_map(|p| [p, flip(p)]).chain(floor) {
            let [x, y] = ball;
            let Some((_, then)) = all.first(|_| [x, y, BALL_RADIUS], LONGEST) else {
                panic!("{ball:?} に誰も届かない");
            };
            let far = out(flip(ball)) < GOAL_AREA;
            if !far && out(ball) >= GOAL_AREA {
                continue;
            }
            let Then::Kept { again, stand } = then else {
                panic!("{ball:?}: {then:?}");
            };
            assert_eq!(again, far, "{ball:?}");
            let feet = if far { flip(stand) } else { stand };
            assert!(out(feet) <= GOAL_AREA - CLEAR + 1e-9, "{ball:?}: {stand:?}");
            assert!(between(ball, stand) <= REACH + BEHIND + 1e-9, "{ball:?}");
        }
    }

    /// 押されて動く重さが `mass` の所に、`v` で飛んできたボールが当たった。`off` は、当たった面の向き。
    fn met(mass: f64, off: Point3, v: Point3) -> Met {
        let long = (off[0] * off[0] + off[1] * off[1] + off[2] * off[2]).sqrt();
        let off = off.map(|o| o / long);
        Met {
            at: 0.3,
            with: BodyPart::Allowed,
            path: Path::new([0.5, 7.0, 2.2], v, Surface { off, mass }),
        }
    }

    /// 守りの手に当たったボールの、この後。`off` は、手のひらの向き。
    fn after(off: Point3, v: Point3, saved: Option<(f64, BodyPart)>) -> Loose {
        let shooters = [[0.0, 9.5]; PEOPLE];
        Loose::new(met(1.9, off, v), saved, &chasers(&shooters, &FAR))
    }

    /// 胴に強く当たって隅へ転がると、誰も追いつけずに、打った側が守るゴールラインを越える。シュートは、当たったところで終わる。
    #[test]
    fn a_hard_rebound_crosses_the_far_goal_line() {
        let (shooters, foes) = ([[0.0, 9.5]; PEOPLE], [[0.0, 7.0]; PEOPLE]);
        let met = met(37.0, [0.12, 1.0, 0.1], [0.0, -23.0, -4.0]);
        let loose = Loose::new(met, None, &chasers(&shooters, &foes));
        assert_eq!(loose.then, Then::Cross(Line::FarOuterGoal), "{loose:?}");
        let [_, y, _] = loose.met.path.at(loose.until);
        assert!((y - LENGTH).abs() < 1e-6, "{y}");
        assert_eq!(loose.ended(0.3).unwrap().how, How::Block(BodyPart::Allowed));
    }

    /// かすめただけなら、そのまま入る。途中でキーパーに当たれば、そこで止まる。シュートは、それまで続く。
    #[test]
    fn a_grazed_shot_goes_on_to_the_goal() {
        let grazed = ([-1.0, 0.02, 0.0], [0.5, -23.0, -4.0]);
        let loose = after(grazed.0, grazed.1, None);
        assert_eq!(loose.then, Then::Cross(Line::Goal), "{loose:?}");
        assert!(loose.ended(0.3 + loose.until - 0.01).is_none());
        let ended = loose.ended(0.3 + loose.until).unwrap();
        assert_eq!(ended.how, How::Goal);
        assert!(ended.point[1].abs() < 1e-6 && ended.point[0].abs() < 1.5);

        let with = BodyPart::Allowed;
        let loose = after(grazed.0, grazed.1, Some((0.2, with)));
        assert_eq!((loose.until, loose.then), (0.2, Then::Save(with)));
        assert_eq!(loose.ended(0.5).unwrap().how, How::Save(with));
    }

    /// 正面に当たれば、打った側へ返る。横へ弾けば、脇の線を越える。
    #[test]
    fn a_blocked_shot_comes_back_or_goes_out() {
        let loose = after([0.0, 1.0, 0.0], [0.0, -23.0, -4.0], None);
        assert!(
            matches!(loose.then, Then::Taken { again: true, .. }),
            "{loose:?}"
        );
        assert_eq!(loose.ended(0.3).unwrap().how, How::Block(BodyPart::Allowed));
        let loose = after([0.8, 0.6, 0.0], [0.0, -23.0, -4.0], None);
        assert_eq!(loose.then, Then::Cross(Line::Side), "{loose:?}");
    }

    /// 床へ弱く落ちて、ゴールエリアの中に残れば、キーパーが拾う。
    #[test]
    fn the_keeper_has_the_goal_area() {
        let loose = after([0.0, 0.1, -1.0], [0.0, -2.0, 0.5], None);
        assert!(
            matches!(loose.then, Then::Kept { again: false, .. }),
            "{loose:?}"
        );
    }

    /// 打った側のゴールへ転がれば、打った側のキーパーが出てきて拾う。追いかける人が近くにいても、向かってくるほうが早い。
    #[test]
    fn the_other_keeper_comes_out_for_it() {
        let (mut shooters, foes) = ([[-8.0, 8.0]; PEOPLE], [[-8.0, 7.0]; PEOPLE]);
        shooters[2] = [0.0, 12.0];
        let all = chasers(&shooters, &foes);
        let home = |p: Point| out(flip(p));
        let picked = |v: f64, y: f64| match all.first(|t| [1.0, y + v * t, BALL_RADIUS], LONGEST) {
            Some((_, Then::Kept { again: true, stand })) => home(stand),
            other => panic!("{other:?}"),
        };
        assert!(picked(4.5, 12.0) > GOAL_AREA + CLEAR);
        // 自分のゴールエリアの中なら、中へ入って拾う。
        assert!(picked(0.0, 36.0) < GOAL_AREA);
    }

    /// 拾いに走る人は、ゴールエリアを横切らずに、脇を回る。
    #[test]
    fn a_chaser_goes_around_the_goal_area() {
        let (mut at, mut rush) = ([-6.0, 5.0], Rush::default());
        let stand = [6.0, 5.0];
        for n in 0..600 {
            chase(&mut at, &mut rush, stand, 0.0, f64::from(n) * TICK, TICK);
            assert!(out(at) > GOAL_AREA + CLEAR - 1e-6, "{at:?}");
        }
        assert!(between(at, stand) < NEAR, "{at:?}");
    }
}
