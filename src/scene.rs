//! 場面: 状態・出来事・判断。JSON の入力の形。

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use std::collections::BTreeMap;
use std::fmt;

use crate::court::{End, Point};
use crate::ruling::Restart;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Team {
    White,
    Black,
}

impl Team {
    pub fn other(self) -> Team {
        match self {
            Team::White => Team::Black,
            Team::Black => Team::White,
        }
    }
}

/// 選手は背番号、役員は A〜E。JSON では `"white:7"` / `"white:A"`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Id {
    Player(u8),
    Official(char),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Person {
    pub team: Team,
    pub id: Id,
}

impl Person {
    pub fn is_official(self) -> bool {
        matches!(self.id, Id::Official(_))
    }

    /// 「チーム役員の責任者」は役員 A とする。
    pub fn responsible_official(team: Team) -> Person {
        Person {
            team,
            id: Id::Official('A'),
        }
    }
}

impl fmt::Display for Person {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let team = match self.team {
            Team::White => "white",
            Team::Black => "black",
        };
        match self.id {
            Id::Player(n) => write!(f, "{team}:{n}"),
            Id::Official(c) => write!(f, "{team}:{c}"),
        }
    }
}

impl std::str::FromStr for Person {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let err = || {
            format!("人は \"white:7\"（選手・1〜99）か \"black:A\"（役員・A〜E）で書く: \"{s}\"")
        };
        let (team, id) = s.split_once(':').ok_or_else(err)?;
        let team = match team {
            "white" => Team::White,
            "black" => Team::Black,
            _ => return Err(err()),
        };
        let id = match id.parse::<u8>() {
            Ok(n @ 1..=99) => Id::Player(n),
            Ok(_) => return Err(err()),
            Err(_) => match id.chars().collect::<Vec<_>>()[..] {
                [c @ 'A'..='E'] => Id::Official(c),
                _ => return Err(err()),
            },
        };
        Ok(Person { team, id })
    }
}

impl Serialize for Person {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Person {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d)?.parse().map_err(de::Error::custom)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    #[serde(default)]
    pub state: State,
    pub events: Vec<Event>,
    /// 判断（見た人が決めること）。鍵は `e<出来事の番号・1 始まり>.<問いの名前>`。
    #[serde(default)]
    pub judgments: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Period {
    BeforeGame,
    FirstHalf,
    HalfTime,
    #[default]
    SecondHalf,
    Overtime1First,
    Overtime1Second,
    Overtime2First,
    Overtime2Second,
    Shootout,
    AfterGame,
}

impl Period {
    pub fn is_overtime(self) -> bool {
        matches!(
            self,
            Period::Overtime1First
                | Period::Overtime1Second
                | Period::Overtime2First
                | Period::Overtime2Second
        )
    }

    /// 「競技の最後の 30 秒」がある時間帯（8:11 と付属の解釈: 後半と、延長の後半）。
    pub fn has_last_30_seconds(self) -> bool {
        matches!(
            self,
            Period::SecondHalf | Period::Overtime1Second | Period::Overtime2Second
        )
    }
}

/// 判定が始まる瞬間までに決まっていること。判定のたびに次の状態へ進む。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct State {
    pub period: Period,
    /// その時間帯の残り秒数。書かなければ、要るときに問いが返る。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remaining_seconds: Option<f64>,
    /// 終了の合図の後（合図の後に残ったスローだけを行う間）。
    pub after_final_signal: bool,
    pub white: TeamState,
    pub black: TeamState,
    pub ball: Ball,
    /// 中断中の情報。無ければプレー中。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stoppage: Option<Stoppage>,
    /// パッシブプレーの予告合図が出ている間だけ持つ。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forewarning: Option<Forewarning>,
    /// 前半（または延長の前半）にスローオフをしたチーム。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_throw_off: Option<Team>,
    /// 最後に認めた得点。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_goal: Option<LastGoal>,
    /// 選手とボールの位置。書いた所だけ、ラインと距離を計算する。
    #[serde(skip_serializing_if = "Positions::is_empty")]
    pub positions: Positions,
    pub settings: Settings,
}

