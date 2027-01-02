//! シュートが終わってから、次に攻める側がボールを持つまで。入ったなら、キーパーが拾って中央へ出し、笛の後にスローオフをする。
//! キーパーが止めたか外れたなら、キーパーが拾って、上がっていく味方へ出す。
//! 前の守りに当たったなら、行き先は loose.rs が決める。誰かが拾えば、競技は止まらない。線を越えれば、打った側のスローインから。
//! 打った側が守るゴールラインを越えれば、攻守は入れ替わらずに、打った側のキーパーが拾って投げるか、スローオフをする。
//! 守りがつかんで止めたなら、打った側のフリースローから。
//! 打たずに攻め続けて笛が鳴ったなら、持っていた人が床へ落としたボールを、守っていた側が拾って、そこからフリースロー。
//! 守っていた側が拾うなら、シュートが終わった瞬間に攻守が入れ替わるので、ここでの攻めは、いつも拾う側。秒数の出どころは docs/formation.md。

use super::attack::{Attack, How, IN_REACH, PASS, THROW};
use super::defense::Duty;
use super::keeper::Keeper;
use super::loose::{CLEAR, Loose, Then, beside, chase, inside, outside};
use super::place::{CENTRE, FEET, Point, ahead, between, flip, heading, is_pivot, mix, out};
use super::referees::Referees;
use super::squad::{CROSS, Pace, Rush};
use crate::court::{FREE_THROW, GOAL_AREA, HALF_GOAL, LENGTH, THROW_OFF_AREA, WIDTH};
use crate::formation::PEOPLE;
use crate::gait::PASS_OPEN;
use crate::play::{BALL_RADIUS, GRAVITY, PUT_DOWN, Point3};
use crate::rebound::{Line, Path};

/// シュートが終わってから、守っていた側と、落ちたボールを拾う人が動き出すまで（秒）。走り出す時刻の実測から。
pub const NOTICE: f64 = 0.5;
/// 入れられた側が、中央へ上がる走り方。一番速いときの速さと、速くなり方の実測から。緩め方は仮の値。
pub const CLIMB: Pace = Pace {
    top: 4.5,
    speed_up: 2.5,
    ease: 3.0,
};
/// 転がったボールが止まる所の、ゴールラインから後ろへの長さと、拾う人が立つ所の、前への長さ（m。実測の中央値）。
pub const BEHIND: f64 = 0.12;
pub const REACH: f64 = 0.42;
/// キーパーの体に当たったボールが、コートの側へ跳ね返って止まるまでの長さ（m）と、時間（秒）。仮の値。
const REBOUND: f64 = 0.5;
const ROLL: f64 = 0.4;
/// 胸の前で持っていたボールの高さ（m。仮の値）。
const HELD_HIGH: f64 = 1.2;
/// キーパーが拾いに行く走り方と、拾えた近さ（m）。仮の値。
const FETCH: Pace = Pace {
    top: 2.0,
    speed_up: 5.0,
    ease: 2.0,
};
pub const NEAR: f64 = 0.03;
/// 拾ってから投げるまで（秒）と、投げる所のゴールラインからの長さ（m）。どちらも実測の中央値。
const KEPT: f64 = 1.1;
const THROW_FROM: f64 = 1.0;
/// スローオフを投げる人が立つ所の、センターラインから手前への長さ（m。仮の値）。足は、円に入っていればよい（10:3）。
const INSIDE: f64 = 0.4;
/// 投げる人の体の中心から、腕を引いたときのボールまでの長さ（m）。笛には、ボールも円の中にあることが要る（10:3）。
const HELD_OUT: f64 = 1.3;
/// 笛までに、ほかの 5 人が並ぶ所の、センターラインから手前への長さ（m）。足が線を越えない。
const LINE_UP: f64 = 0.7;
const ABOUT: f64 = 0.1;
/// 受けてから笛まで（秒。仮の値）。笛が鳴ってから、投げる構えに入る。
const WHISTLE: f64 = 0.2;
/// スローオフのパスの速さ（m/秒）。近い味方へ軽く出す（実測の中央値は 3.0 m を 0.5 秒）。
const SOFT: f64 = 6.0;
/// ゴールの上を越えたボールが止まる所の、ゴールの中央から横への長さ（m。仮の値）。
const BESIDE_GOAL: f64 = HALF_GOAL + 0.7;
/// スローインを投げる人の体の中心の、サイドラインから外への長さと、角で投げるときの、ゴールラインから前への長さ（m。仮の値）。
/// 片足がサイドラインを踏む（11:4）。
const ON_LINE: f64 = 0.1;
const CORNER: f64 = 0.2;
/// スローインを投げる人から、相手が離れる長さと、これより離れれば投げる長さ（m）。足の間で 3 m 要る（11:5）。
const AWAY: f64 = 4.0;
const AWAY_ENOUGH: f64 = 3.7;
/// フリースローまでの歩き方。速さは実測の中央値。速くなり方と緩め方は仮の値。
pub const STROLL: Pace = Pace {
    top: 1.0,
    speed_up: 2.5,
    ease: 1.0,
};
/// つかまれた人が渡したボールを、投げる人が受けるときの、2 人の間（m。実測の中央値）。
const TOSS: f64 = 2.2;
/// 投げる人の体の中心が、フリースローラインから外へ離れる長さ（m）。止まって投げるので、足が線を踏まない。
const OUTSIDE: f64 = 0.4;
/// フリースローを投げる所から、相手が離れる長さ（m）。足の間で 3 m 要る（13:8）。
pub const BACK: f64 = 3.5;
/// 並び終えたとみなす、行き先までの長さ（m。仮の値）。
const SET: f64 = 0.2;

