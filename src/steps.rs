//! 点の動き（時刻ごとの所と、パス）から、左右の足と体の向きを出して、プレーにする。
//! 決まりは docs/formation.md の「棒人形の足と体の向き」。

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

use crate::blocking;
use crate::court::{self, End, LENGTH, LINE_WIDTH, WIDTH};
use crate::gait::{PASS_OPEN, QUICK, SHOT_SWING, SLOW, along, beat, in_air, jump, moving, tread};
use crate::play::{FOOT_LENGTH, FORMAT, Side, Sign, Signal};
use crate::saving::{self, Cue, Dive, Form};
use crate::scene::{BodyPart, Id, Person, Team};

type Point = [f64; 2];

/// 歩く人の、足が宙にある時間（秒）。走る人は、もう少し長い（gait::in_air）。
pub const IN_AIR: f64 = 0.4;
/// どちらのチームでも、キーパーの番号。
const KEEPER: Id = Id::Player(1);
/// 規則で、持って進めるのは 3 歩まで（7:3）。
const MOST_STEPS: usize = 3;
/// 立っている人が踏み直す、足のずれ（m）と向きのずれ（度）。
pub const OFF: f64 = 0.15;
const TWISTED: f64 = 40.0;
/// 進む向きへ胸を向ける割合。速いほど、進む向きを向く。
const TURNED_TO_RUN: [(f64, f64); 4] = [(2.0, 0.0), (2.5, 0.27), (3.5, 0.7), (4.5, 0.95)];
/// 受ける人の胸が、出した人から次の相手へ回り始める時刻（受けたときが 0）と、回る長さ（秒）。
const TURN_FROM: f64 = -0.25;
const TURN_TIME: f64 = 0.70;
/// 拾う人がボールをどちらに見ていたかを決めるのは、手が届く何秒前か。届くときには体のすぐ脇にあり、向きが定まらない。
const SEEN_COMING: f64 = 0.3;
/// 拾うときにこれより速ければ（m/秒。仮の値）、走りながら拾っている。
const SCOOPING: f64 = 1.0;
/// 正面からこれより後ろ（度）のものは、どちらの肩からでも見られる（仮の値）。
const BEHIND: f64 = 150.0;
/// 走っている人の胸が、正面から回れる限り（度。仮の値）。それより後ろは、首だけで見る。
const RUNNING_LOOK: f64 = 90.0;
/// 審判が正面に見る所の、攻めているゴールからの長さ（m。仮の値）。
const WATCHED: f64 = 8.0;
/// つま先は、胸の向く方からゴールの方へ、この割合だけ残る。
const TOES_TO_GOAL: f64 = 0.3;
/// 床に着いた足から、体が離れられる長さ（m）。脚の長さで決まる。
const REACH: f64 = 0.55;
/// 構えて腰を落としたキーパーの足から、体が離れられる長さ（m）。脚の長さと、構えた腰の高さから出る。
const READY_REACH: f64 = 0.70;
/// 走っている人の、体の真ん中から足までの横の長さ（m）。
const RUN: f64 = 0.07;
/// 着く足を、もう片方の足から横に離す長さ（m）。
const APART: f64 = 0.1;
/// 体を回す速さの上限（度/秒）。
const SPIN: f64 = 400.0;
/// 点は急に動き出して急に止まるので、この長さ（秒）でならす。
const EVEN: f64 = 0.3;
/// 腕を引き始める・振り出す時刻（放す何秒前か）。
const DRAW: f64 = 0.45;
/// 受けてから放すまでの、一番短い秒数。点の動きは 1 コマずつ進むので、DRAW ちょうどには放せない。
const SOONEST: f64 = DRAW - EVEN / 10.0;
/// 受けてから、跳んで投げるために踏み切れるまでの秒数。
const READY_TO_LEAP: f64 = jump::PLANT_TO_TAKEOFF + jump::DRAW_TO_PLANT;
const SWING: f64 = 0.16;
/// 受けてから腕を引き始めるまでと、そこから胸を開き切るまでに、短くてもかかる時間（秒。仮の値）。
const READY: f64 = 0.08;
const OPENING: f64 = 0.05;
/// 受けてからパスを放すまでがこれより短いと、いつもの速さの腕では間に合わない（秒）。開き切ってから振り出すまでに 0.01 秒残す。
const QUICKEST: f64 = READY + OPENING + SWING + 0.01;
/// 計算で出す、投げる間の胸の向きに場所を空ける範囲（放すときが 0）。
const THROWING: (f64, f64) = (-0.65, 0.15);
/// 床からのシュート: 投げる手と反対の足を踏み込む時刻（放す何秒前か）と、体がその足の上を通る時刻（放して何秒後か）。
/// 踏み込む時刻は試合の連続写真 18 本から、上を通る時刻は plays/step-shot.json の足の所から。
pub const FRONT_FOOT: f64 = 0.14;
const OVER_FRONT_FOOT: f64 = 0.10;
/// 踏み込むときは腰が落ちるので、足は REACH より遠くへ届く（m）。
const LUNGE: f64 = 0.65;
/// 後ろに残した足が、前へ出て着く時刻（放して何秒後か。plays/step-shot.json と同じ）。
const BACK_FOOT: f64 = 0.36;
/// 受けるボールの高さと、胸の前に出す長さ（m）。
const CATCH_HEIGHT: f64 = 1.35;
const CATCH_AHEAD: f64 = 0.42;
pub const HEIGHT: f64 = 1.85;
/// 跳んで手を出す人が、腕を上げ始める何秒前から何秒後までに、足を寄せるか。
const GATHER: f64 = 0.1;
/// 着地して、両足で受け止める長さ（秒。仮の値）。
const ABSORB: f64 = 0.3;
/// 足が着いている間の、体が足の真ん中の上を通る時（着いた時が 0、離れる時が 1）。歩きも走りも 0.43〜0.45（実測）で、後ろへ下がる人は 0.5 をはさんで逆とみなす。
const OVER: f64 = 0.44;
/// これより遅い人は、進む向きが決まっていないと見る（m/秒。仮の値）。
const BARELY: f64 = 0.5;
/// ボールを受ける何秒前から、足を合わせられる短い歩幅で進むか（秒。仮の値）。
const BALL_SOON: f64 = 1.0;
/// 始まる前から歩いてきたことにする長さ（秒）。
const BEFORE: f64 = 1.5;
/// 終わりに、足をそろえて立ち止まるまでの長さ（秒）。
const AFTER: f64 = 0.7;
const TICK: f64 = 0.02;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Dots {
    pub title: String,
    /// 所を取った間隔（秒）。
    pub every: f64,
    /// 始めに攻めるチームと、攻めるゴールの中央。
    pub attack: Team,
    pub goal: Point,
    /// 始めにボールを持っている人。
    pub holder: Person,
    pub people: BTreeMap<Person, Vec<Point>>,
    /// 審判の所。数は `people` と同じ。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub referees: Vec<Vec<Point>>,
    /// 人が読む名前。
    #[serde(default)]
    pub names: BTreeMap<Person, String>,
    /// 攻守が入れ替わっている間の名前。攻守が入れ替わるたびに、`names` と入れ替わる。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub turned_names: BTreeMap<Person, String>,
    /// 左手で投げる人。
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub left_handed: BTreeSet<Person>,
    pub passes: Vec<Pass>,
    /// 終わると攻守が入れ替わる。跳んで手を出した人に当たって、打った側が拾ったときだけは、入れ替わらない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shots: Vec<Shot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fouls: Vec<Foul>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub screens: Vec<Blocked>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forewarnings: Vec<Forewarning>,
    /// 前に出した動きの続きなら、そのときの足。
    #[serde(skip)]
    pub before: Option<Before>,
}

/// 出した動きの、全員の足。
#[derive(Debug, Clone)]
pub struct Feet {
    people: BTreeMap<Person, Vec<Step>>,
    referees: Vec<Vec<Step>>,
}

/// 続きの始まり。`at` より前は、もう見せた。
#[derive(Debug, Clone)]
pub struct Before {
    at: f64,
    feet: Feet,
}

impl Feet {
    fn of(&self, whose: Whose) -> &Vec<Step> {
        match whose {
            Whose::Player(who) => &self.people[&who],
            Whose::Referee(n) => &self.referees[n],
        }
    }

    /// `at` まで見せた続きを、`start` から始まる点の動きで出すとき。
    /// 見せた所までに決まった足だけを残し、その先は決め直す。
    pub fn before(&self, at: f64, start: f64) -> Before {
        let keep = |feet: &Vec<Step>| {
            let feet = &feet[..feet.iter().take_while(|c| c.fixed <= at).count()];
            let later = |n: usize| feet[n + 1..].iter().any(|c| c.foot == feet[n].foot);
            let left = |n: usize| feet[n].up <= at || later(n);
            let kept = feet.iter().enumerate().map(|(n, c)| Step {
                down: c.down - start,
                up: if left(n) { c.up - start } else { f64::MAX },
                next: c.next.map(|next| next - start),
                fixed: c.fixed - start,
                ..*c
            });
            kept.filter(|c| c.up > -BEFORE).collect()
        };
        Before {
            at: at - start,
            feet: Feet {
                people: self.people.iter().map(|(p, f)| (*p, keep(f))).collect(),
                referees: self.referees.iter().map(keep).collect(),
            },
        }
    }
}

/// 守りがつかんで止める。つかまれた人が味方へ渡し、その人がフリースローを投げる。
#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Foul {
    pub by: Person,
    /// ボールを持っていて、つかまれた人。
    pub on: Person,
    /// つかんだ時刻と、笛が鳴った時刻。
    pub grab: f64,
    pub at: f64,
    /// 笛を吹く審判。`referees` の何番目か（0 から）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub referee: Option<usize>,
}

/// 打たずに攻め続けて、審判がパッシブプレーの予告合図を出している間（7:11）。
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Forewarning {
    /// 出した時刻。点の動きが始まる前から出ていれば、0 より前。
    pub from: f64,
    /// 下ろした時刻。最後まで出ていれば、点の動きの終わりより後。
    pub to: f64,
    /// それでも打たずに、`to` で笛が鳴ったなら。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passive: Option<Passive>,
}

/// パッシブプレーの笛が鳴って、相手のフリースローになる。
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Passive {
    /// ボールを持っていて、床へ落とす人。
    pub by: Person,
    /// 笛を吹く審判。`referees` の何番目か（0 から）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub referee: Option<usize>,
    /// 後にパスかシュートが続くなら要る。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restart: Option<Restart>,
}

