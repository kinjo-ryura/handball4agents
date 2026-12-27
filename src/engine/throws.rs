//! 得点とスロー（9〜15 条）。

use serde_json::json;

use super::{Engine, Handled};
use crate::ruling::*;
use crate::scene::*;

impl Engine<'_> {
    pub(super) fn goal_for(&self, team: Team, articles: &[&'static str]) -> Ruling {
        let play = if self.state.after_final_signal {
            Play::PeriodOver
        } else {
            Play::Stop
        };
        let mut r = Ruling::new(play, articles).restart(Restart::new(
            Throw::ThrowOff,
            team.other(),
            Spot::Centre,
        ));
        r.goal = Some(team);
        r
    }

    pub(super) fn ball_in_goal(&mut self, goal: Team) -> Handled {
        if let Some(s) = &self.state.stoppage {
            let restart = s.restart.clone();
            let own_goalkeeper_throw = restart
                .as_ref()
                .is_some_and(|r| r.throw == Throw::GoalkeeperThrow && r.team == goal);
            let mut r = Ruling::new(
                if restart.is_some() {
                    Play::Stop
                } else {
                    Play::PeriodOver
                },
                &["9:1"],
            )
            .note("ラインを越える前に競技が止まっていたので、得点にならない");
            if own_goalkeeper_throw {
                r.cite(&["12:2", "15:2"]);
            } else {
                r.cite(&["2:9"]);
            }
            r.restart = restart;
            return Ok(Some(r));
        }
        // 誰にも触れずに自分のゴールに入ったゴールキーパースローは、まだ行われていない（12:2・15:2）。
        let ball = &self.state.ball;
        if ball.thrown == Some(Throw::GoalkeeperThrow)
            && ball.flight.as_ref().is_some_and(|f| f.by.team == goal)
        {
            let mut r = self.goalkeeper_throw(goal, &["12:2", "15:2"]);
            r.restart = r.restart.map(Restart::whistled);
            return Ok(Some(r.note("得点にならない。笛の後にやり直す")));
        }
        Ok(Some(self.goal_for(goal.other(), &["9:1", "10:2"])))
    }

    /// 取り消せるのは次のスローオフの笛まで。先に競技が止まっていた得点は、その後でも取り消す。
    pub(super) fn goal_found_invalid(
        &mut self,
        stopped_before: bool,
        restart: Option<CorrectRestart>,
    ) -> Handled {
        let Some(last) = self.state.last_goal else {
            return self.invalid("取り消す得点が無い（state の last_goal に書く）");
        };
        if last.fixed && !stopped_before {
            return Ok(Some(
                Ruling::new(Play::Continue, &["9:2"])
                    .note("次のスローオフの笛が鳴ったので、得点は取り消せない"),
            ));
        }
        let mut r = Ruling::new(Play::Stop, &["9:2"]);
        if stopped_before {
            r.cite(&["2:9"]);
        }
        r.disallowed_goal = Some(last.team);
        r.restart = match restart {
            Some(x) => Some(Restart::new(x.throw, x.team, x.throw.usual_spot()).whistled()),
            None => {
                return self
                    .invalid("得点を取り消すので、restart に正しい再開（throw と team）を書く");
            }
        };
        let goals = &mut self.state.team_mut(last.team).goals;
        *goals = goals.saturating_sub(1);
        self.state.last_goal = None;
        Ok(Some(r))
    }

    pub(super) fn ball_out(&mut self, line: Line, end: Option<Team>) -> Handled {
        self.require_in_play()?;
        if self.state.after_final_signal {
            return Ok(Some(Ruling::new(Play::PeriodOver, &["2:4"])));
        }
        // 予告合図の後のシュートがゴールかゴールキーパーに当たって出たら、合図は消える（解釈 4 D）。
        if self
            .state
            .ball
            .flight
            .as_ref()
            .is_some_and(|f| f.kind == FlightKind::Shot && f.rebounded)
        {
            self.state.forewarning = None;
        }
        if line == Line::Side {
            let team = self.last_touch_team()?.other();
            return Ok(Some(
                Ruling::new(Play::Stop, &["11:1", "11:2", "11:3"]).restart(Restart::new(
                    Throw::ThrowIn,
                    team,
                    Spot::WhereCrossedSideLine,
                )),
            ));
        }
        let Some(end) = end else {
            return self.invalid("アウターゴールラインなら、end にその側を守るチームを書く");
        };
        let by_defending_court_player = match self.state.ball.last_touch {
            Some(p) => p.team == end && !self.state.is_goalkeeper(p),
            None => {
                let choices = vec![
                    Choice {
                        answer: json!("defending_court_player"),
                        meaning: "守る側のコートプレーヤー",
                    },
                    Choice {
                        answer: json!("goalkeeper"),
                        meaning: "守る側のゴールキーパー",
                    },
                    Choice {
                        answer: json!("attacker"),
                        meaning: "攻める側の選手",
                    },
                ];
                self.ask(
                    "last_touch",
                    "ラインを越える前に、最後に触れたのは誰か",
                    &["11:1", "12:1"],
                    choices,
                )? == json!("defending_court_player")
            }
        };
        Ok(Some(if by_defending_court_player {
            Ruling::new(Play::Stop, &["11:1", "11:3"]).restart(Restart::new(
                Throw::ThrowIn,
                end.other(),
                Spot::Corner,
            ))
        } else {
            self.goalkeeper_throw(end, &["12:1"])
        }))
    }

    pub(super) fn whistle(&mut self) -> Handled {
        if let Some(r) = self.positions_before_whistle()? {
            return Ok(Some(r));
        }
        match &mut self.state.stoppage {
            Some(s) if s.restart.is_some() => {
                s.whistled = true;
                if s.restart
                    .as_ref()
                    .is_some_and(|r| r.throw == Throw::ThrowOff)
                    && let Some(g) = &mut self.state.last_goal
                {
                    g.fixed = true;
                }
                Ok(None)
            }
            _ => self.invalid("whistle は再開の笛。再開するスローが無い"),
        }
    }

    pub(super) fn take_throw(&mut self, by: Person, fault: Option<Fault>) -> Handled {
        let Some((restart, whistled)) = self
            .state
            .stoppage
            .as_ref()
            .and_then(|s| Some((s.restart.clone()?, s.whistled)))
        else {
            return self.invalid("再開するスローが無い");
        };
        if restart.team != by.team {
            return self.invalid(format!("{by} のチームのスローではない"));
        }
        let again = |articles: &[&'static str]| {
            Ruling::new(Play::Stop, articles).restart(restart.clone().whistled())
        };
        if restart.whistle && !whistled {
            return Ok(Some(
                again(&["15:5"]).note("笛の前に投げた。笛の後にやり直す"),
            ));
        }
        if restart.throw == Throw::GoalkeeperThrow && !self.state.is_goalkeeper(by) {
            return Ok(Some(
                again(&["12:2", "15:6"]).note("ゴールキーパーが投げる"),
            ));
        }
        if fault.is_none() {
            let found = self.fault_from_positions(by, restart.throw, whistled)?;
            if let Some(f) = found {
                return Ok(self
                    .throw_with(by, Some(f.fault), &restart, whistled)?
                    .map(|r| r.note(f.note)));
            }
        }
        self.throw_with(by, fault, &restart, whistled)
    }

    /// 笛と投げる人が正しいスロー。違反があれば裁く。
    fn throw_with(
        &mut self,
        by: Person,
        fault: Option<Fault>,
        restart: &Restart,
        whistled: bool,
    ) -> Handled {
        let again = |articles: &[&'static str]| {
            Ruling::new(Play::Stop, articles).restart(restart.clone().whistled())
        };
        let seven = restart.throw == Throw::SevenMetreThrow;
        let position = match restart.throw {
            Throw::ThrowOff => "10:3",
            Throw::ThrowIn => "11:4",
            Throw::GoalkeeperThrow => "12:2",
            Throw::FreeThrow => "13:7",
            Throw::SevenMetreThrow => "14:5",
        };
        let article = match fault {
            None => {
                self.throw_taken(by, restart.throw);
                return self.opponents_too_close(by, restart.throw, whistled);
            }
            Some(f @ (Fault::GoalkeeperCrossed4MetreLine | Fault::DefenderPosition)) => {
                if !seven {
                    return self.invalid(
                        "この違反は 7m スローのときだけ。ほかのスローは interfere_with_throw",
                    );
                }
                let article = if f == Fault::DefenderPosition {
                    "14:8"
                } else {
                    "14:9"
                };
                if self.yes("goal_scored", "そのスローで得点になったか", &[article])? {
                    let mut r = self.goal_for(by.team, &[article, "9:1", "10:2"]);
                    r.restart = r.restart.map(Restart::whistled);
                    return Ok(Some(r));
                }
                return Ok(Some(again(&[article]).note("やり直す。罰則は無い")));
            }
            Some(Fault::CrossedSevenMetreLine | Fault::NotAShot) if !seven => {
                return self.invalid("この違反は 7m スローのときだけ");
            }
            Some(Fault::BouncedInThrowOffArea) if restart.throw != Throw::ThrowOff => {
                return self.invalid("この違反はスローオフのときだけ");
            }
            Some(Fault::CrossedSevenMetreLine) => "14:5",
            Some(Fault::NotAShot | Fault::Over3Seconds) if seven => "14:4",
            Some(Fault::Over3Seconds | Fault::NotAShot) => "15:5",
            Some(Fault::BouncedInThrowOffArea) => "10:3",
            Some(Fault::ThrowerPosition) if restart.throw == Throw::FreeThrow => "15:1",
            Some(Fault::ThrowerPosition) => position,
            Some(Fault::TeammatePosition) if seven => "14:7",
            Some(Fault::TeammatePosition) if restart.throw == Throw::ThrowIn => "15:3",
            Some(Fault::TeammatePosition) => position,
            Some(Fault::TeammateTouched) if restart.throw == Throw::GoalkeeperThrow => "12:2",
            Some(Fault::TeammateTouched) => "15:3",
        };
        if whistled && self.state.after_final_signal {
            return Ok(Some(
                Ruling::new(Play::PeriodOver, &[article, "15:7", "2:6"])
                    .note("合図の後のスローでの違反は、逆向きのフリースローにならない"),
            ));
        }
        // すぐに相手のボールになったなら、そのまま続ける。笛の前後どちらでも同じ（15:7）。
        if self.yes(
            "loses_ball",
            "投げた側が、すぐにボールを失ったか（そのスローで得点したなら「いいえ」）",
            &["15:7"],
        )? {
            self.throw_taken(by, restart.throw);
            return Ok(Some(Ruling::new(
                Play::Continue,
                &[article, "15:7", "13:2"],
            )));
        }
        // 笛の後の違反は罰し、笛の無かったスローは直してやり直す（15:7）。
        if whistled {
            self.state.ball.possession = Some(by.team);
            return Ok(Some(self.free_throw_against(by.team, &[article, "15:7"])));
        }
        Ok(Some(
            again(&[article, "15:7", "15:5"]).note("位置を直し、笛の後にやり直す"),
        ))
    }

    fn throw_taken(&mut self, by: Person, throw: Throw) {
        self.table_whistle = false;
        self.state.stoppage = None;
        self.state.ball = Ball {
            possession: Some(by.team),
            last_touch: Some(by),
            flight: Some(Flight {
                by,
                kind: if throw == Throw::SevenMetreThrow {
                    FlightKind::Shot
                } else {
                    FlightKind::Pass
                },
                blocked: false,
                rebounded: false,
                dribble_used: false,
            }),
            thrower: Some(by),
            thrown: Some(throw),
            ..Ball::default()
        };
    }

    pub(super) fn fault_before_throw(&mut self, by: Person) -> Handled {
        let restart = self
            .state
            .stoppage
            .as_ref()
            .and_then(|s| s.restart.clone())
            .filter(|r| r.team == by.team);
        let Some(restart) = restart else {
            return self.invalid("fault_before_throw は、自分のチームのスローの前に使う");
        };
        Ok(Some(
            Ruling::new(Play::Stop, &["15:6", "15:5"])
                .restart(restart.whistled())
                .note("位置を直し、笛で再開する"),
        ))
    }

    pub(super) fn delay_own_throw(&mut self, by: Person) -> Handled {
        let mut r = match self.fault_before_throw(by)? {
            Some(r) => r,
            None => return Ok(None),
        };
        r.articles = vec!["7:11", "解釈4", "15:5"];
        r.notes = vec![
            "まず遅らせないように示す。予告合図は、ボールがプレーに戻ってから出せる（解釈 4 B）"
                .to_string(),
        ];
        Ok(Some(r))
    }
}