#[derive(Clone)]
pub struct Restart {
    pub stage: Stage,
    /// その段に入ってからの秒数。
    pub since: f64,
    pub ball: Point,
    /// ボールの高さ。誰も持っていない間だけ、正しい。
    pub high: f64,
    whistled: Option<f64>,
    /// 入って、スローオフから始まるか。
    throw_off: bool,
    fall: Fall,
    /// 拾う人が立つ所と、そこで拾うときの速さ。
    stand: Point,
    pace: f64,
    /// 拾うのがキーパーでないなら、その人。
    pub runner: Option<usize>,
    /// 打った側が拾って、攻め直すか。
    again: bool,
    /// スローインかフリースローなら、投げる所。
    spot: Option<Point>,
    free_throw: bool,
    /// フリースローの笛を吹いた審判。`Referees` の順。
    called: usize,
}

/// 誰も持っていないボールの道。
#[derive(Clone)]
enum Fall {
    /// 当たった所から、止まる所へ転がる。
    Roll([Point; 2]),
    /// 守りに当たって跳ね返り、`until` 秒後に拾われるか、線を越えて、`rest` に落ちて止まる。
    Off {
        path: Path,
        until: f64,
        rest: Option<Point>,
        /// 攻守が入れ替わって、反対のゴールから見るか。
        turned: bool,
    },
    /// 持っていた人の手から、真下へ落ちる。
    Drop(Point),
}

impl Fall {
    fn at(&self, since: f64) -> Point3 {
        let (path, until, rest, turned) = match self {
            Fall::Roll([from, to]) => {
                let [x, y] = mix(*from, *to, (since / ROLL).min(1.0));
                return [x, y, BALL_RADIUS];
            }
            Fall::Drop([x, y]) => return [*x, *y, BALL_RADIUS],
            Fall::Off {
                path,
                until,
                rest,
                turned,
            } => (path, *until, *rest, *turned),
        };
        let [x, y, z] = path.at(since.min(until));
        let ([x, y], z) = match rest {
            Some(rest) if since > until => {
                let s = ((since - until) / drop_time(z)).min(1.0);
                (mix([x, y], rest, s), z + s * s * (BALL_RADIUS - z))
            }
            _ => ([x, y], z),
        };
        let [x, y] = if turned { flip([x, y]) } else { [x, y] };
        [x, y, z]
    }