/// 攻めの `by` が、守りの `on` の道を体でふさぐ。
#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Blocked {
    pub by: Person,
    pub on: Person,
    /// ふさぎに出てから、離れるまで。
    pub from: f64,
    pub to: f64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Pass {
    pub by: Person,
    pub to: Person,
    pub release: f64,
    pub catch: f64,
    /// 打つのと同じに跳んで、宙から出すなら。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leap: Option<Leap>,
    /// そのとき、打つと見て跳んだ人。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block: Option<Person>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Shot {
    pub by: Person,
    pub release: f64,
    /// 狙う所。
    pub aim: [f64; 3],
    /// ボールが入るか、体に当たるか、外れてゴールラインを越える時刻。
    pub ends: f64,
    #[serde(default)]
    pub result: Ending,
    /// 跳んで打つなら、床を離れる時刻と着地する時刻。床から打つなら書かない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leap: Option<Leap>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save: Option<Save>,
    /// 山なりのシュートに、立て直して、もう一度手を出すなら。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub again: Option<Save>,
    /// 跳んで打つ人の前で、跳んで手を出す人。いつ跳ぶかは、打つ人の踏み切る足から決まる（src/blocking.rs）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block: Option<Person>,
    /// その人に当たったなら、その後のボール。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub off: Option<Off>,
    /// 後にパスかシュートが続くなら要る。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restart: Option<Restart>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Ending {
    /// `aim` を通って入る。
    #[default]
    Goal,
    /// `aim` を通って、ゴールの脇か上へ外れる。
    Out,
    /// 止めに行ったキーパーか、跳んで手を出した人の体に当たって、落ちる。
    Touch {
        by: Person,
        point: [f64; 3],
        with: BodyPart,
    },
}

/// 跳んで手を出した人に当たって、跳ね返ったボール。
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Off {
    /// 床で弾んだ時刻と所。
    pub bounces: Vec<(f64, Point)>,
    /// 誰かが拾う前に、線を越えたか、キーパーに当たったなら。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<OffEnd>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OffEnd {
    pub at: f64,
    pub point: [f64; 3],
    pub how: Stop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stop {
    /// ゴールに入った。
    Goal,
    /// ゴールの脇か上を越えた。
    OuterGoal,
    /// 打った側が守るゴールに入った。
    FarGoal,
    /// 打った側が守るゴールの、脇か上を越えた。
    FarOuterGoal,
    Side,
    /// 止めに行ったキーパーの体に当たった。
    Save(BodyPart),
}

/// キーパーが止めに行く。いつ動き出すかは、打つ人の動きから決まる（src/saving.rs）。
#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Save {
    pub by: Person,
    #[serde(default, skip_serializing_if = "Cue::is_open")]
    pub sees: Cue,
    /// それを見てから、動き出すまで（秒）。省けば、いつもの遅れ。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<f64>,
    /// 手を出す所。
    pub reach: [f64; 3],
}

impl Shot {
    fn saves(&self) -> impl Iterator<Item = Save> + use<> {
        [self.save, self.again].into_iter().flatten()
    }
}

impl Save {
    fn after(&self) -> f64 {
        self.after.unwrap_or(self.sees.after())
    }
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Leap {
    pub takeoff: f64,
    pub landing: f64,
}

/// シュートかパッシブプレーの笛の後、次に攻める側がボールを拾って、投げるまで。
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Restart {
    /// 拾う人と、拾う時刻・所。
    pub by: Person,
    pub at: f64,
    pub point: [f64; 3],
    /// 入った後の、スローオフの笛。中央の人が受けてから、投げるまで。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whistle: Option<f64>,
}

/// シュートと、つかんで止めた所と、パッシブプレーの笛で区切った、片方のチームの攻め。
struct Phase<'a> {
    team: Team,
    /// 始めに持っている人か、拾った人か、つかまれた人。
    holder: Person,
    /// 拾ったか、つかまれて笛が鳴った時刻。始めの攻めには無い。
    since: Option<f64>,
    /// 前のシュートか、パッシブプレーの笛の後に拾う所。始めの攻めには無い。
    restart: Option<&'a Restart>,
    start: Start,
    passes: &'a [Pass],
    close: Option<Close<'a>>,
}