impl State {
    pub fn team(&self, t: Team) -> &TeamState {
        match t {
            Team::White => &self.white,
            Team::Black => &self.black,
        }
    }

    pub fn team_mut(&mut self, t: Team) -> &mut TeamState {
        match t {
            Team::White => &mut self.white,
            Team::Black => &mut self.black,
        }
    }

    pub fn is_goalkeeper(&self, p: Person) -> bool {
        matches!(p.id, Id::Player(n) if self.team(p.team).goalkeeper == Some(n))
    }

    /// ボールを持つ権利があるチーム。中断中は、再開のスローをするチーム。
    pub fn possession(&self) -> Option<Team> {
        match &self.stoppage {
            Some(s) => s.restart.as_ref().map(|r| r.team),
            None => self.ball.possession,
        }
    }
}

/// コート上の位置。座標の決め方は [`crate::court`]。
/// 競技が止まると人は動くので、止める判定が出るたびに選手とボールの位置を消す。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Positions {
    /// 白が守るゴールの側。後半になっても、自動では入れ替えない。
    pub white_defends: End,
    /// 選手ごとの、床に触れている点（足・手・膝など）。宙にいる間は空。
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub players: BTreeMap<Person, Vec<Point>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ball: Option<Point>,
}

impl Positions {
    fn is_empty(&self) -> bool {
        *self == Positions::default()
    }

    /// そのチームが守るゴールの側。
    pub fn end(&self, team: Team) -> End {
        match team {
            Team::White => self.white_defends,
            Team::Black => self.white_defends.other(),
        }
    }