    /// 線を越えて、競技が止まるか。
    fn goes_out(&self) -> bool {
        matches!(self, Fall::Off { rest: Some(_), .. })
    }

    /// 拾えるようになる時刻。
    fn ready(&self) -> f64 {
        match self {
            Fall::Roll([from, to]) if from == to => 0.0,
            Fall::Roll(_) => ROLL,
            Fall::Drop(_) => PUT_DOWN + drop_time(HELD_HIGH),
            Fall::Off {
                path, until, rest, ..
            } => until + rest.map_or(0.0, |_| drop_time(path.at(*until)[2])),
        }
    }
}

/// 高さ `z` で線を越えたボールが、床に落ちて止まるまでの時間（秒）。
fn drop_time(z: f64) -> f64 {
    (2.0 * (z - BALL_RADIUS).max(0.0) / GRAVITY)
        .sqrt()
        .max(ROLL)
}

#[derive(Debug, Clone, Copy)]
pub enum Stage {
    /// 転がっている。
    Loose,
    /// キーパーが持っている。
    Kept,
    /// スローオフを投げる人へ飛んでいる。
    ToCentre(Flight),
    /// 投げる人が持っている。
    Centre,
    /// つかまれた人が持っている。
    Stopped,
    /// フリースローを投げる人へ飛んでいる。
    ToThrower(Flight),
    /// スローインかフリースローを投げる人が、投げる所まで運んでいる。
    Carried,
    /// その人が、投げる所で構えている。
    OnSpot,
    /// 始めのスローが飛んでいる。
    Thrown(Flight),
    /// 味方が受けたか、キーパーでない人が拾った。ここから先は attack.rs が動かす。
    Taken,
}

#[derive(Debug, Clone, Copy)]
pub struct Flight {
    from: Point,
    to: Point,
    time: f64,
}

/// スローオフを投げるのは、中央に一番近い人。
pub fn thrower(six: &[Point; PEOPLE]) -> usize {
    nearest(CENTRE, six, None)
}

/// 線を越えたボールが止まる所と、スローインになるなら、投げる人の体の中心が立つ所。打った側から見て。
fn crossed(line: Line, [x, y, _]: Point3) -> (Point, Option<Point>) {
    let half = WIDTH / 2.0;
    let on_line = (half + ON_LINE).copysign(x);
    let beside = x.abs().max(BESIDE_GOAL).copysign(x);
    match line {
        Line::Side => (
            [(half + BEHIND).copysign(x), y],
            Some([on_line, y.max(CORNER)]),
        ),
        Line::Goal | Line::OuterGoal => ([beside, -BEHIND], Some([on_line, CORNER])),
        Line::FarGoal => ([x, LENGTH + BEHIND], None),
        Line::FarOuterGoal => ([beside, LENGTH + BEHIND], None),
    }
}

impl Restart {
    /// 前の守りに当たって、打った側が拾うか、線を越えて打った側のスローになる。守っていた側が拾うなら無い。
    /// `since` は、当たってからの秒数で、`shooters` は今いる所。
    pub fn again(loose: &Loose, since: f64, shooters: &[Point; PEOPLE]) -> Option<Self> {
        let (stand, pace, runner, rest, spot) = match loose.then {
            Then::Taken {
                who,
                again: true,
                stand,
                pace,
            } => (stand, pace, Some(who), None, None),
            Then::Kept { again: true, stand } => (stand, 0.0, None, None, None),
            Then::Cross(line) => {
                let (rest, spot) = crossed(line, loose.met.path.at(loose.until));
                let by = spot.map(|spot| nearest(spot, shooters, None));
                let stand = match by {
                    Some(by) => beside(rest, shooters[by]),
                    None => [rest[0], LENGTH - REACH],
                };
                (stand, 0.0, by, Some(rest), spot)
            }
            _ => return None,
        };
        let fall = Fall::Off {
            path: loose.met.path.clone(),
            until: loose.until,
            rest,
            turned: false,
        };
        Some(Restart {
            throw_off: loose.then == Then::Cross(Line::FarGoal),
            again: true,
            pace,
            since,
            spot,
            ..Restart::falling(fall, stand, runner)
        })
    }

