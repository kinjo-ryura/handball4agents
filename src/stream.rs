//! 動きを、少しずつ、切れ目なく続けて出す。見ている人が、いつでも次の動きを頼めるようにするため。
//!
//! 体の形は少し先まで見て決まるので、点の動きを先へ進めておき、もう変わらない所までを出す。

use crate::dots::{Floor, Now, Order};
use crate::play;
use crate::play::{Point3, Sign, Signal};
use crate::pose::{Frame, Joints, Motion};
use crate::scene::Team;
use crate::steps::Feet;
use std::collections::VecDeque;

/// 1 秒のコマ数。
pub const RATE: f64 = 25.0;
/// 体の形が決まるのは、点の動きの終わりより、これだけ前まで（秒）。投げる相手を選ぶのが、いちばん早い。
const AHEAD: f64 = 1.6;
/// 続きを出すとき、前へさかのぼって計算し直す長さ（秒）。
const BACK: f64 = 3.0;
/// 計算し直して残ったずれを、ならして消す長さ（コマ）。
const EVEN: u64 = 8;
/// 頼み直せるように覚えておく、出したコマの長さ（秒）。
const KEEP: f64 = 1.0;
/// ボールは急に向きを変えるので、選手の何倍細かく出すか。
const BALL: u64 = 2;

/// 始めに出すコマ。
const FIRST: u64 = (BACK * RATE) as u64;

#[derive(Clone)]
pub struct Stream {
    floor: Floor,
    /// 次に出すコマ。
    next: u64,
    /// 前に出したときの、点の動きの始まりと、足。
    feet: Option<(f64, Feet)>,
    /// 出したコマ。最後が、`next` の 1 つ前。
    frames: VecDeque<Frame>,
    /// 頼み直すときに戻る、頼み終えるごとの点の動き。
    marks: VecDeque<Floor>,
    late: Option<Late>,
}

/// 前の動きが済むのを待ってから始まる動き。待つ間に戻ったら、頼み直す。
#[derive(Clone)]
struct Late {
    order: Order,
    asked: f64,
    began: f64,
}

/// 前に出した所の続き。
pub struct Part {
    /// 始めのコマの番号（`Stream` の始めから数えて 0 から）。
    pub first: u64,
    /// 点の動きの終わりでのこと。次に何を頼むかは、これで決める。出したコマの終わりより、`AHEAD` だけ先。
    pub ahead: Now,
    /// コマごとの、見えている動きのこと。
    pub shown: Vec<Now>,
    pub frames: Vec<Frame>,
    /// `RATE` の `BALL` 倍の細かさの、ボールの所。
    pub ball: Vec<Point3>,
    /// コマごとの、審判が示していること。
    pub calls: Vec<Option<Call>>,
}

/// あるコマで、審判が示していること。
#[derive(Clone, Copy)]
pub struct Call {
    pub signal: Signal,
    /// 示すことが起きてからの秒。
    pub since: f64,
    /// 笛が鳴っているか。
    pub blows: bool,
}

impl Part {
    /// `first` と `ahead`。続けて、コマごとに、全員（白、黒の背番号の順）の 15 の関節、その間のボールの所、`shown`。
    /// `Now` は、白が攻めているかと、決まった動きの途中かを 1 か 0 で、`aiming` を、無ければ 0 で。
    pub fn numbers(&self) -> Vec<f32> {
        let now = |now: &Now| {
            let [white, playing] = [now.attacker == Team::White, now.playing].map(usize::from);
            [white, playing, now.aiming.unwrap_or(0)].map(|n| n as f64)
        };
        let balls = self.ball.chunks(BALL as usize);
        let frames = self.frames.iter().zip(balls).zip(&self.shown);
        let frames = frames.flat_map(|((frame, ball), shown)| {
            let people = frame.people.values().flat_map(sent);
            let points = people.chain(ball.iter().copied()).flatten();
            points.chain(now(shown))
        });
        let head = [self.first as f64].into_iter().chain(now(&self.ahead));
        head.chain(frames).map(|v| v as f32).collect()
    }