/// 攻めの終わり方。
#[derive(Clone, Copy)]
enum Close<'a> {
    Shot(&'a Shot),
    /// 打つ前に、つかんで止められた。
    Foul(&'a Foul),
    /// 打つ前に、パッシブプレーの笛が鳴った。その時刻と。
    Passive(f64, &'a Passive),
}

impl Close<'_> {
    /// 持っている人がボールを放すか、笛が鳴る時刻。
    fn at(&self) -> f64 {
        match self {
            Close::Shot(s) => s.release,
            Close::Foul(f) => f.at,
            Close::Passive(at, _) => *at,
        }
    }
}

/// 攻めの始まり方。
#[derive(Debug, Clone, Copy, PartialEq)]
enum Start {
    /// 前のシュートが入って、スローオフから。
    ThrowOff,
    /// 前のシュートが止められるか外れて、ゴールキーパースローから。跳んだ人に当たって、打った側のキーパーが自分のゴールエリアの中で拾うか、
    /// 打った側が守るゴールの脇か上を越えたときも。
    GoalkeeperThrow,
    /// 前のシュートが、跳んだ人に当たって線を越えて、打った側のスローインから。
    ThrowIn,
    /// 打つ前に、つかんで止められて、フリースローから。
    FreeThrow,
    /// 相手がパッシブプレーを取られて、拾った人のフリースローから。
    PassivePlay,
    /// 競技が止まっていない。始めの攻めか、前のシュートが跳んだ人に当たって、誰かが拾った後。
    Live,
}

impl Start {
    /// 競技が止まっている間に、ボールを持つ人の数。
    fn dead(self) -> usize {
        match self {
            Start::ThrowOff | Start::FreeThrow => 2,
            Start::GoalkeeperThrow | Start::ThrowIn | Start::PassivePlay => 1,
            Start::Live => 0,
        }
    }
}

/// ひとりが持っている間。
#[derive(Debug, Clone, Copy)]
struct Hold {
    by: Person,
    from: f64,
    to: f64,
    /// 誰から受けたか。拾ったか、始めから持っていれば無い。
    passer: Option<Person>,
    /// 次に出す相手。打つか、出さなければ無い。
    next: Option<Person>,
    /// 止まった競技が再開するまでか。
    dead: bool,
}

/// 最後の足を合わせて放すもの。シュートと、宙から出すパス。
#[derive(Debug, Clone, Copy)]
struct Throw {
    by: Person,
    release: f64,
    leap: Option<Leap>,
    block: Option<Person>,
}

impl Throw {
    /// 最後の足が着く時刻。跳ぶなら踏み切る足、床からなら前に踏み込む足。
    fn plant(&self) -> f64 {
        self.leap.map_or(self.release - FRONT_FOOT, |l| {
            l.takeoff - jump::PLANT_TO_TAKEOFF
        })
    }

    /// これより後に着く足を、最後の足にする。
    fn last_step_from(&self) -> f64 {
        self.plant() - 0.6 * QUICK
    }
}

impl Shot {
    /// 次に誰かが拾うまでに、最後にボールが当たったか、線を越えた時刻。
    fn over(&self) -> f64 {
        let end = self.off.as_ref().and_then(|off| off.end);
        end.map_or(self.ends, |end| end.at)
    }

    /// ボールが入ったか、当たったか、越えた所。
    fn point(&self) -> [f64; 3] {
        match self.result {
            Ending::Touch { point, .. } => point,
            Ending::Goal | Ending::Out => self.aim,
        }
    }
}

pub fn parse(text: &str) -> Result<Dots, String> {
    let dots: Dots =
        serde_json::from_str(text).map_err(|e| format!("点の動きの JSON が読めません: {e}"))?;
    dots.check()?;
    Ok(dots)
}

impl Dots {
    fn check(&self) -> Result<(), String> {
        if !(0.005..=0.2).contains(&self.every) {
            return Err(format!("every は 0.005〜0.2 秒: {}", self.every));
        }
        let long = self.people.values().map(Vec::len).max().unwrap_or(0);
        let mut all = self.people.values().chain(&self.referees);
        if long < 2 || all.any(|p| p.len() != long) {
            return Err("people と referees の所は、全員が同じ数で、2 つ以上".to_string());
        }
        if !self.people.contains_key(&self.holder) {
            return Err(format!("{} が people にありません", self.holder));
        }
        if let Some(who) = self
            .left_handed
            .iter()
            .find(|p| !self.people.contains_key(p))
        {
            return Err(format!("左手で投げる {who} が people にありません"));
        }
        if self.passes.last().is_some_and(|p| p.catch > self.end()) {
            return Err("最後のパスは、受ける所まで入れる".to_string());
        }
        let here = |who: &Person| self.people.contains_key(who);
        let mut screens = self.screens.iter();
        if let Some(s) = screens.find(|s| s.by.team == s.on.team || !here(&s.by) || !here(&s.on)) {
            return Err(format!(
                "screens は、people の人が、相手のチームの道をふさぐ（{:.2} 秒）",
                s.from
            ));
        }
        let phases = self.phases();
        let mut ended = 0.0;
        for a in &phases {
            let shoots = matches!(a.close, Some(Close::Shot(_)));
            if let Some(r) = a.restart
                && (r.by.team != a.team || r.at <= ended || r.at > self.end())
            {
                return Err(format!(
                    "restart は、守っていた側の人（跳んだ人に当たったなら、どちらでもよい）が、シュートが終わった後に拾う（{:.2} 秒）",
                    r.at
                ));
            }
            let (holder, since) = self.follow(a.holder, a.since, a.passes)?;
            if let Some(r) = a.restart
                && a.start != Start::ThrowOff
                && (r.whistle.is_some() || (shoots && a.passes.is_empty()))
            {
                return Err(
                    "止めたか外れた後は、笛を待たずに、拾った人が味方へ出してから攻める"
                        .to_string(),
                );
            }
            if let Some(r) = a.restart.filter(|_| a.start == Start::ThrowOff) {
                let caught = a.passes.first().map_or(f64::MAX, |p| p.catch);
                let thrown = a.passes.get(1).map_or(f64::MAX, |p| p.release);
                let whistled = r.whistle.map(|w| caught <= w && w <= thrown);
                if whistled == Some(false) || (whistled.is_none() && a.passes.len() > 1) {
                    return Err("スローオフの笛は、中央の人が受けてから、投げるまで".to_string());
                }
                if shoots && a.passes.len() < 2 {
                    return Err("次に打つのは、スローオフの後".to_string());
                }
            }
            if a.start == Start::FreeThrow && a.passes.len() < 2 && a.close.is_some() {
                return Err("次に打つのは、フリースローの後".to_string());
            }
            match a.close {
                Some(Close::Foul(f))
                    if f.on != holder
                        || f.by.team == f.on.team
                        || !self.people.contains_key(&f.by)
                        || f.grab < since.unwrap_or(0.0)
                        || f.at <= f.grab
                        || f.at > self.end() =>
                {
                    return Err(format!(
                        "fouls は、守る人が、ボールを持っている {holder} をつかんで、笛が鳴る（{:.2} 秒）",
                        f.at
                    ));
                }
                Some(Close::Passive(at, p)) => {
                    if p.by != holder || at < since.unwrap_or(0.0) || at > self.end() {
                        return Err(format!(
                            "パッシブプレーの笛は、{holder} がボールを持っている間に鳴る（{at:.2} 秒）"
                        ));
                    }
                    ended = at;
                }
                Some(Close::Shot(s)) => {
                    self.check_shot(s, holder, since)?;
                    ended = s.over();
                }
                Some(Close::Foul(_)) | None => {}
            }
        }
        let passes: usize = phases.iter().map(|a| a.passes.len()).sum();
        let closed = phases.iter().filter(|a| a.close.is_some()).count();
        let called = self.fouls.iter().filter_map(|f| f.referee);
        let mut called = called.chain(self.passives().filter_map(|(_, p)| p.referee));
        if called.any(|n| n >= self.referees.len()) {
            return Err(
                "fouls と passive の referee は、referees の何番目か（0 から）".to_string(),
            );
        }
        if passes < self.passes.len()
            || closed < self.shots.len() + self.fouls.len() + self.passives().count()
        {
            return Err(
                "シュートかパッシブプレーの後に続けるには、拾う人（restart）が要る".to_string(),
            );
        }
        Ok(())
    }

    /// `since` に受けた人が、踏み切り、放し、着地するのが、この順で、終わりまでに済むか。
    fn leaps(&self, since: Option<f64>, leap: Leap, release: f64) -> bool {
        let ready = since.map_or(0.0, |since| since + READY_TO_LEAP);
        let times = [ready, leap.takeoff, release, leap.landing];
        times.is_sorted_by(|a, b| a < b) && leap.landing <= self.end()
    }

    /// `block` が、`by` の投げるボールに、跳んで手を出せるか。
    fn check_block(
        &self,
        block: Option<Person>,
        by: Person,
        leap: Option<Leap>,
    ) -> Result<(), String> {
        match block {
            Some(foe)
                if foe.team == by.team || !self.people.contains_key(&foe) || leap.is_none() =>
            {
                Err(format!(
                    "{foe} が跳んで手を出せるのは、守っていて、投げる人も跳ぶときだけ"
                ))
            }
            _ => Ok(()),
        }
    }

    /// `holder` が `since` に受けて打つ。始めから持っていれば無く、もう腕を引いていてもよい。
    fn check_shot(&self, s: &Shot, holder: Person, since: Option<f64>) -> Result<(), String> {
        if s.by != holder {
            return Err(format!(
                "{} はボールを持っていません（持つのは {holder}）",
                s.by
            ));
        }
        let ready = since.map_or(0.0, |since| since + SOONEST);
        let in_time = match s.leap {
            Some(l) => self.leaps(since, l, s.release),
            None => ready < s.release && s.release <= self.end(),
        };
        if !in_time || s.ends <= s.release {
            return Err(format!(
                "シュートを放すのは、受けて {DRAW} 秒より後。跳ぶなら、受けて {:.2} 秒より後に踏み切り、放して、着地する。始めから持っていれば、始まりより後ならよい（{:.2} 秒）",
                READY_TO_LEAP, s.release
            ));
        }
        for save in s.saves() {
            if save.by.team == s.by.team || !self.people.contains_key(&save.by) {
                return Err(format!("{} は、守っているキーパーではない", save.by));
            }
            if save.sees == Cue::Plant && s.leap.is_none() {
                return Err(
                    "踏み切る足（plant）を見て止めに行けるのは、跳んで打つ人だけ".to_string(),
                );
            }
        }
        self.check_block(s.block, s.by, s.leap)?;
        if let Ending::Touch { by, .. } = s.result
            && !s.saves().any(|save| save.by == by)
            && Some(by) != s.block
        {
            return Err(format!(
                "{by} の体に当たって終わるなら、止めに行く人（save か block）に書く"
            ));
        }
        if let Some(off) = &s.off {
            let blocked = matches!(s.result, Ending::Touch { by, .. } if Some(by) == s.block);
            let bounced = off.bounces.iter().map(|b| b.0);
            let times = [s.ends].into_iter().chain(bounced);
            let times: Vec<f64> = times.chain(off.end.map(|end| end.at)).collect();
            if !blocked || !times.is_sorted_by(|a, b| a < b) {
                return Err(
                    "off は、跳んだ人（block）に当たった後のことを、起きた順に書く".to_string(),
                );
            }
            if s.save.is_none() && matches!(off.end, Some(end) if matches!(end.how, Stop::Save(_)))
            {
                return Err("キーパーに当たったなら、止めに行く人（save）が要る".to_string());
            }
        }
        Ok(())
    }

    /// パッシブプレーの笛が鳴った時刻と、そのこと。時刻の順。
    fn passives(&self) -> impl DoubleEndedIterator<Item = (f64, &Passive)> {
        let all = self.forewarnings.iter();
        all.filter_map(|f| Some((f.to, f.passive.as_ref()?)))
    }

    /// 拾う人のいないシュートかパッシブプレーの後は、入れない。
    fn phases(&self) -> Vec<Phase<'_>> {
        let mut phases = Vec::new();
        let mut passes = &self.passes[..];
        let mut shots = self.shots.iter().map(Close::Shot).peekable();
        let mut fouls = self.fouls.iter().map(Close::Foul).peekable();
        let passives = self.passives();
        let mut passives = passives.map(|(at, p)| Close::Passive(at, p)).peekable();
        let mut first = || {
            let heads = [shots.peek(), passives.peek(), fouls.peek()];
            let sooner = |a: &&Close, b: &&Close| a.at().total_cmp(&b.at());
            match heads.into_iter().flatten().min_by(sooner)? {
                Close::Shot(_) => shots.next(),
                Close::Foul(_) => fouls.next(),
                Close::Passive(..) => passives.next(),
            }
        };
        let mut next = Some((self.attack, self.holder, None, Start::Live));
        let mut since = None;
        while let Some((team, holder, restart, start)) = next {
            let close = first();
            let until = close.map_or(f64::MAX, |close| close.at());
            let (before, after) = passes.split_at(passes.partition_point(|p| p.release < until));
            passes = after;
            phases.push(Phase {
                team,
                holder,
                since,
                restart,
                start,
                passes: before,
                close,
            });
            next = close.and_then(|close| match close {
                Close::Foul(f) => Some((team, f.on, None, Start::FreeThrow)),
                Close::Passive(_, p) => {
                    let r = p.restart.as_ref()?;
                    Some((team.other(), r.by, Some(r), Start::PassivePlay))
                }
                Close::Shot(s) => {
                    let r = s.restart.as_ref()?;
                    let (team, start) = self.resumes(team, s)?;
                    Some((team, r.by, Some(r), start))
                }
            });
            let picked = next.and_then(|(_, _, restart, _)| restart);
            since = picked.map(|r| r.at).or(close.map(|close| close.at()));
        }
        phases
    }

    /// `team` のシュートの後、どちらのチームが、何で続けるか。拾う人で決まるのに、拾う人がいなければ無い。
    fn resumes(&self, team: Team, s: &Shot) -> Option<(Team, Start)> {
        let end = s.off.as_ref().and_then(|off| off.end);
        Some(match (s.result, end.map(|end| end.how)) {
            (Ending::Goal, _) | (_, Some(Stop::Goal)) => (team.other(), Start::ThrowOff),
            (_, Some(Stop::FarGoal)) => (team, Start::ThrowOff),
            (_, Some(Stop::FarOuterGoal)) => (team, Start::GoalkeeperThrow),
            (_, Some(Stop::OuterGoal | Stop::Side)) => (team, Start::ThrowIn),
            (Ending::Out, _) => (team.other(), Start::GoalkeeperThrow),
            // 競技が止まらないので、どちらのチームも拾える。
            (Ending::Touch { by, .. }, None) if Some(by) == s.block => {
                let r = s.restart.as_ref()?;
                let kept = r.by.id == KEEPER && self.in_own_area(r);
                let start = if kept {
                    Start::GoalkeeperThrow
                } else {
                    Start::Live
                };
                (r.by.team, start)
            }
            (Ending::Touch { .. }, _) => {
                s.restart.as_ref()?;
                (team.other(), Start::GoalkeeperThrow)
            }
        })
    }

    /// 拾う人のチームが守るゴールエリアの中に、ボールがあるか。
    fn in_own_area(&self, r: &Restart) -> bool {
        let [x, y, _] = r.point;
        self.end_of(r.by.team).in_goal_area(court::Point(x, y))
    }

    /// そのチームが守る側。
    fn end_of(&self, team: Team) -> End {
        if self.goal_of(team.other())[0] < LENGTH / 2.0 {
            End::X0
        } else {
            End::X40
        }
    }

    /// 攻守が入れ替わった時刻。
    pub(crate) fn turns(&self) -> Vec<f64> {
        let phases = self.phases();
        let nexts = phases.iter().skip(1).map(Some).chain([None]);
        let turned = phases
            .iter()
            .zip(nexts)
            .filter(|(a, next)| next.is_none_or(|next| next.team != a.team));
        let over = turned.filter_map(|(a, _)| match a.close? {
            Close::Shot(s) => Some(s.over()),
            Close::Passive(at, _) => Some(at),
            Close::Foul(_) => None,
        });
        over.collect()
    }

    /// 持っている人から次の人へ、パスがつながっているか。終わりに持っている人と、受けた時刻を返す。
    fn follow(
        &self,
        mut holder: Person,
        mut since: Option<f64>,
        passes: &[Pass],
    ) -> Result<(Person, Option<f64>), String> {
        for p in passes {
            for who in [p.by, p.to] {
                if !self.people.contains_key(&who) {
                    return Err(format!("{who} が people にありません"));
                }
            }
            if p.by != holder || p.to == holder {
                return Err(format!(
                    "{:.2} 秒に {} が出すパスは、ボールを持っている {holder} から、ほかの人へ",
                    p.release, p.by
                ));
            }
            if p.leap.is_some_and(|l| !self.leaps(since, l, p.release)) {
                return Err(format!(
                    "{} が跳んで出すなら、受けて {:.2} 秒より後に踏み切り、放して、着地する（{:.2} 秒）",
                    p.by, READY_TO_LEAP, p.release
                ));
            }
            self.check_block(p.block, p.by, p.leap)?;
            // 引き始めてから振り出すまでに、腕を上げる時間が要る。
            if since.is_some_and(|since| p.release - since < SOONEST) || p.catch <= p.release {
                return Err(format!(
                    "{} が受けてから放すまでは {DRAW} 秒以上、受けるのは放した後（{:.2} 秒）",
                    p.by, p.release
                ));
            }
            (holder, since) = (p.to, Some(p.catch));
        }
        Ok((holder, since))
    }

    /// 誰がいつ持っているか。時刻の順。始めから持っている人は、裁くときと同じく 0 から数える。
    fn holds(&self) -> Vec<Hold> {
        let mut holds = Vec::new();
        for a in self.phases() {
            let end = a.close.map_or(f64::MAX, |close| close.at());
            let mut hold = (a.holder, a.since.unwrap_or(0.0), None);
            let nexts = a.passes.iter().map(Some).chain([None]);
            for (n, pass) in nexts.enumerate() {
                let (by, from, passer) = hold;
                holds.push(Hold {
                    by,
                    from,
                    to: pass.map_or(end, |p| p.release),
                    passer,
                    next: pass.map(|p| p.to),
                    dead: n < a.start.dead(),
                });
                if let Some(p) = pass {
                    hold = (p.to, p.catch, Some(p.by));
                }
            }
        }
        holds
    }

    fn end(&self) -> f64 {
        let long = self.people.values().next().map_or(0, Vec::len);
        self.every * (long.saturating_sub(1)) as f64
    }

    /// plays/ と同じ形のプレー。
    pub fn play(&self) -> Value {
        self.play_and_feet().0
    }

    pub fn play_and_feet(&self) -> (Value, Feet) {
        let paths: BTreeMap<Person, Path> = self
            .people
            .iter()
            .map(|(p, points)| (*p, Path::new(points, self.every)))
            .collect();
        let bodies: BTreeMap<Person, Turning> = paths
            .keys()
            .map(|p| (*p, Turning::new(self, Whose::Player(*p), &paths[p], &paths)))
            .collect();
        let mut walks: BTreeMap<Person, Vec<Step>> = paths
            .iter()
            .map(|(p, path)| (*p, self.walk(Whose::Player(*p), path, &bodies[p])))
            .collect();
        for a in self.phases() {
            if let (Start::ThrowIn, Some(throw)) = (a.start, a.passes.first())
                && let Some(feet) = walks.get_mut(&throw.by)
            {
                let release = on_floor(throw.release, feet);
                step_on_line(feet, release);
            }
        }
        let passed: Vec<f64> = self
            .passes
            .iter()
            .map(|p| match p.leap {
                Some(_) => p.release,
                None => on_floor(p.release, &walks[&p.by]),
            })
            .collect();
        let people: serde_json::Map<String, Value> = walks
            .iter()
            .map(|(p, feet)| {
                let releases: Vec<f64> = self
                    .passes
                    .iter()
                    .zip(&passed)
                    .filter(|(s, _)| s.by == *p)
                    .map(|(_, release)| *release)
                    .chain(self.shots_by(Some(*p)).map(|s| s.release))
                    .collect();
                let mut body = self.body(&bodies[p], feet, &releases);
                if self.hand(Some(*p)) == Side::Left {
                    body["throwing_hand"] = json!("left");
                }
                body["name"] = json!(self.names.get(p));
                body["turned_name"] = json!(self.turned_names.get(p));
                (p.to_string(), body)
            })
            .collect();
        let referees = self.referees.iter().enumerate().map(|(n, points)| {
            let (who, path) = (Whose::Referee(n), Path::new(points, self.every));
            let body = Turning::new(self, who, &path, &paths);
            let feet = self.walk(who, &path, &body);
            (self.body(&body, &feet, &[]), feet)
        });
        let (referees, stood): (Vec<Value>, Vec<_>) = referees.unzip();
        let (mut actions, mut saves) = (Vec::new(), Vec::new());
        let holds = self.holds();
        let since = |by: Person, release: f64| {
            let hold = holds.iter().find(|h| h.by == by && h.to == release);
            hold.filter(|h| h.from > 0.0).map_or(f64::MIN, |h| h.from)
        };
        // つかまれた人が渡すのは、下から軽く投げる。
        let tossed = |p: &Pass| {
            let mut fouls = self.fouls.iter().filter(|f| f.on == p.by);
            fouls.any(|f| since(p.by, p.release) == f.at)
        };
        let circling = |l: Leap| l.takeoff - jump::PLANT_TO_TAKEOFF - jump::DRAW_TO_PLANT;
        let circle = json!({
            "draw_path": "circle", "jump_height": jump::HEIGHT,
            "release_pose": {"arm_up": 35, "trunk_forward": 15, "trunk_side": 20},
        });
        // `throw` を打つと見て、跳んで手を出す。
        let block = |id: String, throw: String, by: Person| {
            let raise = json!({"sees": format!("{throw}.plant"), "after": blocking::AFTER});
            let lower = format!("{id}.raise+{}", blocking::LOWER);
            json!({
                "id": id, "type": "block", "by": by, "raise": raise, "lower": lower, "jump_height": blocking::HEIGHT,
            })
        };
        for (n, (p, release)) in self.passes.iter().zip(&passed).enumerate() {
            let n = n + 1;
            let to = paths[&p.to].at(p.catch);
            let ahead = heading(bodies[&p.to].chest(p.catch));
            let aim = [
                to[0] + CATCH_AHEAD * ahead[0],
                to[1] + CATCH_AHEAD * ahead[1],
                CATCH_HEIGHT,
            ];
            let caught = since(p.by, p.release);
            let (draw, swing, how) = if let Some(l) = p.leap {
                let draw = circling(l).max(caught + READY);
                (draw, SHOT_SWING, circle.clone())
            } else {
                // 足に合わせて放すのを早めると、間に合わないことがある。その分だけ、腕を速く動かす。
                let hurry = ((release - caught) / QUICKEST).min(1.0);
                let draw = (release - DRAW).max(caught + READY * hurry);
                // 走りながら受けてすぐ出すと、構え始めが、開き切るいつもの時刻より遅くなる。
                let open = (release - PASS_OPEN).max(draw + OPENING * hurry);
                let (turn, pose) = if tossed(p) {
                    (
                        0.1,
                        json!({
                            "arm_up": -45, "trunk_forward": 8, "trunk_side": 0, "elbow_bend": 60, "forearm_forward": 60
                        }),
                    )
                } else {
                    (
                        0.4,
                        json!({
                            "arm_up": 25, "trunk_forward": 18, "trunk_side": 8, "elbow_bend": 50, "forearm_forward": 0
                        }),
                    )
                };
                let how = json!({"open": open, "draw_path": "straight", "turn": turn, "release_pose": pose});
                (draw, SWING * hurry, how)
            };
            let mut pass = json!({
                "id": format!("pass{n}"), "type": "throw", "by": p.by, "to": p.to, "aim": aim,
                "draw": draw, "swing": release - swing, "release": release,
            });
            extend(&mut pass, &how);
            actions.push(pass);
            if let Some(by) = p.block {
                saves.push(block(format!("pass_block{n}"), format!("pass{n}"), by));
            }
            actions.push(
                json!({"id": format!("catch{n}"), "type": "catch", "by": p.to, "at": p.catch}),
            );
        }
        let phases = self.phases();
        for (n, a) in phases.iter().enumerate() {
            if let Some(Close::Foul(f)) = a.close {
                let toss = phases.get(n + 1).and_then(|next| next.passes.first());
                actions.push(json!({
                    "id": format!("foul{}", n + 1), "type": "foul", "by": f.by, "on": f.on, "grab": f.grab, "at": f.at,
                    "thrower": toss.map(|p| p.to),
                }));
            }
            if let Some(Close::Passive(at, p)) = a.close {
                actions.push(json!({
                    "id": format!("passive{}", n + 1), "type": "passive", "by": p.by, "at": at,
                }));
            }
            if let Some(r) = a.restart {
                actions.push(json!({
                    "id": format!("pick_up{n}"), "type": "catch", "by": r.by, "at": r.at, "point": r.point,
                }));
                if let Some(at) = r.whistle {
                    actions.push(json!({"id": format!("whistle{n}"), "type": "whistle", "at": at}));
                }
            }
            let Some(Close::Shot(s)) = a.close else {
                continue;
            };
            let n = n + 1;
            let mut shot = json!({
                "id": format!("shot{n}"), "type": "throw", "by": s.by, "to": "goal", "aim": s.aim,
                "swing": s.release - SHOT_SWING, "release": s.release,
            });
            let (draw, how) = match s.leap {
                Some(l) => (circling(l), circle.clone()),
                None => (
                    s.release - DRAW,
                    json!({
                        "draw_path": "straight",
                        "release_pose": {"arm_up": 22, "trunk_forward": 32, "trunk_side": 18, "forearm_forward": 0},
                    }),
                ),
            };
            for (name, save) in ["save", "save_again"].into_iter().zip(s.saves()) {
                let id = format!("{name}{n}");
                let sees = match save.sees {
                    Cue::Open => "open",
                    Cue::Plant => "plant",
                    Cue::Release => "release",
                };
                let start = json!({"sees": format!("shot{n}.{sees}"), "after": save.after()});
                let reach = format!("{id}.start+{}", saving::REACH);
                saves.push(json!({
                    "id": id, "type": "save", "by": save.by, "start": start, "reach": reach, "reach_point": save.reach,
                }));
            }
            if let Some(by) = s.block {
                saves.push(block(format!("block{n}"), format!("shot{n}"), by));
            }
            shot["draw"] = json!(draw.max(since(s.by, s.release) + READY));
            extend(&mut shot, &how);
            actions.push(shot);
            let end = a.team.other();
            if let Some(OffEnd { at, point, how }) = s.off.as_ref().and_then(|off| off.end) {
                let end = match how {
                    Stop::FarGoal | Stop::FarOuterGoal => a.team,
                    _ => end,
                };
                actions.push(match how {
                    Stop::Save(with) => json!({
                        "id": format!("save_touch{n}"), "type": "touch", "by": s.save.map(|save| save.by), "at": at,
                        "point": point, "with": with,
                    }),
                    Stop::OuterGoal | Stop::FarOuterGoal => json!({
                        "id": format!("out{n}"), "type": "ball_out", "end": end, "at": at, "point": point,
                    }),
                    Stop::Side => json!({
                        "id": format!("out{n}"), "type": "ball_out", "line": "side", "at": at, "point": point,
                    }),
                    Stop::Goal | Stop::FarGoal => json!({
                        "id": format!("goal{n}"), "type": "ball_in_goal", "goal": end, "at": at, "point": point,
                    }),
                });
            }
            actions.push(match s.result {
                Ending::Touch { by, point, with } => {
                    let mut touch = json!({
                        "id": format!("touch{n}"), "type": "touch", "by": by, "at": s.ends, "point": point, "with": with,
                    });
                    if let Some(off) = &s.off {
                        let bounces = off.bounces.iter();
                        let bounces = bounces.map(|(at, point)| json!({"at": at, "point": point}));
                        touch["bounces"] = bounces.collect();
                    }
                    touch
                }
                Ending::Out => json!({"id": format!("out{n}"), "type": "ball_out", "end": end, "at": s.ends}),
                Ending::Goal => json!({"id": format!("goal{n}"), "type": "ball_in_goal", "goal": end, "at": s.ends}),
            });
        }
        let time = |a: &Value| a["release"].as_f64().or(a["at"].as_f64());
        actions.sort_by(|a, b| time(a).partial_cmp(&time(b)).expect("どちらも時刻がある"));
        actions.extend(saves);
        let play = json!({
            "format": FORMAT,
            "title": self.title,
            "state": {"ball": {
                "possession": self.attack,
                "handling": {"by": self.holder, "phase": "held"},
            }},
            "people": people,
            "referees": referees,
            "signals": self.signals(),
            "forewarnings": self.forewarnings.iter().map(|f| json!({"from": f.from, "to": f.to})).collect::<Vec<_>>(),
            "actions": actions,
        });
        let feet = Feet {
            people: walks,
            referees: stood,
        };
        (play, feet)
    }

    /// 足と、投げる間（`releases` の前後）のほかの、胸の向き。
    fn body(&self, body: &Turning, feet: &[Step], releases: &[f64]) -> Value {
        let feet: Vec<Value> = feet
            .iter()
            .map(|c| {
                let foot = match c.foot {
                    Side::Left => "left",
                    Side::Right => "right",
                };
                json!({"foot": foot, "toe": c.toe, "deg": c.deg, "down": c.down, "up": c.up})
            })
            .collect();
        let mut facing = Vec::new();
        for n in 0..=(self.end() / 0.1).ceil() as u32 {
            let at = f64::from(n) * 0.1;
            let throwing = releases
                .iter()
                .any(|r| r + THROWING.0 < at && at < r + THROWING.1);
            if !throwing {
                facing.push(json!({"at": at, "deg": body.chest(at)}));
            }
        }
        json!({"height": HEIGHT, "feet": feet, "facing": facing})
    }

    fn hand(&self, who: Option<Person>) -> Side {
        if who.is_some_and(|who| self.left_handed.contains(&who)) {
            Side::Left
        } else {
            Side::Right
        }
    }

    /// もう見せた所の終わり。続きでなければ、始まる前。
    fn shown(&self) -> f64 {
        self.before.as_ref().map_or(f64::MIN, |b| b.at)
    }

    /// `who` が、足をまだ決めていないもの。
    fn throws_ahead(&self, who: Option<Person>) -> impl Iterator<Item = Throw> {
        let shown = self.shown();
        self.throws()
            .into_iter()
            .filter(move |s| Some(s.by) == who && s.plant() > shown)
    }

    /// 時刻の順。
    fn throws(&self) -> Vec<Throw> {
        let shots = self.shots.iter().map(|s| Throw {
            by: s.by,
            release: s.release,
            leap: s.leap,
            block: s.block,
        });
        let passes = self.passes.iter().filter(|p| p.leap.is_some());
        let passes = passes.map(|p| Throw {
            by: p.by,
            release: p.release,
            leap: p.leap,
            block: p.block,
        });
        let mut all: Vec<Throw> = shots.chain(passes).collect();
        all.sort_by(|a, b| a.release.total_cmp(&b.release));
        all
    }

    fn shots_by(&self, who: Option<Person>) -> impl Iterator<Item = &Shot> {
        self.shots.iter().filter(move |s| Some(s.by) == who)
    }

    /// `who` が止めに行く、動き出しの時刻と、手を出す所。
    fn saves_by(&self, who: Option<Person>) -> impl Iterator<Item = (f64, [f64; 3])> {
        self.shots.iter().flat_map(move |s| {
            let takeoff = s.leap.map_or(s.release, |leap| leap.takeoff);
            s.saves()
                .filter(move |save| Some(save.by) == who)
                .map(move |save| {
                    let start = save.sees.seen(s.release, takeoff) + save.after();
                    (start, save.reach)
                })
        })
    }

    /// `who` が跳んで手を出すときの、腕を上げ始める時刻。
    fn blocks_by(&self, who: Option<Person>) -> impl Iterator<Item = f64> {
        let throws = self.throws().into_iter();
        let throws = throws.filter(move |s| who.is_some() && s.block == who);
        throws.map(|s| s.plant() + blocking::AFTER)
    }

    /// 左右の足が着く所。シュートを打つ人は、投げる手と反対の足で踏み切れる（床からなら、踏み込める）ように、
    /// 走る 1 歩の時間を少しずつ変えて足を合わせる。
    fn walk(&self, whose: Whose, path: &Path, body: &Turning) -> Vec<Step> {
        let who = whose.player();
        let mut holds = self.holds();
        holds.retain(|h| Some(h.by) == who);
        // 競技が止まっている間は、何歩でも進める。
        let live: Vec<Hold> = holds.iter().copied().filter(|h| !h.dead).collect();
        let mut tempos: Vec<f64> = Vec::new();
        for shot in self.throws_ahead(who) {
            let plant = shot.plant();
            let hold = holds.iter().find(|h| h.to == shot.release);
            let since = hold.map_or(0.0, |h| h.from);
            let cost = |tempo: f64| {
                let feet = &[&tempos[..], &[tempo]].concat();
                let feet = self.steps(whose, path, body, &live, feet, false);
                let i = feet.iter().position(|c| c.down == plant);
                let i = i.expect("踏み切る足は、いつも着く");
                let held = feet[..=i].iter().filter(|c| c.down > since).count();
                let beat = plant - feet[i - 1].down;
                (tempo - 1.0).abs()
                    + (beat.min(SLOW) / QUICK - 1.0).max(1.0 - beat / QUICK)
                    + if feet[i].foot == self.hand(who) {
                        1.0
                    } else {
                        0.0
                    }
                    + if held > MOST_STEPS { 10.0 } else { 0.0 }
            };
            let mut tries: Vec<i32> = (-20..=20).collect();
            tries.sort_by_key(|n| n.abs());
            let mut best = (f64::MAX, f64::MAX);
            for tempo in tries.into_iter().map(|n| 1.0 + 0.01 * f64::from(n)) {
                // 変えた分だけで、これまでの一番を超えるなら、歩かせてみるまでもない。
                if (tempo - 1.0).abs() > best.0 {
                    continue;
                }
                let tried = (cost(tempo), tempo);
                if tried < best {
                    best = tried;
                }
            }
            tempos.push(best.1);
        }
        self.steps(whose, path, body, &live, &tempos, true)
    }

    /// 歩く間は交互に出し、止まっている間は、ずれが大きくなったら踏み直す。
    /// `tempos` は、その人のシュートごとの、打つまでの 1 歩の時間に掛ける数。書いた数のシュートまでを合わせる。
    /// `holds` は、その人が持っていて、歩数を数える間。`to_end` なら終わりまで、でなければ、最後に合わせたシュートを打つまで。
    fn steps(
        &self,
        whose: Whose,
        path: &Path,
        body: &Turning,
        holds: &[Hold],
        tempos: &[f64],
        to_end: bool,
    ) -> Vec<Step> {
        let who = whose.player();
        let end = self.end() + AFTER;
        let shown = self.shown();
        let before = self.before.as_ref();
        let before = before.map(|b| b.feet.of(whose).clone());
        let mut done = before.unwrap_or_else(|| {
            [Side::Left, Side::Right]
                .map(|foot| {
                    let (toe, deg) = body.place(path, foot, -BEFORE, QUICK);
                    Step {
                        foot,
                        toe,
                        deg,
                        down: -BEFORE,
                        up: f64::MAX,
                        next: Some(-BEFORE + QUICK),
                        fixed: -BEFORE,
                    }
                })
                .to_vec()
        });
        let mut shots = self.throws_ahead(who).zip(tempos);
        let mut shot = shots.next();
        let mut blocks = self.blocks_by(who).filter(|raise| *raise > shown);
        let mut block = blocks.next();
        // 宙にある足の着く所まで決めた後で、打つことや止めに跳ぶことになったら、その足は、踏み切るために着く。
        let plants = [
            shot.map(|(s, _)| s.last_step_from()),
            block.map(|raise| raise - GATHER),
        ];
        for from in plants.into_iter().flatten() {
            done.retain(|c| c.down <= shown.max(from));
        }
        let pace = |t: f64| length(path.velocity(t));
        // t に着いた足の、次の足が着くまで。横へは速さによらず細かく踏み、後ろへはその間を取る。
        let long = |t: f64, shoots: bool| {
            let soon = |h: &Hold| h.from < t + BALL_SOON && t < h.to;
            let coming = path.coming(t);
            let quick = beat(coming);
            if shoots || holds.iter().any(soon) {
                return quick;
            }
            let v = path.pace(t);
            let off = wrap(towards([0.0; 2], v) - body.hips(t)).abs();
            let aside = smooth((off.min(180.0 - off) - 30.0) / 30.0);
            let most = if off < 90.0 { 1.0 } else { 0.5 };
            let moving = (length(v) / BARELY).min(1.0);
            quick + moving * most * (1.0 - aside) * (tread(coming) - quick)
        };
        let next = done[done.len() - 1].next.unwrap_or(-BEFORE + QUICK);
        let mut next = next.max(shown + IN_AIR);
        let mut saves = self.saves_by(who).filter(|(start, _)| *start > shown);
        let mut save = saves.next();
        while next < end && (to_end || shot.is_some()) {
            let last = done[done.len() - 1];
            let standing = [Side::Left, Side::Right].map(|side| {
                let i = done.iter().rposition(|c| c.foot == side);
                i.expect("両足とも、始めから着いている")
            });
            // 見せた所で宙にあって、着く所が決まっていない足は、先に離れた方から着く。
            let up = |foot: &usize| done[standing[*foot]].up;
            let aloft = [0, 1].into_iter().filter(|foot| up(foot) < f64::MAX);
            let aloft = aloft.min_by(|a, b| up(a).total_cmp(&up(b)));
            if let Some((s, _)) = shot
                && next > s.last_step_from()
            {
                shot = shots.next();
                let plant = s.plant();
                // 走っていれば続きの足、立っていれば投げる手と反対の足で打つ。
                let going = plant - last.down < 1.5 * SLOW;
                let behind = if going { last.foot } else { self.hand(who) };
                let foot = aloft.unwrap_or((behind == Side::Left) as usize);
                let side = [Side::Left, Side::Right][foot];
                let (back, reach, touches, last) = match s.leap {
                    Some(l) => {
                        let second = l.landing + jump::LANDING_TO_SECOND_FOOT;
                        let touches = vec![
                            (side, plant, l.takeoff),
                            (side, l.landing, f64::MAX),
                            (side.other(), second, f64::MAX),
                        ];
                        (plant - 0.1, REACH, touches, second + QUICK)
                    }
                    // 床からなら、後ろの足は放す直前まで残す。
                    None => {
                        let touches = vec![(side, plant, f64::MAX)];
                        (s.release - 0.08, LUNGE, touches, s.release + BACK_FOOT)
                    }
                };
                for (i, leave) in [(foot, plant - in_air(pace(plant - 0.2))), (1 - foot, back)] {
                    done[standing[i]].leave(leave, |_| reach, path, shown);
                }
                for (foot, down, up) in touches {
                    let (toe, deg) = if s.leap.is_some() {
                        body.place(path, foot, down, beat(pace(down)))
                    } else {
                        let over = s.release + OVER_FRONT_FOOT;
                        body.place_under(path, foot, [down, over], beat(pace(over)), LUNGE)
                    };
                    done.push(Step {
                        foot,
                        toe,
                        deg,
                        down,
                        up,
                        next: None,
                        fixed: plant,
                    });
                }
                settle(&mut done, last);
                next = last;
                continue;
            }
            // `down` に着いて、`when` の時の体の下へ寄せた足。もう体の下にあれば無い。
            let under =
                |foot: Side, t: f64| body.place_under(path, foot, [t, t], beat(pace(t)), REACH);
            let gather = |was: &mut Step, down: f64, when: f64| {
                let (toe, deg) = under(was.foot, when);
                if between(toe, was.toe) < 2.0 * OFF && wrap(deg - was.deg).abs() < TWISTED {
                    return None;
                }
                let up = (down - IN_AIR).max(was.down + 0.05).max(down - 0.25);
                was.up = was.reached(up, |t| body.reach(t), path);
                Some(Step {
                    foot: was.foot,
                    toe,
                    deg,
                    down,
                    up: f64::MAX,
                    next: None,
                    fixed: was.up,
                })
            };
            if let Some((start, reach)) = save
                && next > start
            {
                save = saves.next();
                let (from, deg) = (path.at(start), body.chest(start));
                let (v, front) = (path.velocity(start), heading(deg));
                let speed = v[0] * front[0] + v[1] * front[1];
                let glide = Form::of(reach).glide(speed);
                let dive = Dive {
                    from,
                    deg,
                    glide,
                    reach,
                };
                // 動きながら止めに行くなら、次の足を早めて、体の下に両足を着いた所から動き出す。
                // 前へ動き続けるなら、踏み出す足を、上げるまでの間に体がその上を通る所へ着く。
                let (was, over, stood) = match dive.passes() {
                    Some(after) => {
                        let near = standing[usize::from(dive.side() == Side::Right)];
                        (near, start + after, done[near].down)
                    }
                    None => {
                        let behind = standing[usize::from(last.foot == Side::Left)];
                        (behind, start, last.down)
                    }
                };
                if start - stood > IN_AIR {
                    let gathered = gather(&mut done[was], start, over);
                    done.extend(gathered);
                }
                for (side, fall) in dive.feet() {
                    let was = done.iter_mut().rfind(|c| c.foot == side);
                    let was = was.expect("両足とも、始めから着いている");
                    let down = start + fall.down;
                    let to = dive.lands(fall.to, (was.toe, was.deg));
                    if to == Some((was.toe, was.deg)) {
                        continue;
                    }
                    was.up = start + fall.up;
                    // 前へ動き続けるなら、動き出す前から着いている足は、上げる時まで待つと脚が伸び切る。
                    if dive.passes().is_some() && was.down <= start {
                        was.up = was.reached(was.up, |t| body.reach(t), path).max(start);
                    }
                    let (toe, deg) =
                        to.unwrap_or_else(|| body.place(path, side, down, beat(pace(down))));
                    next = down + QUICK;
                    done.push(Step {
                        foot: side,
                        toe,
                        deg,
                        down,
                        up: f64::MAX,
                        next: None,
                        fixed: start,
                    });
                }
                settle(&mut done, next);
                continue;
            }
            if let Some(raise) = block
                && next > raise - GATHER
            {
                block = blocks.next();
                let takeoff = raise + blocking::TAKEOFF;
                // 両足で踏み切れるように、体の下から離れている足だけを、古い方から素早く寄せる。
                let other = usize::from(last.foot == Side::Left);
                let first = next.clamp(raise - GATHER, raise);
                for (i, down) in [(other, first), (1 - other, raise + GATHER)] {
                    let was = &mut done[standing[i]];
                    match gather(was, down, takeoff) {
                        Some(step) => done.push(Step {
                            up: takeoff,
                            ..step
                        }),
                        None => was.up = takeoff,
                    }
                }
                let landing = raise + blocking::landing();
                for foot in [Side::Left, Side::Right] {
                    let (toe, deg) = under(foot, landing);
                    done.push(Step {
                        foot,
                        toe,
                        deg,
                        down: landing,
                        up: f64::MAX,
                        next: None,
                        fixed: raise,
                    });
                }
                next = landing + ABSORB + IN_AIR;
                settle(&mut done, next);
                continue;
            }
            let long = long(next, shot.is_some());
            let spots = standing.map(|i| body.place(path, done[i].foot, next, long));
            let off: [f64; 2] = std::array::from_fn(|n| {
                let ((toe, deg), was) = (spots[n], &done[standing[n]]);
                (between(toe, was.toe) / OFF).max(wrap(deg - was.deg).abs() / TWISTED)
            });
            let walking = pace(next + 0.1) > 0.4;
            // 続けて歩いている間は、足を交互に出す。立っている所からは、ずれの大きい方から出す。
            let other = (last.foot == Side::Left) as usize;
            let going = next - last.down < 1.5 * SLOW;
            let foot = aloft.unwrap_or(if going || off[other] >= off[1 - other] - 0.1 {
                other
            } else {
                1 - other
            });
            let used_up = holds.iter().any(|h| {
                let since = done.iter().filter(|c| h.from < c.down && c.down <= next);
                h.from < next && next <= h.to && since.count() >= MOST_STEPS
            });
            if aloft.is_none() && (used_up || !(walking || off[foot] > 1.0)) {
                next += TICK;
                continue;
            }
            let was = &mut done[standing[foot]];
            // 止めに行った人は、両足が着き直すまで、残した足で支える。
            let saves = self.saves_by(who).filter(|(start, _)| *start < next);
            let rises = saves.map(|(start, reach)| start + Form::of(reach).settled());
            was.leave(
                next - in_air(pace(next - 0.2)),
                |t| body.reach(t),
                path,
                rises.fold(shown, f64::max),
            );
            let (side, fixed) = (was.foot, was.up);
            let (toe, deg) = spots[foot];
            let mut step = Step {
                foot: side,
                toe,
                deg,
                down: next,
                up: f64::MAX,
                next: None,
                fixed,
            };
            // もう片方の足が床に残っていれば、交差しない所に着く。
            let ahead = heading(body.hips(next));
            let out = [ahead[1] * side.sign(), -ahead[0] * side.sign()];
            let (here, there) = (step.middle(), done[standing[1 - foot]].middle());
            let apart = (here[0] - there[0]) * out[0] + (here[1] - there[1]) * out[1];
            let push = if between(there, path.at(next)) < body.reach(next) {
                (APART - apart).max(0.0)
            } else {
                0.0
            };
            step.toe = std::array::from_fn(|k| step.toe[k] + push * out[k]);
            done.push(step);
            // 走り出すなら、次の足は早く出る。
            next += long * shot.map_or(1.0, |(_, tempo)| *tempo);
            settle(&mut done, next);
        }
        for c in &mut done {
            c.up = c.up.min(end);
        }
        // 終わりと同じ時刻に着く足は、丸めで先に着いたことになっていても落とす。
        done.retain(|c| c.up - c.down > 1e-6);
        done
    }
}