    /// 前の守りに当たって、守っていた側が拾う。`becomes` は、守る人ごとの、攻めのときの人。
    pub fn lost(loose: &Loose, since: f64, becomes: [usize; PEOPLE]) -> Self {
        let (stand, pace, runner) = match loose.then {
            Then::Taken {
                who, stand, pace, ..
            } => (stand, pace, Some(becomes[who])),
            Then::Kept { stand, .. } => (stand, 0.0, None),
            Then::Cross(_) | Then::Save(_) => unreachable!("打った側のものか、シュートが続く"),
        };
        let fall = Fall::Off {
            path: loose.met.path.clone(),
            until: loose.until,
            rest: None,
            turned: true,
        };
        Restart {
            pace,
            since,
            ..Restart::falling(fall, flip(stand), runner)
        }
    }

    /// 入ったか、外れたか、キーパーに当たって、キーパーが拾う。`point` は、打った側から見た、終わった所。
    /// ほかの所は、入れ替わった後の側から見る。
    pub fn new(how: How, [x, y, _]: Point3, keeper: &Keeper) -> Self {
        if matches!(how, How::Goal | How::Out) {
            let [x, _] = flip([x, y]);
            let fall = Fall::Roll([[x, LENGTH + BEHIND]; 2]);
            return Restart {
                throw_off: how == How::Goal,
                ..Restart::falling(fall, [x, LENGTH - REACH], None)
            };
        }
        // 止めた人は、当たった後も進む。ボールがその分だけ先へ落ちないと、体がボールを通り抜ける。
        let (hit, rest) = (flip([x, y]), keeper.settles());
        let stops = [0, 1].map(|i| hit[i] + rest[i] - keeper.at[i]);
        let roll = [hit, [stops[0], stops[1] - REBOUND]];
        Restart::falling(Fall::Roll(roll), beside(roll[1], rest), None)
    }

    /// 守りが `on` をつかんで止めた。攻めは、もう並びの所へ向かっている。
    pub fn free_throw(attack: &Attack, on: usize, referees: &Referees) -> Self {
        let (six, at) = (&attack.squad.shown, &attack.squad.at);
        let spot = outside(six[on], FREE_THROW + OUTSIDE);
        let by = nearest_but(spot, six, |w| w == on || is_pivot(at[w]));
        Restart {
            stage: Stage::Stopped,
            spot: Some(spot),
            free_throw: true,
            called: referees.nearer(spot),
            ..Restart::falling(Fall::Roll([six[on]; 2]), six[on], Some(by))
        }
    }

    /// パッシブプレーの笛が鳴って、落ちたボールを、守っていた側が拾い、そこからフリースローをする。競技が止まっても、笛を待たない（13:1a）。
    /// `ball` は落ちる所。6 人とも、入れ替わった後の側から見た、今いる所。
    pub fn passive(ball: Point, six: &[Point; PEOPLE]) -> Self {
        let by = nearest(ball, six, None);
        let stand = beside(ball, six[by]);
        Restart {
            spot: Some(stand),
            ..Restart::falling(Fall::Drop(ball), stand, Some(by))
        }
    }

    fn falling(fall: Fall, stand: Point, runner: Option<usize>) -> Self {
        let [x, y, high] = fall.at(0.0);
        Restart {
            stage: Stage::Loose,
            since: 0.0,
            ball: [x, y],
            high,
            whistled: None,
            throw_off: false,
            fall,
            stand,
            pace: 0.0,
            runner,
            again: false,
            spot: None,
            free_throw: false,
            called: 0,
        }
    }