    /// コマごとに、審判 2 人の 15 の関節と、反則の笛を吹いている審判の番号（1 から。いなければ 0）。
    /// `numbers` と分けてあるのは、審判を知らない古いページが、`numbers` をそのまま読めるように。
    /// 反則のほかの笛は `call_numbers` だけに入れる。古いページは、笛が鳴れば反則だと書くため。
    pub fn referee_numbers(&self) -> Vec<f32> {
        let frames = self.frames.iter().zip(&self.calls);
        let frames = frames.flat_map(|(frame, call)| {
            let points = frame.referees.iter().flat_map(sent).flatten();
            let foul = call.filter(|c| c.blows && c.signal.shows == Sign::FreeThrow);
            points.chain([foul.map_or(0.0, |c| (c.signal.referee + 1) as f64)])
        });
        frames.map(|v| v as f32).collect()
    }

    /// コマごとに、示している審判の番号（1 から。いなければ 0）・何を示しているか（1 から、フリースロー・得点・スローオフ・
    /// スローイン・ゴールキーパースロー・パッシブプレー）・笛が鳴っているか（1 か 0）・起きてからの秒。示していなければ、全部 0。
    pub fn call_numbers(&self) -> Vec<f32> {
        let call = |call: &Option<Call>| {
            call.map_or(
                [0.0; 4],
                |Call {
                     signal,
                     since,
                     blows,
                 }| {
                    let shows = match signal.shows {
                        Sign::FreeThrow => 1.0,
                        Sign::Goal => 2.0,
                        Sign::ThrowOff => 3.0,
                        Sign::ThrowIn => 4.0,
                        Sign::GoalkeeperThrow => 5.0,
                        Sign::PassivePlay => 6.0,
                    };
                    let by = (signal.referee + 1) as f32;
                    [by, shows, f32::from(blows), since as f32]
                },
            )
        };
        self.calls.iter().flat_map(call).collect()
    }

    /// コマごとに、パッシブプレーの予告合図が出ていれば、あと何本のパスを通せるかに 1 を足した数。出ていなければ 0。
    pub fn passive_numbers(&self) -> Vec<f32> {
        let left = |now: &Now| now.passes_left.map_or(0.0, |left| f32::from(left) + 1.0);
        self.shown.iter().map(left).collect()
    }

    /// コマごとに、今頼んだ動きが、すぐ始まるなら 0、打つ動きだけが間に合うなら 1（`Now::committed`）、どれも間に合わないなら 2（`Now::shooting` か `Now::spent`）。
    pub fn committed_numbers(&self) -> Vec<f32> {
        let late = |now: &Now| {
            if now.shooting || now.spent {
                2.0
            } else {
                f32::from(now.committed)
            }
        };
        self.shown.iter().map(late).collect()
    }
}

/// ページへ渡す 15 の関節。
fn sent(j: &Joints) -> [Point3; 15] {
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
}

impl Stream {
    /// パスを回している所から始める。
    pub fn new(mut floor: Floor) -> Result<Self, String> {
        floor.order(&Order::Circulate)?;
        floor.call_passive();
        let mut stream = Stream {
            floor,
            next: FIRST,
            feet: None,
            frames: VecDeque::new(),
            marks: VecDeque::new(),
            late: None,
        };
        stream.marks.push_back(stream.floor.mark());
        while stream.floor.now() < BACK + AHEAD {
            stream.floor.tick();
        }
        Ok(stream)
    }

    /// 始めから数えて `from` コマ目（0 から）より後を、出さなかったことにする。次の `more` は、そこから続ける。
    pub fn back(&mut self, from: u64) {
        let oldest = self.next - self.frames.len().saturating_sub(1) as u64;
        let to = (FIRST + from).clamp(oldest, self.next);
        let kept = self.frames.len() - (self.next - to) as usize;
        self.frames.truncate(kept);
        self.next = to;
        let at = to as f64 / RATE;
        let kept = self.marks.partition_point(|m| m.now() <= at);
        self.marks.truncate(kept.max(1));
        self.floor.back_to(self.marks[kept.max(1) - 1].clone(), at);
    }