#[derive(Debug, Clone, Copy)]
struct Step {
    foot: Side,
    toe: Point,
    deg: f64,
    down: f64,
    up: f64,
    /// 次に足が着くかを考え始める時刻。次に着く足も一続きに決まっているなら、無い。
    next: Option<f64>,
    /// 着く所が決まる時刻。前にその足が床を離れた時で、シュートや、跳んで手を出す動きの足なら、その動きが始まる時。
    fixed: f64,
}

/// `more` の項目を足す。どちらも、項目を並べた JSON。
fn extend(action: &mut Value, more: &Value) {
    let more = more.as_object().into_iter().flatten();
    for (key, value) in more {
        action[key] = value.clone();
    }
}

/// 最後の足まで決まり、その次は `next` から考える。
fn settle(feet: &mut [Step], next: f64) {
    if let Some(last) = feet.last_mut() {
        last.next = Some(next);
    }
}

impl Step {
    /// `up` に床を離れる。体が `reach` より離れて脚が届かなくなったら、つま先が残せないので、その前に。
    /// `shown` までは着いているのを、もう見せた。
    fn leave(&mut self, up: f64, reach: impl Fn(f64) -> f64, path: &Path, shown: f64) {
        if self.up <= shown {
            return;
        }
        self.up = self
            .reached(up.max(self.down + 0.15), reach, path)
            .max(shown);
    }