    /// 投げるまで、守りがすること。
    pub fn duty(&self) -> Duty {
        match self.spot {
            _ if matches!(self.stage, Stage::Thrown(_) | Stage::Taken) => Duty::Guard,
            _ if self.dead() => Duty::KeepOut,
            Some(spot) if self.free_throw => Duty::StepBack(spot),
            Some(spot) if self.landed() => Duty::GiveWay(spot),
            _ => Duty::Guard,
        }
    }

    /// フリースローを投げる人が構えるまでの、投げる所と、笛を吹いた審判。
    pub fn awaited(&self) -> Option<(Point, usize)> {
        let waits = matches!(
            self.stage,
            Stage::Stopped | Stage::ToThrower(_) | Stage::Carried
        );
        let spot = self.spot.filter(|_| self.free_throw && waits);
        spot.map(|spot| (spot, self.called))
    }

    /// 落ちたボールに、守りがまだ気づいていないか。攻守が入れ替わるときは、入れ替わった後の走り方が待つ。
    pub fn unnoticed(&self) -> bool {
        self.again && matches!(self.stage, Stage::Loose) && self.since < NOTICE
    }

    /// 始めのスローが飛んでいるか。
    pub fn thrown(&self) -> bool {
        matches!(self.stage, Stage::Thrown(_))
    }

    /// 打った側が、線を越えて止まったボールから始めるか。
    pub fn out(&self) -> bool {
        self.fall.goes_out()
    }

    /// 打った側が、線を越えたか、自分のゴールエリアでキーパーが持って、止まったボールから始めるか（12:1）。
    pub fn stops(&self) -> bool {
        self.fall.goes_out() || out(flip(self.stand)) < GOAL_AREA
    }

    /// 入って、スローオフから始まるか。
    pub fn scored(&self) -> bool {
        self.throw_off
    }

    /// 笛が鳴ったか。
    pub fn whistled(&self) -> bool {
        self.whistled.is_some()
    }

    /// 誰も持っていないボールが、行き着いた後か。
    fn landed(&self) -> bool {
        self.since >= self.fall.ready() || !matches!(self.stage, Stage::Loose)
    }

    /// 得点の後、スローオフがまだで、競技が止まっているか。跳ね返ったボールが転がっている間は、まだ入っていない。
    pub fn dead(&self) -> bool {
        self.throw_off && self.landed() && !matches!(self.stage, Stage::Thrown(_) | Stage::Taken)
    }

    /// キーパーが、競技の止まらないまま持っているか。
    pub fn kept_live(&self) -> bool {
        self.again && matches!(self.stage, Stage::Kept) && !self.stops()
    }

    pub fn taken(&self) -> bool {
        matches!(self.stage, Stage::Taken)
    }

