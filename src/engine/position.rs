//! 位置から決まる違反。ゴールエリアへの侵入（5・6 条）と、スローのときの位置と距離（10〜15 条）。
//!
//! 位置が書いてある選手だけを見る。書いていない選手は、今までどおり出来事で受け取る。

use serde_json::{Value, json};

use super::{Engine, Handled, Stop};
use crate::court::{self, End, Point};
use crate::ruling::*;
use crate::scene::*;

/// 位置から見つけた、スローの違反。
pub(super) struct Found {
    pub fault: Fault,
    pub note: String,
}

fn found(fault: Fault, by: Person, what: &str) -> Option<Found> {
    Some(Found {
        fault,
        note: format!("{by} {what}（位置から）"),
    })
}

impl Engine<'_> {
    /// 書かれた位置が読めるか。
    pub(super) fn check_positions(&self) -> Result<(), String> {
        let positions = &self.state.positions;
        for (by, points) in &positions.players {
            check_player(*by, points)?;
        }
        positions.ball.map_or(Ok(()), check_point)
    }

    /// 選手が動いて、床に触れている所が変わった。
    pub(super) fn move_player(&mut self, by: Person, to: &[Point]) -> Handled {
        if let Err(m) = check_player(by, to) {
            return self.invalid(m);
        }
        let before = self.state.positions.players.insert(by, to.to_vec());
        if self.state.stoppage.is_some() {
            return Ok(None);
        }
        let before = before.unwrap_or_default();
        for area in [by.team, by.team.other()] {
            let end = self.state.positions.end(area);
            let inside = |p: &Point| end.in_goal_area(*p);
            if area == by.team && self.state.is_goalkeeper(by) {
                // 体のどこかが外の床に触れたら、ゴールエリアを出ている（5:3）。
                let was_out = before.iter().any(|p| !inside(p));
                let is_out = to.iter().any(|p| !inside(p));
                if was_out && !to.is_empty() && !is_out {
                    return self.enter_goal_area(by, area);
                }
                let has_ball = self
                    .state
                    .ball
                    .handling
                    .as_ref()
                    .is_some_and(|h| h.by == by);
                if !before.is_empty() && !was_out && is_out && has_ball {
                    return self.goalkeeper_leaves_with_ball(by);
                }
            } else if to.iter().any(inside) && !before.iter().any(inside) {
                return self.enter_goal_area(by, area);
            }
        }
        Ok(None)
    }

    pub(super) fn ball_at(&mut self, at: Point) -> Handled {
        if let Err(m) = check_point(at) {
            return self.invalid(m);
        }
        self.state.positions.ball = Some(at);
        Ok(None)
    }

    /// ゴールエリアに触れたままボールを受けたコートプレーヤーは、ボールを持って入ったのと同じ（6:2a）。
    pub(super) fn catch_at_position(&mut self, by: Person, feet: Feet) -> Handled {
        let Some(points) = self.state.positions.players.get_mut(&by) else {
            return Ok(None);
        };
        if feet == Feet::Air {
            points.clear();
            return Ok(None);
        }
        let points = points.clone();
        for area in [by.team, by.team.other()] {
            let end = self.state.positions.end(area);
            let keeper = area == by.team && self.state.is_goalkeeper(by);
            if !keeper && points.iter().any(|p| end.in_goal_area(*p)) {
                return self.enter_goal_area(by, area);
            }
        }
        Ok(None)
    }

    /// 笛を吹く前に直す位置（15:5・15:6）。
    pub(super) fn positions_before_whistle(&mut self) -> Handled {
        let Some(stoppage) = self.state.stoppage.clone() else {
            return Ok(None);
        };
        let Some(restart) = stoppage.restart else {
            return Ok(None);
        };
        let circle = self.state.settings.throw_off_area;
        let team = restart.team;
        let positions = self.state.positions.clone();
        let goal = positions.end(team.other());
        let correct = |article: &'static str, note: String| {
            Ok(Some(
                Ruling::new(Play::Stop, &[article, "15:5", "15:6"])
                    .restart(restart.clone().whistled())
                    .note(note),
            ))
        };
        match restart.throw {
            Throw::ThrowOff => {
                if circle && positions.ball.is_some_and(|b| !b.in_throw_off_area()) {
                    return correct(
                        "10:3",
                        "ボールがスローオフエリアの中に無い。笛の前に直す（位置から）".to_string(),
                    );
                }
                for (&p, points) in &positions.players {
                    let own = positions.end(p.team);
                    let misplaced = points
                        .iter()
                        .any(|x| !own.in_half(*x) && !(circle && x.in_throw_off_area()));
                    if misplaced && (p.team == team || stoppage.period_start) {
                        let article = if stoppage.period_start {
                            "10:4"
                        } else {
                            "10:3"
                        };
                        return correct(
                            article,
                            format!("{p} が自分の側の半分にいない。笛の前に直す（位置から）"),
                        );
                    }
                }
            }
            Throw::FreeThrow => {
                let inside = inside_free_throw_line(&positions, team, goal, None);
                if let Some(&p) = inside.first() {
                    if self.affects_play()? {
                        return correct(
                            "13:7",
                            format!(
                                "{p} がフリースローラインの上か中にいる。笛の前に直す（位置から）"
                            ),
                        );
                    }
                    if let Some(s) = &mut self.state.stoppage {
                        s.accepted = inside;
                    }
                }
            }
            Throw::SevenMetreThrow => {
                // 投げる選手も 7m ラインの後ろ 1m までに立つので、フリースローラインの中にいる。
                let inside = inside_free_throw_line(&positions, team, goal, None);
                if inside.len() > 1 {
                    let names: Vec<String> = inside.iter().map(Person::to_string).collect();
                    return correct(
                        "14:7",
                        format!(
                            "フリースローラインの上か中に、投げる側が 2 人以上いる（{}）。投げる選手のほかは外へ出す（位置から）",
                            names.join(", ")
                        ),
                    );
                }
            }
            Throw::ThrowIn | Throw::GoalkeeperThrow => {}
        }
        Ok(None)
    }

    /// 投げる瞬間の違反。投げる側を先に見る。7m スローは相手の位置も見る。
    pub(super) fn fault_from_positions(
        &mut self,
        by: Person,
        throw: Throw,
        whistled: bool,
    ) -> Result<Option<Found>, Stop> {
        let positions = self.state.positions.clone();
        let goal = positions.end(by.team.other());
        let feet = positions.players.get(&by);
        if let Some(feet) = feet
            && let Some(f) = self.thrower_fault(by, throw, feet, &positions)?
        {
            return Ok(Some(f));
        }
        if matches!(throw, Throw::FreeThrow | Throw::SevenMetreThrow) {
            let accepted = self
                .state
                .stoppage
                .as_ref()
                .map(|s| s.accepted.clone())
                .unwrap_or_default();
            let inside: Vec<Person> = inside_free_throw_line(&positions, by.team, goal, Some(by))
                .into_iter()
                .filter(|p| !accepted.contains(p))
                .collect();
            // 笛の無いフリースローは、プレーに影響したときだけ直す（13:7）。
            if let Some(&p) = inside.first()
                && (whistled || throw == Throw::SevenMetreThrow || self.affects_play()?)
            {
                return Ok(found(
                    Fault::TeammatePosition,
                    p,
                    "がフリースローラインの上か中にいた",
                ));
            }
        }
        if throw == Throw::FreeThrow && self.state.after_final_signal {
            // 終了の合図の後は、味方も 3m 離れる（2:5）。
            for (&p, points) in &positions.players {
                if p.team == by.team
                    && p != by
                    && let Some(d) = feet.and_then(|f| court::gap(f, points))
                    && court::closer_than(d, 3.0)
                {
                    return Ok(found(
                        Fault::TeammatePosition,
                        p,
                        &format!(
                            "が投げる選手から {d:.2}m の所にいた。終了の合図の後は味方も 3m 離れる（2:5）"
                        ),
                    ));
                }
            }
        }
        if throw == Throw::SevenMetreThrow {
            for (&p, points) in positions.players.iter().filter(|(p, _)| p.team != by.team) {
                if self.state.is_goalkeeper(p) {
                    // 片足が床で 4m ラインの上か後ろに残っていればよい（5:11 の注）。
                    let crossed = !points.is_empty()
                        && !points
                            .iter()
                            .any(|x| goal.on_or_behind_restraining_line(*x));
                    if crossed {
                        return Ok(found(
                            Fault::GoalkeeperCrossed4MetreLine,
                            p,
                            "が 4m ラインを越えていた",
                        ));
                    }
                } else if points.iter().any(|x| {
                    goal.in_free_throw_line(*x)
                        || court::closer_than(goal.distance_to_seven_metre_line(*x), 3.0)
                }) {
                    return Ok(found(
                        Fault::DefenderPosition,
                        p,
                        "がフリースローラインの中か、7m ラインから 3m より近くにいた",
                    ));
                }
            }
        }
        Ok(None)
    }

    fn thrower_fault(
        &mut self,
        by: Person,
        throw: Throw,
        feet: &[Point],
        positions: &Positions,
    ) -> Result<Option<Found>, Stop> {
        let own = positions.end(by.team);
        let goal = own.other();
        let wrong = |what: &str| Ok(found(Fault::ThrowerPosition, by, what));
        if feet.is_empty() && throw != Throw::GoalkeeperThrow {
            return wrong("の足が床に着いていない");
        }
        match throw {
            Throw::ThrowOff if self.state.settings.throw_off_area => {
                if feet.iter().any(|p| !p.in_throw_off_area()) {
                    return wrong("がスローオフエリアから出ている");
                }
            }
            Throw::ThrowOff => {
                if !feet.iter().any(|p| p.on_centre_line()) || feet.iter().any(|p| !own.in_half(*p))
                {
                    return wrong(
                        "の片足がセンターラインの上に無いか、もう片足がラインを越えている",
                    );
                }
                // 1.5m は「約」で、細かく測らない（10:3a・解釈 5）。越えたときだけ聞く。
                if feet
                    .iter()
                    .all(|p| court::closer_than(1.5, p.sideways_from_centre()))
                    && !self.yes(
                        "near_centre",
                        "コートの中央から横に約 1.5m の範囲とみなせるか",
                        &["10:3", "解釈5"],
                    )?
                {
                    return wrong("がコートの中央から離れすぎている");
                }
            }
            Throw::ThrowIn => {
                if !feet.iter().any(|p| p.on_side_line()) {
                    return wrong("の足がサイドラインの上に無い");
                }
            }
            Throw::GoalkeeperThrow => {
                if feet.iter().any(|p| !own.in_goal_area(*p)) {
                    return wrong("がゴールエリアから出ている");
                }
            }
            Throw::FreeThrow => {
                if feet.iter().any(|p| goal.in_free_throw_line(*p)) {
                    return wrong("が相手のフリースローラインの上か中にいる");
                }
                if feet.iter().any(|p| own.in_goal_area(*p)) {
                    return wrong("が自分のゴールエリアの中にいる");
                }
            }
            Throw::SevenMetreThrow => {
                if feet.iter().any(|p| goal.at_or_past_seven_metre_line(*p)) {
                    return Ok(found(
                        Fault::CrossedSevenMetreLine,
                        by,
                        "が 7m ラインに触れたか越えた",
                    ));
                }
                if !feet
                    .iter()
                    .any(|p| goal.within_behind_seven_metre_line(*p, 1.0))
                    || !court::faces_seven_metre_line(feet)
                {
                    return wrong("が 7m ラインの後ろ 1m までの所にいない");
                }
            }
        }
        Ok(None)
    }

    /// 投げた瞬間に、相手が近すぎたか。妨げたかは聞く（15:4・15:9）。7m スローは別（14:8）。
    pub(super) fn opponents_too_close(
        &mut self,
        by: Person,
        throw: Throw,
        whistled: bool,
    ) -> Handled {
        let positions = self.state.positions.clone();
        let own = positions.end(by.team);
        let circle = throw == Throw::ThrowOff && self.state.settings.throw_off_area;
        let feet = positions.players.get(&by);
        let mut choices = vec![Choice {
            answer: json!("none"),
            meaning: "誰も妨げていない",
        }];
        let mut distances = Vec::new();
        for (&p, points) in positions.players.iter().filter(|(p, _)| p.team != by.team) {
            let distance = feet.and_then(|f| court::gap(f, points));
            let meaning = match throw {
                Throw::SevenMetreThrow => continue,
                Throw::GoalkeeperThrow => {
                    if !points.iter().any(|x| own.in_goal_area(*x)) {
                        continue;
                    }
                    "投げる側のゴールエリアの中にいた"
                }
                Throw::ThrowOff if circle => {
                    if !points.iter().any(|x| x.in_throw_off_area()) {
                        continue;
                    }
                    "スローオフエリアの中にいた"
                }
                Throw::ThrowOff | Throw::ThrowIn | Throw::FreeThrow => {
                    if !distance.is_some_and(|d| court::closer_than(d, 3.0)) {
                        continue;
                    }
                    let end = positions.end(p.team);
                    if throw != Throw::ThrowOff
                        && points.iter().all(|x| !end.in_goal_area(*x))
                        && points.iter().any(|x| end.in_free_throw_line(*x))
                    {
                        "投げる選手から 3m より近くにいた。自分のゴールエリアラインのすぐ外に立っていたなら、近くてよい（11:5・13:8）"
                    } else {
                        "投げる選手から 3m より近くにいた"
                    }
                }
            };
            choices.push(Choice {
                answer: json!(p.to_string()),
                meaning,
            });
            distances.push((p, distance));
        }
        if distances.is_empty() {
            return Ok(None);
        }
        let text = if whistled {
            "正しい位置にいなかった相手のうち、スローを妨げたのは誰か（笛の前からそこにいて、そのまま笛が鳴ったなら、妨げてよい）"
        } else {
            "正しい位置にいなかった相手のうち、スローを妨げたのは誰か（投げる側の不利にならなければ「none」）"
        };
        let answer: Value = self.ask("who_interfered", text, &["15:4", "15:5", "15:9"], choices)?;
        let Some((p, distance)) = distances
            .into_iter()
            .find(|(p, _)| answer == json!(p.to_string()))
        else {
            return Ok(None);
        };
        let note = match distance {
            Some(d) => format!("{p} は投げる選手から {d:.2}m の所にいた（位置から）"),
            None => format!("{p} は正しい位置にいなかった（位置から）"),
        };
        Ok(self.interfere_with_throw(p)?.map(|r| r.note(note)))
    }

    fn affects_play(&mut self) -> Result<bool, Stop> {
        self.yes(
            "affects_play",
            "投げる側の選手がフリースローラインの上か中にいたことが、プレーに影響したか",
            &["13:7"],
        )
    }
}

/// team の選手のうち、goal の側のフリースローラインの上か中にいる人。
fn inside_free_throw_line(
    positions: &Positions,
    team: Team,
    goal: End,
    except: Option<Person>,
) -> Vec<Person> {
    positions
        .players
        .iter()
        .filter(|(p, points)| {
            p.team == team
                && Some(**p) != except
                && points.iter().any(|x| goal.in_free_throw_line(*x))
        })
        .map(|(p, _)| *p)
        .collect()
}

fn check_player(by: Person, points: &[Point]) -> Result<(), String> {
    if by.is_official() {
        return Err(format!("位置を書けるのは選手だけ: {by}"));
    }
    points.iter().try_for_each(|p| check_point(*p))
}

fn check_point(p: Point) -> Result<(), String> {
    if p.is_plausible() {
        return Ok(());
    }
    Err(format!(
        "[{}, {}] はコートから離れすぎている。単位は m、原点はコートの角（x が 0〜40、y が 0〜20）",
        p.0, p.1
    ))
}
