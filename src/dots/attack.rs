//! 攻める 6 人とボール: パス回し・決まった動き・受けてから放すまで・シュート。

use serde::{Deserialize, Serialize};

use super::block::Block;
use super::defense::AFTER;
use super::feet::{Feet, STILL};
use super::hold::{Hold, REACH};
use super::jump_pass::JumpPass;
use super::loose::{CLEAR, Loose, nearest_to_goal, outside};
use super::place::{
    BESIDE, BODY, GUARD, Point, ahead, apart, between, dot, edge_on, flip, from_line, heading,
    is_pivot, is_wide, length, mix, nearest, out, sign, to_court, toward, turn,
};
use super::screen::{Screen, Shooter};
use super::squad::{
    DASH, Gait, Leg, Pace, RUN_IN, Rush, SHARP, SPEED_UP, STOP, Squad, rushed, stops_inside,
};
use crate::court::{GOAL_AREA, HALF_GOAL};
use crate::formation::{Formations, PEOPLE};
use crate::gait::{CADENCE, PASS_OPEN, beat, jump, stride};
use crate::moves::{self, MOST_STEPS};
use crate::play::{BALL_RADIUS, GRAVITY, Point3, Side};
use crate::pose::fly;
use crate::saving::Cue;
use crate::scene::BodyPart;
use crate::steps::{FRONT_FOOT, HEIGHT, IN_AIR};

/// パスの速さ（m/秒。仮の値）。
pub const PASS: f64 = 15.0;
/// 走り込まない人の、受けるときの速さ（m/秒。実測の中央値）。ポストも、この速さで歩く。
const WALK: f64 = 1.0;
/// パスを使わずに持って待つ長さ（秒。仮の値）。放すまでが 3 秒を超えない（7:2）。
const KEEP: f64 = 2.4;
/// 放した後に、自分の所へ戻る走り方。遠いほど速くなる（試合で、遠くから戻る動きに合う値）。
const RETURN: Pace = Pace {
    top: RUN_IN,
    speed_up: SPEED_UP,
    ease: 1.7,
};
/// 受けてから放すまでに、短くてもかかる時間（秒。1 歩で出した場面の実測の中央値）。
pub const THROW: f64 = 0.65;
/// 反対のゴールの前へ走って上がる間に、受けてから放すまで（秒）。持って進める歩数を使い切る（7:3）。
const CARRY_UP: f64 = MOST_STEPS as f64 / CADENCE;
/// どちらも手を伸ばせば届く近さ（m）。これより近い人へは、投げない。
pub const IN_REACH: f64 = 2.0;
/// 場所を入れ替わる相手の後ろを回るとき、まっすぐの道から一番離れる所（m。仮の値）。
const BEHIND: f64 = 2.0;

/// 出す人が受けてからこれより後には、守りを離し始めない（秒）。離して受けるまで約 2.5 秒かかり、持てるのは 3 秒まで（7:2）。
const LATE: f64 = 0.3;
/// 守りを誘い出すときの走り方。
pub const LURE: Pace = Pace {
    top: RUN_IN,
    speed_up: SHARP,
    ease: SHARP,
};
/// 受けてから踏み切るまでに、短くてもかかる時間（秒。実測の短い方から 1 割ほど）。
const GATHER: f64 = 0.42;
/// 跳んでいる間に残る、走る速さの割合（実測の中央値）。
const KEPT: f64 = 0.85;
/// 受けてからこれより進まず、守りがこれより離れていれば、床から打つ（m。実測の分かれ目）。
const FLOOR_RUN: f64 = 1.0;
const FLOOR_AWAY: f64 = 1.5;
/// 床から打つとき、受けてから放すまでに、短くてもかかる時間（秒。実測の短い方から 4 分の 1）。
const FLOOR_THROW: f64 = 0.45;
/// 放す所がゴールからこれより遠ければ、守りの上からは打たない（m。実測の分かれ目）。
const FAR: f64 = 9.0;
/// 守りの体の中心からこれより近い所を、放す所とゴールの中央を結ぶ線が通れば、その体の陰になる（m。実測の分かれ目）。
const SHADE: f64 = 0.6;
/// 守りが床に立って上げた手の、指先の高さ（m。身長との比は実測）。
const RAISED: f64 = 1.26 * HEIGHT;
/// 誰も打てずに並び直すのは、この回数まで。次は、陰に隠れていても打つ（仮の値。試合で、打つまでに走り込んだのは多くて 5 回）。
const MOST_AGAIN: u8 = 1;
/// 並びの所からこれより前にいる人は、走り込む長さが足りない（m。仮の値）。
const AHEAD: f64 = 1.0;
/// 止まるまでの時間（秒）。跳んだら着地してから（仮の値）、床からなら放してから（実測）。
const JUMP_HALT: f64 = 0.4;
const FLOOR_HALT: f64 = 1.1;
/// シュートの速さ（m/秒。守りの前で跳ぶ大学生の実験の値）。
const SHOT: f64 = 23.0;
/// 山なりに打つボールが、手を離れるときの上向きの角度（度）。
const LOFT: f64 = 45.0;
/// 狙う所の、ゴールの中央から横への長さと、高さ（m）。枠の外は、柱の脇を外れる（仮の値）。
const ASIDE: f64 = 1.0;
const WIDE: f64 = 1.9;
const LOW: f64 = 0.5;
const HIGH: f64 = 1.6;
/// 放すときの手の、体の中心から前と、投げる手の側への長さと、高さ（m）。跳んで打つ人と、床から打つ人。棒人形の手の所と同じ。
const HAND_JUMPING: Point3 = [0.48, -0.18, 2.58];
const HAND_STANDING: Point3 = [0.90, 0.08, 1.88];

/// 打つ人が狙う所と、キーパーが手を出す側。近い・遠いは、打つ人から見て。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Aim {
    FarLow,
    FarHigh,
    NearLow,
    NearHigh,
    /// 打つ人から見て、左か右の隅。
    LeftLow,
    LeftHigh,
    RightLow,
    RightHigh,
    /// 遠い側の柱の脇。
    Wide,
    /// キーパーの頭の上を、山なりに越して、ゴールの中央へ。
    Lob,
}

impl Aim {
    /// ゴールラインの上の所。`far` は、遠い側の符号。
    pub fn on_line(self, far: f64) -> Point3 {
        let (x, high) = match self {
            Aim::FarLow => (far * ASIDE, LOW),
            Aim::FarHigh => (far * ASIDE, HIGH),
            Aim::NearLow => (-far * ASIDE, LOW),
            Aim::NearHigh => (-far * ASIDE, HIGH),
            Aim::LeftLow => (-ASIDE, LOW),
            Aim::LeftHigh => (-ASIDE, HIGH),
            Aim::RightLow => (ASIDE, LOW),
            Aim::RightHigh => (ASIDE, HIGH),
            Aim::Wide => (far * WIDE, LOW),
            Aim::Lob => (0.0, HIGH),
        };
        [x, 0.0, high]
    }
}

#[derive(Clone)]
pub struct Attack {
    pub squad: Squad,
    /// ボールを持つ人。放した瞬間から、受ける人を指す。
    pub holder: usize,
    /// 投げる構え。放すまである。
    pub throw: Option<Throw>,
    /// 飛んでいるパスの所。人が持っている間は無い。
    pub flying: Option<Point>,
    /// ボールが最後に動いた横の向き。
    way: f64,
    /// 持つ人が、着いて持ってからの秒数。
    held: f64,
    running: Option<Running>,
    /// 仕掛ける前のパス回しを続けるか。
    pub circulating: bool,
    /// パスを回すときの歩数。
    pub paces: u8,
    carry: Option<Carry>,
    /// 次に打つ人が狙う所。
    pub aim: Aim,
    /// 次に打つ人が、打たずに出す相手。
    pub feed: Option<usize>,
    pub jump_pass: Option<JumpPass>,
    pub screen: Option<Screen>,
    /// 打ったシュート。入るか、止められるか、外れるまで残る。その後は restart.rs が続ける。
    pub shot: Option<Shot>,
    /// 打つ人が、つかまれている間だけある。
    pub hold: Option<Hold>,
    /// 受けてから足を着いた所。次の人が受けるまで残す。
    pub prints: Vec<Point>,
    feet: [Feet; PEOPLE],
    /// 6 人の、行き先へ向かう所（`squad.at`）の速さ。
    v: [Point; PEOPLE],
}

#[derive(Clone)]
pub struct Throw {
    pub to: usize,
    /// 腰と胸を開き切ってからの秒数。
    pub since: f64,
}

/// 再生している決まった動き。`next` は次に出すパス。
#[derive(Clone)]
struct Running {
    cast: moves::CastMove,
    steps: Vec<Step>,
    next: usize,
    /// 走り込む前に、ついている守りを離している、打つ人。
    shaking: Option<Shake>,
    /// もう走り込んでいる、打つ人。
    rushing: Option<usize>,
    /// 打つ人が打てないときに受ける人。
    support: Option<usize>,
    /// 誰も打てずに、並び直した回数。
    again: u8,
    shoots: Shoots,
}

