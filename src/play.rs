//! プレー: 時刻つきで再生できる動きの JSON を読み、時刻を全部秒に直す。書き方は docs/play.md。

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::gait::jump;
use crate::pose;
use crate::scene::{BodyPart, Line, Person, State, Team};

pub const FORMAT: u32 = 1;
pub const GRAVITY: f64 = 9.81;
/// つま先からかかとまで。
pub const FOOT_LENGTH: f64 = 0.28;
pub const BALL_RADIUS: f64 = 0.095;

pub type Point3 = [f64; 3];

/// パッシブプレーの笛が鳴ってから、持っていた人がボールを手から離すまで（秒。仮の値）。
pub const PUT_DOWN: f64 = 0.5;

/// 秒か、`"shot.release-0.19"`（動作の目印からのずれ）。
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum Time {
    At(f64),
    Mark(String),
}

/// 相手の動作の目印を見て、遅れて動く。見られるのは起きたことだけなので、目印より前にはできない。
#[derive(Debug, Clone, Deserialize)]
#[serde(
    deny_unknown_fields,
    expecting = "何を見て何秒後に動くかは {\"sees\": \"shot.open\", \"after\": 0.21} の形で書く"
)]
struct Reaction {
    sees: String,
    after: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn other(self) -> Side {
        match self {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        }
    }

    /// 体の右を正とした符号。
    pub fn sign(self) -> f64 {
        match self {
            Side::Left => -1.0,
            Side::Right => 1.0,
        }
    }
}

/// 投げた目的。どうなったかは、受けた・ゴールに入ったなど、別の動作に書く。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub enum Target {
    /// `"goal"`: シュート。
    Goal,
    /// 選手の名前: その人へのパス。
    Person(Person),
}

impl TryFrom<String> for Target {
    type Error = String;

