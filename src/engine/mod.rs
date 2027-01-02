//! 出来事を順に読み、判定を出して、次の状態へ進める。

mod ball;
mod foul;
mod goal_area;
mod position;
mod throws;
mod timing;

use serde_json::{Value, json};
use std::collections::BTreeSet;

use crate::ruling::*;
use crate::scene::*;

/// 判定を続けられない理由。
pub(crate) enum Stop {
    Ask(Box<Question>),
    /// 場面が成り立たない（持っていない人がパスした、など）。
    Invalid(String),
}

pub(crate) type Handled = Result<Option<Ruling>, Stop>;

/// 場面を読んで、判定か、足りない判断の問いを返す。場面が成り立たなければ Err。
pub fn judge(scene: &Scene) -> Result<Outcome, String> {
    read(scene, false).map(|(outcome, _)| outcome)
}

/// 競技が止まる判定が出たら、その後の出来事を読まずに終える。得点の後の笛か、笛を待たないスロー（フリースローは、相手への反則か、パッシブプレーの後だけ）を投げる所が後にあれば、続ける。
/// 読んだ出来事の数も返す。
pub(crate) fn judge_until_stop(scene: &Scene) -> Result<(Outcome, usize), String> {
    read(scene, true)
}

fn read(scene: &Scene, until_stop: bool) -> Result<(Outcome, usize), String> {
    let mut e = Engine {
        state: scene.state.clone(),
        judgments: &scene.judgments,
        used: BTreeSet::new(),
        key: String::new(),
        table_whistle: false,
        void_action: false,
    };
    e.check_positions()?;
    let mut rulings = Vec::new();
    let mut count = 0;
    for (i, event) in scene.events.iter().enumerate() {
        count = i + 1;
        e.key = format!("e{count}");
        let handled = match e.handle(event) {
            Ok(Some(r)) => e.advantage_to_defenders(r).map(Some),
            other => other,
        };
        match handled {
            Ok(None) => {}
            Ok(Some(r)) => {
                let r = e.finish(r);
                // 違反の後の動きは、競技が続くつもりで書かれているので、続けない。
                let fouled = matches!(event, Event::Foul { .. });
                // 笛が鳴ったと分かって書かれた動きなら、次に触るのは、フリースローを投げる人。
                let passive = ["7:11", "7:12"].iter().any(|a| r.articles.contains(a));
                let next = scene.events[count..].iter().find(|e| {
                    use Event::{BallInGoal, BallOut, Catch, Foul, Pass, Shot, TakeThrow};
                    matches!(
                        e,
                        TakeThrow { .. }
                            | Catch { .. }
                            | Pass { .. }
                            | Shot { .. }
                            | Foul { .. }
                            | BallOut { .. }
                            | BallInGoal { .. }
                    )
                });
                let called = passive && matches!(next, Some(Event::TakeThrow { .. }));
                let thrown = |s: &Restart| match s.throw {
                    Throw::GoalkeeperThrow | Throw::ThrowIn => !s.whistle,
                    Throw::FreeThrow => (fouled || called) && !s.whistle,
                    _ => false,
                };
                let thrown = r.restart.as_ref().is_some_and(thrown);
                let restarts = scene.events[count..].iter().any(|e| match e {
                    Event::Whistle => r.goal.is_some(),
                    Event::TakeThrow { .. } => thrown,
                    _ => false,
                });
                let stops = r.play != Play::Continue && !restarts;
                rulings.push(r);
                if until_stop && stops {
                    break;
                }
            }
            Err(Stop::Ask(q)) => {
                let outcome = Outcome::NeedsJudgment {
                    edition: EDITION,
                    rulings,
                    question: *q,
                };
                return Ok((outcome, count));
            }
            Err(Stop::Invalid(m)) => return Err(format!("{}: {m}", e.key)),
        }
    }
    // 効かなかった判断は、鍵の書き間違いか、場面の読み違い。黙って捨てない。
    let unused: Vec<&str> = scene
        .judgments
        .keys()
        .filter(|k| !e.used.contains(*k))
        .map(String::as_str)
        .collect();
    if !unused.is_empty() {
        return Err(format!("使われなかった判断: {}", unused.join(", ")));
    }
    let outcome = Outcome::Decided {
        edition: EDITION,
        rulings,
        state: Box::new(e.state),
    };
    Ok((outcome, count))
}

pub(crate) struct Engine<'a> {
    pub state: State,
    judgments: &'a std::collections::BTreeMap<String, Value>,
    used: BTreeSet<String>,
    key: String,
    /// チームタイムアウトの笛で止まっている。気づかれずに続いた動きは無効になる（2:9 注）。
    table_whistle: bool,
    /// いまの出来事が、その無効な動きの中の反則。罰則だけが残る。
    void_action: bool,
}