    /// `orders` をして、`seconds` 秒より長い続きを出す。
    pub fn more(&mut self, orders: &[Order], seconds: f64) -> Result<Part, String> {
        let moves = |order: &Order| matches!(order, Order::Move { .. });
        let now = self.floor.now();
        let late = self.late.take_if(|late| now < late.began);
        let late = late.filter(|late| late.asked <= now && !orders.iter().any(moves));
        for order in orders.iter().chain(late.iter().map(|late| &late.order)) {
            let asked = self.floor.now();
            self.floor.order(order)?;
            if moves(order) {
                self.late = Some(Late {
                    order: order.clone(),
                    asked,
                    began: self.floor.now(),
                });
            }
        }
        let first = self.next;
        let shown = first as f64 / RATE;
        let old = |m: &Floor| m.now() < shown - KEEP;
        while self.marks.get(1).is_some_and(old) {
            self.marks.pop_front();
        }
        self.marks.push_back(self.floor.mark());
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
        if let Some(last) = self.frames.back() {
            let off = Off::new(last, &motion.at(time(self.next - 1, RATE)));
            for (n, frame) in (1..EVEN).zip(&mut frames) {
                off.add(frame, left(n as f64));
            }
            for (n, ball) in (0..EVEN * BALL).zip(&mut ball) {
                add(ball, off.ball, left(1.0 + n as f64 / BALL as f64));
            }
        }
        let call = |t: f64| {
            play.signals.iter().find_map(|signal| {
                let since = t - signal.at;
                let on = |[from, to]: [f64; 2]| (from..to).contains(&since);
                on(signal.shows.span()).then(|| Call {
                    signal: *signal,
                    since,
                    blows: signal.shows.blasts().iter().any(|blast| on(*blast)),
                })
            })
        };
        let calls = (self.next..end).map(|n| call(time(n, RATE))).collect();
        let shown = (self.next..end).map(|n| self.floor.at(n as f64 / RATE));
        let shown = shown.collect();
        let old = self.frames.len().saturating_sub((KEEP * RATE) as usize);
        self.frames.drain(..old);
        self.frames.extend(frames.iter().cloned());
        self.next = end;
        self.feet = Some((start, feet));
        Ok(Part {
            first: first - FIRST,
            ahead: self.floor.at(self.floor.now()),
            shown,
            frames,
            ball,
            calls,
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
    /// 選手、審判の順。
    bodies: Vec<Vec<Point3>>,
    ball: Point3,
}

impl Off {
    fn new(last: &Frame, again: &Frame) -> Self {
        let less = |a: Point3, b: Point3| std::array::from_fn(|k| a[k] - b[k]);
        let (mut last, mut again) = (last.clone(), again.clone());
        let ball = last.ball.zip(again.ball);
        let both = bodies(&mut last).zip(bodies(&mut again));
        let bodies = both.map(|(was, now)| {
            let both = points(was).into_iter().zip(points(now));
            both.map(|(a, b)| less(*a, *b)).collect()
        });
        Off {
            bodies: bodies.collect(),
            ball: ball.map_or([0.0; 3], |(a, b)| less(a, b)),
        }
    }

    fn add(&self, frame: &mut Frame, share: f64) {
        for (joints, off) in bodies(frame).zip(&self.bodies) {
            for (point, off) in points(joints).into_iter().zip(off) {
                add(point, *off, share);
            }
        }
        if let Some(ball) = &mut frame.ball {
            add(ball, self.ball, share);
        }
    }
}

fn bodies(frame: &mut Frame) -> impl Iterator<Item = &mut Joints> {
    frame.people.values_mut().chain(&mut frame.referees)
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
