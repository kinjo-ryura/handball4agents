//! プレーから場面を取り出して裁く。決まりは docs/play.md の「場面を取り出して裁く」。

use serde::Serialize;
use std::cell::OnceCell;
use std::collections::BTreeMap;

use crate::court::Point;
use crate::engine::judge_until_stop;
use crate::play::{Contact, Kind, Play, Target, Throw};
use crate::pose::{Motion, heels};
use crate::ruling::Outcome;
use crate::scene::{Event, Fault, Feet, Person, Phase, Scene, State};

/// 笛から、これより長くかけて投げると違反になる（秒。15:5）。
const THROW_WITHIN: f64 = 3.0;

/// プレーの時刻のついた出来事。
#[derive(Debug, Clone, Serialize)]
pub struct TimedEvent {
    /// 判定と問いが、この出来事を指す名前（`e<番号>`）。
    pub key: String,
    pub at: f64,
    #[serde(flatten)]
    pub event: Event,
}

#[derive(Debug, Clone, Serialize)]
pub struct Judged {
    /// 裁いた出来事。競技が止まって再開しないか、判断が足りなければ、そこまで。
    pub events: Vec<TimedEvent>,
    #[serde(flatten)]
    pub outcome: Outcome,
}

pub fn judge(play: &Play) -> Result<Judged, String> {
    judge_events(play, events(play))
}

/// `play` から取り出してある出来事を裁く。出来事は判断によらないので、判断を足して裁き直すときに使い回せる。
pub fn judge_events(play: &Play, mut events: Vec<TimedEvent>) -> Result<Judged, String> {
    let scene = Scene {
        state: start(play)?,
        events: events.iter().map(|e| e.event.clone()).collect(),
        judgments: play.judgments.clone(),
    };
    let (outcome, read) = judge_until_stop(&scene)?;
    events.truncate(read);
    Ok(Judged { events, outcome })
}

/// 始まりの状態。最初から床に着いている足を、位置にする。
pub fn start(play: &Play) -> Result<State, String> {
    let mut state = play.state.clone();
    let positions = &mut state.positions;
    if !positions.players.is_empty() || positions.ball.is_some() {
        return Err("プレーの state に、選手とボールの位置は書かない（足から出す）".to_string());
    }
    let floor = Floor::new(play);
    for who in play.people.keys() {
        let points = floor.feet(*who, 0.0);
        if !points.is_empty() {
            positions.players.insert(*who, points);
        }
    }
    Ok(state)
}

