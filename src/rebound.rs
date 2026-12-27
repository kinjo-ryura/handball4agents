//! 体に当たって跳ね返ったボールの道。向きは、当たった面の向きと、当たった所の重さと、床から決まる。
//!
//! 所は、y = 0 のゴールラインの中央を原点にして、x が横、z が高さ（m）。

use std::array::from_fn;

use crate::court::{HALF_GOAL, LENGTH, WIDTH};
use crate::play::{BALL_RADIUS, GRAVITY, Point3};

/// ボールの重さ（kg。男子の 3 号球）。
const BALL: f64 = 0.45;
/// ぶつかった速さのうち、離れるときに残る割合。どちらも仮の値。
const OFF_SKIN: f64 = 0.5;
const OFF_FLOOR: f64 = 0.7;
/// 面とボールの間の摩擦係数（仮の値）。
const GRIP: f64 = 0.5;
/// 転がるボールが遅くなる強さ（m/秒²。仮の値）。
const DRAG: f64 = 0.3;
/// 床からこれより遅く跳ね返るなら、もう弾まずに転がる（m/秒）。
const FLAT: f64 = 0.6;
/// ゴールの高さ（m。1:2）。
const GOAL_HEIGHT: f64 = 2.0;

/// 触れた面。`mass` は、押されて動く重さ（kg）。
#[derive(Debug, Clone, Copy)]
pub struct Surface {
    /// 触れた所からボールの中心へ向かう、長さ 1 の向き。
    pub off: Point3,
    pub mass: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line {
    /// 枠の中。
    Goal,
    /// ゴールの脇か上。
    OuterGoal,
    /// 反対のゴール（y = `LENGTH`）の、枠の中と、脇か上。
    FarGoal,
    FarOuterGoal,
    Side,
}

/// 線を越える時刻（跳ね返ってからの秒数）と所。
#[derive(Debug, Clone, Copy)]
pub struct Cross {
    pub at: f64,
    pub point: Point3,
    pub line: Line,
}

/// 跳ね返ってから、線を越えるか止まるまで。
#[derive(Debug, Clone)]
pub struct Path {
    legs: Vec<Leg>,
    pub cross: Option<Cross>,
}

/// 床に着くまでか、転がって止まるまでの一続き。
#[derive(Debug, Clone, Copy)]
struct Leg {
    from: f64,
    long: f64,
    p: Point3,
    v: Point3,
    a: Point3,
}

#[derive(Debug, Clone, Copy)]
struct Ball {
    p: Point3,
    v: Point3,
    /// 回る速さ（ラジアン/秒）。
    spin: Point3,
}

impl Path {
    /// `p` で、`v` で飛んできたボールが `surface` に当たった。
    pub fn new(p: Point3, v: Point3, surface: Surface) -> Self {
        let mut ball = Ball {
            p,
            v,
            spin: [0.0; 3],
        };
        ball.hit(surface, OFF_SKIN);
        let (mut legs, mut from) = (vec![], 0.0);
        loop {
            let flat = ball.p[2] <= BALL_RADIUS + 1e-9 && ball.v[2] < FLAT;
            let leg = if flat {
                ball.v[2] = 0.0;
                ball.roll(from)
            } else {
                ball.fall(from)
            };
            legs.push(leg);
            if let Some(cross) = leg.cross() {
                return Path {
                    legs,
                    cross: Some(cross),
                };
            }
            if flat {
                return Path { legs, cross: None };
            }
            from += leg.long;
            (ball.p, ball.v) = (leg.at(leg.long), leg.speed(leg.long));
            ball.p[2] = BALL_RADIUS;
            let floor = Surface {
                off: [0.0, 0.0, 1.0],
                mass: f64::INFINITY,
            };
            ball.hit(floor, OFF_FLOOR);
        }
    }

    /// 跳ね返ってから `t` 秒後の所。
    pub fn at(&self, t: f64) -> Point3 {
        let i = self.legs.partition_point(|leg| leg.from <= t);
        let leg = &self.legs[i.saturating_sub(1)];
        leg.at((t - leg.from).clamp(0.0, leg.long))
    }

    /// 床で弾む時刻と所。最後は、転がり始める所。
    pub fn bounces(&self) -> impl Iterator<Item = (f64, Point3)> {
        self.legs.iter().skip(1).map(|leg| (leg.from, leg.p))
    }