    /// `up` か、その前に体が `reach` より離れる時。
    fn reached(&self, up: f64, reach: impl Fn(f64) -> f64, path: &Path) -> f64 {
        let (mut far, middle) = (self.down + 0.1, self.middle());
        while far < up && between(middle, path.at(far)) < reach(far) {
            far += TICK;
        }
        up.min(far)
    }

    fn middle(&self) -> Point {
        let toe = heading(self.deg);
        std::array::from_fn(|k| self.toe[k] - FOOT_LENGTH / 2.0 * toe[k])
    }
}

/// 放すのが、走っていて両足が宙にある瞬間に当たったら、直前の足が床を離れる時まで早める。
/// 足を残すほうで合わせると、速く走っている人の脚が伸びきる。
fn on_floor(release: f64, feet: &[Step]) -> f64 {
    if feet.iter().any(|c| c.down <= release && release < c.up) {
        return release;
    }
    let left = feet.iter().map(|c| c.up).filter(|up| *up <= release);
    left.fold(f64::MIN, f64::max) - 0.01
}

/// スローインを投げるときに着いている足のうち、サイドラインに近い方のつま先を、線の上に置く（11:4）。
fn step_on_line(feet: &mut [Step], release: f64) {
    let line = |y: f64| {
        let middle = LINE_WIDTH / 2.0;
        if y < WIDTH / 2.0 {
            middle
        } else {
            WIDTH - middle
        }
    };
    let off = |c: &Step| (c.toe[1] - line(c.toe[1])).abs();
    let standing = feet
        .iter_mut()
        .filter(|c| c.down <= release && release < c.up);
    if let Some(foot) = standing.min_by(|a, b| off(a).total_cmp(&off(b))) {
        foot.toe[1] = line(foot.toe[1]);
    }
}

