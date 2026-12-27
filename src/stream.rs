//! 動きを、少しずつ、切れ目なく続けて出す。見ている人が、いつでも次の動きを頼めるようにするため。
//!
//! 体の形は少し先まで見て決まるので、点の動きを先へ進めておき、もう変わらない所までを出す。

use crate::dots::{Floor, Order};
use crate::play;
use crate::play::Point3;
use crate::pose::{Frame, Joints, Motion};
use crate::scene::Person;
use crate::steps::Feet;
use std::collections::BTreeMap;

/// 1 秒のコマ数。
pub const RATE: f64 = 25.0;
/// 体の形が決まるのは、点の動きの終わりより、これだけ前まで（秒）。投げる相手を選ぶのが、いちばん早い。
const AHEAD: f64 = 1.6;
/// 続きを出すとき、前へさかのぼって計算し直す長さ（秒）。
const BACK: f64 = 3.0;
/// 計算し直して残ったずれを、ならして消す長さ（コマ）。
const EVEN: u64 = 8;
/// ボールは急に向きを変えるので、選手の何倍細かく出すか。
const BALL: u64 = 2;

pub struct Stream {
    floor: Floor,
    /// 次に出すコマ。
    next: u64,
    /// 前に出したときの、点の動きの始まりと、足。
    feet: Option<(f64, Feet)>,
    last: Option<Frame>,
}

/// 前に出した所の続き。
pub struct Part {
    /// 決まった動きの途中か。
    pub playing: bool,
    pub frames: Vec<Frame>,
    /// `RATE` の `BALL` 倍の細かさの、ボールの所。
    pub ball: Vec<Point3>,
}

impl Part {
    /// 決まった動きの途中なら 1、でなければ 0。続けて、コマごとに、全員（白、黒の背番号の順）の 15 の関節と、その間のボールの所。
    pub fn numbers(&self) -> Vec<f32> {
        let joints = |j: &Joints| {
            [
                j.hip[0],
                j.hip[1],
                j.shoulder[0],
                j.shoulder[1],
                j.head,
                j.elbow[0],
                j.elbow[1],
                j.hand[0],
                j.hand[1],
                j.knee[0],
                j.knee[1],
                j.heel[0],
                j.heel[1],
                j.toe[0],
                j.toe[1],
            ]
        };
        let balls = self.ball.chunks(BALL as usize);
        let frames = self.frames.iter().zip(balls).flat_map(|(frame, ball)| {
            let people = frame.people.values().flat_map(joints);
            people.chain(ball.iter().copied()).flatten()
        });
        let playing = f64::from(u8::from(self.playing));
        let all = [playing].into_iter().chain(frames);
        all.map(|v| v as f32).collect()
    }
}

impl Stream {
    /// パスを回している所から始める。
    pub fn new(mut floor: Floor) -> Result<Self, String> {
        floor.order(&Order::Circulate)?;
        while floor.now() < BACK + AHEAD {
            floor.tick();
        }
        Ok(Stream {
            floor,
            next: (BACK * RATE) as u64,
            feet: None,
            last: None,
        })
    }

    /// `orders` をして、`seconds` 秒より長い続きを出す。
    pub fn more(&mut self, orders: &[Order], seconds: f64) -> Result<Part, String> {
        for order in orders {
            self.floor.order(order)?;
        }
        let shown = self.next as f64 / RATE;
        while self.floor.now() < shown + seconds + AHEAD || !self.floor.told() {
            self.floor.tick();
        }
        let (start, mut dots) = self.floor.since(shown - BACK)?;
        if let Some((was, feet)) = &self.feet {
            dots.before = Some(feet.before(shown - was, start - was));
        }
        let (made, feet) = dots.play_and_feet();
        let play = play::parse(&made.to_string())?;
        let motion = Motion::new(&play);
        let end = ((self.floor.now() - AHEAD) * RATE).floor() as u64;
        let time = |n: u64, rate: f64| n as f64 / rate - start;
        let mut frames: Vec<Frame> = (self.next..end).map(|n| motion.at(time(n, RATE))).collect();
        let mut ball = (self.next * BALL..end * BALL)
            .map(|n| motion.ball_at(time(n, RATE * BALL as f64)))
            .collect::<Option<Vec<_>>>()
            .ok_or("ボールがありません")?;
        if let Some(last) = &self.last {
            let off = Off::new(last, &motion.at(time(self.next - 1, RATE)));
            for (n, frame) in (1..EVEN).zip(&mut frames) {
                off.add(frame, left(n as f64));
            }
            for (n, ball) in (0..EVEN * BALL).zip(&mut ball) {
                add(ball, off.ball, left(1.0 + n as f64 / BALL as f64));
            }
        }
        self.last = frames.last().cloned().or(self.last.take());
        self.next = end;
        self.feet = Some((start, feet));
        Ok(Part {
            playing: self.floor.playing(),
            frames,
            ball,
        })
    }
}

/// つなぎ目から `n` コマ後に、ずれを残す割合。
fn left(n: f64) -> f64 {
    let s = (n / EVEN as f64).min(1.0);
    1.0 - s * s * (3.0 - 2.0 * s)
}

/// 最後に出したコマの、同じ時刻を計算し直したものからのずれ。
struct Off {
    people: BTreeMap<Person, Vec<Point3>>,
    ball: Point3,
}

impl Off {
    fn new(last: &Frame, again: &Frame) -> Self {
        let less = |a: Point3, b: Point3| std::array::from_fn(|k| a[k] - b[k]);
        let people = last.people.iter().map(|(who, was)| {
            let (mut was, mut now) = (was.clone(), again.people[who].clone());
            let both = points(&mut was).into_iter().zip(points(&mut now));
            (*who, both.map(|(a, b)| less(*a, *b)).collect())
        });
        let ball = last.ball.zip(again.ball);
        Off {
            people: people.collect(),
            ball: ball.map_or([0.0; 3], |(a, b)| less(a, b)),
        }
    }

    fn add(&self, frame: &mut Frame, share: f64) {
        for (who, joints) in &mut frame.people {
            for (point, off) in points(joints).into_iter().zip(&self.people[who]) {
                add(point, *off, share);
            }
        }
        if let Some(ball) = &mut frame.ball {
            add(ball, self.ball, share);
        }
    }
}

fn add(point: &mut Point3, off: Point3, share: f64) {
    for (v, off) in point.iter_mut().zip(off) {
        *v += share * off;
    }
}

fn points(j: &mut Joints) -> Vec<&mut Point3> {
    let pairs = [
        &mut j.shoulder,
        &mut j.elbow,
        &mut j.hand,
        &mut j.hip,
        &mut j.knee,
        &mut j.ankle,
        &mut j.heel,
        &mut j.toe,
    ];
    let one = [&mut j.head, &mut j.neck, &mut j.hips];
    one.into_iter().chain(pairs.into_iter().flatten()).collect()
}
