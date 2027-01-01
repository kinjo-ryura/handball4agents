//! 反則とスポーツマンシップに反する行為（8 条）、罰則（16 条）。

use serde_json::json;

use super::{Engine, Handled, Stop};
use crate::ruling::*;
use crate::scene::*;

/// 1 つの違反。どの段階の罰則になり、どこまでアドバンテージを見られるか。
pub(super) struct Offence {
    pub by: Person,
    pub level: Level,
    pub article: &'static str,
    /// スポーツマンシップに反する行為（16:9 の例外に効く）。体への反則なら false。
    pub conduct: bool,
    /// すぐに止める（4:2〜3・4:5〜6。13:2 と 14:2 を当てない）。
    pub immediate: bool,
}

/// 段階ごとの、見えたこと。段階の名前で聞くと、知りたい判定そのものを、聞いた人に決めさせることになる。
type Seen = &'static [(Level, &'static str)];

/// 8:3〜8:6 の材料と例から。
const FOUL_SEEN: Seen = &[
    (
        Level::None,
        "ボールを取りにいく・前をふさぐなどの守りの中の軽い接触で、主に体をねらったものではない",
    ),
    (
        Level::Progressive,
        "主に体をねらった（つかむ・押す・ぶつかるなど）。下のどれにも当たらない",
    ),
    (
        Level::Suspension,
        "相手が危ないのに構わずした。例: 勢いが強い・速く走っている相手にした・長くつかんだ・引き倒した・頭や首に当たった・\
         胴や投げる腕を強くたたいた・跳んだ相手の足をつかむなどして体勢を崩そうとした・すごい勢いでぶつかった",
    ),
    (
        Level::Disqualification,
        "けがをさせかねない危なさだった。例: 走る・跳ぶ・投げる途中の相手が、身を守れない崩れ方や落ち方をした・相手が身構えられない所へした・\
         顔や首への特に激しい接触・相手の体を気に掛けない無謀なやり方",
    ),
    (
        Level::DisqualificationWithReport,
        "なぐる・蹴るような暴力に近かったか、大けがになりかねない特に危険なやり方だった。または、プレーと関係なく、わざとけがをさせようとした",
    ),
];

/// 名前のある行為（`Act`）と比べて選ぶ。
const CONDUCT_SEEN: Seen = &[
    (
        Level::Progressive,
        "激しくない抗議・言葉や身ぶりで絡む・スローを遅らせる、と同じくらい",
    ),
    (
        Level::Suspension,
        "大声や激しい身ぶりの抗議・相手のボールになったのに放さない、と同じくらい",
    ),
    (
        Level::Disqualification,
        "見せつけるようにボールを投げ捨てる・中断中に相手へボールを投げつける・仕返し、と同じくらい",
    ),
    (
        Level::DisqualificationWithReport,
        "侮辱・脅し、と同じくらい",
    ),
];