/// 受けた人が、打つか、打たずに味方へ出すか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shoots {
    #[default]
    Always,
    /// 打てないと見たら、出す。
    IfOpen,
    /// いつも出す。打たせるなら、後から `Always` にする。
    Never,
}

impl Running {
    /// 打つ人が打てなければ出す相手が、続いて走り込んでいるか。
    fn follows(&self) -> bool {
        self.support.is_some() && self.support == self.rushing
    }
}

/// ゴールから離れて守りを誘い出し、つられて出てきたのを見て、逆へ切り返す。
#[derive(Clone)]
struct Shake {
    who: usize,
    /// ついている守りと、1 つ前にいた所。
    by: usize,
    was: Point,
    rush: Rush,
    /// 誘い始めてからの秒数。
    since: f64,
    /// 守りがつられて動き出してからの秒数。まだなら 0。
    lured: f64,
    /// 切り返すために、止まり始めたか。
    turns: bool,
}

/// 役に、今その所にいる人を当てたもの。
#[derive(Clone)]
struct Step {
    from: usize,
    to: usize,
    /// 走る人と、行き先の所。
    runs: Vec<(usize, usize)>,
    screen: Option<usize>,
    carry: u8,
    shoot: bool,
}

/// 受ける人の動き。パスが放された瞬間に動き出す。
#[derive(Clone)]
enum Carry {
    ToPass(Walk),
    ToShoot(RunUp),
}

#[derive(Clone)]
struct Walk {
    steps: u8,
    /// 速さと向き。放された次の計算で決まる。
    pace: Option<(f64, Point)>,
    /// 受けた所と、そこから進む残り（m）。受けるまでは無い。
    caught: Option<(Point, f64)>,
}

#[derive(Clone, Default)]
struct RunUp {
    steps: u8,
    v: Point,
    /// 受けてからの秒数と、進んだ長さ（m）。
    since: Option<f64>,
    ran: f64,
    /// 受けてから足を着いた所。
    marks: Vec<Point>,
    /// 何をするかと、決めた時刻（受けてからの秒数）。打つなら、最後の足が着いた時。
    decided: Option<(Choice, f64)>,
    /// 1 つ前に、自分と守る人がいた所と、そこから今までの秒数。
    was: Option<(Point, [Point; PEOPLE], f64)>,
    shoots: Shoots,
    /// 打てないと見て、落とす相手。
    drops_to: Option<usize>,
    /// 何をするかを決めたとき、床からでなく、跳ぶつもりだったか。
    leaps: bool,
    /// 6m ラインの前で受けたか。
    pivot: bool,
    /// 道をふさいでいる味方がいれば、その脇を抜けるために向かう所。
    gate: Option<Point>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Choice {
    Jump,
    Floor,
    /// 打てないので、隣のバックへ出す。
    Give,
}

/// 時刻は、踏み切ってから（床からなら、放してから）の秒数。
#[derive(Debug, Clone)]
pub struct Shot {
    pub t: f64,
    v: Point,
    /// 遠い側の符号。
    pub far: f64,
    /// 放す所と、狙う所。
    pub from: Point3,
    pub aim: Point3,
    /// 山なりに打つか。
    pub lob: bool,
    pub release: f64,
    /// 床からなら無い。
    pub landing: Option<f64>,
    /// 何にも当たらなければ、ボールがゴールラインを越える時刻。
    pub arrives: f64,
    /// 打った人が止まる時刻。
    halt: f64,
    /// 跳んで手を出す守り。
    pub block: Option<Block>,
    /// その守りに当たった後。
    pub off: Option<Loose>,
    pub ended: Option<Ended>,
}

/// 打ったボールの終わり方と、その時刻・ボールの所。
#[derive(Debug, Clone, Copy)]
pub struct Ended {
    pub at: f64,
    pub point: Point3,
    pub how: How,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    Goal,
    Out,
    /// キーパーの体に当たった。
    Save(BodyPart),
    /// 跳んだ守りの体に当たった。
    Block(BodyPart),
}

impl Attack {
    /// 始めは、中央にいる人が持つ。
    pub fn new(data: Formations) -> Self {
        let squad = Squad::new(data);
        let aside = |w: &usize| squad.at[*w][0].abs();
        let centre = (0..PEOPLE).min_by(|a, b| aside(a).total_cmp(&aside(b)));
        let hand = |w: usize| squad.data.hand(&squad.who[w]);
        let feet = std::array::from_fn(|w| Feet::of(hand(w)));
        Attack {
            holder: centre.expect("6 人いる"),
            squad,
            throw: None,
            flying: None,
            way: 1.0,
            held: 0.0,
            running: None,
            circulating: false,
            paces: 1,
            carry: None,
            aim: Aim::FarLow,
            feed: None,
            jump_pass: None,
            screen: None,
            shot: None,
            hold: None,
            prints: vec![],
            feet,
            v: Default::default(),
        }
    }

    /// ボールの所。
    pub fn ball(&self) -> Point {
        let hand = self.squad.shown[self.holder];
        match &self.shot {
            Some(s) if s.t > s.release => {
                let [x, y, _] = s.ball(s.t);
                [x, y]
            }
            _ => self.flying.unwrap_or(hand),
        }
    }

    /// 動きが、まだ終わっていないか。
    pub fn busy(&self) -> bool {
        self.running.is_some()
            || self.squad.moving()
            || self.squad.still_crossing()
            || self.shot.is_some()
            || self.jump_pass.is_some()
            || self.hold.is_some()
    }

    /// 決まった動きが、シュートの終わりまで済んでいないか。
    pub fn playing(&self) -> bool {
        self.running.is_some() || self.shot.is_some() || self.hold.is_some()
    }

    /// 決まった動きを始める人に、ボールが来るのを待っているか。
    pub fn waiting(&self) -> bool {
        self.running.as_ref().is_some_and(|r| r.next == 0)
    }

    /// 打つ人が走り出してから、打つか、つかまれるまでか。
    pub fn running_up(&self) -> bool {
        let shaking = self.running.as_ref().is_some_and(|r| r.shaking.is_some());
        let shoots = matches!(self.carry, Some(Carry::ToShoot(_)));
        shaking || self.rushing().is_some() || shoots || self.feeding()
    }

    /// 今動きを頼んでも、打つか味方へ出すまで、始まらないか。
    pub fn committed(&self) -> bool {
        self.running_up() || self.leap().is_some()
    }

    /// 誰かが持っていて、まだ仕掛けていないか。仕掛けている間は、予告合図を出さない（解釈 4）。
    pub fn idles(&self) -> bool {
        let started = self.running.as_ref().is_some_and(|r| r.next > 0);
        self.flying.is_none() && self.hold.is_none() && !started && !self.committed()
    }

    /// 打ったシュートが、まだ終わっていないか。
    pub fn shooting(&self) -> bool {
        self.shot.is_some()
    }

    /// 打つ人が、今決めれば出す相手。
    pub fn feeds(&self) -> Option<usize> {
        self.feed.filter(|to| self.aiming() && *to != self.holder)
    }

    /// 打つ人が跳んでから、宙からパスを出すまでか。
    pub fn feeding(&self) -> bool {
        self.jump_pass.as_ref().is_some_and(JumpPass::holds)
    }

    /// 今跳んでいる人の、踏み切ってからの動き。
    pub fn leap(&self) -> Option<&Shot> {
        let pass = self.jump_pass.as_ref().map(|pass| &pass.shot);
        self.shot.as_ref().or(pass)
    }

    pub fn leap_mut(&mut self) -> Option<&mut Shot> {
        let pass = self.jump_pass.as_mut().map(|pass| &mut pass.shot);
        self.shot.as_mut().or(pass)
    }

    /// 走り込みながら、パスが出るのを待っている打つ人。
    fn rushing(&self) -> Option<usize> {
        let running = self.running.as_ref()?;
        running
            .rushing
            .filter(|_| running.next < running.steps.len())
    }

    /// 打つ人がボールを持ってから、踏み切る（床からなら、放す）までか。狙う所は、この間まで替えられる。
    pub fn aiming(&self) -> bool {
        matches!(&self.carry, Some(Carry::ToShoot(run)) if run.since.is_some())
    }

    pub fn go(&mut self, formation: usize) {
        (self.running, self.carry, self.shot, self.throw) = (None, None, None, None);
        (self.hold, self.screen, self.jump_pass) = (None, None, None);
        self.squad.go(formation);
    }

    /// ボールを持っていて、打つか味方へ出すかを、まだ決めていない打つ人。
    fn undecided(&self) -> Option<&RunUp> {
        match &self.carry {
            Some(Carry::ToShoot(run)) if run.since.is_some() && run.decided.is_none() => Some(run),
            _ => None,
        }
    }

    /// 打つ人が、打ち方を決めてから、踏み切るまでか。
    pub fn about_to_shoot(&self) -> bool {
        self.aiming() && self.undecided().is_none() && self.throw.is_none()
    }