/// ならした道筋。始まる前は同じ速さで来たことにし、終わったら止まる。
struct Path {
    every: f64,
    points: Vec<Point>,
}

impl Path {
    fn new(points: &[Point], every: f64) -> Self {
        let rough = Path {
            every,
            points: points.to_vec(),
        };
        let half = EVEN / 2.0;
        let points = (0..points.len())
            .map(|n| {
                let t = n as f64 * every;
                let mut sum = [0.0; 2];
                for k in -10..=10 {
                    let p = rough.at(t + half * f64::from(k) / 10.0);
                    sum = [sum[0] + p[0], sum[1] + p[1]];
                }
                sum.map(|v| v / 21.0)
            })
            .collect();
        Path { every, points }
    }

    fn at(&self, t: f64) -> Point {
        let p = &self.points;
        let x = t / self.every;
        let (from, to, s) = if x < 0.0 {
            // 端の 1 コマのぶれを延ばさないよう、始まる前は少し長く見た速さで延ばす。
            let few = ((0.1 / self.every).round() as usize).clamp(1, p.len() - 1);
            (p[0], p[few], x / few as f64)
        } else {
            let i = (x.floor() as usize).min(p.len() - 2);
            (p[i], p[i + 1], (x - i as f64).min(1.0))
        };
        std::array::from_fn(|k| from[k] + s * (to[k] - from[k]))
    }

