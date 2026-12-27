//! 時間・交代・外からの介入（2〜4・17・18 条）。

use super::foul::Offence;
use super::{Engine, Handled};
use crate::ruling::*;
use crate::scene::*;

impl Engine<'_> {
    pub(super) fn start_period(&mut self, throw_off: Option<Team>) -> Handled {
        if self.state.period == Period::BeforeGame {
            self.state.period = Period::FirstHalf;
        }
        let team = match self.state.period {
            Period::FirstHalf | Period::Overtime1First | Period::Overtime2First => {
                let Some(t) = throw_off else {
                    return self.invalid(
                        "前半（と延長の前半）は、コイントスで決まった throw_off のチームを書く",
                    );
                };
                self.state.first_throw_off = Some(t);
                t
            }
            Period::SecondHalf | Period::Overtime1Second | Period::Overtime2Second => {
                let first = match self.state.first_throw_off {
                    Some(t) => t,
                    None => self.ask_team(
                        "first_throw_off",
                        "前半（延長なら延長の前半）にスローオフをしたのはどちらか",
                        &["10:1"],
                    )?,
                };
                first.other()
            }
            _ => return self.invalid("start_period は、前後半か延長の始まりに使う"),
        };
        self.state.after_final_signal = false;
        self.state.stoppage = None;
        self.state.forewarning = None;
        self.state.ball = Ball::default();
        Ok(Some(Ruling::new(Play::Stop, &["10:1", "10:4"]).restart(
            Restart::new(Throw::ThrowOff, team, Spot::Centre),
        )))
    }

    pub(super) fn final_signal(&mut self) -> Handled {
        let pending = match &self.state.stoppage {
            Some(s) => s.restart.clone(),
            // フリースローか 7m スローを投げている最中か、宙にある（2:4）。
            None => match (&self.state.ball.flight, self.state.ball.thrown) {
                (Some(f), Some(throw)) => Some(Restart::new(
                    throw,
                    f.by.team,
                    if throw == Throw::SevenMetreThrow {
                        Spot::SevenMetreLine
                    } else {
                        Spot::Infraction
                    },
                )),
                _ => None,
            },
        }
        .filter(|r| matches!(r.throw, Throw::FreeThrow | Throw::SevenMetreThrow));
        self.state.remaining_seconds = Some(0.0);
        if let Some(r) = pending {
            self.state.after_final_signal = true;
            return Ok(Some(
                Ruling::new(Play::Stop, &["2:4", "2:5"])
                    .restart(r.whistled())
                    .note("このスローを行い（途中だったならやり直し）、直接の結果が出たら終わる"),
            ));
        }
        let next = match self.state.period {
            Period::FirstHalf => "ハーフタイムの後、後半（2:1）",
            Period::Overtime1First | Period::Overtime2First => {
                "1 分のハーフタイムの後、延長の後半（2:2）"
            }
            _ if self.state.white.goals != self.state.black.goals => "得点の多い方の勝ち（9:3）",
            Period::SecondHalf | Period::Overtime1Second => {
                "同点。勝者を決める試合なら、5 分の休憩の後に延長（2:2）"
            }
            _ => "同点。勝者を決める試合なら、大会の規定の方法（7m スローコンテストなど。2:2）",
        };
        let mut r = Ruling::new(Play::PeriodOver, &["2:3"]).note(next);
        if next.contains("2:2") {
            r.cite(&["2:2"]);
        }
        Ok(Some(r))
    }

    pub(super) fn signal_too_early(&mut self) -> Handled {
        let Some(s) = self.state.stoppage.take() else {
            return self.invalid("signal_too_early は final_signal の後に使う");
        };
        self.state.after_final_signal = false;
        self.state.remaining_seconds = None;
        let mut r = match s.restart.or(s.before_signal) {
            Some(x) => Ruling::new(Play::Stop, &["2:7", "13:3"]).restart(x.whistled()),
            // プレー中に鳴った。時計係の誤りで消えたチャンスは 7m スロー（14:1b）。
            None if self.state.ball.possession.is_some() && self.clear_chance()? => {
                let team = self.possession_or_ask()?;
                self.seven_metre_for(team, &["2:7", "14:1"])
            }
            None => self.neutral_stop(&["2:7"])?,
        };
        r.timeout = true;
        Ok(Some(r.note("選手をコートに残し、残りの時間を行う")))
    }

    pub(super) fn signal_too_late(&mut self) -> Handled {
        let note = match self.state.period {
            Period::FirstHalf | Period::Overtime1First | Period::Overtime2First => {
                "後半を、長くなった分だけ短くする"
            }
            _ => "もう何も変えられない",
        };
        Ok(Some(Ruling::new(Play::PeriodOver, &["2:7"]).note(note)))
    }

    pub(super) fn team_timeout(&mut self, team: Team) -> Handled {
        let refusal = self.timeout_refusal(team)?;
        let has_ball = self.possession_or_ask()? == team;
        if refusal.is_none() && has_ball {
            self.state.ball.possession = Some(team);
            let mut r = self.neutral_stop(&["2:10", "解釈3", "2:8"])?;
            r.timeout = true;
            r.restart = r.restart.map(Restart::whistled);
            let taken = TimeoutTaken {
                period: self.state.period,
                remaining_seconds: self.state.remaining_seconds,
            };
            self.state.team_mut(team).timeouts.push(taken);
            self.table_whistle = true;
            return Ok(Some(r.note("1 分のチームタイムアウトを認める")));
        }
        let why = refusal.unwrap_or("ボールを持っていないので、請求できない");
        // 認められない請求で競技を止めてしまい、明らかな得点チャンスを消したら 7m スロー（解釈 7）。
        if self.state.stoppage.is_none() && !has_ball && self.clear_chance()? {
            return Ok(Some(
                self.seven_metre_for(team.other(), &["2:10", "解釈7", "14:1"])
                    .note(why),
            ));
        }
        Ok(Some(self.neutral_stop(&["2:10", "解釈3"])?.note(why)))
    }

    /// 回数で認められない理由。
    fn timeout_refusal(&mut self, team: Team) -> Result<Option<&'static str>, super::Stop> {
        let period = self.state.period;
        if !matches!(period, Period::FirstHalf | Period::SecondHalf) {
            return Ok(Some("チームタイムアウトは正規の競技時間だけ。延長には無い"));
        }
        let taken = &self.state.team(team).timeouts;
        let this_half = taken.iter().filter(|t| t.period == period).count();
        let total = taken.len();
        let late = |s: Option<f64>| s.is_some_and(|s| s <= 300.0);
        match self.state.settings.team_timeouts {
            TeamTimeoutRule::OnePerHalf => {
                Ok((this_half >= 1).then_some("この前後半の 1 回をもう使った"))
            }
            TeamTimeoutRule::ThreePerGame => {
                if total >= 3 {
                    return Ok(Some("3 回をもう使った"));
                }
                if this_half >= 2 {
                    return Ok(Some("前後半は 2 回まで"));
                }
                let late_taken = taken
                    .iter()
                    .any(|t| t.period == Period::SecondHalf && late(t.remaining_seconds));
                if period == Period::SecondHalf && late_taken && late(self.state.remaining_seconds)
                {
                    return Ok(Some("最後の 5 分は 1 回まで"));
                }
                if total > 0
                    && !self.yes(
                        "opponent_had_ball_since",
                        "前のチームタイムアウトの後、相手が 1 度はボールを持ったか",
                        &["2:10", "解釈3"],
                    )?
                {
                    return Ok(Some("前の請求の後、相手がまだボールを持っていない"));
                }
                Ok(None)
            }
        }
    }

    /// 相手がボールを持っていて、これで明らかな得点チャンスが消えたか。
    fn destroys_clear_chance(&mut self, by: Team) -> Result<bool, super::Stop> {
        if self.state.stoppage.is_some() || self.state.ball.possession == Some(by) {
            return Ok(false);
        }
        self.clear_chance()
    }

    pub(super) fn faulty_substitution(&mut self, by: Person) -> Handled {
        self.entry(by, Level::Suspension, "4:5")
    }

    fn entry(&mut self, by: Person, level: Level, article: &'static str) -> Handled {
        let r = self.offence(Offence {
            by,
            level,
            article,
            conduct: false,
            immediate: true,
        })?;
        Ok(Some(r))
    }

    /// 明らかな得点チャンスを消した侵入は、8:10b の失格と報告書。そうでなければ通常の罰則。
    fn entry_that_may_destroy_chance(
        &mut self,
        by: Person,
        otherwise: Level,
        article: &'static str,
    ) -> Handled {
        if self.destroys_clear_chance(by.team)? {
            let mut r = self.seven_metre_for(by.team.other(), &[article, "8:10", "14:1", "解釈7"]);
            r.punishments = self.punish(by, Level::DisqualificationWithReport, "8:10", true);
            return Ok(Some(r));
        }
        self.entry(by, otherwise, article)
    }

    pub(super) fn illegal_entry(&mut self, by: Person) -> Handled {
        self.entry_that_may_destroy_chance(by, Level::Suspension, "4:6")
    }

    pub(super) fn official_enters(&mut self, by: Person) -> Handled {
        if !by.is_official() {
            return self.invalid("official_enters の by は役員（A〜E）");
        }
        self.entry_that_may_destroy_chance(by, Level::Progressive, "4:2")
    }

    pub(super) fn ineligible_player(&mut self, by: Person) -> Handled {
        self.entry(
            Person::responsible_official(by.team),
            Level::Progressive,
            "4:3",
        )
    }

    pub(super) fn extra_person_in_bench(&mut self, team: Team) -> Handled {
        self.entry(
            Person::responsible_official(team),
            Level::Progressive,
            "4:2",
        )
    }

    pub(super) fn wrong_uniform(&mut self, by: Person) -> Handled {
        let r = self.neutral_stop(&["4:7", "4:8"])?;
        Ok(Some(r.note(format!(
            "{by} に直させる。ボールの権利は移らない（指針）"
        ))))
    }

    pub(super) fn faulty_equipment(&mut self, by: Person) -> Handled {
        if self.state.period == Period::BeforeGame {
            return Ok(Some(
                Ruling::new(Play::Stop, &["4:9", "17:3"])
                    .note(format!("{by} は直すまで出られない")),
            ));
        }
        let mut r = if self.state.stoppage.is_none() && self.state.ball.possession == Some(by.team)
        {
            self.free_throw_against(by.team, &["4:9"])
        } else {
            self.neutral_stop(&["4:9"])?
        };
        r.punishments = self.punish(
            Person::responsible_official(by.team),
            Level::Progressive,
            "4:9",
            true,
        );
        Ok(Some(r.note(format!("{by} は直すまでコートを出る"))))
    }

    pub(super) fn treated_on_court(&mut self, by: Person) -> Handled {
        let mut r = self.neutral_stop(&["4:11", "解釈8"])?;
        r.timeout = true;
        r.restart = r.restart.map(Restart::whistled);
        if self.state.settings.injured_player_sits_out
            && !self.yes(
                "exempt",
                "相手の反則によるけがで、その相手に罰則が出たか、ゴールキーパーの頭にボールが当たったけがか",
                &["4:11", "解釈8"],
            )?
        {
            r = r.note(format!(
                "{by} はコートを出て、自分のチームの 3 回目の攻撃が終わるまで戻れない"
            ));
        }
        Ok(Some(r))
    }

    pub(super) fn return_after_treatment(
        &mut self,
        by: Person,
        completed_attacks: u8,
        excused: bool,
    ) -> Handled {
        if completed_attacks >= 3 || excused || !self.state.settings.injured_player_sits_out {
            return Ok(None);
        }
        self.entry(by, Level::Suspension, "4:11")
    }

    /// レフェリーが見ていないので罰則は出せない。注意だけで、8:6 と 8:10 なら報告書（解釈 7）。
    pub(super) fn reported_by_table(&mut self, by: Person, level: Level) -> Handled {
        let mut r = if self.destroys_clear_chance(by.team)? {
            self.seven_metre_for(by.team.other(), &["14:1", "解釈7"])
        } else {
            self.neutral_stop(&["解釈7"])?
        };
        if level == Level::DisqualificationWithReport {
            r.punishments.push(Punishment {
                to: by,
                kind: PunishmentKind::ReportOnly,
                reduction_minutes: 0,
                report: true,
                articles: vec!["解釈7"],
            });
        }
        Ok(Some(r.note(
            "レフェリーが見ていないので、罰則は出さずに口頭で注意する",
        )))
    }

    pub(super) fn unwarranted_whistle(&mut self) -> Handled {
        if self.state.stoppage.is_none() && self.clear_chance()? {
            let team = self.possession_or_ask()?;
            return Ok(Some(self.seven_metre_for(team, &["14:1", "解釈7"])));
        }
        Ok(Some(self.neutral_stop(&["解釈7"])?))
    }

    pub(super) fn outside_interference(&mut self) -> Handled {
        if self.state.stoppage.is_some() {
            return Ok(Some(self.neutral_stop(&[])?));
        }
        let team = self.possession_or_ask()?;
        if self.yes(
            "would_have_scored",
            "それが無ければ、ボールは必ずゴールに入っていたか",
            &["9:1"],
        )? {
            return Ok(Some(self.goal_for(team, &["9:1", "10:2"])));
        }
        if self.clear_chance()? {
            let mut r = self.seven_metre_for(team, &["14:1"]);
            r.timeout = true;
            return Ok(Some(r));
        }
        let mut r = self.neutral_stop(&[])?;
        r.timeout = true;
        Ok(Some(r))
    }

    pub(super) fn referees_differ_on_punishment(
        &mut self,
        by: Person,
        levels: [Level; 2],
        agreed: Option<Level>,
    ) -> Handled {
        let level = agreed.unwrap_or(levels[0].max(levels[1]));
        let mut r = self.offence(Offence {
            by,
            level,
            article: "17:6",
            conduct: false,
            immediate: true,
        })?;
        r.timeout = true;
        r.cite(&["2:8"]);
        Ok(Some(r))
    }

    pub(super) fn referees_differ_on_team(
        &mut self,
        throw: Throw,
        court_referee: Team,
        goal_line_referee: Team,
        agreed: Option<Team>,
    ) -> Handled {
        if court_referee == goal_line_referee {
            return self.invalid("2 人の意見が同じ。食い違ったときだけ使う");
        }
        let team = agreed.unwrap_or(court_referee);
        let mut r = Ruling::new(Play::Stop, &["17:7", "2:8", "15:5"])
            .restart(Restart::new(throw, team, throw.usual_spot()).whistled());
        r.timeout = true;
        Ok(Some(r))
    }

    pub(super) fn shootout_throw(&mut self, by: Person, scored: bool) -> Handled {
        if self.state.period != Period::Shootout {
            return self.invalid("shootout_throw は period が shootout のときに使う");
        }
        let t = &mut self.state.team_mut(by.team).shootout;
        t.taken += 1;
        t.goals += u32::from(scored);
        let (w, b) = (&self.state.white.shootout, &self.state.black.shootout);
        if w.taken.abs_diff(b.taken) > 1 {
            return self.invalid("2 チームは交互に投げる");
        }
        // 最初の 5 本は、残りを全部決めても届かなくなった時点。6 本目からは、同じ本数で差が付いた時点。
        let winner = if w.taken <= 5 && b.taken <= 5 {
            if w.goals > b.goals + (5 - b.taken) {
                Some(Team::White)
            } else if b.goals > w.goals + (5 - w.taken) {
                Some(Team::Black)
            } else {
                None
            }
        } else if w.taken == b.taken && w.goals != b.goals {
            Some(if w.goals > b.goals {
                Team::White
            } else {
                Team::Black
            })
        } else {
            None
        };
        Ok(winner.map(|t| {
            Ruling::new(Play::PeriodOver, &["2:2"]).note(match t {
                Team::White => "白の勝ち",
                Team::Black => "黒の勝ち",
            })
        }))
    }
}