    fn try_from(s: String) -> Result<Self, String> {
        match s.as_str() {
            "goal" => Ok(Target::Goal),
            name => name
                .parse()
                .map(Target::Person)
                .map_err(|e| format!("to は \"goal\"（シュート）か、パスを受ける人の名前: {e}")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DrawPath {
    Circle,
    Straight,
}

/// ボールを放す瞬間の姿勢。角度は度で、意味は docs/play.md。
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleasePose {
    pub arm_up: f64,
    pub trunk_forward: f64,
    /// 投げる手と反対の側へ倒すと正。
    pub trunk_side: f64,
    #[serde(default = "usual::arm_ahead")]
    pub arm_ahead: f64,
    #[serde(default = "usual::elbow_bend")]
    pub elbow_bend: f64,
    #[serde(default = "usual::forearm_forward")]
    pub forearm_forward: f64,
}

/// 書かなかったときの、ふだんの値。
mod usual {
    pub fn turn() -> f64 {
        1.0
    }
    pub fn arm_ahead() -> f64 {
        8.0
    }
    pub fn elbow_bend() -> f64 {
        30.0
    }
    pub fn forearm_forward() -> f64 {
        20.0
    }
}

impl ReleasePose {
    fn check(&self) -> Result<(), String> {
        for (name, deg, low, high) in [
            ("arm_up", self.arm_up, -90.0, 90.0),
            ("trunk_forward", self.trunk_forward, -60.0, 80.0),
            ("trunk_side", self.trunk_side, -80.0, 80.0),
            ("arm_ahead", self.arm_ahead, -90.0, 120.0),
            ("elbow_bend", self.elbow_bend, 0.0, 150.0),
            ("forearm_forward", self.forearm_forward, -180.0, 180.0),
        ] {
            if !(low..=high).contains(&deg) {
                return Err(format!("{name} は {low}〜{high} 度: {deg}"));
            }
        }
        Ok(())
    }
}

/// 時刻の式を、ほかの時刻へたどる深さの限り。
const DEPTH: u8 = 8;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPlay {
    format: u32,
    title: String,
    #[serde(default)]
    state: State,
    #[serde(default)]
    judgments: BTreeMap<String, serde_json::Value>,
    people: BTreeMap<Person, RawBody>,
    #[serde(default)]
    referees: Vec<RawBody>,
    #[serde(default)]
    signals: Vec<RawSignal>,
    #[serde(default)]
    forewarnings: Vec<RawForewarning>,
    actions: Vec<RawAction>,
    ball_from: Option<RawBallFrom>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBody {
    name: Option<String>,
    turned_name: Option<String>,
    height: f64,
    throwing_hand: Option<Side>,
    feet: Vec<RawContact>,
    facing: Vec<RawFacing>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawContact {
    foot: Side,
    toe: [f64; 2],
    /// つま先の向き。省けば、着いたときの胸の向き。
    deg: Option<f64>,
    down: Time,
    up: Time,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFacing {
    at: Time,
    deg: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBallFrom {
    at: Time,
    point: Point3,
}

#[derive(Debug, Deserialize)]
struct RawAction {
    id: String,
    #[serde(flatten)]
    kind: RawKind,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum RawKind {
    Catch {
        by: Person,
        at: Time,
        /// 省けば、投げた人が狙った所。
        point: Option<Point3>,
    },
    Throw {
        by: Person,
        to: Target,
        aim: Point3,
        draw: Option<Time>,
        /// 腰と胸を開き切る。省けば、`swing` から `release` までの速さに合わせる。
        open: Option<Time>,
        swing: Time,
        release: Time,
        draw_path: DrawPath,
        /// 腰と胸を開く大きさ。省けば 1（実測のシュートと同じ）。
        #[serde(default = "usual::turn")]
        turn: f64,
        jump_height: Option<f64>,
        release_pose: ReleasePose,
    },
    Block {
        by: Person,
        raise: Reaction,
        lower: Time,
        jump_height: f64,
    },
    Save {
        by: Person,
        start: Reaction,
        reach: Time,
        reach_point: Point3,
    },
    /// 抜くと見せて、逆へ抜く。
    Feint { by: Person, show: Time, cut: Time },
    /// 相手を見て、足を動かし始める。
    React { by: Person, start: Reaction },
    /// 収めずに触れた。
    Touch {
        by: Person,
        at: Time,
        point: Point3,
        #[serde(default)]
        with: BodyPart,
        /// 跳ね返って飛ぶなら、床で弾む所。空なら、次の所までそのまま飛ぶ。省けば、ボールは勢いを失って落ちる。
        bounces: Option<Vec<RawBounce>>,
    },
    BallInGoal {
        goal: Team,
        at: Time,
        /// 省けば、投げた人が狙った所。
        point: Option<Point3>,
    },
    /// 入らずに、線を越えて出た。
    BallOut {
        /// 省けば、アウターゴールライン（ゴールの脇か上）。
        line: Option<Line>,
        /// アウターゴールラインなら、その側を守るチーム。
        end: Option<Team>,
        at: Time,
        /// 省けば、投げた人が狙った所。
        point: Option<Point3>,
    },
    /// 審判の、再開の笛。
    Whistle { at: Time },
    /// ボールを持つ人をつかんで止める。`grab` でつかみ、`at` で笛が鳴る。
    Foul {
        by: Person,
        on: Person,
        grab: Time,
        at: Time,
        /// フリースローを投げる人。それまでのパスは、この人へ渡すだけで、スローではない。省けば、次に投げる人。
        thrower: Option<Person>,
    },
    /// パッシブプレーの笛。ボールを持っていた `by` は、`PUT_DOWN` 秒後に、ボールを床へ落とす。
    Passive { by: Person, at: Time },
}

/// パッシブプレーの予告合図。審判の全員が、その間ずっと片腕を上げる。
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawForewarning {
    from: Time,
    to: Time,
}

/// 審判が、起きたことを笛と腕で示す。
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSignal {
    referee: usize,
    shows: Sign,
    at: Time,
    goal: Team,
}

/// 審判が示すこと。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Sign {
    /// つかんで止めて、フリースロー。
    FreeThrow,
    Goal,
    ThrowOff,
    ThrowIn,
    GoalkeeperThrow,
    /// 予告合図の後も打たずに、パッシブプレーで、相手のフリースロー。
    PassivePlay,
}

/// 審判が、いつ、何を示すか。
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Signal {
    /// `referees` の何番目か（0 から）。
    pub referee: usize,
    pub shows: Sign,
    /// 示すことが起きた時。
    pub at: f64,
    /// 腕で指すゴールを守るチーム。
    pub goal: Team,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBounce {
    at: Time,
    point: [f64; 2],
}

#[derive(Debug, Clone)]
pub struct Play {
    pub title: String,
    pub state: State,
    /// `hb4` の問いへの答え。鍵は、取り出した出来事の番号で書く。
    pub judgments: BTreeMap<String, serde_json::Value>,
    pub people: BTreeMap<Person, Body>,
    /// 裁くときには使わない。
    pub referees: Vec<Body>,
    pub signals: Vec<Signal>,
    /// パッシブプレーの予告合図を、出した時刻と下ろした時刻。
    pub forewarnings: Vec<[f64; 2]>,
    pub actions: Vec<Action>,
    pub ball_from: Option<(f64, Point3)>,
    /// 名前（`shot.release` など）のついた瞬間。時刻の順。
    pub marks: Vec<(String, f64)>,
    pub duration: f64,
}

#[derive(Debug, Clone)]
pub struct Body {
    /// 人が読む名前。
    pub name: Option<String>,
    /// 攻守が入れ替わっている間の名前。得点のたびに、`name` と入れ替わる。
    pub turned_name: Option<String>,
    pub height: f64,
    pub throwing_hand: Side,
    /// 着いた順。
    pub feet: Vec<Contact>,
    /// 胸の向き。書かれた向きに、投げる間の計算した向きを足したもの。
    pub facing: Vec<(f64, f64)>,
}

#[derive(Debug, Clone, Copy)]
pub struct Contact {
    pub foot: Side,
    pub toe: [f64; 2],
    pub deg: Option<f64>,
    pub down: f64,
    pub up: f64,
}

#[derive(Debug, Clone)]
pub struct Action {
    pub id: String,
    pub kind: Kind,
}

#[derive(Debug, Clone)]
pub enum Kind {
    Catch {
        by: Person,
        at: f64,
        point: Point3,
    },
    Throw(Throw),
    Block {
        by: Person,
        raise: f64,
        lower: f64,
        jump_height: f64,
    },
    Save {
        by: Person,
        start: f64,
        reach: f64,
        reach_point: Point3,
    },
    Feint {
        by: Person,
        /// 見せる側へ、体が動き出す。
        show: f64,
        /// 見せる側へ踏み出した足が着き、逆へ切り返し始める。
        cut: f64,
    },
    React {
        by: Person,
        start: f64,
    },
    Touch {
        by: Person,
        at: f64,
        point: Point3,
        with: BodyPart,
        /// 跳ね返って、床で弾む時刻と所。勢いを失って落ちるなら無い。
        bounces: Option<Vec<(f64, [f64; 2])>>,
    },
    BallInGoal {
        goal: Team,
        at: f64,
        point: Point3,
    },
    BallOut {
        line: Line,
        /// アウターゴールラインなら、その側を守るチーム。
        end: Option<Team>,
        at: f64,
        point: Point3,
    },
    Whistle {
        at: f64,
    },
    Foul {
        by: Person,
        on: Person,
        grab: f64,
        at: f64,
        thrower: Option<Person>,
    },
    Passive {
        by: Person,
        /// 笛が鳴った時刻。
        at: f64,
    },
}

#[derive(Debug, Clone)]
pub struct Throw {
    pub by: Person,
    pub to: Target,
    /// 投げる向き（度）。放すときに体がある所から、狙った所へ。
    pub aim_deg: f64,
    /// 踏み切る足か、床から投げるときに、後から着いた足。
    pub foot: Side,
    /// その足が着いた時刻。
    pub plant: f64,
    /// 床に足を着けたまま放すなら、無い。
    pub leap: Option<Leap>,
    pub draw: f64,
    pub open: f64,
    pub swing: f64,
    pub release: f64,
    pub draw_path: DrawPath,
    /// 腰と胸を開く大きさ。実測のシュートが 1。
    pub turn: f64,
    pub release_pose: ReleasePose,
}

/// 投げるときの跳躍。
#[derive(Debug, Clone, Copy)]
pub struct Leap {
    pub takeoff: f64,
    pub landing: f64,
    /// 重心が上がる高さ。
    pub height: f64,
}

impl Leap {
    /// 最高点の時刻。
    pub fn apex(&self) -> f64 {
        self.takeoff + (2.0 * self.height / GRAVITY).sqrt()
    }
}

/// 放すときの足。`plant` は、踏み切った接地か、床に残っている前の足の接地。
struct Footing {
    plant: Contact,
    /// 跳んだときだけの、着地。
    landing: Option<Contact>,
}

impl Footing {
    /// 放すときに体がある所。床からなら前の足、跳ぶなら踏み切りと着地の間。
    fn place(&self, release: f64) -> [f64; 2] {
        let from = self.plant;
        let Some(to) = self.landing else {
            return from.toe;
        };
        let s = (release - from.up) / (to.down - from.up);
        std::array::from_fn(|i| from.toe[i] + s * (to.toe[i] - from.toe[i]))
    }
}

/// 書かれた胸の向きに、投げる間の向きを足す。
fn add_throwing_chest(
    facing: &mut Vec<(f64, f64)>,
    throw: &mut Throw,
    hand: Side,
) -> Result<(), String> {
    let mut chest = pose::throwing_chest(throw, hand);
    let (first, last) = (chest[0], chest[chest.len() - 1]);
    if let Some((at, _)) = facing.iter().find(|f| first.0 <= f.0 && f.0 <= last.0) {
        return Err(format!(
            "投げる間（{:.2}〜{:.2} 秒）の胸の向きは計算で出すので、facing に書けません（{at:.2} 秒）",
            first.0, last.0
        ));
    }
    // 書かれた向きから、近い方へ回す（350 度と −10 度は同じ向き）。
    let next = facing.partition_point(|f| f.0 < first.0);
    let near = facing[next.saturating_sub(1)].1;
    let round = ((near - first.1) / 360.0).round() * 360.0;
    throw.aim_deg += round;
    chest.iter_mut().for_each(|k| k.1 += round);
    // 投げ終わりから、後に書かれた向きへも、近い方へ回す。
    let after = facing.get(next).map_or(0.0, |f| f.1);
    let back = ((last.1 + round - after) / 360.0).round() * 360.0;
    facing[next..].iter_mut().for_each(|f| f.1 += back);
    facing.splice(next..next, chest);
    Ok(())
}

pub fn parse(text: &str) -> Result<Play, String> {
    let raw: RawPlay =
        serde_json::from_str(text).map_err(|e| format!("プレーの JSON が読めません: {e}"))?;
    if raw.format != FORMAT {
        return Err(format!(
            "形の版 {} は読めません（読めるのは {FORMAT}）",
            raw.format
        ));
    }
    raw.resolve()
}

impl RawPlay {
    fn time(&self, t: &Time, depth: u8) -> Result<f64, String> {
        let name = match t {
            Time::At(s) => return Ok(*s),
            Time::Mark(name) => name,
        };
        let (id, rest) = name
            .split_once('.')
            .ok_or_else(|| format!("時刻は秒か \"shot.release-0.19\" の形で書く: \"{name}\""))?;
        let split = rest.find(['+', '-']).unwrap_or(rest.len());
        let (mark, offset) = rest.split_at(split);
        let offset = match offset {
            "" => 0.0,
            s => s
                .parse::<f64>()
                .map_err(|_| format!("目印からのずれが読めません: \"{name}\""))?,
        };
        if depth == 0 {
            return Err(format!("時刻が輪になっています: \"{name}\""));
        }
        let action = self
            .actions
            .iter()
            .find(|a| a.id == id)
            .ok_or_else(|| format!("動作 {id} がありません: \"{name}\""))?;
        let at = self
            .mark(action, mark, depth - 1)?
            .ok_or_else(|| format!("{id} に目印 {mark} はありません: \"{name}\""))?;
        Ok(at + offset)
    }

    fn react(&self, r: &Reaction, depth: u8) -> Result<f64, String> {
        if r.sees.contains(['+', '-']) {
            return Err(format!(
                "sees には、目印の名前だけを書く（ずらせない）: \"{}\"",
                r.sees
            ));
        }
        if r.after <= 0.0 {
            return Err(format!("after は 0 秒より長い: {}", r.after));
        }
        Ok(self.time(&Time::Mark(r.sees.clone()), depth)? + r.after)
    }

    fn mark(&self, action: &RawAction, name: &str, depth: u8) -> Result<Option<f64>, String> {
        let time = |t: &Time| self.time(t, depth).map(Some);
        match (&action.kind, name) {
            (
                RawKind::Catch { at, .. }
                | RawKind::Touch { at, .. }
                | RawKind::BallInGoal { at, .. }
                | RawKind::BallOut { at, .. }
                | RawKind::Whistle { at }
                | RawKind::Passive { at, .. }
                | RawKind::Foul { at, .. },
                "at",
            ) => time(at),
            (RawKind::Foul { grab, .. }, "grab") => time(grab),
            (RawKind::Throw { swing, .. }, "swing") => time(swing),
            (RawKind::Throw { release, .. }, "release") => time(release),
            (RawKind::Throw { open: Some(t), .. }, "open") => time(t),
            (RawKind::Throw { swing, release, .. }, "open") => Ok(Some(pose::usual_open(
                self.time(swing, depth)?,
                self.time(release, depth)?,
            ))),
            (RawKind::Throw { draw: Some(t), .. }, "draw") => time(t),
            (RawKind::Throw { by, .. }, "draw") => {
                let Footing { plant, landing } = self.footing(action, depth)?;
                Ok(Some(if landing.is_none() {
                    plant.down - 0.60
                } else if plant.foot == self.body(*by)?.hand().other() {
                    plant.down - jump::DRAW_TO_PLANT
                } else {
                    plant.up
                }))
            }
            (RawKind::Throw { .. }, "plant") => Ok(Some(self.footing(action, depth)?.plant.down)),
            (RawKind::Throw { .. }, "takeoff") => {
                let f = self.footing(action, depth)?;
                Ok(f.landing.map(|_| f.plant.up))
            }
            (RawKind::Throw { .. }, "landing") => {
                Ok(self.footing(action, depth)?.landing.map(|c| c.down))
            }
            (RawKind::Block { raise, .. }, "raise") => self.react(raise, depth).map(Some),
            (RawKind::Block { lower, .. }, "lower") => time(lower),
            (RawKind::Save { start, .. }, "start") => self.react(start, depth).map(Some),
            (RawKind::Save { reach, .. }, "reach") => time(reach),
            (RawKind::Feint { show, .. }, "show") => time(show),
            (RawKind::Feint { cut, .. }, "cut") => time(cut),
            (RawKind::React { start, .. }, "start") => self.react(start, depth).map(Some),
            _ => Ok(None),
        }
    }

    fn body(&self, p: Person) -> Result<&RawBody, String> {
        self.people
            .get(&p)
            .ok_or_else(|| format!("{p} が people にありません"))
    }

    fn contacts(&self, body: &RawBody, depth: u8) -> Result<Vec<Contact>, String> {
        let mut feet = Vec::new();
        for c in &body.feet {
            feet.push(Contact {
                foot: c.foot,
                toe: c.toe,
                deg: c.deg,
                down: self.time(&c.down, depth)?,
                up: self.time(&c.up, depth)?,
            });
        }
        feet.sort_by(|a, b| a.down.total_cmp(&b.down));
        Ok(feet)
    }

    /// 跳んだかどうかは、放すときに床に着いている足があるかで決まる。
    fn footing(&self, action: &RawAction, depth: u8) -> Result<Footing, String> {
        let RawKind::Throw {
            by,
            release,
            jump_height,
            ..
        } = &action.kind
        else {
            unreachable!("投げる動作の目印だけが呼ぶ")
        };
        let release = self.time(release, depth)?;
        let feet = self.contacts(self.body(*by)?, depth)?;
        let front = feet
            .iter()
            .filter(|c| c.down <= release && release < c.up)
            .max_by(|a, b| a.down.total_cmp(&b.down));
        if let Some(plant) = front {
            if jump_height.is_some() {
                return Err(format!(
                    "{}: 放すときに足が床に着いているので、jump_height は書けません",
                    action.id
                ));
            }
            return Ok(Footing {
                plant: *plant,
                landing: None,
            });
        }
        if jump_height.is_none() {
            return Err(format!(
                "{}: 放すときに両足が宙にあるので、jump_height が要ります",
                action.id
            ));
        }
        let plant = feet
            .iter()
            .filter(|c| c.up <= release)
            .max_by(|a, b| a.up.total_cmp(&b.up))
            .ok_or_else(|| format!("{}: 放す前に床を離れた足がありません", action.id))?;
        let landing = feet
            .iter()
            .find(|c| c.down > release)
            .ok_or_else(|| format!("{}: 着地がありません", action.id))?;
        Ok(Footing {
            plant: *plant,
            landing: Some(*landing),
        })
    }

    /// ボールが行った所。書いていなければ、直前に投げた人が狙った所。
    fn went(
        &self,
        action: &RawAction,
        written: Option<Point3>,
        depth: u8,
    ) -> Result<Point3, String> {
        if let Some(point) = written {
            return Ok(point);
        }
        let at = self.mark(action, "at", depth)?;
        let mut last: Option<(f64, &RawKind)> = None;
        for a in &self.actions {
            let name = match a.kind {
                RawKind::Throw { .. } => "release",
                RawKind::Catch { .. } | RawKind::Touch { .. } => "at",
                _ => continue,
            };
            if let Some(t) = self.mark(a, name, depth)?
                && Some(t) < at
                && last.is_none_or(|l| l.0 < t)
            {
                last = Some((t, &a.kind));
            }
        }
        match (last, &action.kind) {
            (Some((_, RawKind::Throw { to, aim, .. })), RawKind::Catch { by, .. })
                if *to == Target::Person(*by) =>
            {
                Ok(*aim)
            }
            (
                Some((
                    _,
                    RawKind::Throw {
                        to: Target::Goal,
                        aim,
                        ..
                    },
                )),
                RawKind::BallInGoal { .. } | RawKind::BallOut { .. },
            ) => Ok(*aim),
            _ => Err(format!(
                "{}: point を省けるのは、直前に投げた人が狙ったとおりに行ったときだけ",
                action.id
            )),
        }
    }

    fn resolve(self) -> Result<Play, String> {
        let mut marks = Vec::new();
        let mut ids = std::collections::BTreeSet::new();
        let mut actions = Vec::new();
        for a in &self.actions {
            if !ids.insert(&a.id) {
                return Err(format!("id が重なっています: {}", a.id));
            }
            let mut mark = |name: &str| -> Result<f64, String> {
                let at = self
                    .mark(a, name, DEPTH)?
                    .ok_or_else(|| format!("{} に目印 {name} はありません", a.id))?;
                marks.push((format!("{}.{name}", a.id), at));
                Ok(at)
            };
            let kind = match &a.kind {
                RawKind::Catch { by, point, .. } => Kind::Catch {
                    by: *by,
                    at: mark("at")?,
                    point: self.went(a, *point, DEPTH)?,
                },
                RawKind::Throw {
                    by,
                    to,
                    aim,
                    open,
                    draw_path,
                    turn,
                    jump_height,
                    release_pose,
                    ..
                } => {
                    release_pose.check().map_err(|e| format!("{}: {e}", a.id))?;
                    if !(0.0..=1.5).contains(turn) {
                        return Err(format!("{}: turn は 0〜1.5: {turn}", a.id));
                    }
                    if let Target::Person(to) = to {
                        self.body(*to)?;
                        if to == by || to.team != by.team {
                            return Err(format!("{}: パスは、自分のほかの味方へ出す", a.id));
                        }
                    }
                    let release = mark("release")?;
                    let footing = self.footing(a, DEPTH)?;
                    let from = footing.place(release);
                    let throw = Throw {
                        by: *by,
                        to: *to,
                        aim_deg: (aim[1] - from[1]).atan2(aim[0] - from[0]).to_degrees(),
                        foot: footing.plant.foot,
                        plant: mark("plant")?,
                        leap: match jump_height {
                            Some(height) => Some(Leap {
                                takeoff: mark("takeoff")?,
                                landing: mark("landing")?,
                                height: *height,
                            }),
                            None => None,
                        },
                        draw: mark("draw")?,
                        open: mark("open")?,
                        swing: mark("swing")?,
                        release,
                        draw_path: *draw_path,
                        turn: *turn,
                        release_pose: *release_pose,
                    };
                    if !(throw.draw < throw.swing && throw.swing < throw.release) {
                        return Err(format!("{}: 腕の目印は draw → swing → release の順", a.id));
                    }
                    if open.is_some() && !(throw.draw < throw.open && throw.open < throw.swing) {
                        return Err(format!("{}: open は draw と swing の間の順", a.id));
                    }
                    Kind::Throw(throw)
                }
                RawKind::Block {
                    by, jump_height, ..
                } => Kind::Block {
                    by: *by,
                    raise: mark("raise")?,
                    lower: mark("lower")?,
                    jump_height: *jump_height,
                },
                RawKind::Save {
                    by, reach_point, ..
                } => Kind::Save {
                    by: *by,
                    start: mark("start")?,
                    reach: mark("reach")?,
                    reach_point: *reach_point,
                },
                RawKind::Feint { by, .. } => {
                    let (show, cut) = (mark("show")?, mark("cut")?);
                    if cut <= show {
                        return Err(format!("{}: cut は show の後", a.id));
                    }
                    let feet = self.contacts(self.body(*by)?, DEPTH)?;
                    if !feet.iter().any(|c| (c.down - cut).abs() < 1e-6) {
                        return Err(format!(
                            "{}: cut は、見せる側へ踏み出した足が着く時刻",
                            a.id
                        ));
                    }
                    Kind::Feint { by: *by, show, cut }
                }
                RawKind::React { by, .. } => Kind::React {
                    by: *by,
                    start: mark("start")?,
                },
                RawKind::Touch {
                    by,
                    point,
                    with,
                    bounces,
                    ..
                } => {
                    let at = mark("at")?;
                    let bounces = bounces.as_ref().map(|all| {
                        let all = all.iter();
                        let all = all.map(|b| Ok((self.time(&b.at, DEPTH)?, b.point)));
                        all.collect::<Result<Vec<_>, String>>()
                    });
                    let bounces = bounces.transpose()?;
                    let times = bounces.iter().flatten().map(|b| b.0);
                    if !([at].into_iter().chain(times)).is_sorted_by(|a, b| a < b) {
                        return Err(format!("{}: bounces は、触れた後に弾んだ順", a.id));
                    }
                    Kind::Touch {
                        by: *by,
                        at,
                        point: *point,
                        with: *with,
                        bounces,
                    }
                }
                RawKind::BallInGoal { goal, point, .. } => Kind::BallInGoal {
                    goal: *goal,
                    at: mark("at")?,
                    point: self.went(a, *point, DEPTH)?,
                },
                RawKind::BallOut {
                    line, end, point, ..
                } => {
                    let line = line.unwrap_or(Line::OuterGoal);
                    if (line == Line::OuterGoal) != end.is_some() {
                        return Err(format!(
                            "{}: end は、アウターゴールラインから出たときに書く",
                            a.id
                        ));
                    }
                    Kind::BallOut {
                        line,
                        end: *end,
                        at: mark("at")?,
                        point: self.went(a, *point, DEPTH)?,
                    }
                }
                RawKind::Whistle { .. } => Kind::Whistle { at: mark("at")? },
                RawKind::Passive { by, .. } => Kind::Passive {
                    by: *by,
                    at: mark("at")?,
                },
                RawKind::Foul {
                    by, on, thrower, ..
                } => {
                    let (grab, at) = (mark("grab")?, mark("at")?);
                    if on.team == by.team || thrower.is_some_and(|t| t.team != on.team) {
                        return Err(format!("{}: つかむのは相手で、投げるのはその味方", a.id));
                    }
                    if at <= grab {
                        return Err(format!("{}: 笛（at）は、つかんだ（grab）後", a.id));
                    }
                    for who in [Some(*on), *thrower].into_iter().flatten() {
                        self.body(who)?;
                    }
                    Kind::Foul {
                        by: *by,
                        on: *on,
                        grab,
                        at,
                        thrower: *thrower,
                    }
                }
            };
            if let Kind::Catch { by, .. }
            | Kind::Block { by, .. }
            | Kind::Save { by, .. }
            | Kind::Feint { by, .. }
            | Kind::React { by, .. }
            | Kind::Touch { by, .. }
            | Kind::Foul { by, .. }
            | Kind::Passive { by, .. }
            | Kind::Throw(Throw { by, .. }) = &kind
            {
                self.body(*by)?;
            }
            actions.push(Action {
                id: a.id.clone(),
                kind,
            });
        }
        marks.sort_by(|a, b| a.1.total_cmp(&b.1));

        let mut people = BTreeMap::new();
        for (p, b) in &self.people {
            let mut body = self.figure(b).map_err(|e| format!("{p}: {e}"))?;
            let mut throws: Vec<&mut Throw> = actions
                .iter_mut()
                .filter_map(|a| match &mut a.kind {
                    Kind::Throw(s) if s.by == *p => Some(s),
                    _ => None,
                })
                .collect();
            throws.sort_by(|a, b| a.release.total_cmp(&b.release));
            for w in throws.windows(2) {
                if w[1].draw < w[0].release {
                    return Err(format!(
                        "{p}: 次に投げる腕を引き始めるのは、前のボールを放した後（{:.2} 秒に放し、{:.2} 秒に引き始めている）",
                        w[0].release, w[1].draw
                    ));
                }
            }
            for throw in throws {
                add_throwing_chest(&mut body.facing, throw, b.hand())
                    .map_err(|e| format!("{p}: {e}"))?;
            }
            people.insert(*p, body);
        }
        let referees = self.referees.iter();
        let referees = referees
            .map(|b| self.figure(b).map_err(|e| format!("審判: {e}")))
            .collect::<Result<Vec<_>, _>>()?;
        let signals = self.signals.iter().map(|s| {
            if s.referee >= self.referees.len() {
                return Err("signals の referee は、referees の何番目か（0 から）".to_string());
            }
            Ok(Signal {
                referee: s.referee,
                shows: s.shows,
                at: self.time(&s.at, DEPTH)?,
                goal: s.goal,
            })
        });
        let signals = signals.collect::<Result<_, String>>()?;
        let forewarnings = self.forewarnings.iter().map(|f| {
            let [from, to] = [self.time(&f.from, DEPTH)?, self.time(&f.to, DEPTH)?];
            if to < from {
                return Err(format!("forewarnings の to は from の後（{from:.2} 秒）"));
            }
            Ok([from, to])
        });
        let forewarnings = forewarnings.collect::<Result<_, String>>()?;
        let ball_from = match &self.ball_from {
            Some(b) => Some((self.time(&b.at, DEPTH)?, b.point)),
            None => None,
        };
        let duration = people
            .values()
            .flat_map(|b| b.feet.iter().map(|c| c.up))
            .chain(marks.iter().map(|m| m.1))
            .fold(0.0, f64::max);
        Ok(Play {
            title: self.title,
            state: self.state,
            judgments: self.judgments,
            people,
            referees,
            signals,
            forewarnings,
            actions,
            ball_from,
            marks,
            duration,
        })
    }

    fn figure(&self, b: &RawBody) -> Result<Body, String> {
        let feet = self.contacts(b, DEPTH)?;
        if feet.is_empty() || b.facing.is_empty() {
            return Err("feet と facing が 1 つ以上要ります".to_string());
        }
        for (i, c) in feet.iter().enumerate() {
            if c.up <= c.down {
                return Err(format!("足が離れるのは着いた後（着くのが {} 秒）", c.down));
            }
            if feet[..i].iter().any(|d| d.foot == c.foot && d.up > c.down) {
                return Err(format!(
                    "同じ足が離れる前にまた着いています（{} 秒）",
                    c.down
                ));
            }
        }
        let mut facing = Vec::new();
        for f in &b.facing {
            facing.push((self.time(&f.at, DEPTH)?, f.deg));
        }
        facing.sort_by(|a, b| a.0.total_cmp(&b.0));
        Ok(Body {
            name: b.name.clone(),
            turned_name: b.turned_name.clone(),
            height: b.height,
            throwing_hand: b.hand(),
            feet,
            facing,
        })
    }
}

impl Play {
    /// 攻守が入れ替わった時刻。パッシブプレーなら、笛が鳴った時。シュートの後なら、ボールが最後に線を越えたか、体に当たった時で、
    /// 次に受けるか拾うのがどちらのチームかで分かる。
    pub fn turns(&self) -> Vec<f64> {
        let mut actions: Vec<(f64, &Kind)> = self
            .actions
            .iter()
            .filter_map(|a| match &a.kind {
                Kind::Throw(t) => Some((t.release, &a.kind)),
                Kind::Catch { at, .. }
                | Kind::Touch { at, .. }
                | Kind::BallInGoal { at, .. }
                | Kind::BallOut { at, .. }
                | Kind::Passive { at, .. } => Some((*at, &a.kind)),
                Kind::Block { .. }
                | Kind::Save { .. }
                | Kind::Feint { .. }
                | Kind::React { .. }
                | Kind::Whistle { .. }
                | Kind::Foul { .. } => None,
            })
            .collect();
        actions.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut turns = vec![];
        // 打った側と、最後に起きた時刻と、このまま誰も拾わなければ入れ替わるか。
        let mut shot: Option<(Person, Option<f64>, bool)> = None;
        for (at, kind) in actions {
            match (kind, &mut shot) {
                (Kind::Passive { .. }, _) => turns.push(at),
                (Kind::Throw(t), _) if t.to == Target::Goal => shot = Some((t.by, None, false)),
                (Kind::Touch { by, .. }, Some((_, over, turned))) => {
                    (*over, *turned) = (Some(at), self.state.is_goalkeeper(*by));
                }
                (Kind::BallInGoal { goal, .. }, Some((shooter, over, turned))) => {
                    (*over, *turned) = (Some(at), *goal != shooter.team);
                }
                (Kind::BallOut { .. }, Some((_, over, turned))) => {
                    // 守りのコートプレーヤーに当たって出たなら、打った側のスローイン。
                    *turned |= over.is_none();
                    *over = Some(at);
                }
                (Kind::Catch { by, .. }, Some((shooter, over, _))) => {
                    if by.team != shooter.team {
                        turns.push(over.unwrap_or(at));
                    }
                    shot = None;
                }
                _ => {}
            }
        }
        if let Some((_, Some(over), true)) = shot {
            turns.push(over);
        }
        turns
    }
}

impl RawBody {
    /// 書かなければ右利き。
    fn hand(&self) -> Side {
        self.throwing_hand.unwrap_or(Side::Right)
    }
}
