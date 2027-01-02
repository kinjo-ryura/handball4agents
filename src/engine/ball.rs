//! ボールの扱い（7 条）とパッシブプレー（7:11・7:12・付属の解釈 4）。

use super::{Engine, Handled, Stop};
use crate::ruling::*;
use crate::scene::*;

impl Engine<'_> {
    /// 手に触れる前の共通の検査と、持つ側・パスの数の更新。違反なら判定を返す。
    fn receive(&mut self, by: Person) -> Handled {
        self.require_in_play()?;
        if self.state.after_final_signal {
            return Ok(Some(
                Ruling::new(Play::PeriodOver, &["2:4"])
                    .note("終了の合図の後のスローは、直接の結果が出た時点で終わる"),
            ));
        }
        let ball = &self.state.ball;
        if let Some(area) = ball.in_goal_area
            && let Some(r) = self.touch_in_goal_area(by, area)?
        {
            return Ok(Some(r));
        }
        let ball = &self.state.ball;
        if ball.thrower == Some(by) {
            return Ok(Some(self.free_throw_against(by.team, &["15:2", "15:8"])));
        }
        if ball.thrown == Some(Throw::SevenMetreThrow)
            && ball.thrower.is_some_and(|t| t.team == by.team)
        {
            return Ok(Some(self.free_throw_against(by.team, &["14:6", "15:7"])));
        }
        let flight = ball.flight.clone();
        if let Some(f) = &flight
            && f.by == by
            && !f.rebounded
            && !f.blocked
        {
            return Ok(Some(self.free_throw_against(by.team, &["7:7"])));
        }
        self.set_possession(by.team);
        if let Some(f) = flight
            && f.by.team == by.team
        {
            self.count_pass(&f);
            let max = self.state.settings.max_passes_after_forewarning;
            let signal = self.state.forewarning.as_ref();
            if signal.is_some_and(|w| w.left(max).is_none()) {
                let mut r = self.free_throw_against(by.team, &["7:12", "解釈4"]);
                if let Some(x) = &mut r.restart {
                    x.spot = Spot::Ball;
                }
                return Ok(Some(r));
            }
        }
        self.clear_flight();
        self.state.ball.last_touch = Some(by);
        Ok(None)
    }

    /// 投げたチームに戻ったボールを、予告合図の後のパスに数える。ゴールキーパーかゴールに当たって戻ったシュートなら、予告合図が消える（解釈 4 D）。
    pub(super) fn count_pass(&mut self, flight: &Flight) {
        if flight.kind == FlightKind::Shot && flight.rebounded {
            self.state.forewarning = None;
        } else if let Some(w) = &mut self.state.forewarning {
            w.caught(
                flight.blocked,
                self.state.settings.max_passes_after_forewarning,
            );
        }
    }

    pub(super) fn clear_flight(&mut self) {
        let b = &mut self.state.ball;
        b.flight = None;
        b.thrower = None;
        b.thrown = None;
        b.in_goal_area = None;
    }

    fn handling_by(&mut self, by: Person) -> Option<&mut Handling> {
        self.state.ball.handling.as_mut().filter(|h| h.by == by)
    }

    /// 持っていない人の動きは、ボールの扱いの判定に効かない。
    pub(super) fn holds(&self, by: Person) -> bool {
        self.state
            .ball
            .handling
            .as_ref()
            .is_some_and(|h| h.by == by && h.phase == Phase::Held)
    }

    pub(super) fn catch(&mut self, by: Person, feet: Feet) -> Handled {
        self.require_in_play()?;
        let airborne = feet == Feet::Air;
        if let Some(h) = self.handling_by(by) {
            match h.phase {
                Phase::Held => return self.invalid(format!("{by} はもうボールを持っている")),
                Phase::Tossed => {
                    return Ok(Some(self.free_throw_against(by.team, &["7:7"])));
                }
                Phase::Bouncing => {
                    h.phase = Phase::Held;
                    // 状態にドリブル中とだけ書いてあっても、もう 1 度はつけない。
                    h.dribble_used = true;
                    h.steps = 0;
                    h.held_seconds = 0.0;
                    h.airborne_catch = airborne;
                    return Ok(None);
                }
            }
        }
        let caught_shot = self.state.ball.flight.as_ref().is_some_and(|f| {
            f.by.team != by.team && (f.kind == FlightKind::Shot || self.state.ball.thrown.is_some())
        });
        if let Some(r) = self.receive(by)? {
            return Ok(Some(r));
        }
        self.state.ball.handling = Some(Handling {
            by,
            phase: Phase::Held,
            steps: 0,
            held_seconds: 0.0,
            airborne_catch: airborne,
            dribble_used: false,
            caught_shot,
        });
        Ok(None)
    }

    pub(super) fn foot(&mut self, by: Person, dragged: bool) -> Handled {
        if !self.holds(by) || dragged {
            return Ok(None);
        }
        self.step(by)
    }

    pub(super) fn land(&mut self, by: Person, feet: Feet) -> Handled {
        if feet == Feet::Air {
            return self.invalid("land の feet は both か one");
        }
        if !self.holds(by) {
            return Ok(None);
        }
        self.step(by)
    }

    /// 宙で受けた後の最初の着地は数えない（7:3）。それ以外は 1 歩。
    fn step(&mut self, by: Person) -> Handled {
        let Some(h) = self.handling_by(by) else {
            return Ok(None);
        };
        if h.airborne_catch {
            h.airborne_catch = false;
            return Ok(None);
        }
        h.steps += 1;
        if h.steps > 3 {
            return Ok(Some(self.free_throw_against(by.team, &["7:3"])));
        }
        Ok(None)
    }

    pub(super) fn wait(&mut self, by: Person, seconds: f64) -> Handled {
        if !self.holds(by) {
            return Ok(None);
        }
        let Some(h) = self.handling_by(by) else {
            return Ok(None);
        };
        h.held_seconds += seconds;
        if h.held_seconds > 3.0 {
            return Ok(Some(self.free_throw_against(by.team, &["7:2"])));
        }
        Ok(None)
    }

    pub(super) fn bounce(&mut self, by: Person) -> Handled {
        self.require_in_play()?;
        if let Some(h) = self.handling_by(by) {
            match h.phase {
                Phase::Bouncing => {}
                Phase::Tossed => {
                    return Ok(Some(self.free_throw_against(by.team, &["7:7"])));
                }
                Phase::Held if h.dribble_used => {
                    return Ok(Some(self.free_throw_against(by.team, &["7:4", "7:7"])));
                }
                Phase::Held => {
                    h.phase = Phase::Bouncing;
                    h.dribble_used = true;
                }
            }
            return Ok(None);
        }
        // 受けずに、来たボールをそのままついた。
        if let Some(r) = self.receive(by)? {
            return Ok(Some(r));
        }
        self.state.ball.handling = Some(Handling {
            by,
            phase: Phase::Bouncing,
            steps: 0,
            held_seconds: 0.0,
            airborne_catch: false,
            dribble_used: true,
            caught_shot: false,
        });
        Ok(None)
    }

    pub(super) fn toss(&mut self, by: Person) -> Handled {
        self.require_in_play()?;
        match self.handling_by(by) {
            Some(h) if h.phase == Phase::Held => {
                h.phase = Phase::Tossed;
                Ok(None)
            }
            _ => self.invalid(format!("{by} はボールを持っていない")),
        }
    }

    pub(super) fn fumble(&mut self, by: Person) -> Handled {
        self.require_in_play()?;
        if let Some(h) = self.handling_by(by) {
            match h.phase {
                // 収めていたボールをこぼした。床か他の選手に触れる前に触れ直すと 7:7。
                Phase::Held => h.phase = Phase::Tossed,
                Phase::Bouncing => {}
                Phase::Tossed => {
                    return Ok(Some(self.free_throw_against(by.team, &["7:7"])));
                }
            }
            return Ok(None);
        }
        if let Some(r) = self.receive(by)? {
            return Ok(Some(r));
        }
        self.state.ball.handling = None;
        Ok(None)
    }

    pub(super) fn release(&mut self, by: Person, kind: FlightKind) -> Handled {
        self.require_in_play()?;
        let dribble_used = match self.handling_by(by) {
            Some(h) if h.phase == Phase::Tossed => {
                return Ok(Some(self.free_throw_against(by.team, &["7:7"])));
            }
            Some(h) => h.dribble_used,
            None => {
                if self.holder().is_some() {
                    return self.invalid(format!("{by} はボールを持っていない"));
                }
                if let Some(r) = self.receive(by)? {
                    return Ok(Some(r));
                }
                false
            }
        };
        let b = &mut self.state.ball;
        b.handling = None;
        b.last_touch = Some(by);
        b.flight = Some(Flight {
            by,
            kind,
            blocked: false,
            rebounded: false,
            dribble_used,
        });
        self.set_possession(by.team);
        Ok(None)
    }

    fn holder(&self) -> Option<Person> {
        self.state
            .ball
            .handling
            .as_ref()
            .filter(|h| h.phase == Phase::Held)
            .map(|h| h.by)
    }

    pub(super) fn touch(&mut self, by: Person, with: BodyPart, outside: bool) -> Handled {
        self.require_in_play()?;
        if outside {
            return Ok(Some(self.free_throw_against(by.team, &["7:10"])));
        }
        let from_opponent = self
            .state
            .ball
            .last_touch
            .is_some_and(|p| p.team != by.team)
            && self.holder().is_none();
        if with == BodyPart::LowerLeg && !from_opponent {
            let saves = self.state.is_goalkeeper(by)
                && self.yes(
                    "saving_in_goal_area",
                    "ゴールキーパーがゴールエリアの中で守る動きだったか",
                    &["5:1"],
                )?;
            if !saves {
                return Ok(Some(self.free_throw_against(by.team, &["7:8"])));
            }
        }
        if let Some(area) = self.state.ball.in_goal_area
            && let Some(r) = self.touch_in_goal_area(by, area)?
        {
            return Ok(Some(r));
        }
        if let Some(h) = self.handling_by(by) {
            return if h.phase == Phase::Bouncing {
                Ok(None)
            } else {
                Ok(Some(self.free_throw_against(by.team, &["7:7"])))
            };
        }
        if self.state.ball.thrower == Some(by) {
            return Ok(Some(self.free_throw_against(by.team, &["15:2", "15:8"])));
        }
        if self.state.ball.thrown == Some(Throw::SevenMetreThrow)
            && self.state.ball.thrower.is_some_and(|t| t.team == by.team)
        {
            return Ok(Some(self.free_throw_against(by.team, &["14:6", "15:7"])));
        }
        let keeper = self.state.is_goalkeeper(by);
        let b = &mut self.state.ball;
        b.handling = None;
        b.thrower = None;
        b.thrown = None;
        b.last_touch = Some(by);
        if let Some(f) = &mut b.flight {
            if f.by.team == by.team {
                // 味方が触れたので、投げた選手はもう一度触れてよい（7:7）。
                if !keeper {
                    f.by = by;
                }
            } else if keeper {
                f.rebounded = true;
            } else {
                f.blocked = true;
            }
        }
        Ok(None)
    }

    pub(super) fn ball_hits(&mut self, object: Object) -> Handled {
        self.require_in_play()?;
        match object {
            Object::Referee => Ok(Some(Ruling::new(Play::Continue, &["7:9"]))),
            Object::GoalFrame => {
                let b = &mut self.state.ball;
                // thrown は残す。直接の結果はまだ出ていない（2:4。終了の合図が鳴ればやり直し）。
                b.thrower = None;
                if let Some(f) = &mut b.flight {
                    f.rebounded = true;
                }
                Ok(None)
            }
            Object::Floor => {
                // 自分で投げて床に落ちたボールを取り直すのは、ドリブル 1 回と同じ（7:4）。
                if let Some(f) = self.state.ball.flight.clone()
                    && self.state.ball.last_touch == Some(f.by)
                    && self.state.ball.thrower.is_none()
                {
                    self.state.ball.handling = Some(Handling {
                        by: f.by,
                        phase: if f.dribble_used {
                            Phase::Tossed
                        } else {
                            Phase::Bouncing
                        },
                        steps: 0,
                        held_seconds: 0.0,
                        airborne_catch: false,
                        dribble_used: true,
                        caught_shot: false,
                    });
                } else if let Some(h) = &mut self.state.ball.handling
                    && h.phase == Phase::Tossed
                    && !h.dribble_used
                {
                    h.phase = Phase::Bouncing;
                    h.dribble_used = true;
                }
                Ok(None)
            }
            Object::Ceiling => {
                let team = self.last_touch_team()?.other();
                Ok(Some(Ruling::new(Play::Stop, &["11:1", "11:3"]).restart(
                    Restart::new(Throw::ThrowIn, team, Spot::NearestSideLine),
                )))
            }
        }
    }

    pub(super) fn last_touch_team(&mut self) -> Result<Team, Stop> {
        match self.state.ball.last_touch {
            Some(p) => Ok(p.team),
            None => self.ask_team(
                "last_touch",
                "最後にボールに触れたのはどちらのチームか",
                &["11:1", "11:2"],
            ),
        }
    }

    pub(super) fn stand_outside(&mut self, by: Person) -> Handled {
        self.require_in_play()?;
        if self.possession_or_ask()? != by.team {
            return Ok(None);
        }
        if self.yes(
            "already_told",
            "コートに戻るよう示しても戻らなかったか、同じチームが前にも同じことをしたか",
            &["7:10"],
        )? {
            return Ok(Some(self.free_throw_against(by.team, &["7:10"])));
        }
        Ok(Some(
            Ruling::new(Play::Continue, &["7:10"]).note("コートに戻るよう示す。罰則は無い"),
        ))
    }

    pub(super) fn forewarning(&mut self) -> Handled {
        self.require_in_play()?;
        self.possession_or_ask()?;
        self.state.forewarning = Some(Forewarning::default());
        Ok(None)
    }

    pub(super) fn obvious_passive_play(&mut self) -> Handled {
        self.require_in_play()?;
        let team = self.possession_or_ask()?;
        self.set_possession(team);
        let mut r = self.free_throw_against(team, &["7:11", "7:12"]);
        if let Some(x) = &mut r.restart {
            x.spot = Spot::Ball;
        }
        Ok(Some(r))
    }
}