    /// `foes` は、守る人が今いる所。
    pub fn step(
        &mut self,
        dt: f64,
        attack: &mut Attack,
        keeper: &mut Keeper,
        foes: &[Point; PEOPLE],
    ) {
        // 上がる間に並びを選び直したら、着く所だけが替わる。
        attack.squad.run(dt);
        attack.wind(dt);
        self.run(dt, attack);
        self.keep(dt, keeper);
        let rolled = !self.landed();
        self.since += dt;
        if rolled && self.dead() {
            attack.hand_to(thrower(&attack.squad.shown));
        }
        let next = match self.stage {
            Stage::Loose if self.since < self.fall.ready() => None,
            Stage::Loose => match (self.runner, &self.fall) {
                (Some(w), _) if self.spot.is_some() => {
                    let there = between(attack.squad.shown[w], self.stand) < NEAR;
                    there.then_some(Stage::Carried)
                }
                (Some(_), _) => Some(Stage::Taken),
                (None, Fall::Off { rest: None, .. }) => Some(Stage::Kept),
                (None, _) => keeper.picks(self.stand).then_some(Stage::Kept),
            },
            Stage::Stopped => {
                let to = self.runner.expect("投げる人は決まっている");
                let six = attack.squad.shown;
                // 構えて、届くまでの間も、投げる人は歩いてくる。
                let coming = STROLL.top * (PASS_OPEN + TOSS / SOFT);
                let far = between(six[attack.holder], six[to]);
                let near = far < TOSS + coming || self.on_spot(six[to]);
                if attack.throw.is_none() && self.since >= THROW - PASS_OPEN && near {
                    attack.wind_up(to);
                }
                let from = six[attack.holder];
                let flight = attack.release().map(|to| {
                    attack.hand_to(to);
                    self.meet(attack, to, from, SOFT)
                });
                flight.map(Stage::ToThrower)
            }
            Stage::ToThrower(flight) => (self.since >= flight.time).then_some(Stage::Carried),
            Stage::Carried => {
                let there = self.on_spot(attack.squad.shown[attack.holder]);
                there.then_some(Stage::OnSpot)
            }
            Stage::OnSpot => {
                let (by, six) = (attack.holder, attack.squad.shown);
                let clear = if self.free_throw {
                    self.lined_up(attack, foes)
                } else {
                    foes.iter().all(|f| between(*f, six[by]) >= AWAY_ENOUGH)
                };
                if attack.throw.is_none() && self.since >= THROW - PASS_OPEN && clear {
                    let out = |w| {
                        // コートの中から投げるときは、すぐ隣に味方がいることがある。
                        let inside = self.free_throw || matches!(self.fall, Fall::Drop(_));
                        let close = inside && between(six[w], six[by]) < IN_REACH;
                        w == by || close || is_pivot(attack.squad.at[w])
                    };
                    attack.wind_up(nearest_but(six[by], &six, out));
                }
                let speed = if self.free_throw { SOFT } else { PASS };
                self.throw(attack, six[by], speed)
            }
            Stage::Kept if self.throw_off => (self.since >= KEPT).then(|| {
                let w = attack.holder;
                Stage::ToCentre(self.meet(attack, w, keeper.at, PASS))
            }),
            Stage::Kept => {
                // ゴールキーパースローは、ゴールエリアの中から投げる（12:2）。
                let ready = self.kept_live() || out(flip(keeper.at)) <= GOAL_AREA - CLEAR + NEAR;
                if attack.throw.is_none() && self.since >= KEPT - PASS_OPEN && ready {
                    attack.wind_up(nearest(keeper.at, &attack.squad.shown, None));
                }
                self.throw(attack, keeper.at, PASS)
            }
            Stage::ToCentre(flight) => (self.since >= flight.time).then_some(Stage::Centre),
            Stage::Centre => self.throw_off(attack),
            Stage::Thrown(flight) => (self.since >= flight.time).then_some(Stage::Taken),
            Stage::Taken => None,
        };
        if let Some(next) = next {
            (self.stage, self.since) = (next, 0.0);
        }
        let holder = attack.squad.shown[attack.holder];
        self.ball = match self.stage {
            Stage::Loose => {
                let [x, y, high] = self.fall.at(self.since);
                self.high = high;
                [x, y]
            }
            Stage::Kept => keeper.at,
            Stage::Centre | Stage::Stopped | Stage::Carried | Stage::OnSpot | Stage::Taken => {
                holder
            }
            Stage::ToCentre(f) | Stage::ToThrower(f) | Stage::Thrown(f) => {
                mix(f.from, f.to, self.since / f.time)
            }
        };
    }

    fn on_spot(&self, p: Point) -> bool {
        self.spot.is_some_and(|spot| between(p, spot) < NEAR)
    }

