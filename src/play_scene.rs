//! プレーから場面を取り出して裁く。決まりは docs/play.md の「場面を取り出して裁く」。

use serde::Serialize;
use std::collections::BTreeMap;

use crate::court::Point;
use crate::engine::judge_until_stop;
use crate::play::{Body, Contact, Kind, Play, Target, Throw};
use crate::pose::{Motion, heel};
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
    let mut events = events(play);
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
    for (who, body) in &play.people {
        let points = on_floor(body, 0.0);
        if !points.is_empty() {
            positions.players.insert(*who, points);
        }
    }
    Ok(state)
}

/// 起きた順の出来事。止まった後のものも含む。
pub fn events(play: &Play) -> Vec<TimedEvent> {
    let mut found: Vec<(f64, Event)> = Vec::new();
    for (who, body) in &play.people {
        steps(*who, body, play.duration, &mut found);
    }
    // 受ける前から持っている人は、プレーの始まりから数える。
    let mut held_since: BTreeMap<Person, f64> = BTreeMap::new();
    if let Some(h) = &play.state.ball.handling
        && h.phase == Phase::Held
    {
        held_since.insert(h.by, 0.0);
    }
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
                        found.extend(places(play, at).into_iter().map(|e| (at, e)));
                        false
                    }
                };
                let fault = late.then_some(Fault::Over3Seconds);
                found.push((at, Event::TakeThrow { by: *by, fault }));
                stopped = None;
            }
            Kind::Whistle { .. } => {
                whistled = Some(at);
                found.extend(places(play, at).into_iter().map(|e| (at, e)));
                found.push((at, Event::Whistle));
            }
            Kind::Catch { by, .. }
                if touched && play.state.is_goalkeeper(*by) && in_own_area(play, *by, at) =>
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
            // ボールに触れたことは、touch に書く。
            Kind::Block { .. } | Kind::Save { .. } => {}
        }
    }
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

/// 床に着いている足が、全部、自分のゴールエリアの中か。
fn in_own_area(play: &Play, who: Person, at: f64) -> bool {
    let own = play.state.positions.end(who.team);
    let feet = on_floor(&play.people[&who], at);
    feet.iter().all(|p| own.in_goal_area(*p))
}

/// スローのときの、全員の足とボールの所。止まった時に、位置は忘れられているため。
fn places(play: &Play, at: f64) -> Vec<Event> {
    let people = play.people.iter().map(|(who, body)| Event::Move {
        by: *who,
        to: on_floor(body, at),
    });
    let ball = Motion::new(play).at(at).ball;
    let ball = ball.map(|[x, y, _]| Event::BallAt {
        at: Point(millis(x), millis(y)),
    });
    people.chain(ball).collect()
}

/// 出来事として渡す時刻。
fn happens(kind: &Kind) -> f64 {
    match kind {
        Kind::Catch { at, .. }
        | Kind::Touch { at, .. }
        | Kind::BallInGoal { at, .. }
        | Kind::BallOut { at, .. }
        | Kind::Foul { at, .. }
        | Kind::Whistle { at } => *at,
        Kind::Throw(s) => s.release,
        Kind::Block { raise, .. } => *raise,
        Kind::Save { reach, .. } => *reach,
    }
}

/// 足が着く・離れるたびに、着いている所を渡す。着いたなら、1 歩も渡す。
fn steps(by: Person, body: &Body, end: f64, found: &mut Vec<(f64, Event)>) {
    let mut times: Vec<f64> = body.feet.iter().flat_map(|c| [c.down, c.up]).collect();
    times.sort_by(f64::total_cmp);
    times.dedup();
    // 終わりの時刻に離れるのは、跳んだのではなく、データがそこで終わるから。
    for at in times.into_iter().filter(|t| *t > 0.0 && *t < end) {
        let to = on_floor(body, at);
        found.push((at, Event::Move { by, to }));
        match body.feet.iter().filter(|c| c.down == at).count() {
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

fn down(c: &Contact, at: f64) -> bool {
    c.down <= at && at < c.up
}

/// 着いている足の、つま先とかかと。
fn on_floor(body: &Body, at: f64) -> Vec<Point> {
    body.feet
        .iter()
        .filter(|c| down(c, at))
        .flat_map(|c| {
            let [x, y] = heel(body, c);
            [Point(c.toe[0], c.toe[1]), Point(millis(x), millis(y))]
        })
        .collect()
}

/// 計算で出した数の、小数の端数を落とす（mm とミリ秒まで）。
fn millis(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}