/// 起きた順の出来事。止まった後のものも含む。
pub fn events(play: &Play) -> Vec<TimedEvent> {
    let mut found: Vec<(f64, Event)> = Vec::new();
    let floor = Floor::new(play);
    for who in play.people.keys() {
        floor.steps(*who, &mut found);
    }
    // 受ける前から持っている人は、プレーの始まりから数える。
    let mut held_since: BTreeMap<Person, f64> = BTreeMap::new();
    if let Some(h) = &play.state.ball.handling
        && h.phase == Phase::Held
    {
        held_since.insert(h.by, 0.0);
    }
    // 始まる前に出ていた予告合図は、そこまでに通ったパスの数が分からないので、渡さない。
    let forewarned = play.forewarnings.iter().filter(|[from, _]| *from >= 0.0);
    let mut actions: Vec<_> = play.actions.iter().map(|a| (happens(&a.kind), a)).collect();
    actions.sort_by(|a, b| a.0.total_cmp(&b.0));
    // 止まってから、次のスローまでは、拾う・渡すを出来事にしない。
    let (mut stopped, mut whistled) = (None, None);
    // 投げたボールに、誰かが触れた後か。キーパーが自分のゴールエリアで収めれば、どちらのチームでもゴールキーパースローになる。
    let mut touched = false;
    for (at, action) in actions {
        match &action.kind {
            Kind::Catch { .. } if stopped.is_some() => {}
            Kind::Throw(Throw { by, .. }) if stopped.is_some() => {
                let late = match (stopped, whistled) {
                    (_, Some(whistle)) => at - whistle > THROW_WITHIN,
                    (Some(Again::OnWhistle), None) => continue,
                    (Some(Again::By(thrower)), None) if *by != thrower => continue,
                    (_, None) => {
                        found.extend(floor.places(at).map(|e| (at, e)));
                        false
                    }
                };
                let fault = late.then_some(Fault::Over3Seconds);
                found.push((at, Event::TakeThrow { by: *by, fault }));
                stopped = None;
            }
            Kind::Whistle { .. } => {
                whistled = Some(at);
                found.extend(floor.places(at).map(|e| (at, e)));
                found.push((at, Event::Whistle));
            }
            Kind::Catch { by, .. }
                if touched && play.state.is_goalkeeper(*by) && floor.in_own_area(*by, at) =>
            {
                found.push((at, Event::GoalkeeperControls { by: *by }));
                (stopped, whistled) = (Some(Again::AtOnce), None);
            }
            Kind::Catch { by, .. } => {
                held_since.insert(*by, at);
                let feet = match play.people[by].feet.iter().filter(|c| down(c, at)).count() {
                    0 => Feet::Air,
                    1 => Feet::One,
                    _ => Feet::Both,
                };
                found.push((at, Event::Catch { by: *by, feet }));
            }
            Kind::Throw(Throw { by, to, .. }) => {
                touched = false;
                if let Some(since) = held_since.remove(by) {
                    let seconds = millis(at - since);
                    found.push((at, Event::Wait { by: *by, seconds }));
                }
                let event = match to {
                    Target::Goal => Event::Shot { by: *by },
                    Target::Person(_) => Event::Pass { by: *by },
                };
                found.push((at, event));
            }
            Kind::BallInGoal { goal, .. } => {
                found.push((at, Event::BallInGoal { goal: *goal }));
                (stopped, whistled) = (Some(Again::OnWhistle), None);
            }
            Kind::BallOut { line, end, .. } => {
                let (line, end) = (*line, *end);
                found.push((at, Event::BallOut { line, end }));
                (stopped, whistled) = (Some(Again::AtOnce), None);
            }
            Kind::Touch { by, with, .. } => {
                let (by, with, outside) = (*by, *with, false);
                found.push((at, Event::Touch { by, with, outside }));
                touched = true;
            }
            Kind::Foul {
                by, on, thrower, ..
            } => {
                if let Some(since) = held_since.remove(on) {
                    let seconds = millis(at - since);
                    found.push((at, Event::Wait { by: *on, seconds }));
                }
                found.push((at, Event::Foul { by: *by, on: *on }));
                let again = thrower.map_or(Again::AtOnce, Again::By);
                (stopped, whistled) = (Some(again), None);
            }
            Kind::Passive { by, .. } => {
                held_since.remove(by);
                // 予告合図の後なら、渡したパスの数から、裁く側が決める（7:12）。
                if !forewarned.clone().any(|[from, to]| *from < at && at <= *to) {
                    found.push((at, Event::ObviousPassivePlay));
                }
                (stopped, whistled) = (Some(Again::AtOnce), None);
            }
            // ボールに触れたことは、touch に書く。歩数は、足から数える。
            Kind::Block { .. } | Kind::Save { .. } | Kind::Feint { .. } | Kind::React { .. } => {}
        }
    }
    // 同じ時刻に受けたパスは、予告合図の後のパスに数えないので、後に足す。
    found.extend(forewarned.map(|[from, _]| (*from, Event::Forewarning)));
    // 同じ時刻なら、足が先。着いた瞬間に受けた足を、歩数に数えないため。
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found
        .into_iter()
        .enumerate()
        .map(|(i, (at, event))| TimedEvent {
            key: format!("e{}", i + 1),
            at: millis(at),
            event,
        })
        .collect()
}

/// 止まった競技の、再開のしかた。
#[derive(Clone, Copy)]
enum Again {
    /// 笛が鳴ってから投げる。
    OnWhistle,
    /// 笛を待たずに投げる。
    AtOnce,
    /// 笛を待たずに、この人が投げる。
    By(Person),
}