    fn velocity(&self, t: f64) -> Point {
        self.over(t, 0.05)
    }

    /// 1 歩半ほどをならした速さ。
    fn pace(&self, t: f64) -> Point {
        self.over(t, 0.25)
    }

    /// これから 1 歩の間の、いちばん速い速さ。
    fn coming(&self, t: f64) -> f64 {
        let soon = (1..=4).map(|n| length(self.velocity(t + 0.1 * f64::from(n))));
        soon.fold(0.0, f64::max)
    }

    fn over(&self, t: f64, half: f64) -> Point {
        let (a, b) = (self.at(t - half), self.at(t + half));
        std::array::from_fn(|k| (b[k] - a[k]) / (2.0 * half))
    }
}

/// 選手か、`referees` の何番目か。
#[derive(Clone, Copy)]
enum Whose {
    Player(Person),
    Referee(usize),
}

impl Whose {
    fn player(self) -> Option<Person> {
        match self {
            Whose::Player(who) => Some(who),
            Whose::Referee(_) => None,
        }
    }
}

/// 時刻ごとの、胸と腰とつま先の向き（度）。腰が胸と違うのは、走りながら投げるか、審判が腕で指す間だけ。
struct Turning {
    chest: Vec<f64>,
    hips: Vec<f64>,
    toes: Vec<f64>,
    /// キーパーが打たれるのに構えている度合い（0〜1）。
    ready: Vec<f64>,
}

impl Turning {
    /// `path` は、`whose` の道筋。
    fn new(dots: &Dots, whose: Whose, path: &Path, paths: &BTreeMap<Person, Path>) -> Self {
        let who = whose.player();
        // 腕で方向を指す審判は、指し終えるまでボールを追わず、示すことが起きたときに決めた向きを保つ。
        let signals = dots.signals().into_iter();
        let signals = signals.filter(|s| matches!(whose, Whose::Referee(n) if s.referee == n));
        let signs: Vec<(f64, f64, f64)> = signals
            .filter_map(|s| {
                let ([_, to], here) = (s.shows.points()?, path.at(s.at));
                let way = towards([0.0; 2], s.shows.way(dots.end_of(s.goal), here)?);
                let chest = dots.beside_way(way, s.shows.chest_off(), s.at, here, paths);
                Some((s.at, s.at + to, chest))
            })
            .collect();
        let ticks = ((dots.end() + BEFORE + 1.0) / TICK).ceil() as usize;
        let (holds, turns) = (dots.holds(), dots.turns());
        let (mut chest, mut hips, mut toes) = (Vec::new(), Vec::new(), Vec::new());
        let mut ready = Vec::new();
        let diving = |t: f64| {
            let saves = dots.saves_by(who);
            let saves = saves.map(|(start, reach)| (start, Form::of(reach).free));
            let blocks = dots.blocks_by(who);
            let mut all = saves.chain(blocks.map(|raise| (raise, blocking::landing() + ABSORB)));
            all.any(|(start, long)| start < t && t < start + long)
        };
        for n in 0..=ticks {
            let t = n as f64 * TICK - BEFORE;
            // 止めに行く間と、跳んでから両足で受け止めるまでは、体を回さない。
            if diving(t) {
                for track in [&mut chest, &mut hips, &mut toes, &mut ready] {
                    track.extend(track.last().copied());
                }
                continue;
            }
            let here = path.at(t);
            let attacking = dots.attacking(&turns, t);
            let (front, look) = match who {
                Some(who) => {
                    let front = dots.front(who, attacking, here);
                    (front, dots.look(who, t, front, paths, &holds))
                }
                None => dots.watch(t, attacking, here, paths),
            };
            let v = path.pace(t);
            let fast = length(v);
            let near = who.map_or(0.0, |who| dots.shot_at(who, attacking, t, here, paths));
            ready.push(near * (1.0 - moving(fast)));
            let most = 180.0 + smooth(fast / 2.0) * (RUNNING_LOOK - 180.0);
            let look = look.clamp(-most, most);
            // 道をふさぐ人は、守りに背中を当てる。前が空くので、そのまま離れて受けられる。
            let look = who
                .and_then(|who| dots.blocks_way(who, t))
                .map_or(look, |s| {
                    let back = wrap(towards(paths[&s.on].at(t), here) - front);
                    wrap(look + smooth((t - s.from) / TURN_TIME) * wrap(back - look))
                });
            let sign = signs.iter().find(|(from, to, _)| *from < t && t < *to);
            let look = sign.map_or(look, |(.., chest)| wrap(chest - front));
            // 1、2 歩だけ動くときは、体を回さない。
            let turn = wrap(towards([0.0; 2], v) - front - look);
            let run = look + turn;
            let running = along(&TURNED_TO_RUN, fast);
            // 後ろへは、全力で走り出すのでなければ、前を向いたまま下がる。
            let back = if running > 0.0 && turn.abs() > 90.0 {
                smooth((turn.abs() - 90.0) / 40.0) * (1.0 - smooth(path.coming(t) - 3.0))
            } else {
                0.0
            };
            // 投げる間と、審判が腕で指す間は、走っていても、胸だけはその方を向く。
            let aiming = dots
                .passes
                .iter()
                .filter(|p| Some(p.by) == who)
                .map(|p| p.release)
                .chain(dots.shots_by(who).map(|s| s.release))
                .any(|release| release - 0.35 < t && t < release + 0.1)
                || sign.is_some();
            let on = running * (1.0 - back);
            let twisted = if aiming { 0.0 } else { on };
            let stand = (1.0 - TOES_TO_GOAL) * look;
            for (track, still, on) in [
                (&mut chest, look, twisted),
                (&mut hips, look, on),
                (&mut toes, stand, on),
            ] {
                let to = front + still + on * (run - still);
                let to = match track.last() {
                    Some(was) => was + wrap(to - was).clamp(-SPIN * TICK, SPIN * TICK),
                    None => to,
                };
                track.push(to);
            }
        }
        Turning {
            chest,
            hips,
            toes,
            ready,
        }
    }

    fn read(track: &[f64], t: f64) -> f64 {
        let x = ((t + BEFORE) / TICK).clamp(0.0, (track.len() - 1) as f64);
        let i = (x as usize).min(track.len() - 2);
        track[i] + (x - i as f64) * (track[i + 1] - track[i])
    }

    fn chest(&self, t: f64) -> f64 {
        Self::read(&self.chest, t)
    }

    fn hips(&self, t: f64) -> f64 {
        Self::read(&self.hips, t)
    }

    /// 床に着いた足から、体が離れられる長さ（m）。
    fn reach(&self, t: f64) -> f64 {
        REACH + Self::read(&self.ready, t) * (READY_REACH - REACH)
    }

    /// 時刻 t に着く足の、つま先の所と向き。着いている間の `OVER` の時に、体がその上を通る所に着く。
    /// `long` は 1 歩にかかる時間。同じ足は 2 歩ごとに着く。
    fn place(&self, path: &Path, foot: Side, t: f64, long: f64) -> (Point, f64) {
        let (v, front) = (path.velocity(t), heading(self.hips(t)));
        // 止まりかけている人の進む向きは当てにならない。
        let ahead = (v[0] * front[0] + v[1] * front[1]) / length(v).max(BARELY);
        let over = 0.5 + (OVER - 0.5) * ahead;
        let mid = t + over * (2.0 * long - in_air(length(v)));
        self.place_under(path, foot, [t, mid], long, self.reach(t))
    }

    /// 時刻 t に着き、体が時刻 mid にその上を通る足の、つま先の所と向き。
    fn place_under(
        &self,
        path: &Path,
        foot: Side,
        [t, mid]: [f64; 2],
        long: f64,
        reach: f64,
    ) -> (Point, f64) {
        let (body, v) = (path.at(mid), path.velocity(mid));
        let ahead = heading(self.hips(mid));
        let left = [-ahead[1], ahead[0]];
        let fast = ((length(v) - 1.0) / 2.0).clamp(0.0, 1.0);
        // 横へ動くときは、足が交差しないだけ開く。
        let across = (v[0] * left[0] + v[1] * left[1]).abs();
        let ready = Self::read(&self.ready, mid);
        let stand = blocking::STANCE + ready * (saving::STANCE - blocking::STANCE);
        let wide = (stand + fast * (RUN - stand)).max(across * long / 2.0 + 0.04);
        let deg = Self::read(&self.toes, mid);
        let toe = heading(deg);
        let to: Point = std::array::from_fn(|k| body[k] - foot.sign() * wide * left[k]);
        let now = path.at(t);
        let near = (reach / between(now, to).max(1e-9)).min(1.0);
        let place =
            std::array::from_fn(|k| now[k] + near * (to[k] - now[k]) + FOOT_LENGTH / 2.0 * toe[k]);
        (place, deg)
    }
}

/// 真後ろのものを、`side`（正が左）の肩から見る向き。`side` が 0 なら、近い方の肩から。
fn over_shoulder(deg: f64, side: f64) -> f64 {
    if deg.abs() > BEHIND && side != 0.0 {
        deg.abs() * side.signum()
    } else {
        deg
    }
}

impl Dots {
    /// 正面。攻めなら攻めるゴールの方、守りなら守るゴールの逆。
    /// 向きは、正面から何度かで足し引きするので、背中の側を回らない。
    fn front(&self, who: Person, attacking: Team, here: Point) -> f64 {
        // キーパーは守るゴールに近すぎて、その逆が正面にならない。
        if who.team == attacking || who.id == KEEPER {
            towards(here, self.goal_of(who.team))
        } else {
            towards(here, self.goal_of(who.team.other())) + 180.0
        }
    }

    /// `who` が守っているキーパーなら、打たれるほどボールが近い度合い（0〜1）。
    fn shot_at(
        &self,
        who: Person,
        attacking: Team,
        t: f64,
        here: Point,
        paths: &BTreeMap<Person, Path>,
    ) -> f64 {
        if who.id != KEEPER || attacking == who.team {
            return 0.0;
        }
        let [near, far] = saving::WITHIN;
        let ball = self.ball(t, paths);
        ball.map_or(1.0, |ball| {
            smooth((far - between(here, ball)) / (far - near))
        })
    }