    /// 止まるか、線を越える時刻。
    pub fn ends(&self) -> f64 {
        let last = self.legs[self.legs.len() - 1];
        self.cross.map_or(last.from + last.long, |cross| cross.at)
    }
}

impl Ball {
    /// 面に当たる。面が軽ければ押し負けて、あまり跳ね返らない。滑る分は摩擦で遅くなり、その分だけ回る。
    fn hit(&mut self, surface: Surface, bounce: f64) {
        let Surface { off, mass } = surface;
        let into = dot(self.v, off);
        if into >= 0.0 {
            return;
        }
        let push = -(1.0 + bounce) * into / (1.0 / BALL + 1.0 / mass);
        // 触れている点の、面に沿った速さ。中空の球なので、回す重さは 2/3。
        let arm = off.map(|o| -BALL_RADIUS * o);
        let turning = cross(self.spin, arm);
        let slip: Point3 = from_fn(|i| self.v[i] - into * off[i] + turning[i]);
        let fast = dot(slip, slip).sqrt();
        let inertia = 2.0 / 3.0 * BALL * BALL_RADIUS * BALL_RADIUS;
        let stop = fast / (1.0 / BALL + BALL_RADIUS * BALL_RADIUS / inertia + 1.0 / mass);
        let rub = (GRIP * push).min(stop) / fast.max(1e-9);
        let force: Point3 = from_fn(|i| push * off[i] - rub * slip[i]);
        let twist = cross(arm, force);
        self.v = from_fn(|i| self.v[i] + force[i] / BALL);
        self.spin = from_fn(|i| self.spin[i] + twist[i] / inertia);
    }

    fn fall(&self, from: f64) -> Leg {
        let up = self.v[2];
        let high = (self.p[2] - BALL_RADIUS).max(0.0);
        Leg {
            from,
            long: (up + (up * up + 2.0 * GRAVITY * high).sqrt()) / GRAVITY,
            p: self.p,
            v: self.v,
            a: [0.0, 0.0, -GRAVITY],
        }
    }

    fn roll(&self, from: f64) -> Leg {
        let fast = dot(self.v, self.v).sqrt().max(1e-9);
        Leg {
            from,
            long: fast / DRAG,
            p: self.p,
            v: self.v,
            a: self.v.map(|v| -DRAG * v / fast),
        }
    }
}

impl Leg {
    fn at(&self, t: f64) -> Point3 {
        from_fn(|i| self.p[i] + self.v[i] * t + self.a[i] * t * t / 2.0)
    }

    fn speed(&self, t: f64) -> Point3 {
        from_fn(|i| self.v[i] + self.a[i] * t)
    }

    fn cross(&self) -> Option<Cross> {
        let half = WIDTH / 2.0;
        // 線ごとの、枠の中と外の呼び方。
        let ways = [
            (1, 0.0, Line::Goal, Line::OuterGoal),
            (1, LENGTH, Line::FarGoal, Line::FarOuterGoal),
            (0, half, Line::Side, Line::Side),
            (0, -half, Line::Side, Line::Side),
        ];
        let first = ways.into_iter().filter_map(|(i, line, inside, beside)| {
            let t = self.reaches(i, line)?;
            Some((t, inside, beside))
        });
        let (t, inside, beside) = first.min_by(|a, b| a.0.total_cmp(&b.0))?;
        let point = self.at(t);
        let framed = point[0].abs() <= HALF_GOAL && point[2] <= GOAL_HEIGHT;
        let line = if framed { inside } else { beside };
        Some(Cross {
            at: self.from + t,
            point,
            line,
        })
    }

    /// 座標の `i` 番目が、初めて `line` になる時刻。
    fn reaches(&self, i: usize, line: f64) -> Option<f64> {
        let (a, b, c) = (self.a[i] / 2.0, self.v[i], self.p[i] - line);
        let times = if a.abs() < 1e-9 {
            [-c / b, f64::NAN]
        } else {
            let root = (b * b - 4.0 * a * c).sqrt();
            [(-b - root) / (2.0 * a), (-b + root) / (2.0 * a)]
        };
        let inside = times.into_iter().filter(|t| 0.0 < *t && *t <= self.long);
        inside.min_by(f64::total_cmp)
    }
}

fn dot(a: Point3, b: Point3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Point3, b: Point3) -> Point3 {
    from_fn(|i| {
        let (j, k) = ((i + 1) % 3, (i + 2) % 3);
        a[j] * b[k] - a[k] * b[j]
    })
}