impl Engine<'_> {
    fn handle(&mut self, event: &Event) -> Handled {
        use Event::*;
        match *event {
            Move { by, ref to } => self.move_player(by, to),
            BallAt { at } => self.ball_at(at),

            Catch { by, feet } => match self.catch(by, feet)? {
                None => self.catch_at_position(by, feet),
                ruling => Ok(ruling),
            },
            Foot { by, dragged } => self.foot(by, dragged),
            Land { by, feet } => self.land(by, feet),
            Wait { by, seconds } => self.wait(by, seconds),
            Bounce { by } => self.bounce(by),
            Toss { by } => self.toss(by),
            Fumble { by } => self.fumble(by),
            Pass { by } => self.release(by, FlightKind::Pass),
            Shot { by } => self.release(by, FlightKind::Shot),
            Touch { by, with, outside } => self.touch(by, with, outside),
            BallHits { object } => self.ball_hits(object),
            StandOutside { by } => self.stand_outside(by),
            Forewarning => self.forewarning(),
            ObviousPassivePlay => self.obvious_passive_play(),

            EnterGoalArea { by, area } => self.enter_goal_area(by, area),
            BallInGoalArea { area, motion } => self.ball_in_goal_area(area, motion),
            GoalkeeperControls { by } => self.goalkeeper_controls(by),
            GoalkeeperLeavesWithBall { by } => self.goalkeeper_leaves_with_ball(by),
            GoalkeeperReachesOutside { by } => self.goalkeeper_ball_fault(by, "5:7"),
            GoalkeeperTakesBallIn { by } => self.goalkeeper_ball_fault(by, "5:8"),
            GoalkeeperKicksOutgoingBall { by } => self.goalkeeper_ball_fault(by, "5:10"),
            PlayIntoOwnArea { by, result } => self.play_into_own_area(by, result),

            Foul { by, on } => self.foul(by, on),
            GoalkeeperCollision { by, on } => self.goalkeeper_collision(by, on),
            Misconduct { by, act } => self.misconduct(by, act),
            InterfereWithThrow { by } => self.interfere_with_throw(by),

            BallInGoal { goal } => self.ball_in_goal(goal),
            GoalFoundInvalid {
                stopped_before,
                restart,
            } => self.goal_found_invalid(stopped_before, restart),
            BallOut { line, end } => self.ball_out(line, end),
            Whistle => self.whistle(),
            TakeThrow { by, fault } => self.take_throw(by, fault),
            FaultBeforeThrow { by } => self.fault_before_throw(by),
            DelayOwnThrow { by } => self.delay_own_throw(by),

            StartPeriod { throw_off } => self.start_period(throw_off),
            FinalSignal => self.final_signal(),
            SignalTooEarly => self.signal_too_early(),
            SignalTooLate => self.signal_too_late(),
            TeamTimeout { team } => self.team_timeout(team),
            FaultySubstitution { by } => self.faulty_substitution(by),
            IllegalEntry { by } => self.illegal_entry(by),
            OfficialEnters { by } => self.official_enters(by),
            IneligiblePlayer { by } => self.ineligible_player(by),
            ExtraPersonInBench { team } => self.extra_person_in_bench(team),
            WrongUniform { by } => self.wrong_uniform(by),
            FaultyEquipment { by } => self.faulty_equipment(by),
            TreatedOnCourt { by } => self.treated_on_court(by),
            ReturnAfterTreatment {
                by,
                completed_attacks,
                excused,
            } => self.return_after_treatment(by, completed_attacks, excused),
            ReportedByTable { by, level } => self.reported_by_table(by, level),
            UnwarrantedWhistle => self.unwarranted_whistle(),
            OutsideInterference => self.outside_interference(),
            NeutralStop => self.neutral_stop(&[]).map(Some),
            RefereesDifferOnPunishment { by, levels, agreed } => {
                self.referees_differ_on_punishment(by, levels, agreed)
            }
            RefereesDifferOnTeam {
                throw,
                court_referee,
                goal_line_referee,
                agreed,
            } => self.referees_differ_on_team(throw, court_referee, goal_line_referee, agreed),
            ShootoutThrow { by, scored } => self.shootout_throw(by, scored),
        }
    }

    /// 攻める側の違反でも、相手がすぐにボールを得たなら止めない（13:2）。
    fn advantage_to_defenders(&mut self, mut r: Ruling) -> Result<Ruling, Stop> {
        // すぐに止める違反（4:2〜3・4:5〜6）と、審判がもう止めている場面（4:9・7:11・17:6）には当てない。
        const STOPS_AT_ONCE: [&str; 7] = ["4:2", "4:3", "4:5", "4:6", "4:9", "7:11", "17:6"];
        let free_throw = r
            .restart
            .as_ref()
            .filter(|x| x.throw == Throw::FreeThrow)
            .map(|x| x.team);
        let Some(defenders) = free_throw else {
            return Ok(r);
        };
        if r.play != Play::Stop
            || !r.articles.contains(&"13:1a")
            || r.articles.iter().any(|a| STOPS_AT_ONCE.contains(a))
            || self.state.stoppage.is_some()
            || self.state.after_final_signal
            || !self.yes(
                "loses_ball",
                "違反の後、相手がすぐにボールを得たか",
                &["13:2"],
            )?
        {
            return Ok(r);
        }
        r.play = Play::Continue;
        r.restart = None;
        r.articles.retain(|a| !["13:1a", "13:6"].contains(a));
        r.cite(&["13:2"]);
        if !r.punishments.is_empty() {
            r = r.note("罰則は、相手の不利にならなければすぐに、そうでなければこの場面が終わってから示す（13:2）");
        }
        self.set_possession(defenders);
        self.state.ball = Ball {
            possession: Some(defenders),
            ..Ball::default()
        };
        Ok(r)
    }

    /// 判定を次の状態へ戻す。
    fn finish(&mut self, mut r: Ruling) -> Ruling {
        r.event.clone_from(&self.key);
        if r.punishments.iter().any(|p| p.reduction_minutes > 0) {
            r.timeout = true;
        }
        if r.punishments
            .iter()
            .any(|p| p.kind == PunishmentKind::Disqualification)
        {
            r.timeout = true;
        }
        if r.timeout {
            r.cite(&["2:8"]);
        }
        if let Some(t) = r.goal {
            self.state.team_mut(t).goals += 1;
            self.state.last_goal = Some(LastGoal {
                team: t,
                fixed: false,
            });
        }
        // 守る側に罰則が出ると、予告合図は消える（付属の解釈 4 D）。
        // 笛で止まった後の、無効な動きへの罰則では消えない（JHA 問題集 2-53）。
        let void_action = std::mem::take(&mut self.void_action);
        if let Some(att) = self.state.ball.possession
            && !void_action
            && r.punishments.iter().any(|p| p.to.team != att)
        {
            self.state.forewarning = None;
        }
        if r.play == Play::Continue {
            return r;
        }
        if r.play == Play::PeriodOver {
            r.restart = None;
        }
        // 15:5b: タイムアウトの後と、警告の後の再開には笛が要る。
        if let Some(restart) = &mut r.restart
            && (r.timeout || !r.punishments.is_empty())
        {
            restart.whistle = true;
        }
        self.state.positions.forget();
        let previous = self.state.stoppage.take().unwrap_or_default();
        let period_start = (previous.period_start || r.articles.contains(&"10:1"))
            && r.restart
                .as_ref()
                .is_some_and(|x| x.throw == Throw::ThrowOff);
        let mut given = previous.given;
        given.extend(r.punishments.iter().map(|p| Given {
            to: p.to,
            kind: p.kind,
            reduction_minutes: p.reduction_minutes,
        }));
        if let Some(restart) = &r.restart {
            self.track_forewarning_at_stop(restart);
            self.state.ball.possession = Some(restart.team);
        }
        self.state.stoppage = Some(Stoppage {
            before_signal: if r.play == Play::PeriodOver {
                previous.restart.or(previous.before_signal)
            } else {
                None
            },
            restart: r.restart.clone(),
            whistled: false,
            period_start,
            accepted: Vec::new(),
            given,
        });
        self.state.ball = Ball {
            possession: self.state.ball.possession,
            last_touch: self.state.ball.last_touch,
            ..Ball::default()
        };
        r
    }

    fn track_forewarning_at_stop(&mut self, restart: &Restart) {
        let max = self.state.settings.max_passes_after_forewarning;
        let same_team = self.state.ball.possession == Some(restart.team);
        let Some(f) = &mut self.state.forewarning else {
            return;
        };
        match restart.throw {
            Throw::FreeThrow | Throw::ThrowIn | Throw::GoalkeeperThrow if same_team => {
                f.restarted(max);
            }
            _ => self.state.forewarning = None,
        }
    }

    // --- 判断を聞く ---

    pub fn ask(
        &mut self,
        name: &str,
        text: &str,
        articles: &[&'static str],
        choices: Vec<Choice>,
    ) -> Result<Value, Stop> {
        let key = format!("{}.{name}", self.key);
        match self.judgments.get(&key) {
            Some(v) if choices.iter().any(|c| &c.answer == v) => {
                self.used.insert(key);
                Ok(v.clone())
            }
            Some(v) => {
                let list: Vec<String> = choices.iter().map(|c| c.answer.to_string()).collect();
                Err(Stop::Invalid(format!(
                    "判断 {key} の答え {v} は選べません。選べるのは {}",
                    list.join(" / ")
                )))
            }
            None => Err(Stop::Ask(Box::new(Question {
                key,
                text: text.to_string(),
                choices,
                articles: articles.to_vec(),
            }))),
        }
    }

    pub fn yes(&mut self, name: &str, text: &str, articles: &[&'static str]) -> Result<bool, Stop> {
        let choices = vec![
            Choice {
                answer: json!(true),
                meaning: "はい",
            },
            Choice {
                answer: json!(false),
                meaning: "いいえ",
            },
        ];
        Ok(self.ask(name, text, articles, choices)? == json!(true))
    }

    pub fn ask_team(
        &mut self,
        name: &str,
        text: &str,
        articles: &[&'static str],
    ) -> Result<Team, Stop> {
        let choices = vec![
            Choice {
                answer: json!("white"),
                meaning: "白",
            },
            Choice {
                answer: json!("black"),
                meaning: "黒",
            },
        ];
        let v = self.ask(name, text, articles, choices)?;
        Ok(if v == json!("white") {
            Team::White
        } else {
            Team::Black
        })
    }

    pub fn possession_or_ask(&mut self) -> Result<Team, Stop> {
        match self.state.possession() {
            Some(t) => Ok(t),
            None => self.ask_team(
                "possession",
                "そのとき、どちらのチームのボールだったか（どちらでもなければ、最後に持っていた方）",
                &["13:4"],
            ),
        }
    }

    pub fn clear_chance(&mut self) -> Result<bool, Stop> {
        self.yes(
            "clear_chance",
            "相手の明らかな得点チャンスが、これで失われたか（ゴールエリアの前で、正しい守り方では誰にも止められずに打てた・\
             速攻で前にゴールキーパーしかいなかった・空のゴールへじゃまされずに投げられた、のどれか。ボールを受ければすぐそうできた場合も含む）",
            &["14:1", "解釈6"],
        )
    }

    pub fn is_last_30_seconds(&mut self) -> Result<bool, Stop> {
        if !self.state.period.has_last_30_seconds() || self.state.after_final_signal {
            return Ok(false);
        }
        match self.state.remaining_seconds {
            Some(s) => Ok(s <= 30.0),
            None => self.yes("last_30_seconds", "競技の最後の 30 秒だったか", &["8:11"]),
        }
    }

    // --- 部品 ---

    pub fn invalid<T>(&self, m: impl Into<String>) -> Result<T, Stop> {
        Err(Stop::Invalid(m.into()))
    }

    pub fn require_in_play(&self) -> Result<(), Stop> {
        if self.state.stoppage.is_some() {
            return self.invalid(
                "競技は止まっている。先に再開する（whistle と take_throw、または start_period）",
            );
        }
        Ok(())
    }

    /// 違反した側の相手のフリースロー。
    pub fn free_throw_against(&self, offender: Team, articles: &[&'static str]) -> Ruling {
        let article = if self.state.ball.possession == Some(offender) {
            "13:1a"
        } else {
            "13:1b"
        };
        let mut r = Ruling::new(Play::Stop, articles).restart(Restart::new(
            Throw::FreeThrow,
            offender.other(),
            Spot::Infraction,
        ));
        r.cite(&[article]);
        r
    }

    pub fn seven_metre_for(&self, team: Team, articles: &[&'static str]) -> Ruling {
        Ruling::new(Play::Stop, articles).restart(Restart::new(
            Throw::SevenMetreThrow,
            team,
            Spot::SevenMetreLine,
        ))
    }

    /// ボールを持つ側を変える。変われば攻撃が終わるので、予告合図も消える。
    pub fn set_possession(&mut self, team: Team) {
        if self.state.ball.possession != Some(team) {
            self.state.forewarning = None;
        }
        self.state.ball.possession = Some(team);
    }

    /// 違反は無いのに止めた。持っていた側が続ける（13:4）。中断中なら、もとの再開のまま（13:3）。
    pub fn neutral_stop(&mut self, articles: &[&'static str]) -> Result<Ruling, Stop> {
        let mut r = Ruling::new(Play::Stop, articles);
        if let Some(s) = &self.state.stoppage {
            r.restart = s.restart.clone();
            r.cite(&["13:3"]);
        } else {
            let team = self.possession_or_ask()?;
            r.restart = Some(Restart::new(Throw::FreeThrow, team, Spot::Ball).whistled());
            r.cite(&["13:4", "15:5"]);
        }
        Ok(r)
    }
}