    pub fn forget(&mut self) {
        self.players.clear();
        self.ball = None;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LastGoal {
    pub team: Team,
    /// 次のスローオフの笛が鳴ったので、もう取り消せない（9:2）。
    #[serde(default)]
    pub fixed: bool,
}

/// 得点を取り消したときの、正しい再開。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CorrectRestart {
    pub throw: crate::ruling::Throw,
    pub team: Team,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TeamState {
    /// コート上のゴールキーパーの番号。ゴールキーパー無しで攻めているときは null。
    pub goalkeeper: Option<u8>,
    pub goals: u32,
    /// 人ごとの罰則。鍵は背番号か役員の A〜E。
    pub records: BTreeMap<String, Record>,
    /// このチームが取ったチームタイムアウト。
    pub timeouts: Vec<TimeoutTaken>,
    pub shootout: ShootoutTally,
}

impl Default for TeamState {
    fn default() -> Self {
        TeamState {
            goalkeeper: Some(1),
            goals: 0,
            records: BTreeMap::new(),
            timeouts: Vec::new(),
            shootout: ShootoutTally::default(),
        }
    }
}

impl TeamState {
    pub fn record(&self, id: Id) -> Record {
        self.records.get(&id_key(id)).cloned().unwrap_or_default()
    }

    pub fn record_mut(&mut self, id: Id) -> &mut Record {
        self.records.entry(id_key(id)).or_default()
    }

    /// 選手（officials = false）か役員（true）の合計。
    pub fn total(&self, officials: bool, f: impl Fn(&Record) -> u8) -> u8 {
        self.records
            .iter()
            .filter(|(k, _)| k.parse::<u8>().is_err() == officials)
            .map(|(_, r)| f(r))
            .sum()
    }
}

fn id_key(id: Id) -> String {
    match id {
        Id::Player(n) => n.to_string(),
        Id::Official(c) => c.to_string(),
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Record {
    pub warnings: u8,
    pub suspensions: u8,
    pub disqualified: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimeoutTaken {
    pub period: Period,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining_seconds: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShootoutTally {
    pub taken: u32,
    pub goals: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Ball {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub possession: Option<Team>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_touch: Option<Person>,
    /// 手に持っている（かドリブル中の）選手と、その扱いの経過。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handling: Option<Handling>,
    /// 手を離れて飛んでいるボール。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flight: Option<Flight>,
    /// ゴールエリアの床にあるボール。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub in_goal_area: Option<GoalAreaBall>,
    /// スローをした選手。他の選手かゴールに触れるまで、もう一度触れない（15:2）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thrower: Option<Person>,
    /// そのスローの種類。thrower と一緒に消える。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thrown: Option<crate::ruling::Throw>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Handling {
    pub by: Person,
    #[serde(default)]
    pub phase: Phase,
    #[serde(default)]
    pub steps: u8,
    #[serde(default)]
    pub held_seconds: f64,
    /// 宙で受けて、まだ着地していない（最初の着地は歩数に数えない）。
    #[serde(default)]
    pub airborne_catch: bool,
    /// ドリブル（バウンド・転がし）をもう使った。
    #[serde(default)]
    pub dribble_used: bool,
    /// 相手のシュートを受けたボール（空のゴールへのシュートかを問うのに使う）。
    #[serde(default)]
    pub caught_shot: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Held,
    Bouncing,
    /// 自分で宙に投げた。
    Tossed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Flight {
    pub by: Person,
    pub kind: FlightKind,
    /// 守る側のコートプレーヤーに当たった。
    #[serde(default)]
    pub blocked: bool,
    /// ゴールかゴールキーパーに当たった。
    #[serde(default)]
    pub rebounded: bool,
    /// 投げる前にドリブルを使っていた。
    #[serde(default)]
    pub dribble_used: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlightKind {
    Pass,
    Shot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoalAreaBall {
    /// どちらのゴールエリアか。
    pub area: Team,
    pub motion: Motion,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Motion {
    Rolling,
    Stationary,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Stoppage {
    /// 再開のしかた。時間帯が終わったときは無い。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restart: Option<Restart>,
    /// 終了の合図の前に決まっていた再開のしかた（合図が早すぎたときに戻す。2:7）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before_signal: Option<Restart>,
    /// 再開の笛がもう鳴った。
    pub whistled: bool,
    /// 前後半（か延長の前後半）の始まりのスローオフ。全員が自分の側の半分にいる（10:4）。
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub period_start: bool,
    /// フリースローラインの中にいたが、影響が無いとして、そのまま笛を吹いた選手（13:7）。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub accepted: Vec<Person>,
    /// この中断の間に出た罰則（16:9 の「再開の前」に効く）。
    pub given: Vec<Given>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Given {
    pub to: Person,
    pub kind: crate::ruling::PunishmentKind,
    pub reduction_minutes: u8,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Forewarning {
    /// 予告合図の後に通ったパスの数。
    pub passes: u8,
    /// 最後のパスの後にスローをもらい、もう 1 本だけ通せる（付属の解釈 4 D）。
    pub extra_pass: bool,
}

/// 数え方は、付属の解釈 4 D。`max` は、通せるパスの最大回数。
impl Forewarning {
    /// 味方が受けた。`blocked` は、守る側に当たって戻ったボールか。
    pub fn caught(&mut self, blocked: bool, max: u8) {
        if blocked && self.passes >= max {
            self.one_more(max);
        } else {
            self.passes += 1;
        }
    }

    /// 止まって、同じチームのスローから続ける。
    pub fn restarted(&mut self, max: u8) {
        if self.passes >= max {
            self.one_more(max);
        }
    }

    fn one_more(&mut self, max: u8) {
        (self.passes, self.extra_pass) = (max, true);
    }

    /// あと何本通せるか。通せる数を超えたら無い。
    pub fn left(&self, max: u8) -> Option<u8> {
        (max + u8::from(self.extra_pass)).checked_sub(self.passes)
    }
}

/// 大会ごとに変えてよいと規則書にある所。既定は IHF の本則。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// 予告合図の後のパスの最大回数（7:12。各国協会は 6 まで）。
    pub max_passes_after_forewarning: u8,
    pub team_timeouts: TeamTimeoutRule,
    /// コート上で治療を受けた選手が、3 回の攻撃の間戻れない（4:11。各国協会は年少で外せる）。
    pub injured_player_sits_out: bool,
    /// スローオフエリアを使う（10:3b）。
    pub throw_off_area: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            max_passes_after_forewarning: 4,
            team_timeouts: TeamTimeoutRule::OnePerHalf,
            injured_player_sits_out: true,
            throw_off_area: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TeamTimeoutRule {
    /// 前後半に 1 回ずつ（2:10）。
    OnePerHalf,
    /// 1 試合 3 回・前後半は 2 回まで・最後の 5 分は 1 回まで（2:10 の注）。
    ThreePerGame,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Feet {
    #[default]
    Both,
    One,
    /// 両足とも床から離れている。
    Air,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BodyPart {
    /// 手・腕・頭・胴・太もも・膝（7:1 で使ってよい所）。
    #[default]
    Allowed,
    /// 膝より下の脚か足（7:8）。
    LowerLeg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Object {
    GoalFrame,
    Referee,
    Floor,
    /// 天井か、コートの上の設備。
    Ceiling,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OwnAreaResult {
    Goal,
    /// ゴールエリアの中で止まった。
    Rests,
    /// ゴールキーパーが触れ、ゴールには入らなかった。
    GoalkeeperTouches,
    OutOverGoalLine,
    /// ゴールキーパーに触れずにプレーイングエリアへ戻った。
    ReturnsToPlay,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Line {
    Side,
    OuterGoal,
}

/// スポーツマンシップに反する行為。段階（8:7〜8:10）は行為で決まる。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Act {
    /// 8:7a 判定への抗議（声の大きさや身ぶりが激しくないもの）
    Protest,
    /// 8:7b 相手や味方に言葉や身ぶりで絡む・気を散らす
    Harass,
    /// 8:7d 大げさな反応で審判を惑わす
    Exaggerate,
    /// 8:7e 足や膝下を広げて積極的に止める
    LegBlock,
    /// 8:7f 戦術のためにゴールエリアへ繰り返し入る
    RepeatedAreaEntry,
    /// 4:10 出血の手当ての指示に従わない
    IgnoreBleedingInstruction,
    /// 14:10 7m スローの用意ができた後のゴールキーパーの交代
    LateGoalkeeperChange,
    /// 8:8a 大声・激しい身ぶりの抗議、挑発
    LoudProtest,
    /// 8:8b 相手のボールになったのに、すぐに放さない
    KeepBall,
    /// 8:8c 交代地域に入ったボールを取らせない
    BlockBallInBench,
    /// 8:8d 妨害の無いシュートか 7m スローで、ゴールキーパーの頭に当てる
    ShotAtGoalkeeperHead,
    /// 8:8e 終了の合図の後のフリースローで、守る側の頭に当てる
    ThrowAtDefenderHead,
    /// 8:8f 足を上げるか広げてボールを止め、プレーにはっきり影響した
    ClearLegBlock,
    /// 8:8h 接触が無いかわずかなのに倒れるなど、審判をだます
    Simulation,
    /// 8:8j 役員がコートの外で、誤ってボールか選手に触れた
    OfficialAccidentalTouch,
    /// 8:9a 判定の後、見せつけるようにボールを投げるか打つ
    ThrowBallAway,
    /// 8:9b ゴールキーパーが 7m スローを見せつけるように止めようとしない
    RefuseToSave,
    /// 8:9c 中断中に、わざと相手にボールを投げつける
    ThrowBallAtOpponent,
    /// 8:9d 反則された仕返し
    Revenge,
    /// 8:10a 侮辱・脅し（つばを吐きかけるのを含む）
    InsultOrThreat,
    /// 挙がっていない行為。段階を問いで受け取る
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fault {
    /// 正しい位置に立っていない、位置を離れた、足を離した、跳んだ
    ThrowerPosition,
    /// 笛の後 3 秒を超えて持った
    Over3Seconds,
    /// 7m ラインに触れたか越えた
    CrossedSevenMetreLine,
    /// 7m スローをゴールへのシュートにしなかった
    NotAShot,
    /// スローオフエリアの中で、笛の後にボールをついた
    BouncedInThrowOffArea,
    /// 味方の位置が正しくない（ラインを越えたなど）
    TeammatePosition,
    /// 味方がボールに触れたか、味方に手渡した
    TeammateTouched,
    /// 相手のゴールキーパーが、手を離れる前に 4m ラインを越えた（7m スロー）
    GoalkeeperCrossed4MetreLine,
    /// 相手のコートプレーヤーの位置が正しくない（7m スロー）
    DefenderPosition,
}

/// 裁く前の事実。違反かどうかは、ここに書かず、条文と問いで決める。
/// ただし、見れば名前が決まる違反（不正交代など）は、その名前で書く。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Event {
    // --- 位置 ---
    /// 選手が動いて、床に触れている所が変わった。跳んだら空。歩数は数えない（foot で書く）。
    Move {
        by: Person,
        to: Vec<Point>,
    },
    /// ボールの位置。
    BallAt {
        at: Point,
    },

    // --- ボールの扱い（7 条） ---
    /// ボールを受けて収めた（ドリブルの後に両手か片手で持ったのも含む）。
    Catch {
        by: Person,
        #[serde(default)]
        feet: Feet,
    },
    /// 片足を上げて下ろした・片足を床に着けた・ある所から別の所へ動かした。
    Foot {
        by: Person,
        /// 動かした足に引きずられただけの足（7:3 注は 1 歩に数えない）。
        #[serde(default)]
        dragged: bool,
    },
    /// 跳んだ後の着地。
    Land {
        by: Person,
        feet: Feet,
    },
    /// 持ったまま時間が過ぎた。
    Wait {
        by: Person,
        seconds: f64,
    },
    /// ボールをつく・転がす（1 回でも、続けてでも）。
    Bounce {
        by: Person,
    },
    /// 自分で宙に投げる。
    Toss {
        by: Person,
    },
    /// 受けそこねて触れた（収めていない）。
    Fumble {
        by: Person,
    },
    Pass {
        by: Person,
    },
    Shot {
        by: Person,
    },
    /// 収めずに触れた（止める・叩く・当たる）。
    Touch {
        by: Person,
        #[serde(default)]
        with: BodyPart,
        /// 体の一部がコートの外の床に触れている（7:10）。
        #[serde(default)]
        outside: bool,
    },
    BallHits {
        object: Object,
    },
    /// ボールを持たずにコートの外に位置を取った（7:10）。
    StandOutside {
        by: Person,
    },
    /// 予告合図（7:12）。
    Forewarning,
    /// 予告合図無しのパッシブプレー（7:12・付属の解釈 4 E）を審判が見た。
    ObviousPassivePlay,

    // --- ゴールエリア（5・6 条） ---
    /// ゴールエリアに触れた・踏み込んだ。
    EnterGoalArea {
        by: Person,
        area: Team,
    },
    BallInGoalArea {
        area: Team,
        motion: Motion,
    },
    /// ゴールキーパーがゴールエリアの中で、ボールと体を収めた。
    GoalkeeperControls {
        by: Person,
    },
    /// ゴールキーパーがボールを持ってゴールエリアを出た。
    GoalkeeperLeavesWithBall {
        by: Person,
    },
    /// ゴールエリアの中から、外の床にあるボールに触れた（5:7）。
    GoalkeeperReachesOutside {
        by: Person,
    },
    /// 外の床にあるボールをゴールエリアへ入れた（5:8）。
    GoalkeeperTakesBallIn {
        by: Person,
    },
    /// プレーイングエリアへ出ていくボールに、足か膝下で触れた（5:10）。
    GoalkeeperKicksOutgoingBall {
        by: Person,
    },
    /// 守る側の選手が、ボールを自分のゴールエリアへ入れた（6:7）。
    PlayIntoOwnArea {
        by: Person,
        result: OwnAreaResult,
    },

    // --- 反則・行為・罰則（8・16 条） ---
    Foul {
        by: Person,
        on: Person,
    },
    /// ゴールエリアを出たゴールキーパーが、相手へのパスを取りに行って衝突した（8:5 注）。
    GoalkeeperCollision {
        by: Person,
        on: Person,
    },
    Misconduct {
        by: Person,
        act: Act,
    },
    /// 相手のスローを妨げた（3m を守らないなど。8:7c・8:8g）。
    InterfereWithThrow {
        by: Person,
    },

    // --- 得点とスロー（9〜15 条） ---
    /// ボールがゴールラインを完全に越えた。goal は入ったゴールを守るチーム。
    BallInGoal {
        goal: Team,
    },
    /// 最後に認めた得点が、誤りだったと分かった（9:2）。
    GoalFoundInvalid {
        /// ゴールに入る前に、タイムキーパーか TO の笛が鳴っていた（2:9 注）。
        #[serde(default)]
        stopped_before: bool,
        /// 取り消すときの再開。取り消せない場面では使わない。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        restart: Option<CorrectRestart>,
    },
    /// ボールがラインを完全に越えて外に出た。
    BallOut {
        line: Line,
        /// アウターゴールラインのとき、その側を守るチーム。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        end: Option<Team>,
    },
    /// 再開の笛。
    Whistle,
    /// スローをした。
    TakeThrow {
        by: Person,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fault: Option<Fault>,
    },
    /// 再開のスローの前の、投げる側の位置などの違反（15:6）。
    FaultBeforeThrow {
        by: Person,
    },
    /// 自分のチームのスローを遅らせた（7:11）。
    DelayOwnThrow {
        by: Person,
    },

    // --- 時間・交代・外からの介入（2〜4・17・18 条） ---
    /// 時間帯の始まりのスローオフ。後半と延長の後半は、前半の逆のチームになる。
    StartPeriod {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        throw_off: Option<Team>,
    },
    /// 終了の合図。
    FinalSignal,
    /// 終了の合図が早すぎたと分かった（2:7）。
    SignalTooEarly,
    /// 終了の合図が遅すぎたと分かった（2:7）。
    SignalTooLate,
    /// チームタイムアウトの請求。
    TeamTimeout {
        team: Team,
    },
    /// 不正交代（4:5）。
    FaultySubstitution {
        by: Person,
    },
    /// 余分な選手がコートに入った・交代地域から妨害した（4:6）。
    IllegalEntry {
        by: Person,
    },
    /// 役員が許可なくコートに入った・妨害した（4:2・8:10b）。
    OfficialEnters {
        by: Person,
    },
    /// 参加資格の無い選手がコートに入った（4:3）。
    IneligiblePlayer {
        by: Person,
    },
    /// 交代地域に余分な人がいる（4:2）。
    ExtraPersonInBench {
        team: Team,
    },
    /// 服装か番号の違反（4:7・4:8）。
    WrongUniform {
        by: Person,
    },
    /// 危ない用具（4:9）。
    FaultyEquipment {
        by: Person,
    },
    /// 負傷した選手がコートの上で治療を受けた（4:11）。
    TreatedOnCourt {
        by: Person,
    },
    /// 治療を受けた選手が戻った。
    ReturnAfterTreatment {
        by: Person,
        /// 治療の後に終わった、自分のチームの攻撃の数。
        completed_attacks: u8,
        /// ハーフタイムを挟んだか、退場の時間が終わった。
        #[serde(default)]
        excused: bool,
    },
    /// タイムキーパーかスコアキーパーだけが見た違反（付属の解釈 7）。
    ReportedByTable {
        by: Person,
        level: crate::ruling::Level,
    },
    /// レフェリー以外の、理由の無い笛（14:1b）。
    UnwarrantedWhistle,
    /// 観客などの介入・停電など（9:1 注・14:1c）。
    OutsideInterference,
    /// 違反が無いのに競技を止めた（13:4）。
    NeutralStop,
    /// 2 人のレフェリーが罰則の重さで違う意見（17:6）。
    RefereesDifferOnPunishment {
        by: Person,
        levels: [crate::ruling::Level; 2],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agreed: Option<crate::ruling::Level>,
    },
    /// 2 人のレフェリーが、どちらのボールかで違う意見（17:7）。
    RefereesDifferOnTeam {
        throw: crate::ruling::Throw,
        court_referee: Team,
        goal_line_referee: Team,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agreed: Option<Team>,
    },
    /// 勝敗を決める 7m スローコンテストの 1 本（2:2 注）。
    ShootoutThrow {
        by: Person,
        scored: bool,
    },
}
