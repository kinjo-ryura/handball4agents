//! 判定: 場面から条文で決まる答え。JSON の出力の形。

use serde::{Deserialize, Serialize};

use crate::scene::{Person, State, Team};

/// 判定の基準にした規則の版。条番号は版で変わりうるので、判定に必ず付ける。
pub const EDITION: &str = "IHF 2025-07-01";

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Outcome {
    /// 最後の出来事まで判定できた。rulings が空なら、違反も中断も無い。
    Decided {
        edition: &'static str,
        rulings: Vec<Ruling>,
        state: Box<State>,
    },
    /// 判断が足りない。答えを judgments に足して、同じ場面をもう一度渡す。
    NeedsJudgment {
        edition: &'static str,
        /// ここまでに決まった判定。
        rulings: Vec<Ruling>,
        question: Question,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Question {
    /// judgments に書く鍵。
    pub key: String,
    pub text: String,
    pub choices: Vec<Choice>,
    pub articles: Vec<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Choice {
    pub answer: serde_json::Value,
    pub meaning: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct Ruling {
    /// 判定のもとになった出来事（`e<番号>`）。
    pub event: String,
    pub articles: Vec<&'static str>,
    pub play: Play,
    /// 得点を認めたチーム。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal: Option<Team>,
    /// 認めていた得点を取り消されたチーム。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disallowed_goal: Option<Team>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restart: Option<Restart>,
    /// タイムアウトが要る（2:8）。
    pub timeout: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub punishments: Vec<Punishment>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

impl Ruling {
    pub fn new(play: Play, articles: &[&'static str]) -> Ruling {
        Ruling {
            event: String::new(),
            articles: articles.to_vec(),
            play,
            goal: None,
            disallowed_goal: None,
            restart: None,
            timeout: false,
            punishments: Vec::new(),
            notes: Vec::new(),
        }
    }

    pub fn restart(mut self, r: Restart) -> Ruling {
        self.restart = Some(r);
        self
    }

    pub fn note(mut self, s: impl Into<String>) -> Ruling {
        self.notes.push(s.into());
        self
    }

    pub fn cite(&mut self, articles: &[&'static str]) {
        for a in articles {
            if !self.articles.contains(a) {
                self.articles.push(a);
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Play {
    /// 止めずに続ける（アドバンテージ、または違反でない）。
    Continue,
    /// 止める。中断中の出来事なら、止まったまま。
    Stop,
    /// その時間帯（か試合）が終わる。
    PeriodOver,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Throw {
    ThrowOff,
    ThrowIn,
    GoalkeeperThrow,
    FreeThrow,
    SevenMetreThrow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Spot {
    /// 違反のあった所。フリースローラインの内側と自分のゴールエリアの中なら、すぐ外（13:6）。
    Infraction,
    /// 中断したときにボールがあった所（同上）。
    Ball,
    /// 違反のあった所か、ボールがあった所のうち有利な方（13:6）。
    BetterOfInfractionAndBall,
    /// ボールがサイドラインを越えた所（11:3）。
    WhereCrossedSideLine,
    /// サイドラインとアウターゴールラインの交点（11:3）。
    Corner,
    /// 天井に当たった所から一番近いサイドライン（11:3）。
    NearestSideLine,
    GoalArea,
    SevenMetreLine,
    Centre,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Restart {
    pub throw: Throw,
    pub team: Team,
    pub spot: Spot,
    /// 再開に笛が要る（15:5）。
    pub whistle: bool,
}

impl Restart {
    pub fn new(throw: Throw, team: Team, spot: Spot) -> Restart {
        Restart {
            throw,
            team,
            spot,
            whistle: matches!(throw, Throw::ThrowOff | Throw::SevenMetreThrow),
        }
    }

    pub fn whistled(mut self) -> Restart {
        self.whistle = true;
        self
    }
}

impl Throw {
    /// 詳しい場所が分からないときの、スローの場所。
    pub fn usual_spot(self) -> Spot {
        match self {
            Throw::ThrowOff => Spot::Centre,
            Throw::ThrowIn => Spot::WhereCrossedSideLine,
            Throw::GoalkeeperThrow => Spot::GoalArea,
            Throw::FreeThrow => Spot::Infraction,
            Throw::SevenMetreThrow => Spot::SevenMetreLine,
        }
    }
}

/// 違反の段階（重さ。8:3〜8:10）。それまでの罰則は数えない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    None,
    Progressive,
    Suspension,
    Disqualification,
    DisqualificationWithReport,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PunishmentKind {
    Warning,
    Suspension,
    Disqualification,
    /// 本人の罰則は変わらず、チームの人数だけがさらに減る（16:9b・16:9d）。
    TeamReduction,
    /// 報告書だけ（もう失格になっている人の、再開の後の行為）。
    ReportOnly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Punishment {
    pub to: Person,
    pub kind: PunishmentKind,
    /// この罰則でチームの人数が減る分数。
    pub reduction_minutes: u8,
    /// 報告書が要る（8:6・8:10）。ブルーカードも示す（16:8）。
    pub report: bool,
    pub articles: Vec<&'static str>,
}
