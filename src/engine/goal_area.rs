//! ゴールキーパーとゴールエリア（5・6 条）。

use super::{Engine, Handled, Stop};
use crate::ruling::*;
use crate::scene::*;

impl Engine<'_> {
    pub(super) fn goalkeeper_throw(&self, team: Team, articles: &[&'static str]) -> Ruling {
        Ruling::new(Play::Stop, articles).restart(Restart::new(
            Throw::GoalkeeperThrow,
            team,
            Spot::GoalArea,
        ))
    }

    fn require_goalkeeper(&self, by: Person) -> Result<(), Stop> {
        if !self.state.is_goalkeeper(by) {
            return self.invalid(format!(
                "{by} はゴールキーパーではない（state の goalkeeper に番号を書く）"
            ));
        }
        Ok(())
    }

    pub(super) fn enter_goal_area(&mut self, by: Person, area: Team) -> Handled {
        if self.state.stoppage.is_some() {
            return Ok(None);
        }
        let own = area == by.team;
        let keeper = own && self.state.is_goalkeeper(by);
        let handling = self.state.ball.handling.clone().filter(|h| h.by == by);
        if own {
            if let Some(h) = handling {
                // 空のゴールへのシュートを跳んで受け、持ったまま中へ下りた（8:8i の指針 b・f）。
                if h.airborne_catch
                    && h.caught_shot
                    && self.yes(
                        "empty_goal_shot",
                        "相手が、空のゴールへ邪魔されずに打ったシュートだったか",
                        &["8:8", "解釈6"],
                    )?
                {
                    let mut r = self.seven_metre_for(by.team.other(), &["14:1", "解釈6"]);
                    if !keeper {
                        r.cite(&["8:8"]);
                        r.punishments = self.punish(by, Level::Suspension, "8:8", true);
                    }
                    return Ok(Some(r));
                }
                let article = if keeper { "5:9" } else { "6:1" };
                return Ok(Some(self.free_throw_against(by.team, &[article])));
            }
            if keeper || self.state.possession() == Some(by.team) {
                return Ok(None);
            }
            if !self.gains_advantage()? {
                return Ok(None);
            }
            if self.clear_chance()? {
                let mut r = self.seven_metre_for(by.team.other(), &["6:2", "14:1"]);
                let shot = self.state.ball.flight.as_ref().is_some_and(|f| {
                    // スローからの直接のシュートも含む（9〜13 条のどのスローも得点になる）。
                    f.by.team != by.team
                        && (f.kind == FlightKind::Shot || self.state.ball.thrown.is_some())
                });
                if shot
                    && self.yes(
                        "empty_goal_shot",
                        "相手が、空のゴールへ邪魔されずに打ったシュートだったか",
                        &["8:8", "解釈6"],
                    )?
                {
                    r.cite(&["8:8"]);
                    r.punishments = self.punish(by, Level::Suspension, "8:8", true);
                }
                return Ok(Some(r));
            }
            return Ok(Some(self.free_throw_against(by.team, &["6:2"])));
        }
        // 相手のゴールエリア。
        if handling.is_some() {
            return Ok(Some(self.goalkeeper_throw(area, &["6:2", "12:1"])));
        }
        if self.gains_advantage()? {
            return Ok(Some(self.goalkeeper_throw(area, &["6:2", "12:1"])));
        }
        Ok(None)
    }

    fn gains_advantage(&mut self) -> Result<bool, Stop> {
        self.yes(
            "gains_advantage",
            "ゴールエリアに入ったことで得をしたか（ボールを離した後なら、相手の不利になったか）",
            &["6:2", "6:3"],
        )
    }

    pub(super) fn ball_in_goal_area(&mut self, area: Team, motion: Motion) -> Handled {
        self.require_in_play()?;
        if motion == Motion::Stationary {
            return Ok(Some(self.goalkeeper_throw(area, &["6:5", "12:1"])));
        }
        self.set_possession(area);
        self.state.ball.handling = None;
        self.state.ball.in_goal_area = Some(GoalAreaBall { area, motion });
        Ok(None)
    }

    /// ゴールエリアの床を転がるボールに触れた（6:5）。
    pub(super) fn touch_in_goal_area(&mut self, by: Person, ball: GoalAreaBall) -> Handled {
        if by.team != ball.area {
            return Ok(Some(self.goalkeeper_throw(ball.area, &["6:5", "12:1"])));
        }
        if self.state.is_goalkeeper(by) {
            return Ok(Some(
                self.goalkeeper_throw(ball.area, &["6:5", "6:4", "12:1"]),
            ));
        }
        if self.clear_chance()? {
            return Ok(Some(
                self.seven_metre_for(by.team.other(), &["6:5", "14:1", "解釈6"]),
            ));
        }
        Ok(Some(self.free_throw_against(by.team, &["6:5"])))
    }

    pub(super) fn goalkeeper_controls(&mut self, by: Person) -> Handled {
        self.require_in_play()?;
        self.require_goalkeeper(by)?;
        if self.state.after_final_signal {
            return Ok(Some(Ruling::new(Play::PeriodOver, &["2:4"])));
        }
        let flight = self.state.ball.flight.clone();
        let ours = flight.filter(|f| f.by.team == by.team);
        // 味方がゴールエリアへ入れたボール（6:7b）。守る側に当たっただけなら 6:6 で続く。
        let back = ours.filter(|f| f.by != by || f.blocked || f.rebounded);
        if let Some(f) = back {
            if !f.blocked && !f.rebounded {
                return Ok(Some(self.free_throw_against(by.team, &["6:7"])));
            }
            self.count_pass(&f);
        }
        self.set_possession(by.team);
        self.state.ball.last_touch = Some(by);
        Ok(Some(self.goalkeeper_throw(by.team, &["6:4", "12:1"])))
    }

    pub(super) fn goalkeeper_leaves_with_ball(&mut self, by: Person) -> Handled {
        self.require_goalkeeper(by)?;
        let awarded = self.state.stoppage.as_ref().map(|s| s.whistled);
        match awarded {
            Some(true) => {
                self.state.ball.possession = Some(by.team);
                Ok(Some(self.free_throw_against(by.team, &["5:6", "15:7"])))
            }
            Some(false) => {
                let mut r = self.goalkeeper_throw(by.team, &["5:6", "15:7"]);
                r.restart = r.restart.map(Restart::whistled);
                Ok(Some(r.note("ゴールキーパースローをやり直す")))
            }
            None => {
                if self.yes(
                    "ball_and_body_controlled",
                    "ゴールエリアの中で、ボールと体の両方を収めていたか",
                    &["5:4", "5:6"],
                )? {
                    let mut r = self.goalkeeper_throw(by.team, &["5:6", "6:4", "15:7"]);
                    r.restart = r.restart.map(Restart::whistled);
                    return Ok(Some(r));
                }
                self.set_possession(by.team);
                self.clear_flight();
                self.state.ball.last_touch = Some(by);
                self.state.ball.handling = Some(Handling {
                    by,
                    phase: Phase::Held,
                    steps: 0,
                    held_seconds: 0.0,
                    airborne_catch: false,
                    dribble_used: false,
                    caught_shot: false,
                });
                Ok(Some(Ruling::new(Play::Continue, &["5:4"])))
            }
        }
    }

    pub(super) fn goalkeeper_ball_fault(&mut self, by: Person, article: &'static str) -> Handled {
        self.require_in_play()?;
        self.require_goalkeeper(by)?;
        let opponent_shot = self
            .state
            .ball
            .flight
            .as_ref()
            .is_some_and(|f| f.by.team != by.team);
        if (opponent_shot || self.state.ball.possession == Some(by.team.other()))
            && self.clear_chance()?
        {
            return Ok(Some(
                self.seven_metre_for(by.team.other(), &[article, "14:1"]),
            ));
        }
        Ok(Some(self.free_throw_against(by.team, &[article])))
    }

    pub(super) fn play_into_own_area(&mut self, by: Person, result: OwnAreaResult) -> Handled {
        self.require_in_play()?;
        self.state.ball.last_touch = Some(by);
        let opponent = by.team.other();
        Ok(Some(match result {
            OwnAreaResult::Goal => {
                let mut r = self.goal_for(opponent, &["6:7", "9:1"]);
                r.cite(&["10:2"]);
                r
            }
            OwnAreaResult::Rests | OwnAreaResult::GoalkeeperTouches => {
                self.free_throw_against(by.team, &["6:7"])
            }
            OwnAreaResult::OutOverGoalLine => Ruling::new(Play::Stop, &["6:7", "11:1"])
                .restart(Restart::new(Throw::ThrowIn, opponent, Spot::Corner)),
            OwnAreaResult::ReturnsToPlay => Ruling::new(Play::Continue, &["6:7", "6:8"]),
        }))
    }
}