impl Engine<'_> {
    pub(super) fn foul(&mut self, by: Person, on: Person) -> Handled {
        if by == on {
            return self.invalid("foul の by と on が同じ人");
        }
        self.void_action = self.table_whistle && self.state.stoppage.is_some();
        let level = self.ask_level(
            "severity",
            "どんな反則に見えたか（した側の位置・当たった所・勢い・相手への影響を合わせて、一番近いもの）",
            &["8:2", "8:3", "8:4", "8:5", "8:6"],
            FOUL_SEEN,
        )?;
        let article = match level {
            Level::None => "8:2",
            Level::Progressive => "8:3",
            Level::Suspension => "8:4",
            Level::Disqualification => "8:5",
            Level::DisqualificationWithReport => "8:6",
        };
        self.offence(Offence {
            by,
            level,
            article,
            conduct: false,
            immediate: false,
        })
        .map(Some)
    }

    pub(super) fn ask_level(
        &mut self,
        name: &str,
        text: &str,
        articles: &[&'static str],
        seen: Seen,
    ) -> Result<Level, Stop> {
        let choices = seen
            .iter()
            .map(|(l, m)| Choice {
                answer: json!(l),
                meaning: m,
            })
            .collect();
        let v = self.ask(name, text, articles, choices)?;
        serde_json::from_value(v).map_err(|e| Stop::Invalid(e.to_string()))
    }

    pub(super) fn goalkeeper_collision(&mut self, by: Person, on: Person) -> Handled {
        self.require_in_play()?;
        if !self.state.is_goalkeeper(by) || by.team == on.team {
            return self.invalid("goalkeeper_collision の by は、相手チームのゴールキーパー");
        }
        if self.yes(
            "attack_continues",
            "衝突しても、相手のチームは攻撃を続けられたか",
            &["13:2", "14:2"],
        )? {
            let mut r = Ruling::new(Play::Continue, &["8:5", "14:2"]);
            r.punishments = self.punish(by, Level::Disqualification, "8:5", false);
            return Ok(Some(
                r.note("罰則は、この攻撃の場面が終わってから示す（13:2）"),
            ));
        }
        // 8:5 注: 相手がボールに届いたはずなら、守る側の位置に関係なく 7m スロー（解釈 6b）。
        let seven = self.yes(
            "would_have_reached_ball",
            "違反が無ければ、相手はボールに届いたか",
            &["8:5", "解釈6"],
        )?;
        let mut r = if seven {
            self.seven_metre_for(on.team, &["8:5", "14:1", "解釈6"])
        } else {
            self.state.ball.possession = Some(on.team);
            self.free_throw_against(by.team, &["8:5"])
        };
        r.punishments = self.punish(by, Level::Disqualification, "8:5", false);
        Ok(Some(r.note(
            "同じ向きに走っていたときと、相手が衝突を避けられたときは当てはまらない（8:5 の指針）",
        )))
    }

    pub(super) fn misconduct(&mut self, by: Person, act: Act) -> Handled {
        use Level::*;
        let (level, article) = match act {
            Act::Protest
            | Act::Harass
            | Act::Exaggerate
            | Act::LegBlock
            | Act::RepeatedAreaEntry => (Progressive, "8:7"),
            Act::IgnoreBleedingInstruction => (Progressive, "4:10"),
            Act::LateGoalkeeperChange => (Progressive, "14:10"),
            Act::LoudProtest
            | Act::KeepBall
            | Act::BlockBallInBench
            | Act::ShotAtGoalkeeperHead
            | Act::ThrowAtDefenderHead
            | Act::ClearLegBlock
            | Act::Simulation
            | Act::OfficialAccidentalTouch => (Suspension, "8:8"),
            Act::ThrowBallAway | Act::RefuseToSave | Act::ThrowBallAtOpponent | Act::Revenge => {
                (Disqualification, "8:9")
            }
            Act::InsultOrThreat => (DisqualificationWithReport, "8:10"),
            Act::Other => {
                let level = self.ask_level(
                    "severity",
                    "スポーツマンシップに反する行為は、どれと同じくらいに見えたか",
                    &["8:7", "8:8", "8:9", "8:10"],
                    CONDUCT_SEEN,
                )?;
                let article = match level {
                    None | Progressive => "8:7",
                    Suspension => "8:8",
                    Disqualification => "8:9",
                    DisqualificationWithReport => "8:10",
                };
                (level, article)
            }
        };
        self.offence(Offence {
            by,
            level,
            article,
            conduct: true,
            immediate: false,
        })
        .map(Some)
    }

    pub(super) fn interfere_with_throw(&mut self, by: Person) -> Handled {
        let restart = match &self.state.stoppage {
            Some(s) => s.restart.clone(),
            // もう投げた後。影響を受けた側のフリースローからやり直す（15:9）。
            Option::None => match (self.state.ball.thrower, self.state.ball.thrown) {
                (Some(t), Some(throw)) => {
                    let spot = if throw == Throw::SevenMetreThrow {
                        Spot::SevenMetreLine
                    } else {
                        Spot::Infraction
                    };
                    let again = if throw == Throw::SevenMetreThrow {
                        throw
                    } else {
                        Throw::FreeThrow
                    };
                    Some(Restart::new(again, t.team, spot).whistled())
                }
                _ => Option::None,
            },
        };
        let Some(restart) = restart.filter(|r| r.team != by.team) else {
            return self.invalid("interfere_with_throw は、相手のスローの前か、投げた直後に使う");
        };
        // 中断中として裁く（投げた直後の妨害も、スローの実施への妨害）。
        if self.state.stoppage.is_none() {
            self.state.stoppage = Some(Stoppage {
                restart: Some(restart),
                ..Stoppage::default()
            });
        }
        if self.is_last_30_seconds()? && self.denies_chance()? {
            return Ok(Some(self.last_30_out_of_play(by, "15:9", Level::None)));
        }
        let (level, article) = if self.yes(
            "actively_prevents",
            "スローをさせないように、積極的に妨げたか（いいえ = 3m を守らないなどで遅らせた）",
            &["8:7", "8:8"],
        )? {
            (Level::Suspension, "8:8")
        } else {
            (Level::Progressive, "8:7")
        };
        if self.blocks_direct_throw_at_empty_goal(by.team)? {
            let mut r = self.seven_metre_for(by.team.other(), &[article, "15:9", "14:1", "解釈6"]);
            r.punishments = self.punish(by, level, article, true);
            return Ok(Some(r));
        }
        let mut r = Ruling::new(Play::Stop, &[article, "15:9"]);
        r.restart = self.state.stoppage.as_ref().and_then(|s| s.restart.clone());
        r.punishments = self.punish(by, level, article, true);
        // 15:9: 影響を受けたスローは、フリースローからやり直す（7m スローは 7m スロー）。
        if !self.state.after_final_signal
            && let Some(x) = r.restart.clone()
            && !matches!(x.throw, Throw::SevenMetreThrow | Throw::FreeThrow)
            && self.yes(
                "throw_affected",
                "妨害で、スローがうまくできなかったか",
                &["15:9"],
            )?
        {
            r.restart = Some(Restart::new(Throw::FreeThrow, x.team, Spot::Infraction).whistled());
        }
        Ok(Some(r))
    }

    fn denies_chance(&mut self) -> Result<bool, Stop> {
        self.yes(
            "denies_chance",
            "相手がシュートを打つか、明らかな得点チャンスを得るのを、これで妨げたか",
            &["8:11"],
        )
    }

    /// 守る側にゴールキーパーがいないとき、スローから空のゴールへ直接打つのを妨げたか
    /// （解釈 6c と 14:1 の指針。ボールが止まっていても当てはまる）。
    fn blocks_direct_throw_at_empty_goal(&mut self, defending: Team) -> Result<bool, Stop> {
        let direct = self
            .state
            .stoppage
            .as_ref()
            .and_then(|s| s.restart.as_ref())
            .is_some_and(|r| r.team != defending && r.throw != Throw::SevenMetreThrow);
        if !direct
            || self.state.after_final_signal
            || self.state.team(defending).goalkeeper.is_some()
        {
            return Ok(false);
        }
        self.yes(
            "clear_chance",
            "相手が、スローから空のゴールへ直接、邪魔されずに打とうとしていたか",
            &["14:1", "解釈6"],
        )
    }

    /// 8:11a: 最後の 30 秒、ボールが止まっているときの妨害。失格と 7m スロー。
    fn last_30_out_of_play(&mut self, by: Person, article: &'static str, level: Level) -> Ruling {
        let mut r = self.seven_metre_for(by.team.other(), &["8:11", "14:1"]);
        r.cite(&[article]);
        r.punishments = self.punish(by, level.max(Level::Disqualification), "8:11", true);
        r
    }

    /// 違反を裁く。止めるか・再開のしかた・罰則を決める。
    pub(super) fn offence(&mut self, o: Offence) -> Result<Ruling, Stop> {
        let opponent = o.by.team.other();
        match self.state.period {
            Period::BeforeGame | Period::AfterGame => return Ok(self.outside_playing_time(&o)),
            Period::Shootout => return self.during_shootout(&o),
            _ => {}
        }
        // 再開の笛の後の体への反則と不正入場は、投げる前でもプレー中と同じに裁く
        // （JHA 問題集 8-34・15-27・16-24）。7m スローと、終了の合図の後のスローは、そのスローを行う。
        if !o.conduct && !self.state.after_final_signal {
            let live = self
                .state
                .stoppage
                .as_ref()
                .filter(|s| s.whistled)
                .and_then(|s| s.restart.as_ref())
                .filter(|r| r.throw != Throw::SevenMetreThrow)
                .map(|r| r.team);
            if let Some(team) = live {
                // ボールはまだ手を離れていないので、最後の 30 秒は 8:11a のまま。
                if team != o.by.team
                    && o.level > Level::None
                    && self.is_last_30_seconds()?
                    && self.denies_chance()?
                {
                    return Ok(self.last_30_out_of_play(o.by, o.article, o.level));
                }
                self.state.stoppage = None;
                self.state.ball.possession = Some(team);
            }
        }
        if self.state.stoppage.is_some() {
            return self.offence_out_of_play(&o);
        }
        // 攻めている側の違反。
        if self.state.ball.possession == Some(o.by.team) {
            let mut r = self.free_throw_against(o.by.team, &[o.article]);
            r.punishments = self.punish(o.by, o.level, o.article, o.conduct);
            return Ok(r);
        }
        if !o.immediate
            && self.yes(
                "attack_continues",
                "違反があっても、相手はボールと体を保って攻撃を続けられたか",
                &["13:2", "14:2"],
            )?
        {
            let mut r = Ruling::new(Play::Continue, &[o.article, "13:2"]);
            r.punishments = self.punish(o.by, o.level, o.article, o.conduct);
            if !r.punishments.is_empty() {
                r = r.note("罰則は、この攻撃の場面が終わってから示す（13:2）");
            }
            return Ok(r);
        }
        let severe = matches!(
            o.level,
            Level::Disqualification | Level::DisqualificationWithReport
        );
        let mut r = if severe && self.is_last_30_seconds()? && self.denies_chance()? {
            self.seven_metre_for(opponent, &[o.article, "8:11", "14:1"])
        } else if self.clear_chance()? {
            self.seven_metre_for(opponent, &[o.article, "14:1"])
        } else {
            self.free_throw_against(o.by.team, &[o.article])
        };
        r.punishments = self.punish(o.by, o.level, o.article, o.conduct);
        if let Some(x) = &mut r.restart
            && x.throw == Throw::FreeThrow
            && !r.punishments.is_empty()
        {
            x.spot = Spot::BetterOfInfractionAndBall;
            r.cite(&["13:6"]);
        }
        Ok(r)
    }

    fn offence_out_of_play(&mut self, o: &Offence) -> Result<Ruling, Stop> {
        let restart = self.state.stoppage.as_ref().and_then(|s| s.restart.clone());
        let defends = restart.as_ref().is_some_and(|r| r.team != o.by.team);
        if defends && o.level > Level::None && self.is_last_30_seconds()? && self.denies_chance()? {
            return Ok(self.last_30_out_of_play(o.by, o.article, o.level));
        }
        if defends && !o.immediate && self.blocks_direct_throw_at_empty_goal(o.by.team)? {
            let mut r = self.seven_metre_for(o.by.team.other(), &[o.article, "14:1", "解釈6"]);
            r.punishments = self.punish(o.by, o.level, o.article, o.conduct);
            return Ok(r);
        }
        let mut r = Ruling::new(Play::Stop, &[o.article]);
        if restart.is_none() {
            r.play = Play::PeriodOver;
        } else {
            r.cite(&["13:3"]);
        }
        r.restart = restart;
        r.punishments = self.punish(o.by, o.level, o.article, o.conduct);
        Ok(r)
    }

    /// 競技時間の外（16:11）。
    fn outside_playing_time(&mut self, o: &Offence) -> Ruling {
        let mut r = Ruling::new(Play::Stop, &[o.article, "16:11"]);
        if self.state.period == Period::AfterGame {
            r.punishments.push(Punishment {
                to: o.by,
                kind: PunishmentKind::ReportOnly,
                reduction_minutes: 0,
                report: true,
                articles: vec!["16:11"],
            });
            return r;
        }
        match o.level {
            Level::None => {}
            Level::Progressive | Level::Suspension => {
                self.state.team_mut(o.by.team).record_mut(o.by.id).warnings += 1;
                r.punishments.push(Punishment {
                    to: o.by,
                    kind: PunishmentKind::Warning,
                    reduction_minutes: 0,
                    report: false,
                    articles: vec!["16:11"],
                });
            }
            Level::DisqualificationWithReport => {
                self.state
                    .team_mut(o.by.team)
                    .record_mut(o.by.id)
                    .disqualified = true;
                r.punishments.push(Punishment {
                    to: o.by,
                    kind: PunishmentKind::Disqualification,
                    reduction_minutes: 0,
                    report: true,
                    articles: vec!["16:11"],
                });
                r = r.note("チームは 16 人の選手と 5 人の役員で始めてよい（16:11b）");
            }
            Level::Disqualification => {
                r = r.note("16:11 は、競技時間の外での 8:5・8:9 の扱いを書いていない");
            }
        }
        r
    }

    /// 7m スローコンテストの間は 16:6 だけが当たる（16:10）。
    fn during_shootout(&mut self, o: &Offence) -> Result<Ruling, Stop> {
        let mut r = Ruling::new(Play::Stop, &[o.article, "16:10"]);
        let severe = o.level >= Level::Disqualification
            || self.yes(
                "significant_or_repeated",
                "重大な行為か、繰り返しの行為だったか",
                &["2:2", "16:6", "16:10"],
            )?;
        if severe {
            self.state
                .team_mut(o.by.team)
                .record_mut(o.by.id)
                .disqualified = true;
            r.punishments.push(Punishment {
                to: o.by,
                kind: PunishmentKind::Disqualification,
                reduction_minutes: 0,
                report: o.level == Level::DisqualificationWithReport,
                articles: vec!["16:6", "16:10"],
            });
            r = r.note("5 人に挙がっていた選手なら、別の選手に替える（2:2 注）");
        }
        Ok(r)
    }

    /// 段階と、これまでの罰則から、出す罰則を決めて記録する（16 条）。
    pub(super) fn punish(
        &mut self,
        to: Person,
        level: Level,
        article: &'static str,
        conduct: bool,
    ) -> Vec<Punishment> {
        use PunishmentKind::*;
        if level == Level::None {
            return Vec::new();
        }
        let before: Vec<Given> = self
            .state
            .stoppage
            .iter()
            .flat_map(|s| s.given.iter().filter(|g| g.to == to).cloned())
            .collect();
        let team = self.state.team(to.team);
        let record = team.record(to.id);
        let severe = level >= Level::Disqualification;
        let report = level == Level::DisqualificationWithReport;
        let mut out = Punishment {
            to,
            kind: Warning,
            reduction_minutes: 0,
            report,
            articles: vec![article],
        };

        let had = |k: PunishmentKind| before.iter().any(|g| g.kind == k);
        if record.disqualified && !had(Disqualification) {
            // 再開の後の、もう失格になっている人の行為（16:8 の指針）。
            out.kind = ReportOnly;
            out.report = true;
            out.articles.push("16:8");
            return vec![out];
        }
        if had(Disqualification) {
            // 4 分に延びる例外は選手だけ。役員は一番重い罰則だけになる（16:9）。
            if !conduct || (to.is_official() && !report) {
                return Vec::new(); // 16:9: 一番重い罰則だけ
            }
            out.kind = if report {
                Disqualification
            } else {
                TeamReduction
            };
            out.articles.push("16:9");
        } else if had(Suspension) && !to.is_official() {
            if !conduct && !severe {
                return Vec::new();
            }
            out.kind = if severe || record.suspensions >= 2 {
                Disqualification
            } else {
                Suspension
            };
            out.articles.push("16:9");
        } else if to.is_official() {
            let warned = team.total(true, |r| r.warnings) > 0;
            let suspended = team.total(true, |r| r.suspensions) > 0;
            out.kind = match level {
                Level::Progressive if !warned && !suspended => Warning,
                Level::Progressive | Level::Suspension if !suspended => Suspension,
                _ => Disqualification,
            };
        } else {
            let can_warn = record.warnings == 0
                && record.suspensions == 0
                && team.total(false, |r| r.warnings) < 3;
            out.kind = match level {
                Level::Progressive if can_warn => Warning,
                Level::Progressive | Level::Suspension if record.suspensions < 2 => Suspension,
                _ => Disqualification,
            };
        }

        if to.is_official() && !before.is_empty() {
            out.articles.push("16:9");
        }
        let third = out.kind == Disqualification && !severe && !to.is_official();
        out.articles.push(match out.kind {
            Warning => "16:1",
            Suspension => "16:3",
            Disqualification => "16:6",
            TeamReduction | ReportOnly => "16:8",
        });
        if third {
            out.articles.push("16:5");
        }
        if out.kind != Warning {
            // 1 人が 1 つの中断で減らすのは、合わせて 4 分まで（16:9）。
            // 行為でない違反が重なったときは、一番重い 1 つ分の 2 分だけ。
            let minutes: u8 = before.iter().map(|g| g.reduction_minutes).sum();
            let cap = if before.is_empty() || !conduct || to.is_official() {
                2
            } else {
                4
            };
            out.reduction_minutes = 2.min(u8::saturating_sub(cap, minutes));
        }

        let r = self.state.team_mut(to.team).record_mut(to.id);
        match out.kind {
            Warning => r.warnings += 1,
            Suspension => r.suspensions += 1,
            Disqualification => {
                r.disqualified = true;
                if third {
                    r.suspensions += 1;
                }
            }
            TeamReduction | ReportOnly => {}
        }
        vec![out]
    }
}