    /// 今の動きのままで、打たせられる人がいるか。もう味方へ出すしかない人は、数えない。
    pub fn can_insist(&self) -> bool {
        self.passes_to_shooter().is_some()
    }

    /// 今の動きで、次に打たせられる人が持つまでの、パスの数。いなければ無い。
    pub fn passes_to_shooter(&self) -> Option<usize> {
        let running = self.running.as_ref().filter(|_| self.running_up())?;
        match &self.carry {
            Some(Carry::ToShoot(run)) if run.since.is_some() => {
                if run.gives() {
                    return running.follows().then_some(1);
                }
                let to = self.feeds().or(run.drops_to);
                Some(usize::from(to.is_some()))
            }
            _ => {
                let coming = self.flying.is_some() || self.feeding();
                Some(running.steps.len() - running.next + usize::from(coming))
            }
        }
    }

    /// 今の動きで打つ人に、味方へ出さずに打たせる。
    pub fn insist(&mut self) {
        if let Some(running) = &mut self.running {
            running.shoots = Shoots::Always;
        }
    }

    /// 決まった動きをやめる。
    pub fn drop_move(&mut self) {
        (self.running, self.screen) = (None, None);
        // 出す相手もいなくなるので、まだ構えていなければ、自分で打つ。
        if let (Some(Carry::ToShoot(run)), None) = (&mut self.carry, &self.throw) {
            (run.shoots, run.drops_to) = (Shoots::Always, None);
            run.decided = run.decided.filter(|_| !run.gives());
        }
    }

    /// `cast` を始められるまでの、パスの数。同じ数なら、ボールが来た向きのまま出すものを小さくする。
    pub fn wait_for(&self, cast: &moves::CastMove) -> (usize, bool) {
        let first = cast.steps[0].pass.each_ref();
        let [Ok(from), Ok(to)] = first.map(|name| self.squad.standing(name)) else {
            return (usize::MAX, false);
        };
        let goals = self.squad.goals();
        let passes = |a: usize, b: usize| {
            let (one, other) = (goals[a][0], goals[b][0]);
            let between = |w: &usize| {
                let x = goals[*w][0];
                one.min(other) < x && x < one.max(other) && !is_pivot(goals[*w])
            };
            usize::from(a != b) + (0..PEOPLE).filter(between).count()
        };
        let runs_in = cast.steps[0].shoot;
        let wait = match &self.throw {
            Some(next) if from != self.holder || to != next.to || runs_in => {
                1 + passes(next.to, from)
            }
            _ => passes(self.holder, from),
        };
        (wait, (goals[to][0] - goals[from][0]) * self.way < 0.0)
    }