/// 時刻ごとの、足とボールの所。何度も聞くので、時刻によらないものは先に出しておく。
struct Floor<'a> {
    play: &'a Play,
    /// 足ごとの、つま先とかかと。`Body::feet` と同じ順。
    soles: BTreeMap<Person, Vec<[Point; 2]>>,
    /// 作るのに時間がかかるので、要るときに 1 回だけ作る。
    motion: OnceCell<Motion<'a>>,
}

impl<'a> Floor<'a> {
    fn new(play: &'a Play) -> Self {
        let soles = play.people.iter().map(|(who, body)| {
            let toes = body.feet.iter().map(|c| Point(c.toe[0], c.toe[1]));
            let heels = heels(body).into_iter();
            let heels = heels.map(|[x, y]| Point(millis(x), millis(y)));
            (*who, toes.zip(heels).map(<[Point; 2]>::from).collect())
        });
        Floor {
            play,
            soles: soles.collect(),
            motion: OnceCell::new(),
        }
    }

    /// 着いている足の、つま先とかかと。
    fn feet(&self, who: Person, at: f64) -> Vec<Point> {
        let feet = self.play.people[&who].feet.iter().zip(&self.soles[&who]);
        let down = feet.filter(|(c, _)| down(c, at));
        down.flat_map(|(_, sole)| *sole).collect()
    }

    /// 床に着いている足が、全部、自分のゴールエリアの中か。
    fn in_own_area(&self, who: Person, at: f64) -> bool {
        let own = self.play.state.positions.end(who.team);
        self.feet(who, at).iter().all(|p| own.in_goal_area(*p))
    }

    /// スローのときの、全員の足とボールの所。止まった時に、位置は忘れられているため。
    fn places(&self, at: f64) -> impl Iterator<Item = Event> {
        let people = self.play.people.keys().map(move |who| Event::Move {
            by: *who,
            to: self.feet(*who, at),
        });
        let motion = self.motion.get_or_init(|| Motion::new(self.play));
        let ball = motion.ball_at(at).map(|[x, y, _]| Event::BallAt {
            at: Point(millis(x), millis(y)),
        });
        people.chain(ball)
    }

    /// 足が着く・離れるたびに、着いている所を渡す。着いたなら、1 歩も渡す。
    fn steps(&self, by: Person, found: &mut Vec<(f64, Event)>) {
        let feet = &self.play.people[&by].feet;
        let mut times: Vec<f64> = feet.iter().flat_map(|c| [c.down, c.up]).collect();
        times.sort_by(f64::total_cmp);
        times.dedup();
        // 終わりの時刻に離れるのは、跳んだのではなく、データがそこで終わるから。
        let end = self.play.duration;
        for at in times.into_iter().filter(|t| *t > 0.0 && *t < end) {
            let to = self.feet(by, at);
            found.push((at, Event::Move { by, to }));
            match feet.iter().filter(|c| c.down == at).count() {
                0 => {}
                1 => found.push((at, Event::Foot { by, dragged: false })),
                // 両足が同時に着いたら、合わせて 1 歩（7:3）。
                _ => found.push((
                    at,
                    Event::Land {
                        by,
                        feet: Feet::Both,
                    },
                )),
            }
        }
    }
}

/// 出来事として渡す時刻。
fn happens(kind: &Kind) -> f64 {
    match kind {
        Kind::Catch { at, .. }
        | Kind::Touch { at, .. }
        | Kind::BallInGoal { at, .. }
        | Kind::BallOut { at, .. }
        | Kind::Foul { at, .. }
        | Kind::Passive { at, .. }
        | Kind::Whistle { at } => *at,
        Kind::Throw(s) => s.release,
        Kind::Block { raise, .. } => *raise,
        Kind::Save { reach, .. } => *reach,
        Kind::Feint { show, .. } => *show,
        Kind::React { start, .. } => *start,
    }
}

fn down(c: &Contact, at: f64) -> bool {
    c.down <= at && at < c.up
}

/// 計算で出した数の、小数の端数を落とす（mm とミリ秒まで）。
fn millis(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}