    /// フリースローの前に、味方が並び直し、相手が離れたか。
    fn lined_up(&self, attack: &Attack, foes: &[Point; PEOPLE]) -> bool {
        let Some(spot) = self.spot else { return false };
        let away =
            |f: &Point| between(*f, spot) >= BACK - SET || out(*f) <= GOAL_AREA + CLEAR + SET;
        let there = |w| between(attack.squad.shown[w], self.goal(attack, w).0) < SET;
        foes.iter().all(away) && (0..PEOPLE).all(there)
    }

    /// 構え終えていれば、構えた相手へ、`from` から `speed` で投げる。
    fn throw(&self, attack: &mut Attack, from: Point, speed: f64) -> Option<Stage> {
        let to = attack.release()?;
        attack.hand_to(to);
        Some(Stage::Thrown(self.meet(attack, to, from, speed)))
    }

    /// 投げる人が円に入り、味方が自分の側にいれば笛が鳴り、一番近い味方へ投げる。
    fn throw_off(&mut self, attack: &mut Attack) -> Option<Stage> {
        let (six, by) = (attack.squad.shown, attack.holder);
        let inside = between(six[by], CENTRE) <= THROW_OFF_AREA - HELD_OUT;
        let behind = |w: usize| w == by || six[w][1] >= CENTRE[1] + LINE_UP - ABOUT;
        if inside && self.since >= WHISTLE && (0..PEOPLE).all(behind) {
            self.whistled.get_or_insert(self.since);
        }
        if attack.throw.is_none() && self.whistled() && self.since >= THROW - PASS_OPEN {
            attack.wind_up(nearest(six[by], &six, Some(by)));
        }
        self.throw(attack, six[by], SOFT)
    }

    /// 受ける人が着く所へ、`speed` で投げる。
    fn meet(&self, attack: &Attack, to: usize, from: Point, speed: f64) -> Flight {
        const TICK: f64 = 1.0 / 60.0;
        let (goal, pace) = self.goal(attack, to);
        let (mut at, mut rush) = (attack.squad.shown[to], attack.squad.rush[to]);
        let mut time = TICK;
        while between(from, at) > speed * time {
            let (dir, long) = (heading(at, goal), between(at, goal));
            rush.on(&mut at, dir, long, pace, TICK);
            time += TICK;
        }
        Flight { from, to: at, time }
    }

    fn run(&self, dt: f64, attack: &mut Attack) {
        for w in 0..PEOPLE {
            let (goal, pace) = self.goal(attack, w);
            let squad = &mut attack.squad;
            let (at, rush) = (&mut squad.shown[w], &mut squad.rush[w]);
            if matches!(self.stage, Stage::Loose) {
                // 線を越えて競技が止まれば、ゴールエリアを通って拾いに行ける。
                let live = !self.fall.goes_out() || !self.landed();
                let pace = if self.runner == Some(w) {
                    self.pace
                } else {
                    0.0
                };
                if self.again && live {
                    chase(at, rush, goal, pace, self.since, dt);
                    continue;
                }
                if self.runner == Some(w) && !self.again {
                    // ゴールエリアは、打った側から見たほうにある。
                    let (mut from, mut back) = (flip(*at), rush.flipped());
                    chase(&mut from, &mut back, flip(goal), pace, self.since, dt);
                    (*at, *rush) = (flip(from), back.flipped());
                    continue;
                }
            }
            let (dir, long) = (heading(*at, goal), between(*at, goal));
            rush.on(at, dir, long, pace, dt);
        }
    }