    /// 決まった動きを始める。動きに書いた名前は所として読み、今その所にいる人に当てるので、入れ替わったまま続けられる。
    pub fn start(&mut self, cast: &moves::CastMove, shoots: Shoots) -> Result<(), String> {
        let formation = self.squad.formation_named(&cast.formation)?;
        self.squad.cycling = false;
        if formation != self.squad.current {
            self.go(formation);
        }
        let here = |name: &String| self.squad.standing(name);
        let steps = cast
            .steps
            .iter()
            .map(|s| {
                let runs = s.runs.iter();
                Ok(Step {
                    from: here(&s.pass[0])?,
                    to: here(&s.pass[1])?,
                    runs: runs
                        .map(|(w, whose)| Ok((here(w)?, self.squad.index(whose)?)))
                        .collect::<Result<_, String>>()?,
                    screen: s.screen.as_ref().map(here).transpose()?,
                    carry: s.carry,
                    shoot: s.shoot,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        // 始める人の方へ回す。
        let goals = self.squad.goals();
        let toward = goals[steps[0].from][0] - goals[self.holder][0];
        self.way = sign(toward).unwrap_or(self.way);
        self.screen = steps.iter().find_map(|s| {
            let who = s.screen?;
            Some(Screen::new(who, s.to, &goals, self.squad.at[who]))
        });
        self.running = Some(Running {
            cast: cast.clone(),
            steps,
            next: 0,
            shaking: None,
            rushing: None,
            support: None,
            again: 0,
            shoots,
        });
        Ok(())
    }

    /// 図で押した人へ出す。
    pub fn pass_to(&mut self, to: usize) {
        if self.flying.is_none() && self.shot.is_none() && !self.feeding() && to != self.holder {
            (self.running, self.screen) = (None, None);
            self.wind_up(to);
        }
    }

    /// `to` へ投げる構えに入る。違う人へ構えていたら、やり直す。
    pub fn wind_up(&mut self, to: usize) {
        if self.throw.as_ref().is_none_or(|t| t.to != to) {
            self.throw = Some(Throw { to, since: 0.0 });
        }
    }

    /// 構えている間の時間を進める。
    pub fn wind(&mut self, dt: f64) {
        if let Some(throw) = &mut self.throw {
            throw.since += dt;
        }
    }

    /// 構え終えていれば、投げる相手。
    pub fn release(&mut self) -> Option<usize> {
        let done = self.throw.take_if(|t| t.since >= PASS_OPEN);
        done.map(|t| t.to)
    }

    /// 攻守が入れ替わって、`from` からこの並びへ走る。ボールは、今ある所から `taker` へ飛ばす。
    pub fn enter(&mut self, from: [Point; PEOPLE], rush: [Rush; PEOPLE], taker: usize) {
        let ball = self.flying.unwrap_or(self.squad.shown[self.holder]);
        self.line_up(from, rush, taker);
        self.flying = Some(flip(ball));
    }

    /// 得点の後、`thrower` がスローオフをするまで待つ。ボールと 6 人は、その間 restart.rs が動かす。
    pub fn line_up(&mut self, from: [Point; PEOPLE], rush: [Rush; PEOPLE], thrower: usize) {
        self.lose_ball();
        self.holder = thrower;
        self.feet = self.feet.map(|feet| Feet::of(feet.hand));
        self.squad.enter(from, rush);
    }

    /// 6 人の足を進める。`v` は、今の速さ。
    pub fn tread(&mut self, v: &[Point; PEOPLE], dt: f64) {
        for (feet, v) in self.feet.iter_mut().zip(v) {
            feet.tread(*v, dt);
        }
    }

    /// 踏み切る足が着く前に、手が届いた守り。
    pub fn reached(&self, foes: &[Point; PEOPLE]) -> Option<usize> {
        let run = self.undecided()?;
        let at = self.squad.shown[self.holder];
        // 6m ラインの前の人は、背中でふさいだ守りには、手を出させない。
        let reaches = |f: &usize| !run.pivot || from_line(at, foes[*f])[0] > 0.0;
        let far = |f: &usize| between(at, foes[*f]);
        let near = (0..PEOPLE).filter(reaches);
        let near = near.min_by(|a, b| far(a).total_cmp(&far(b)));
        near.filter(|f| far(f) < REACH)
    }

    /// つかまれて、笛が鳴ったか。
    pub fn stopped(&self) -> bool {
        self.hold.as_ref().is_some_and(Hold::whistled)
    }

    /// 打つ人が、`by` につかまれた。`v` は、つかんだ人の勢い。
    pub fn seize(&mut self, by: usize, v: Point) {
        if let Some(Carry::ToShoot(run)) = self.carry.take() {
            let again = self.running.take().map(|r| (r.cast, r.shoots));
            self.hold = Some(Hold::new(by, [run.v, v], again));
            self.throw = None;
        }
    }

    /// 打ったボールを `runner` が拾いに行き、ほかの人は自分の所へ戻る。拾うまでは restart.rs が動かす。
    pub fn win_back(&mut self, rush: [Rush; PEOPLE], runner: usize) {
        self.lose_ball();
        self.squad.regroup(rush);
        self.hand_to(runner);
    }

    fn lose_ball(&mut self) {
        (self.running, self.carry, self.shot, self.flying) = (None, None, None, None);
        (self.throw, self.hold) = (None, None);
        (self.screen, self.feed, self.jump_pass) = (None, None, None);
        self.prints.clear();
        self.held = 0.0;
    }

    /// `foes` は、守る人が今いる所。`marks` は、守る人ごとの、見る相手。守りの間がまだ無ければ、無い。
    /// `hurried` は、打つまでに通せるパスが限られているか。
    pub fn step(
        &mut self,
        dt: f64,
        foes: &[Point; PEOPLE],
        marks: Option<&[usize; PEOPLE]>,
        hurried: bool,
    ) {
        let was = self.squad.at;
        let crossing = self.squad.still_crossing();
        if self.flying.is_none() && (crossing || self.squad.legs[self.holder].is_none()) {
            self.held += dt;
        }
        self.wind(dt);
        if crossing {
            self.pass_up();
        } else if self.running.is_some() {
            self.go_on(foes, hurried);
        } else if self.throw.is_some()
            || self.circulating && self.flying.is_none() && self.lines_up()
        {
            self.pass_around(None);
        }
        self.approach();
        if let Some(next) = self.squad.run(dt) {
            self.go(next);
        }
        if crossing {
            let carrier = self.flying.is_none().then_some(self.holder);
            self.squad.cross(self.squad.at, false, carrier, dt);
        } else {
            self.walk(dt, foes, marks);
        }
        self.v = std::array::from_fn(|w| [0, 1].map(|i| (self.squad.at[w][i] - was[w][i]) / dt));
        self.squad.catch_up(dt);
        self.fly(dt);
        self.leave_prints();
    }

    /// パスの途中なら、ボールは今ある所から向きを変える。
    fn pass(&mut self, to: usize, steps: u8, shoot: bool) {
        self.shot = None;
        self.carry = Some(if shoot {
            Carry::ToShoot(RunUp {
                steps,
                pivot: is_pivot(self.squad.goals()[to]),
                ..RunUp::default()
            })
        } else {
            Carry::ToPass(Walk {
                steps,
                pace: None,
                caught: None,
            })
        });
        self.flying.get_or_insert(self.squad.shown[self.holder]);
        self.hand_to(to);
    }

    /// 打つ人が、打たずに `to` へ出す。`to` が打てないときに誰へ出すかは、選び直す。
    fn feed_to(&mut self, to: usize) {
        self.pass(to, MOST_STEPS, true);
        if let Some(running) = &mut self.running {
            running.support = None;
        }
    }

    /// 次に持つ人を決める。ボールは、その人のいる向きへ流れる。
    pub fn hand_to(&mut self, to: usize) {
        let at = &self.squad.at;
        self.way = sign(at[to][0] - at[self.holder][0]).unwrap_or(self.way);
        self.held = 0.0;
        self.holder = to;
    }

    /// 今から構えれば、放すまでに、全員が並びの所に着くか。
    fn lines_up(&self) -> bool {
        (0..PEOPLE).all(|w| self.squad.left(w) <= PASS_OPEN)
    }

    /// 並びの所の近くにいて、受ければ走り込めるか。
    fn is_back(&self, w: usize) -> bool {
        out(self.squad.goals()[w]) - out(self.squad.at[w]) < AHEAD
    }

    /// 打ちに行った人が、また走り込める所まで下がったか。必ず打つか、通せるパスが限られているなら、受ける人だけを待つ。
    fn regrouped(&self, running: &Running, hurried: bool) -> bool {
        if running.shoots == Shoots::Always || hurried {
            return self.can_run(&running.cast);
        }
        (0..PEOPLE).all(|w| w == self.holder || self.is_back(w))
    }

    /// `cast` で受ける人が、もう走り込める所にいるか。
    pub fn can_run(&self, cast: &moves::CastMove) -> bool {
        let at = |step: &moves::Step| self.squad.standing(&step.pass[1]);
        let mut steps = cast.steps.iter();
        steps.all(|step| at(step).is_ok_and(|w| self.is_back(w)))
    }

    /// 今から構えれば、放すまでに、決めた歩数を進み終えるか。
    fn ready(&self) -> bool {
        let stops = match &self.carry {
            None => true,
            Some(Carry::ToPass(walk)) => walk.left() <= PASS_OPEN,
            Some(Carry::ToShoot(_)) => false,
        };
        let free = self.shot.is_none() && self.hold.is_none() && !self.feeding();
        self.held >= THROW - PASS_OPEN && stops && free
    }

    /// 打つ人は、出す人が持ったのを見て走り出し、ボールと同じ頃に、受ける所へ着く。
    /// 守りに近くにつかれていれば、走り込む前に離す。
    fn rush_in(&mut self, from: usize, to: usize, foes: &[Point; PEOPLE]) {
        // まだ走っている人は、その勢いのまま走り込む。
        let stands = self.squad.legs[to].is_none();
        let marker = self.marker(to, foes).filter(|_| stands);
        let Some(running) = &mut self.running else {
            return;
        };
        if running.shaking.is_some() {
            return;
        }
        if let Some(by) = marker {
            if self.held > LATE {
                self.pass_around(None);
                return;
            }
            // 1 人に 1 人がついて来るので、ふさぐ人が寄ると、打つ人の前の守りが増える。
            self.screen = None;
            running.shaking = Some(Shake {
                who: to,
                by,
                was: foes[by],
                rush: Rush::default(),
                since: 0.0,
                lured: 0.0,
                turns: false,
            });
            return;
        }
        let leg = self.run_in(to, 0.0, foes);
        let steps = match &self.carry {
            Some(Carry::ToPass(walk)) => walk.left(),
            _ => 0.0,
        };
        let release = steps.max(THROW - self.held);
        let flight = between(self.squad.shown[from], leg.to) / PASS;
        // 走る長さが短ければ、もう出せるようになってから、一緒に動き出す。
        if self.ready() || release + flight <= leg.left() {
            // 道をふさぐ人が間に合わなければ、着く頃に受けるように待つ。
            let screen = self.screen.as_mut();
            if screen.is_none_or(|screen| screen.in_time(leg.left())) {
                self.rush(to, leg);
            }
        }
    }

    /// `w` が受けて打つための、走り込み。道をふさぐ人がいれば、その脇とゴールの中央を通る道へ、横から入る。
    fn run_in(&self, w: usize, behind: f64, foes: &[Point; PEOPLE]) -> Leg {
        let spot = self.squad.goals()[w];
        let screen = self.screen.as_ref().filter(|s| s.shooter == w);
        let from = screen.map_or(spot, |s| {
            ahead([0.0; 2], heading([0.0; 2], s.lane(foes)), length(spot))
        });
        self.squad.run_in(w, from, behind, foes)
    }

    fn rush(&mut self, w: usize, leg: Leg) {
        self.feet[w].time_to(&leg);
        self.squad.legs[w] = Some(leg);
        if let Some(running) = &mut self.running {
            running.shaking = None;
            running.rushing = Some(w);
        }
    }

    /// 手を伸ばせば届く近さで、`w` のゴールの側についている守り。
    fn marker(&self, w: usize, foes: &[Point; PEOPLE]) -> Option<usize> {
        let at = self.squad.at[w];
        within(at, foes, IN_REACH).filter(|f| from_line(at, foes[*f])[0] > 0.0)
    }

    /// 守りを離している人を進める。
    fn shake(&mut self, dt: f64, foes: &[Point; PEOPLE]) -> Option<usize> {
        let shake = self.running.as_mut()?.shaking.as_mut()?;
        let (w, foe) = (shake.who, foes[shake.by]);
        let at = &mut self.squad.at[w];
        let away = heading([0.0; 2], *at);
        let comes = [0, 1].map(|i| (foe[i] - shake.was[i]) / dt);
        shake.was = foe;
        // 守りは AFTER だけ遅れて見るので、それより早い動きは、つられたものではない。
        shake.since += dt;
        if shake.lured > 0.0 || shake.since > AFTER && dot(comes, away) > STILL {
            shake.lured += dt;
        }
        // ついて来なければ、もう離れている。コートの線の手前でも止まる。
        shake.turns |= shake.lured >= AFTER
            || between(*at, foe) > IN_REACH
            || !stops_inside(*at, shake.rush.v, *at);
        if shake.turns {
            shake.rush.brake(at, dt);
        } else {
            shake.rush.on(at, away, f64::INFINITY, LURE, dt);
        }
        if shake.turns && length(shake.rush.v) == 0.0 {
            let leg = if shake.lured > 0.0 {
                // 守りは、切り返しを見るまで、今の勢いで出てくる。
                let foe = (shake.by, ahead(foe, comes, AFTER));
                let from = self.squad.shown[self.holder];
                self.squad.cut_in(w, foe, from, foes)
            } else {
                self.run_in(w, 0.0, foes)
            };
            self.rush(w, leg);
        }
        Some(w)
    }

    /// 仕掛ける前は、来た向きのまま隣のバックへ流し、端まで行ったら返す。これで守りがボールの側へ寄る。
    /// ポストとサイドへは出さない。ただし `first`（次の動きを始める人）には、どこにいても回す。
    /// 走って上がる途中で、すぐ横に並んだ人は飛ばす。
    fn neighbour(&self, first: Option<usize>) -> Option<usize> {
        let [on, back] = self.beside(first);
        on.or(back)
    }

    /// ボールが来た向きのままの隣と、その逆の隣。
    fn beside(&self, first: Option<usize>) -> [Option<usize>; 2] {
        let goals = self.squad.goals();
        let shown = &self.squad.shown;
        let mut line: Vec<usize> = (0..PEOPLE)
            .filter(|w| {
                *w == self.holder
                    || between(shown[*w], shown[self.holder]) > IN_REACH
                        && (Some(*w) == first || !(is_pivot(goals[*w]) || is_wide(goals[*w])))
            })
            .collect();
        line.sort_by(|a, b| goals[*a][0].total_cmp(&goals[*b][0]));
        let i = line.iter().position(|w| *w == self.holder);
        let i = i.expect("持つ人は外していない");
        let (before, after) = (i.checked_sub(1), i.checked_add(1));
        let (on, back) = if self.way > 0.0 {
            (after, before)
        } else {
            (before, after)
        };
        [on, back].map(|i| line.get(i?).copied())
    }

    fn pass_around(&mut self, first: Option<usize>) {
        if self.throw.is_none()
            && self.ready()
            && let Some(to) = self.neighbour(first)
        {
            self.wind_up(to);
        }
        if let Some(to) = self.release() {
            self.pass(to, self.paces, false);
        }
    }

    /// 走って上がる間も、パス回しと同じ隣へ出す。決まった動きは、並んでから始める。
    fn pass_up(&mut self) {
        let first = self.running.as_ref().map(|r| r.steps[0].from);
        if self.throw.is_none()
            && self.flying.is_none()
            && self.held >= CARRY_UP - PASS_OPEN
            && let Some(to) = self.neighbour(first)
        {
            self.wind_up(to);
        }
        if let Some(to) = self.release() {
            self.pass(to, 0, false);
        }
    }

    /// 始める人にボールが来るまでは、パスを回して待つ。
    /// 次のパスは、出す人が歩数を進み終え、受ける人が着くのと同じ頃に届くように放す。
    fn go_on(&mut self, foes: &[Point; PEOPLE], hurried: bool) {
        let Some(running) = &self.running else { return };
        let yet = running.next == 0 && running.rushing.is_none();
        if self.flying.is_some() || yet && !self.lines_up() {
            return;
        }
        let hides = self.screen.as_ref().is_none_or(Screen::hides);
        if yet && !(hides && self.regrouped(running, hurried)) {
            let first = running.steps[0].from;
            if !hurried || self.held >= KEEP {
                self.pass_around(None);
            } else if self.holder != first || self.throw.is_some() {
                self.pass_around(Some(first));
            }
            return;
        }
        let Some(step) = running.steps.get(running.next).cloned() else {
            if self.aiming() {
                self.play_on(foes, hurried);
                return;
            }
            if !self.squad.moving() && !self.running_up() {
                self.running = None;
            }
            return;
        };
        let next = running.steps.get(running.next + 1);
        let next = next.map(|s| (s.to, s.shoot));
        // 走り込む前に構えていたパスは、打つためのものではないので、そのまま回す。
        let early = step.shoot && running.rushing.is_none();
        let elsewhere = |t: &Throw| t.to != step.to || early;
        if self.holder != step.from || self.throw.as_ref().is_some_and(elsewhere) {
            self.pass_around(Some(step.from));
            return;
        }
        if early {
            self.rush_in(step.from, step.to, foes);
            return;
        }
        let hand = self.squad.shown[step.from];
        let leg = self.squad.legs[step.to].as_ref();
        let flight = leg.map_or(0.0, |leg| between(hand, leg.to) / PASS);
        if self.ready() && self.squad.left(step.to) <= flight + PASS_OPEN {
            self.wind_up(step.to);
        }
        if self.release().is_none() {
            return;
        }
        self.pass(step.to, step.carry, step.shoot);
        let was = self.squad.place;
        for &(w, whose) in &step.runs {
            // 場所を入れ替わる 2 人のうち、次に受ける人が、助走を兼ねて後ろを回る。
            let swaps = step.runs.iter().any(|(_, to)| *to == was[w]);
            let behind = if swaps { BEHIND } else { 0.0 };
            match next {
                Some((to, shoot)) if to == w => {
                    self.squad.send(w, whose, Gait::to_receive(behind));
                    if shoot {
                        self.rush(w, self.run_in(w, behind, foes));
                    }
                }
                _ => self.squad.send(w, whose, Gait::to_stop(DASH)),
            }
        }
        if let Some(running) = &mut self.running {
            running.next += 1;
        }
    }

    /// 打つ人が持ってから、打つか、打てずに味方へ出すまで。
    fn play_on(&mut self, foes: &[Point; PEOPLE], hurried: bool) {
        if matches!(&self.carry, Some(Carry::ToShoot(run)) if run.pivot) {
            return;
        }
        let known = self.running.as_ref().and_then(|r| r.support);
        let to = known.or_else(|| self.follow(foes));
        let (Some(running), Some(Carry::ToShoot(run))) = (&self.running, &mut self.carry) else {
            return;
        };
        let (runs_in, again, shoots) = (running.follows(), running.again, running.shoots);
        run.shoots = match shoots {
            Shoots::IfOpen if hurried || to.is_none() || again >= MOST_AGAIN => Shoots::Always,
            _ => shoots,
        };
        let Some(who) = to else {
            return;
        };
        let left = run.left_to_let_go();
        let asked = self.feed.filter(|to| *to != self.holder);
        // 選ばれた人へ出すために跳ぶつもりだったのが、取り消された。
        if let Some((choice, _)) = &mut run.decided
            && shoots == Shoots::Never
            && asked.is_none()
            && left > 0.0
        {
            *choice = Choice::Give;
        }
        if let Some((choice @ Choice::Give, _)) = &mut run.decided
            && left > 0.0
        {
            // 道をふさいだ人が離れて空くなら、隣のバックでなく、その人へ出す。その人は受けたら打つので、打たせないときは出さない。
            let screen = self
                .screen
                .as_ref()
                .filter(|_| run.shoots == Shoots::IfOpen);
            let free = screen.filter(|s| s.frees(self.squad.at[s.who], foes));
            run.drops_to = free.map(|s| s.who);
            if asked.or(run.drops_to).is_some() {
                *choice = if run.leaps {
                    Choice::Jump
                } else {
                    Choice::Floor
                };
                self.throw = None;
            }
        }
        let gives = run.gives();
        if gives {
            self.wind_up(who);
        }
        let wait = PASS_OPEN - self.throw.as_ref().map_or(0.0, |t| t.since);
        let hand = self.squad.shown[self.holder];
        self.squad.meet(who, hand, wait, PASS, gives);
        if let (true, Some(leg)) = (gives, &self.squad.legs[who]) {
            self.feet[who].time_again(leg);
        }
        if self.release().is_none() {
            return;
        }
        self.pass(who, if runs_in { MOST_STEPS } else { self.paces }, runs_in);
        let running = self.running.as_mut().expect("上で見た");
        running.support = None;
        if !runs_in {
            let cast = running.cast.clone();
            self.start(&cast, shoots).expect("今の並びでした動き");
            self.running.as_mut().expect("始めた").again = again.saturating_add(1);
        }
    }

    /// 打つ人が打てないときに受ける人を決める。ボールの流れる先の隣のバックが、続いて走り込む。
    /// 先に誰もいないか、まだ前にいて走り込めなければ、誰も走り込まない。
    fn follow(&mut self, foes: &[Point; PEOPLE]) -> Option<usize> {
        let [on, back] = self.beside(None);
        let who = on.or(back)?;
        // 近くにつかれた人が離してから走り込むのを、打つ人は待てない。
        if on.is_some() && self.is_back(who) && self.marker(who, foes).is_none() {
            let leg = self.run_in(who, 0.0, foes);
            self.rush(who, leg);
        }
        self.running.as_mut()?.support = Some(who);
        Some(who)
    }

    /// 受ける人が、どの速さでどこへ向かうか。走り込む人は、走ってきた勢いのまま。
    /// ほかの人は、次に出す人の方へ体を向けながら歩く。次が決まっていなければ、その場で受ける。
    fn approach(&mut self) {
        let leg = self.squad.legs[self.holder].as_ref();
        // ほとんど走らずに着いても、歩く速さでは進む。
        let running = leg.map(|leg| {
            let speed = leg.pace().max(WALK);
            leg.receiving().then_some((speed, leg.dir))
        });
        let steps = match &mut self.carry {
            Some(Carry::ToShoot(run)) => {
                if let Some(leg) = leg {
                    run.v = leg.dir.map(|d| d * leg.pace());
                }
                return;
            }
            Some(Carry::ToPass(walk)) if walk.pace.is_none() => walk.steps,
            _ => return,
        };
        let pace = running.unwrap_or_else(|| {
            let step = self.running.as_ref().and_then(|r| r.steps.get(r.next));
            let to = match step {
                Some(step) if step.from == self.holder => Some(step.to),
                Some(step) => self.neighbour(Some(step.from)),
                None if self.circulating => self.neighbour(None),
                None => None,
            };
            let to = to.filter(|_| steps > 0)?;
            let there = self.squad.legs[to]
                .as_ref()
                .map_or(self.squad.at[to], |l| l.to);
            Some((WALK, heading(self.squad.at[self.holder], there)))
        });
        if let Some(Carry::ToPass(walk)) = &mut self.carry {
            walk.pace = Some(pace.unwrap_or((0.0, [0.0; 2])));
        }
    }

    /// 6 人の行き先。ポストは守りの間で、ほかの人は並びの所。
    fn places(
        &self,
        homes: &[Point; PEOPLE],
        foes: &[Point; PEOPLE],
        marks: Option<&[usize; PEOPLE]>,
    ) -> [Point; PEOPLE] {
        std::array::from_fn(|w| match marks {
            Some(marks) if is_pivot(homes[w]) => {
                // 自分を見る人は、こちらに合わせて動くので数えない。数えると、2 人で一緒にずれ続ける。
                let rest = (0..PEOPLE).filter(|f| marks[*f] != w).map(|f| foes[f][0]);
                amid(self.squad.at[w], homes[w], rest)
            }
            _ => homes[w],
        })
    }

    /// 道をふさぐ人を進める。いれば、その人。
    fn block_way(
        &mut self,
        dt: f64,
        foes: &[Point; PEOPLE],
        marks: Option<&[usize; PEOPLE]>,
    ) -> Option<usize> {
        let screen = self.screen.as_ref()?;
        let (who, to) = (screen.who, screen.shooter);
        if self.holder == who && self.flying.is_none() {
            // 動きの始めのパスより前に持っているだけなら、出した後でふさぐ。
            self.screen
                .take_if(|_| self.running.as_ref().is_none_or(|r| r.next > 0));
            return None;
        }
        let shooter = match &self.carry {
            Some(Carry::ToShoot(run)) => {
                let asked = self.feed.is_some_and(|by| by != to)
                    && (run.since.is_some() || screen.touches(self.squad.at[who], foes));
                if asked || run.gives() || run.drops_to.is_some() {
                    Shooter::Leaves
                } else {
                    Shooter::Holds
                }
            }
            _ if self.shot.as_ref().is_some_and(|s| s.t < s.release) => Shooter::Holds,
            _ if self.leap().is_some() => Shooter::Leaves,
            _ if self.rushing() == Some(to) => Shooter::Runs(self.squad.left(to)),
            _ => Shooter::Waits,
        };
        let marker = marks.and_then(|marks| marks.iter().position(|m| *m == to));
        let foe = marker.or_else(|| within(self.squad.at[to], foes, f64::INFINITY));
        let body = self.squad.at[to];
        let at = &mut self.squad.at[who];
        let room = between(*at, body).min(BODY);
        let screen = self.screen.as_mut()?;
        screen.step(dt, at, self.v[who], shooter, foe?, foes);
        *at = apart(*at, body, room);
        if let Some(Carry::ToShoot(run)) = &mut self.carry
            && let Some(gate) = screen.gate(*at, foes)
        {
            // 離れた後も、最後の所を残す。消すと、途中でポストへ出すのに切り替えたとき、受けて打てることが減る。
            run.gate = Some(gate);
        }
        Some(who)
    }

    /// 歩いている人を進める。ボールを持たない人は自分の所へ戻り、ポストは行き先へ歩く。
    fn walk(&mut self, dt: f64, foes: &[Point; PEOPLE], marks: Option<&[usize; PEOPLE]>) {
        let shaking = self.shake(dt, foes);
        let screening = self.block_way(dt, foes, marks);
        let stays = [
            screening,
            self.jump_pass.as_ref().map(|pass| pass.by),
            Some(self.holder),
            self.rushing(),
            shaking,
            self.squad.dragged,
        ];
        let homes = self.squad.goals();
        for (w, to) in self.places(&homes, foes, marks).into_iter().enumerate() {
            if self.squad.legs[w].is_none() && !stays.contains(&Some(w)) {
                let at = &mut self.squad.at[w];
                let (dir, long) = (heading(*at, to), between(*at, to));
                // ゴールエリアの丸い所を、まっすぐ横切らない。
                let least = nearest_to_goal(*at, to);
                // 打ちに行って出した人は、走っていた勢いを止めてから戻る。
                let v = self.v[w];
                // ポストまで緩めながら着かせると、守りの間が動くたびに遅れてつく。
                if is_pivot(homes[w]) {
                    let speed = WALK.min(long / dt);
                    *at = ahead(*at, slowed(v, dir.map(|d| d * speed), dt), dt);
                } else {
                    let top = RETURN.top.min(long / dt);
                    let mut rush = Rush::going(v);
                    rush.on(at, dir, long, Pace { top, ..RETURN }, dt);
                }
                *at = outside(*at, least);
            }
        }
        // 受けた人がもう打っていても、出した人は、着地して止まるまで動く。
        if let Some(pass) = &mut self.jump_pass {
            let released = pass.step(dt, &mut self.squad.at[pass.by], foes);
            self.jump_pass.take_if(|pass| pass.over());
            if let Some(to) = released {
                self.feed_to(to);
                return;
            }
        }
        if let Some(shot) = &mut self.shot {
            shot.glide(dt, &mut self.squad.at[self.holder], foes);
            return;
        }
        if let Some(hold) = &mut self.hold {
            hold.step(dt, &mut self.squad.at[self.holder]);
            return;
        }
        if self.squad.legs[self.holder].is_some() {
            return;
        }
        let at = &mut self.squad.at[self.holder];
        let v = self.v[self.holder];
        let caught = self.flying.is_none();
        match &mut self.carry {
            // 6m ラインの前の人は、受けてから動き出す。
            Some(Carry::ToShoot(run)) if run.pivot && !caught => run.v = v,
            Some(Carry::ToPass(walk)) => walk.on(dt, at, v, caught, foes),
            Some(Carry::ToShoot(run)) => {
                let feet = &self.feet[self.holder];
                if let Some(shot) = run.on(dt, at, caught, foes, feet, self.aim) {
                    let drops_to = run.drops_to;
                    (self.carry, self.throw) = (None, None);
                    let asked = self.feed.take().filter(|to| *to != self.holder);
                    match asked.or(drops_to) {
                        None => self.shot = Some(shot),
                        Some(to) if shot.landing.is_some() => {
                            self.jump_pass = Some(JumpPass {
                                by: self.holder,
                                to,
                                shot,
                                asked: asked.is_some(),
                            });
                        }
                        Some(to) => self.feed_to(to),
                    }
                }
            }
            None => {}
        }
    }

    /// 決まった動きでは、受ける人が着く所へまっすぐ飛ばす。着くのと同じ頃に届くように放している。
    fn fly(&mut self, dt: f64) {
        let Some(ball) = self.flying else { return };
        let started = self.running.as_ref().is_some_and(|r| r.next > 0);
        let leg = self.squad.legs[self.holder].as_ref().filter(|_| started);
        let goal = leg.map_or(self.squad.shown[self.holder], |leg| leg.to);
        let gone = PASS * dt / between(ball, goal);
        self.flying = (gone < 1.0).then(|| mix(ball, goal, gone));
    }

    fn leave_prints(&mut self) {
        if self.shot.is_some() || self.hold.is_some() || self.feeding() {
            return;
        }
        match &self.carry {
            None => self.prints.clear(),
            Some(Carry::ToShoot(run)) => self.prints.clone_from(&run.marks),
            Some(Carry::ToPass(walk)) => {
                if let (Some((from, _)), Some((speed, dir))) = (walk.caught, walk.pace) {
                    let gone = between(from, self.squad.at[self.holder]);
                    let marks = (1..=MOST_STEPS).map(|n| f64::from(n) * stride(speed));
                    let reached = marks.filter(|m| speed > 0.0 && gone > *m - 0.01);
                    self.prints = reached.map(|m| ahead(from, dir, m)).collect();
                }
            }
        }
    }
}

impl Walk {
    /// 決めた歩数を進み終えるまでの秒数。受ける前なら、受けてから。
    fn left(&self) -> f64 {
        match self.pace {
            Some((speed, _)) if speed > 0.0 => {
                self.caught.map_or(self.long(speed), |(_, left)| left) / speed
            }
            _ => 0.0,
        }
    }

    /// 決めた歩数で進む長さ（m）。
    fn long(&self, speed: f64) -> f64 {
        f64::from(self.steps) * stride(speed)
    }

    /// 決めた歩数だけ、受けたときの速さのまま進む。戻る途中で出された人は、その勢い `v` を先に止める。
    fn on(&mut self, dt: f64, at: &mut Point, v: Point, caught: bool, foes: &[Point; PEOPLE]) {
        let Some((speed, dir)) = self.pace else {
            return;
        };
        let goes = dir.map(|d| d * speed);
        let slows = slowed(v, goes, dt);
        if self.caught.is_none() && between(slows, goes) > 1e-6 {
            *at = ahead(*at, slows, dt);
            return;
        }
        if caught && self.caught.is_none() {
            self.caught = Some((*at, self.long(speed)));
        }
        let left = self.caught.map_or(f64::INFINITY, |(_, left)| left);
        if speed == 0.0 || left == 0.0 {
            return;
        }
        let m = (speed * dt).min(left);
        let to = ahead(*at, dir, m);
        // 守る人にぶつかる手前と、6m ラインの手前では、歩数が残っていても止まる。
        let near = nearest(to, foes);
        let blocked = (near < GUARD && near < nearest(*at, foes)) || out(to) < GOAL_AREA;
        if !blocked {
            *at = to;
        }
        if let Some((_, left)) = &mut self.caught {
            *left = if blocked { 0.0 } else { *left - m };
        }
    }
}

impl RunUp {
    fn gives(&self) -> bool {
        matches!(self.decided, Some((Choice::Give, _)))
    }

    /// 決めてから、足が着いて踏み切る（床からなら、放す）までの、残りの秒数。過ぎてから投げ方を替えると、足が合わない。
    fn left_to_let_go(&self) -> f64 {
        let wait = if self.leaps {
            jump::PLANT_TO_TAKEOFF
        } else {
            FRONT_FOOT
        };
        let since = self.since.unwrap_or(0.0);
        self.decided.map_or(0.0, |(_, at)| at + wait - since)
    }

    /// 受けた勢いのままゴールへ走り、次に踏み切る足が着くまで待てなくなったら打つ。
    /// あまり進まず、守りが離れているうちなら床から、ほかは、踏み切る足が着いたときに跳んで打つ。
    fn on(
        &mut self,
        dt: f64,
        at: &mut Point,
        caught: bool,
        foes: &[Point; PEOPLE],
        feet: &Feet,
        aim: Aim,
    ) -> Option<Shot> {
        let p = *at;
        let pace = length(self.v);
        let faster = |wait: f64| RUN_IN.min(pace + SPEED_UP * wait);
        let speed = faster(dt);
        if caught {
            self.since = Some(self.since.unwrap_or(0.0) + dt);
        }
        let next = ahead(p, self.v, dt);
        // 6m ラインの前では、足が線を踏まない所まで。
        let line = if self.pivot {
            out(p).min(GOAL_AREA + CLEAR)
        } else {
            GOAL_AREA
        };
        // 道をふさぐ人より奥では、ふさがれていた守りの手が、また届く。
        let beside = self.gate.map_or(0.0, out);
        if let Some(since) = self.since {
            let near = nearest(p, foes);
            // 受けたときに宙にいれば、初めに着く足は 1 歩に数えない（7:3）。
            if feet.landed.is_some() && since > IN_AIR - beat(pace) {
                self.marks.push(p);
            }
            let now = (p, *foes, dt);
            let (from, was, passed) = self.was.replace(now).unwrap_or(now);
            let closing = (nearest(from, &was) - near) / passed;
            let used_up = self.marks.len() + 2 > usize::from(self.steps);
            // 走り出したばかりなら、まだ速くなる。
            let ran = pace / SPEED_UP;
            let gone = |wait: f64| rushed(SPEED_UP, ran + wait) - rushed(SPEED_UP, ran);
            let later = |wait: f64| ahead(p, heading([0.0; 2], self.v), gone(wait));
            // あと何歩か待つと、打てなくなるか。
            let last = |steps: f64| {
                let wait = steps * beat(pace);
                let closer = (closing.max(0.0) - pace) * wait + gone(wait);
                let caught_up = near - closer < REACH;
                let over = out(later(wait + jump::PLANT_TO_TAKEOFF)) < line.max(beside);
                caught_up || used_up || over
            };
            if self.decided.is_none() {
                let gathered = since >= GATHER - jump::PLANT_TO_TAKEOFF;
                let stays = self.ran < FLOOR_RUN && near > FLOOR_AWAY && !self.pivot;
                let jumps = gathered && feet.can_take_off(stays) && last(2.0);
                let throws = since >= FLOOR_THROW - FRONT_FOOT && stays && last(1.0);
                if jumps || throws {
                    // 放すときまで、守る人は今の速さのまま進むと見る。
                    let then = |wait: f64| -> [Point; PEOPLE] {
                        std::array::from_fn(|w| mix(was[w], foes[w], 1.0 + wait / passed))
                    };
                    let (choice, wait) = if jumps {
                        (Choice::Jump, jump::PLANT_TO_TAKEOFF)
                    } else {
                        (Choice::Floor, FRONT_FOOT)
                    };
                    let from = later(wait);
                    // 一番低い狙いで見る。選んだ狙いで見ると、狙いを選べると示した後で、選び直すと打たずに出すことになる。
                    let shot = self.shoot(
                        jumps,
                        from,
                        faster(wait),
                        &then(wait),
                        Aim::FarLow,
                        feet.hand,
                    );
                    let body = ahead(from, shot.v, shot.release);
                    let hides = |foe: &Point| {
                        let over = between(body, *foe) >= REACH
                            && shot.clears_hands(*foe)
                            && out(body) <= FAR;
                        shaded(body, *foe) && !over
                    };
                    let gives = match self.shoots {
                        Shoots::Always => false,
                        Shoots::IfOpen => then(wait + shot.release).iter().any(hides),
                        Shoots::Never => true,
                    };
                    self.leaps = jumps;
                    self.decided = Some((if gives { Choice::Give } else { choice }, since));
                }
            }
            match self.decided {
                Some((Choice::Jump, at)) if since >= at + jump::PLANT_TO_TAKEOFF => {
                    return Some(self.shoot(true, p, pace, foes, aim, feet.hand));
                }
                Some((Choice::Floor, at)) if since >= at + FRONT_FOOT => {
                    return Some(self.shoot(false, p, pace, foes, aim, feet.hand));
                }
                _ => {}
            }
            if caught {
                self.ran += pace * dt;
            }
        }
        let to = self.heads(p);
        self.v = clear(p, self.v, to, between(p, to), foes).map(|d| d * speed);
        if out(next) >= line {
            *at = next;
        }
        None
    }

    /// 走って向かう所。
    fn heads(&self, p: Point) -> Point {
        let gate = self.gate.filter(|gate| out(*gate) < out(p));
        gate.unwrap_or([0.0; 2])
    }

    /// `pace` で走ってきた人が、`p` で踏み切って（床からなら、踏み込んで）打つ。
    fn shoot(
        &self,
        jumps: bool,
        p: Point,
        pace: f64,
        foes: &[Point; PEOPLE],
        aim: Aim,
        hand: Side,
    ) -> Shot {
        let v = if jumps {
            // 跳んだ後は曲がれず、向かう所を越えて流れる。
            clear(p, self.v, self.heads(p), f64::INFINITY, foes).map(|d| d * KEPT * pace)
        } else {
            self.v
        };
        Shot::new(p, v, jumps, aim, hand)
    }
}

impl Shot {
    fn new(from: Point, v: Point, jumps: bool, aim: Aim, hand: Side) -> Self {
        let far = if from[0] > 0.0 { -1.0 } else { 1.0 };
        let lob = aim == Aim::Lob;
        let aim = aim.on_line(far);
        let (release, landing, halt, [front, aside, high]) = if jumps {
            let landing = jump::TAKEOFF_TO_LANDING;
            let release = jump::TAKEOFF_TO_RELEASE;
            (release, Some(landing), landing + JUMP_HALT, HAND_JUMPING)
        } else {
            (0.0, None, FLOOR_HALT, HAND_STANDING)
        };
        let to = [aim[0], aim[1]];
        let body = ahead(from, v, release);
        // ここの座標は、コートを鏡に映した向きなので、前から右へは反時計回り。
        let way = heading(body, to);
        let right = [-way[1], way[0]];
        let hand = ahead(ahead(body, way, front), right, hand.sign() * aside);
        let long = between(hand, to);
        let flight = if lob {
            // 始めの向きが `LOFT` になる時間。落ちる分は、上げた分と、放す所と狙う所の高さの差を足したもの。
            let falls = long * LOFT.to_radians().tan() + high - aim[2];
            (2.0 * falls / GRAVITY).sqrt()
        } else {
            long / SHOT
        };
        Shot {
            t: 0.0,
            v,
            far,
            from: [hand[0], hand[1], high],
            aim,
            lob,
            release,
            landing,
            arrives: release + flight,
            halt,
            block: None,
            off: None,
            ended: None,
        }
    }

    /// 打った人を進める。跳んでいる間は同じ速さで、着地してから（床からなら、放してから）だんだん止まる。
    pub fn glide(&mut self, dt: f64, at: &mut Point, foes: &[Point; PEOPLE]) {
        self.t += dt;
        let from = self.landing.unwrap_or(0.0);
        let slow = 1.0 - ((self.t - from) / (self.halt - from)).clamp(0.0, 1.0);
        if self.landing.is_none() {
            self.v = clear(*at, self.v, [0.0; 2], f64::INFINITY, foes).map(|d| d * length(self.v));
        }
        let next = ahead(*at, self.v, dt * slow);
        if self.landing.is_some() || out(next) >= GOAL_AREA {
            *at = next;
        }
    }

    pub fn stopped(&self) -> bool {
        self.t >= self.halt
    }

    /// 守り `foe` の横を通るときのボールが、立って上げた手を越えるか。
    fn clears_hands(&self, foe: Point) -> bool {
        let ([x, y, _], [to, line, _]) = (self.from, self.aim);
        let far = dot(heading([x, y], [to, line]), [foe[0] - x, foe[1] - y]);
        self.ball(self.release + far / SHOT)[2] - BALL_RADIUS >= RAISED
    }

    /// 放してからのボールの所。
    pub fn ball(&self, t: f64) -> Point3 {
        match &self.off {
            Some(off) if t > off.met.at => off.met.path.at(t - off.met.at),
            _ => {
                let gone = (t - self.release) / self.flight();
                fly(self.from, self.aim, self.flight(), gone.clamp(0.0, 1.0))
            }
        }
    }

    /// 放してから、ゴールラインに着くまで（秒）。
    pub fn flight(&self) -> f64 {
        self.arrives - self.release
    }

    /// ゴールラインから `y` の所を通るのは、飛ぶ時間のどれだけが過ぎたときか（0〜1）。
    pub fn gone(&self, y: f64) -> f64 {
        (self.from[1] - y) / self.from[1]
    }

    /// 山なりに上がったのを、キーパーが見分けた後か。
    pub fn lobbed(&self) -> bool {
        self.lob && self.off.is_none() && self.t >= Cue::Release.start(self.release, 0.0)
    }

    /// ふつうの速さで `to` へ打ったときの、飛ぶ時間。
    pub fn usual_flight(&self, to: Point3) -> f64 {
        between([self.from[0], self.from[1]], [to[0], to[1]]) / SHOT
    }

    /// 山なりのボールが、`high` の高さまで下りてくる時刻。
    pub fn comes_down(&self, high: f64) -> f64 {
        let total = self.flight();
        let up = (self.aim[2] - self.from[2]) / total + GRAVITY / 2.0 * total;
        let root = up * up + 2.0 * GRAVITY * (self.from[2] - high);
        self.release + (up + root.max(0.0).sqrt()) / GRAVITY
    }

    /// 着地するまでの残り（秒）。
    pub fn airborne(&self) -> f64 {
        (self.landing.unwrap_or(0.0) - self.t).max(0.0)
    }

    /// 今、踏み切ったところか。
    pub fn just_left(&self) -> bool {
        self.t == 0.0 && self.landing.is_some()
    }

    /// この `dt` 秒の間で、ボールが飛んでいた始めと終わり。飛んでいなければ、終わりが始めより前になる。
    pub fn flew(&self, dt: f64) -> [f64; 2] {
        [(self.t - dt).max(self.release), self.t.min(self.arrives)]
    }

    /// 守りに当たったか、何にも当たらずにゴールラインまで来たなら、終わる。
    pub fn end(&mut self) {
        if self.ended.is_some() {
            return;
        }
        let how = if self.aim[0].abs() > HALF_GOAL {
            How::Out
        } else {
            How::Goal
        };
        self.ended = match &self.off {
            Some(off) => off.ended(self.t),
            None => (self.t >= self.arrives).then_some(Ended {
                at: self.arrives,
                point: self.aim,
                how,
            }),
        };
    }
}

/// ポストが向かう所。左右の隣の守り（`foes` は、守りの横）の、真ん中。間に居続けて、どちらも離れられないようにする。
/// 守りがボールの側へ寄れば、間も動くので、一緒に動く。片側に誰もいなければ、並びの所（`home`）。
fn amid(p: Point, home: Point, foes: impl Iterator<Item = f64> + Clone) -> Point {
    let left = foes.clone().filter(|x| *x < p[0]).max_by(f64::total_cmp);
    let right = foes.filter(|x| *x >= p[0]).min_by(f64::total_cmp);
    match (left, right) {
        (Some(left), Some(right)) => to_court([out(home), (left + right) / 2.0]),
        _ => home,
    }
}

/// `p` から見たゴールの中央が、守り `foe` の体の陰になるか。
pub fn shaded(p: Point, foe: Point) -> bool {
    let [front, aside] = from_line(p, foe);
    between(p, foe) < SHADE || front > 0.0 && aside.abs() < SHADE
}

/// 歩くより速く動いていた人の速さ `v` を、`dt` 秒で `to` へ近づける。
fn slowed(v: Point, to: Point, dt: f64) -> Point {
    if length(v) <= WALK + 1e-6 {
        return to;
    }
    toward(v, to, STOP * dt)
}

/// 打つ人が `to` へ向かう向き。`long` より手前に守る人がいれば、その人から BESIDE だけ離れて脇を通る。
fn clear(p: Point, v: Point, to: Point, long: f64, foes: &[Point; PEOPLE]) -> Point {
    let straight = heading(p, to);
    let blocks = |foe: &&Point| {
        let (far, toward) = (between(p, **foe), heading(p, **foe));
        far < long && dot(toward, straight) > 0.5 && far * turn(toward, straight).abs() < BESIDE
    };
    let blocking = foes.iter().filter(blocks);
    let Some(foe) = blocking.min_by(|a, b| between(p, **a).total_cmp(&between(p, **b))) else {
        return straight;
    };
    let to = heading(p, *foe);
    // 走ってきた勢いのある側へよける。止まっていたなら、コートの中央の側へ。
    let side = sign(turn(to, v)).or_else(|| sign(turn(to, [-p[0], 0.0])));
    edge_on(p, (*foe, BESIDE), side.unwrap_or(1.0))
}

/// `p` から `most` より近くにいる、一番近い守り。
fn within(p: Point, foes: &[Point; PEOPLE], most: f64) -> Option<usize> {
    let far = |f: &usize| between(p, foes[*f]);
    let near = (0..PEOPLE).min_by(|a, b| far(a).total_cmp(&far(b)));
    near.filter(|f| far(f) < most)
}

#[cfg(test)]
mod tests {
    use super::super::TICK;
    use super::*;

    /// 走り出したばかりの人は、これから速くなる分も見て、つかまれる前に決める。
    #[test]
    fn a_runner_still_speeding_up_does_not_wait_too_long() {
        let mut run = RunUp {
            steps: 3,
            v: [0.0, -1.8],
            ..RunUp::default()
        };
        let (mut at, mut feet) = ([0.0, 11.8], Feet::of(Side::Right));
        let mut foes = [[20.0, 20.0]; PEOPLE];
        foes[0] = [0.0, 8.3];
        while run.decided.is_none() {
            run.on(TICK, &mut at, true, &foes, &feet, Aim::Wide);
            assert!(nearest(at, &foes) > REACH, "{:?}", run.since);
            feet.tread(run.v, TICK);
        }
    }

    /// 跳べば、立って上げた手を越える。守りが遠ければ、ボールが落ちてきて当たる。床からは、いつも当たる。
    #[test]
    fn only_a_jump_clears_the_raised_hands() {
        let clears = |jumps: bool| {
            let shot = Shot::new([0.0, 8.0], [0.0; 2], jumps, Aim::FarLow, Side::Right);
            [1.0, 1.8, 4.0].map(|far| shot.clears_hands([0.0, 8.0 - far]))
        };
        assert_eq!(clears(true), [true, false, false]);
        assert_eq!(clears(false), [false; 3]);
    }

    /// 前の守りにゴールの中央が隠れていても、上から打てるなら跳んで打ち、手の届く所まで近づくなら出す。
    #[test]
    fn a_hidden_goal_is_shot_at_over_a_guard_out_of_reach() {
        for (from, deep, expected) in [
            (11.8, 7.0, Choice::Jump),
            (11.8, 7.5, Choice::Give),
            // 同じだけ離れていても、ゴールから遠い。
            (13.3, 8.5, Choice::Give),
        ] {
            let mut run = RunUp {
                steps: 3,
                v: [0.0, -RUN_IN],
                shoots: Shoots::IfOpen,
                ..RunUp::default()
            };
            let (mut at, mut feet) = ([0.0, from], Feet::of(Side::Right));
            let mut foes = [[20.0, 20.0]; PEOPLE];
            while run.decided.is_none() {
                // 打つ人とゴールの中央の間に、立ち続ける。
                foes[0] = [at[0] * deep / at[1], deep];
                run.on(TICK, &mut at, true, &foes, &feet, Aim::Wide);
                feet.tread(run.v, TICK);
            }
            let (choice, since) = run.decided.unwrap();
            assert_eq!(
                choice, expected,
                "{from} m から・守り {deep} m: {since} 秒・{at:?}"
            );
        }
    }

    /// 画面の 1 枚の長さが揃わなくても、放すころに守りがどこにいるかを、同じに見る。
    #[test]
    fn uneven_frames_see_the_same_guard() {
        for frames in [[1.0, 1.0], [0.5, 1.5], [1.5, 0.5]] {
            let mut run = RunUp {
                steps: 3,
                v: [0.0, -RUN_IN],
                shoots: Shoots::IfOpen,
                ..RunUp::default()
            };
            let (mut at, mut feet) = ([0.0, 10.0], Feet::of(Side::Right));
            let mut foes = [[20.0, 20.0]; PEOPLE];
            // 放すころに、ちょうどゴールの前を横切る。
            foes[0] = [-2.5, 4.5];
            for dt in frames.into_iter().cycle().map(|part| part * TICK) {
                assert!(run.on(dt, &mut at, true, &foes, &feet, Aim::Wide).is_none());
                if let Some((choice, since)) = run.decided {
                    assert_eq!(choice, Choice::Give, "{frames:?}: {since} 秒・{at:?}");
                    break;
                }
                foes[0][0] += 3.0 * dt;
                feet.tread(run.v, dt);
            }
        }
    }
}