    /// 審判の正面と、そこから何度かで、見る方。攻めているゴールの前を正面にして、いつもボールを見る。
    fn watch(
        &self,
        t: f64,
        attacking: Team,
        here: Point,
        paths: &BTreeMap<Person, Path>,
    ) -> (f64, f64) {
        let [x, y] = self.goal_of(attacking);
        let front = towards(here, [x + WATCHED.copysign(LENGTH / 2.0 - x), y]);
        let to = |point: Point| wrap(towards(here, point) - front);
        // 真後ろのものは、コートの内側の肩から見る。
        let ball = self.ball(t, paths).map_or(0.0, to);
        (front, over_shoulder(ball, to([here[0], y])))
    }

    /// `t` に `way`（度）を指し始める審判の胸の向き（度）。ボールの方から、指す腕が背中の側へ行かない所（`most` 度）まで回る。
    fn beside_way(
        &self,
        way: f64,
        most: f64,
        t: f64,
        here: Point,
        paths: &BTreeMap<Person, Path>,
    ) -> f64 {
        let (front, look) = self.watch(t, self.attacking(&self.turns(), t), here, paths);
        let inside = wrap(towards(here, [here[0], WIDTH / 2.0]) - way);
        way + over_shoulder(wrap(front + look - way), inside).clamp(-most, most)
    }

    /// 審判が笛と腕で示すこと。誰が示すかは、反則のほかは、立っている所で決まる役で分かる。
    fn signals(&self) -> Vec<Signal> {
        let mut signals = vec![];
        // `goal` は、腕で指すゴールを守るチーム。
        let mut add = |referee: Option<usize>, shows: Sign, at: f64, goal: Team| {
            signals.extend(referee.map(|referee| Signal {
                referee,
                shows,
                at,
                goal,
            }));
        };
        // そのチームが守るゴールのラインから、どれだけ離れているか。
        let from_line = |[x, y]: Point, goal: Team| {
            let depth = self.end_of(goal).depth(court::Point(x, y));
            depth.abs()
        };
        for a in self.phases() {
            let attacked = a.team.other();
            if let Some(Close::Foul(f)) = a.close {
                add(f.referee, Sign::FreeThrow, f.at, attacked);
            }
            if let Some(Close::Passive(at, p)) = a.close {
                add(p.referee, Sign::PassivePlay, at, a.team);
            }
            if let Some(at) = a.restart.and_then(|r| r.whistle) {
                let court = self.referee_at(at, |p| -from_line(p, attacked));
                add(court, Sign::ThrowOff, at, attacked);
            }
            let Some(Close::Shot(s)) = a.close else {
                continue;
            };
            let Some((next, start)) = self.resumes(a.team, s) else {
                continue;
            };
            let (shows, goal) = match start {
                Start::ThrowOff => (Sign::Goal, next),
                Start::ThrowIn => (Sign::ThrowIn, next.other()),
                Start::GoalkeeperThrow => (Sign::GoalkeeperThrow, next),
                Start::FreeThrow | Start::PassivePlay | Start::Live => continue,
            };
            let end = s.off.as_ref().and_then(|off| off.end);
            let how = end.map(|end| end.how);
            let caught = matches!(s.result, Ending::Touch { .. })
                && matches!(how, None | Some(Stop::Save(_)));
            let picked = s.restart.as_ref().filter(|_| caught);
            let at = picked.map_or(s.over(), |r| r.at);
            let by = match end {
                Some(end) if end.how == Stop::Side => {
                    let [x, y, _] = end.point;
                    self.referee_at(at, |p| between(p, [x, y]))
                }
                _ => self.referee_at(at, |p| from_line(p, goal)),
            };
            add(by, shows, at, goal);
        }
        signals
    }

    /// `t` に、`far` が一番小さい所にいる審判。
    fn referee_at(&self, t: f64, far: impl Fn(Point) -> f64) -> Option<usize> {
        let n = (t / self.every).round() as usize;
        let at = |path: &Vec<Point>| far(path[n.min(path.len() - 1)]);
        let all = self.referees.iter().map(at).enumerate();
        all.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(n, _)| n)
    }

    /// `t` に攻めているチーム。`turns` は、攻守が入れ替わった時刻。
    fn attacking(&self, turns: &[f64], t: f64) -> Team {
        let turned = turns.iter().filter(|turn| t >= **turn).count();
        if turned.is_multiple_of(2) {
            self.attack
        } else {
            self.attack.other()
        }
    }

    /// そのチームが攻めるゴールの中央。
    fn goal_of(&self, team: Team) -> Point {
        let [x, y] = self.goal;
        if team == self.attack {
            [x, y]
        } else {
            [LENGTH - x, y]
        }
    }

    /// 見る方。正面（front）から何度か。
    fn look(
        &self,
        who: Person,
        t: f64,
        front: f64,
        paths: &BTreeMap<Person, Path>,
        holds: &[Hold],
    ) -> f64 {
        let here = paths[&who].at(t);
        let to = |point: Point| wrap(towards(here, point) - front);
        let person = |p: Person| to(paths[&p].at(t));
        let mine = holds.iter().find(|h| h.by == who && t < h.to);
        // 次に出す相手は、投げ始めるまでに回りきれるように選ぶ。長く持つなら、選ぶまでは正面を見る。
        let next =
            mine.and_then(|h| Some((person(h.next?), h.from, h.to - TURN_TIME + THROWING.0)));
        let (soon, aim) = match next {
            Some((next, from, chosen)) if chosen > from => {
                (0.0, smooth((t - chosen) / TURN_TIME) * next)
            }
            next => next.map_or((0.0, 0.0), |(next, ..)| (next, next)),
        };
        // 真後ろのものは、次に出す相手の側の肩から見る。
        let over = |deg: f64| over_shoulder(deg, soon);
        // 持つ人は、出した人（拾ったなら、手が届く前にボールの見えていた方）から、次に出す相手へ回る。次が無ければ、正面へ。
        if let Some(h) = mine {
            let fouled = self.fouls.iter().any(|f| f.on == who && f.at == h.from);
            let from = match h.passer {
                Some(_) => h.from + TURN_FROM,
                None if fouled || h.from > 0.0 => h.from,
                None => return aim,
            };
            let was = || match h.passer {
                Some(by) => person(by),
                None if fouled => 0.0,
                None => {
                    let before = h.from - SEEN_COMING;
                    let ball = self.scoop(who, h.from, paths);
                    let ball = ball.or_else(|| self.ball(before, paths));
                    let seen = |ball| wrap(towards(paths[&who].at(before), ball) - front);
                    ball.map_or(0.0, seen)
                }
            };
            if t >= from {
                let was = over(was());
                return was + smooth((t - from) / TURN_TIME) * (aim - was);
            }
        }
        // 追いかけるボールが横や後ろから抜いていっても、走る先から体をそらさない。
        if length(paths[&who].velocity(t)) > SCOOPING
            && let Some(point) = self.scoop(who, t, paths)
        {
            return to(point);
        }
        let flying = self.passes.iter().find(|p| p.release <= t && t < p.catch);
        over(match flying {
            // 飛んでいる間、投げた人は受ける人を、受ける人は投げた人を見る。
            Some(p) if who == p.by => person(p.to),
            Some(p) if who == p.to => person(p.by),
            _ => self.ball(t, paths).map_or(0.0, to),
        })
    }

    /// `t` に `who` がふさいでいる道。
    fn blocks_way(&self, who: Person, t: f64) -> Option<&Blocked> {
        let mut all = self.screens.iter();
        all.find(|s| s.by == who && s.from <= t && t < s.to)
    }

    /// `t` に追いかけているボールを走りながら拾うなら、その所。
    fn scoop(&self, who: Person, t: f64, paths: &BTreeMap<Person, Path>) -> Option<Point> {
        let after = self.shots.iter().filter(|s| s.ends <= t);
        let passives = self.passives().filter(|(at, _)| *at <= t);
        let passives = passives.filter_map(|(_, p)| p.restart.as_ref());
        let mut picked = after.filter_map(|s| s.restart.as_ref()).chain(passives);
        let r = picked.find(|r| r.by == who && t <= r.at)?;
        let running = length(paths[&who].velocity(r.at)) > SCOOPING;
        running.then_some([r.point[0], r.point[1]])
    }

    /// ボールの所。
    fn ball(&self, t: f64, paths: &BTreeMap<Person, Path>) -> Option<Point> {
        let fly = |from: Point, to: Point, s: f64| -> Point {
            std::array::from_fn(|k| from[k] + s.clamp(0.0, 1.0) * (to[k] - from[k]))
        };
        let pass = self.passes.iter().rfind(|p| p.release <= t);
        let shot = self.shots.iter().rfind(|s| s.release <= t);
        let threw = pass.map_or(f64::MIN, |p| p.release);
        let passive = self.passives().rfind(|(at, _)| *at <= t);
        if let Some((at, p)) = passive
            && at > threw.max(shot.map_or(f64::MIN, |s| s.release))
        {
            return Some(match &p.restart {
                Some(r) if r.at < t => paths[&r.by].at(t),
                Some(Restart { point, .. }) => [point[0], point[1]],
                None => paths[&p.by].at(at),
            });
        }
        if let Some(s) = shot.filter(|s| s.release > threw) {
            let [x, y, _] = s.point();
            if t >= s.ends {
                if let Some(r) = s.restart.as_ref().filter(|r| r.at < t) {
                    return Some(paths[&r.by].at(t));
                }
                let rest = s.restart.as_ref().map(|r| (r.at, [r.point[0], r.point[1]]));
                let Some(off) = &s.off else {
                    return Some(rest.map_or([x, y], |(_, point)| point));
                };
                // 跳ね返った道。拾われるか、線を越えるか、キーパーに当たるまで。
                let end = off.end.map(|e| (e.at, [e.point[0], e.point[1]]));
                let mut marks = vec![(s.ends, [x, y])];
                marks.extend(&off.bounces);
                marks.extend(end.or(rest));
                let next = marks.partition_point(|m| m.0 <= t);
                let (a, b) = (marks[next - 1], marks.get(next));
                return Some(b.map_or(a.1, |b| fly(a.1, b.1, (t - a.0) / (b.0 - a.0))));
            }
            let part = (t - s.release) / (s.ends - s.release);
            return Some(fly(paths[&s.by].at(s.release), [x, y], part));
        }
        let Some(p) = pass else {
            return paths.get(&self.holder).map(|p| p.at(t));
        };
        let part = (t - p.release) / (p.catch - p.release);
        Some(fly(paths[&p.by].at(t), paths[&p.to].at(t), part))
    }
}

fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// −180〜180 度。
fn wrap(deg: f64) -> f64 {
    (deg + 180.0).rem_euclid(360.0) - 180.0
}

fn towards(from: Point, to: Point) -> f64 {
    (to[1] - from[1]).atan2(to[0] - from[0]).to_degrees()
}

fn heading(deg: f64) -> Point {
    let (s, c) = deg.to_radians().sin_cos();
    [c, s]
}

fn length(v: Point) -> f64 {
    v[0].hypot(v[1])
}

fn between(a: Point, b: Point) -> f64 {
    length([b[0] - a[0], b[1] - a[1]])
}