    /// 攻めの人が向かう所。投げるまでは、並びの横の所のままセンターラインの手前に並び、投げたら並びへ走る。
    fn goal(&self, attack: &Attack, w: usize) -> (Point, Pace) {
        let y = CENTRE[1];
        if self.runner == Some(w) {
            match (self.stage, self.spot) {
                (Stage::Loose, _) => return (self.stand, CLIMB),
                (Stage::Carried | Stage::OnSpot, Some(spot)) if !self.free_throw => {
                    return (spot, CLIMB);
                }
                _ => {}
            }
        }
        if let (true, Some(spot)) = (self.free_throw, self.spot) {
            let at = attack.squad.at[w];
            return match self.stage {
                Stage::Thrown(_) | Stage::Taken => (at, CROSS),
                _ if self.runner == Some(w) => (spot, STROLL),
                Stage::Stopped if w == attack.holder => (attack.squad.shown[w], STROLL),
                _ => (behind_line(at), STROLL),
            };
        }
        if !self.dead() {
            return (attack.squad.at[w], CROSS);
        }
        // 円の中には、投げる人だけが入る。
        let most = THROW_OFF_AREA + FEET;
        let x = attack.squad.at[w][0];
        let x = if x.abs() < most {
            most.copysign(if x == 0.0 {
                attack.squad.shown[w][0]
            } else {
                x
            })
        } else {
            x
        };
        let goal = if w == attack.holder {
            [0.0, y + INSIDE]
        } else {
            [x, y + LINE_UP]
        };
        (goal, CLIMB)
    }

    fn keep(&self, dt: f64, keeper: &mut Keeper) {
        match self.stage {
            Stage::Loose if self.runner.is_none() => {
                let hurries = matches!(self.fall, Fall::Off { .. });
                let pace = if hurries { CLIMB } else { FETCH };
                keeper.run(self.stand, pace, dt);
            }
            Stage::Kept => {
                let [x, y] = keeper.at;
                let mut to = [x, y.min(LENGTH - THROW_FROM)];
                if !self.kept_live() {
                    to = flip(inside(flip(to), GOAL_AREA - CLEAR));
                }
                keeper.run(to, FETCH, dt);
            }
            _ => keeper.go(super::keeper::behind_attack(), dt),
        }
    }
}

/// フリースローを待つ所。味方は、投げるまで、フリースローラインの外にいる（13:7）。
fn behind_line(p: Point) -> Point {
    let far = FREE_THROW + FEET;
    let [x, y] = outside(p, far);
    let most = WIDTH / 2.0 - CLEAR;
    if x.abs() <= most {
        return [x, y];
    }
    let beside = most - HALF_GOAL;
    [
        most.copysign(x),
        y.max((far * far - beside * beside).sqrt()),
    ]
}

/// スローインを投げる人から離れた、`p` にいる人の行き先。ゴールエリアには入らず、縁に沿って離れる。
pub fn give_way(p: Point, spot: Point) -> Point {
    if between(p, spot) >= AWAY {
        return p;
    }
    let (back, least) = (ahead(spot, heading(spot, p), AWAY), GOAL_AREA + CLEAR);
    if out(back) >= least {
        return back;
    }
    // 投げる人から AWAY の円と、柱から least の円が交わる所のうち、コートの中の側。
    let post = [HALF_GOAL.copysign(spot[0]), 0.0];
    let (dir, far) = (heading(post, spot), between(post, spot));
    let along = (far * far + least * least - AWAY * AWAY) / (2.0 * far);
    let aside = (least * least - along * along).max(0.0).sqrt();
    let [x, y] = ahead(post, dir, along);
    let side = aside.copysign(dir[0]);
    [x - dir[1] * side, y + dir[0] * side]
}

fn nearest(p: Point, six: &[Point; PEOPLE], but: Option<usize>) -> usize {
    nearest_but(p, six, |w| Some(w) == but)
}

fn nearest_but(p: Point, six: &[Point; PEOPLE], but: impl Fn(usize) -> bool) -> usize {
    let near = |a: &usize, b: &usize| between(p, six[*a]).total_cmp(&between(p, six[*b]));
    let others = (0..PEOPLE).filter(|w| !but(*w));
    others.min_by(near).expect("6 人いる")
}

/// 守っていた側は、シュートが終わったのを見てから動き出す。
pub fn seen() -> Rush {
    Rush {
        wait: NOTICE,
        ..Rush::default()
    }
}
