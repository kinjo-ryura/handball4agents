//! 点の動き: 並びと決まった動きから、両チームの 7 人とボールが、時刻ごとにどこにいるかを計算する。決まりは docs/formation.md。
//!
//! 計算は、攻めているゴールの中央を原点にして、x が守る人の左、y がゴールから離れる向き（m）。
//! 外とは、コートの座標（src/court.rs）でやりとりする。

mod attack;
mod block;
mod defense;
mod feet;
mod hold;
mod jump_pass;
mod keeper;
mod loose;
mod passive;
mod place;
mod referees;
mod restart;
mod screen;
mod squad;
mod stream;

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

use crate::court::{End, GOAL_AREA, HALF_GOAL, LENGTH, WIDTH};
use crate::formation::{self, Formations, PEOPLE};
use crate::gait::jump;
use crate::moves::{CastMove, MOST_STEPS};
use crate::play::{PUT_DOWN, Point3};
use crate::rebound::Line;
use crate::saving::Cue;
use crate::scene::{Id, Person, Team};
use crate::steps::{self, Blocked, Dots, Ending, Forewarning, Foul, Leap, Pass, Shot};
pub use attack::Aim;
use attack::{Attack, How, Shoots};
use block::Block;
use defense::{Defense, Duty};
use jump_pass::JumpPass;
use keeper::Keeper;
use loose::{CLEAR, Chasers, Loose, Then};
use passive::Passive;
use place::{Point, ahead, flip, from_court, heading, is_pivot, mix, on_court, to_court, to_spot};
use referees::Referees;
use restart::{Restart, Stage};
use squad::{Rush, Squad, halted};
pub use stream::Now;

/// パス回しを棒人形で見せる長さ（秒）。駒の画面で、直前の動きを覚えておく長さも同じ。
const KEEP: f64 = 12.0;
/// 動きが終わってから見せる長さ（秒）。
const REST: f64 = 2.0;
/// ここまで計算しても終わらない動きは、そこで切る（秒）。
const LONGEST: f64 = 90.0;
/// 先に計算するときの刻み（秒）。
const TICK: f64 = 1.0 / 60.0;
/// 点の動きに書き出す間隔（秒）。
const EVERY: f64 = 0.04;
/// 点の動きの外まで続いている予告合図を、始めと終わりからどれだけ先まで延ばして書くか（秒）。
const EVER: f64 = 1.0;
/// 持っているボールの、体の中心から前への長さ（m。仮の値）。
const AHEAD_OF_BODY: f64 = 0.35;

/// 図の中の、両チームとボール。
#[derive(Clone)]
pub struct Floor {
    /// 攻めているゴール。
    end: End,
    /// 攻めているチーム。始めは白。
    attacker: Team,
    defense: Defense,
    /// 守りだけの図には無い。
    attack: Option<Attack>,
    /// 守っているチームと、攻めているチームのキーパー。
    keepers: [Keeper; 2],
    /// 守りだけの図には無い。
    referees: Option<Referees>,
    /// 止めに行くキーパーが手を出す側。
    guard: Aim,
    /// シュートが終わるか、守りがつかんで止めてから、次に攻める側の誰かが受けるか拾うまでの間だけある。
    restart: Option<Restart>,
    /// 攻守が入れ替わったら、守っていた側が返す動き（`moves` の番号）。
    answer: Option<usize>,
    /// 打たずに攻め続けると、審判が笛を吹くか。図では吹かない。
    passive: Option<Passive>,
    moves: Vec<CastMove>,
    clock: f64,
    /// 棒人形で見るために覚えておく、これまでの動き。
    seen: VecDeque<Moment>,
}

/// 所は、白が x = 40 を攻めるコートの座標。
#[derive(Clone)]
struct Moment {
    t: f64,
    now: Now,
    /// 白と黒の、背番号の順（1 番はキーパー）。
    people: [[[f64; 2]; PEOPLE + 1]; 2],
    /// 役が替わっても、同じ人は同じ順。
    referees: [[f64; 2]; 2],
    ball: Ball,
    /// ボールを持っている打つ人が、打たずに出すように選ばれている相手。
    feeds: Option<Person>,
    /// 打つ人が、宙からパスを出すために跳んで、まだ着地していないなら。
    jump_pass: Option<Aloft>,
    /// 打つ人をつかんでいる守り。
    holds: Option<Person>,
    /// 道をふさいでいる人と、ふさがれている守り。
    screens: Option<[Person; 2]>,
    /// フリースローを待つ間、その笛を吹いた審判。`referees` の順。
    called: Option<usize>,
    whistled: bool,
    /// パッシブプレーの笛が鳴ったなら、吹いた審判。`referees` の順。
    passive: Option<usize>,
}

impl Moment {
    /// 誰かが持っていて、宙からパスを出した人も着地しているか。点の動きは、ここから始められる。
    fn stands(&self) -> bool {
        matches!(self.ball, Ball::Held(_)) && self.jump_pass.is_none()
    }
}

#[derive(Clone, Copy)]
struct Aloft {
    by: Person,
    /// 図で選ばれて出すか。
    asked: bool,
    release: f64,
    leap: Leap,
    /// 跳んで手を出す人。
    block: Option<Person>,
}

#[derive(Clone)]
enum Ball {
    Held(Person),
    /// 飛んでいるパスと、受ける人。
    Flying(Person),
    /// 踏み切ったとき（床からなら、放したとき）から、入るか、止められるか、外れるまで。
    Shot(Box<Flown>),
    /// 誰も持っていないボールの所。
    Loose(Point3),
    /// 競技が止まっている間に持っている人。
    Dead(Person),
}

#[derive(Clone)]
struct Flown {
    by: Person,
    shot: attack::Shot,
    /// 手を出す所は、`shot` と同じゴールから見た所。
    save: Option<steps::Save>,
    again: Option<steps::Save>,
    /// 跳んで手を出す人。
    block: Option<Person>,
    /// 棒人形で、攻めているゴール。
    end: End,
}

/// 図のボタンや駒でできること。
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Order {
    /// 並びを切り替える。
    Formation { side: Side, name: String },
    /// 並びを順に切り替え続けるかを、逆にする。
    Cycle { side: Side },
    /// パスを回すかを、逆にする。
    Circulate,
    /// パスを回すとき、受けてから進む歩数。
    Paces { steps: u8 },
    /// 次に打つ人が狙う所。
    Aim { to: Aim },
    /// 次に打つ人が、打たずに、攻めの `to` へ出す。跳んで打つところなら、宙から出す。狙う所を選び直すと、やめる。
    Feed { to: String },
    /// 次に止めに行くキーパーが、手を出す側。
    Guard { to: Aim },
    /// 決まった動きをする。`name` に人の当て方（`casts` の名前）を書かなければ、一番早く始められるものにする。`back` なら、守っていた側も、反対のゴールへ同じ動きで返す。
    /// `by` を書けば、そのチームが攻めているときだけする。
    /// `must_shoot` なら、打つ人は、打てないと見ても味方へ出さない。もう走り込んでいる人がいれば、その人が打つ。
    /// `no_shot` なら、後から `must_shoot` の動きを頼むまで、打てても味方へ出し、同じ動きをくり返す。
    Move {
        name: String,
        #[serde(default)]
        back: bool,
        #[serde(default)]
        by: Option<Team>,
        #[serde(default)]
        must_shoot: bool,
        #[serde(default)]
        no_shot: bool,
    },
    /// 攻めの人へパスを出す。
    Pass { to: String },
    /// 攻守を入れ替える。
    Swap,
    /// 並びの所を、`to`（コートの座標）へ引っぱって直す。動いている間は効かない。
    Drag {
        side: Side,
        who: String,
        to: [f64; 2],
    },
    /// 引っぱるのをやめる。
    Drop { side: Side },
    /// すれ違ったら受け渡すかを、逆にする。
    Exchange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Defense,
    Attack,
}

/// 図に描くもの。所はコートの座標。
#[derive(Debug, Serialize)]
pub struct View<'a> {
    /// 攻めているゴールの中央。
    pub goal: [f64; 2],
    pub defense: Six<'a>,
    /// 守りだけの図には無い。
    pub attack: Option<Six<'a>>,
    /// 守りだけの図には無い。
    pub referees: Vec<[f64; 2]>,
    pub ball: Option<[f64; 2]>,
    /// 受けてから足を着いた所。
    pub prints: Vec<[f64; 2]>,
    /// 守る人ごとの、見る相手。
    pub watching: Vec<Watching<'a>>,
    pub circulating: bool,
    pub exchange: bool,
    pub aim: Option<Aim>,
    pub guard: Aim,
}

#[derive(Debug, Serialize)]
pub struct Six<'a> {
    pub formation: &'a str,
    pub cycling: bool,
    /// 左（守る人から見て）から並べた、名前と所。
    pub people: Vec<(&'a str, [f64; 2])>,
    pub keeper: [f64; 2],
    /// 引っぱっている人と、並びに書いた所。
    pub dragged: Option<(&'a str, [f64; 2])>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Watching<'a> {
    pub by: &'a str,
    pub whom: &'a str,
    /// 見る相手がポストか。
    pub pivot: bool,
}

impl Floor {
    /// `teams` は、守りと、あれば攻め。
    pub fn new(teams: Vec<Formations>, moves: Vec<CastMove>) -> Result<Self, String> {
        let mut teams = teams.into_iter();
        let defense = teams.next().ok_or("並びがありません")?;
        let attack = teams.next();
        if let Some(attack) = &attack {
            formation::check_against(&defense, attack)?;
        }
        let attack = attack.map(Attack::new);
        let referees = attack.as_ref().map(|a| Referees::new(&a.squad.shown));
        Ok(Floor {
            end: End::X0,
            attacker: Team::White,
            defense: Defense::new(defense),
            attack,
            referees,
            keepers: [keeper::in_goal([0.0, 1.0]), keeper::behind_attack()].map(Keeper::new),
            guard: Aim::NearHigh,
            restart: None,
            answer: None,
            passive: None,
            moves,
            clock: 0.0,
            seen: VecDeque::new(),
        })
    }

    /// 駒の画面で、`dt` 秒進める。
    pub fn step(&mut self, dt: f64) {
        // 画面の 1 枚目は 0 秒。速さが割り切れなくなる。
        if dt > 0.0 {
            self.advance(dt);
        }
        self.forget(KEEP);
    }

    /// `order` の後の動きを、終わるまで先に計算する。続けて呼ぶと、前の動きの終わりから始まる。
    pub fn foresee(&mut self, order: &Order) -> Result<Dots, String> {
        let limit = self.clock + LONGEST;
        self.seen.clear();
        self.remember(0.0);
        self.order(order)?;
        // 決まった動きは、始める人へ出す人が、ボールを受けた所から見せる。その前のパス回しは捨てる。
        let (mut caught, mut waiting) = (self.clock, true);
        while self.busy(limit) {
            let flew = self.flying();
            self.advance(TICK);
            waiting &= self.attack.as_ref().is_some_and(Attack::waiting);
            if waiting && flew && !self.flying() {
                self.forget(self.clock - caught);
                caught = self.clock;
            }
        }
        let circulating = self.attack_mut()?.circulating;
        let (what, long) = match order {
            Order::Move {
                name, back: true, ..
            } => (format!("{name}の往復"), REST),
            Order::Move { name, .. } => (name.clone(), REST),
            _ if circulating => ("パス回し".into(), KEEP),
            _ => ("並び".into(), REST),
        };
        // シュートの後は、ゴールの前に並んだ所まで。
        let shot = self.seen.iter().any(|m| matches!(m.ball, Ball::Shot(_)));
        self.linger(if shot { EVERY } else { long });
        let name = |squad: &Squad| squad.formation().name.clone();
        let attack = name(&self.attack_mut()?.squad);
        self.recorded(&format!(
            "{what}・{} 対 {attack}",
            name(&self.defense.squad)
        ))
    }

    /// `orders` を、間のパス回しも捨てずに、1 本につなぐ。次の操作は、前の動きのシュートが終わった時にするので、
    /// 攻守が入れ替わっていれば、次の動きは反対のゴールへの攻めになり、上がって並ぶとすぐ始まる。
    pub fn foresee_all(&mut self, orders: &[Order]) -> Result<Dots, String> {
        self.seen.clear();
        self.remember(0.0);
        for order in orders {
            let limit = self.clock + LONGEST;
            self.order(order)?;
            while matches!(order, Order::Move { .. })
                && self.attack.as_ref().is_some_and(Attack::playing)
                && self.clock < limit
            {
                self.advance(TICK);
            }
        }
        let limit = self.clock + LONGEST;
        while self.busy(limit) {
            self.advance(TICK);
        }
        self.linger(EVERY);
        self.recorded("続けた動き")
    }

    /// 落ち着いた後も、`long` 秒と、飛んでいるボールを受け、跳んで打った人が着地するまで進める。`EVERY` より短いと、最後に受けたパスが図に残らない。
    fn linger(&mut self, long: f64) {
        let until = self.clock + long;
        while self.clock < until || self.flying() || self.aloft(self.clock) || self.leaping() {
            self.advance(TICK);
        }
    }

    /// 宙からパスを出すために跳んだ人が、まだ着地していないか。
    fn leaping(&self) -> bool {
        self.seen.back().is_some_and(|m| m.jump_pass.is_some())
    }

    /// 最後に跳んで打った人が、時刻 `t` に、まだ着地していないか。着地した所が図の 1 コマに残るまでを含む。
    fn aloft(&self, t: f64) -> bool {
        let mut last = self.seen.iter().rev();
        let last = last.find_map(|m| match &m.ball {
            Ball::Shot(flown) => Some((m.t - flown.shot.t, flown.shot.landing)),
            _ => None,
        });
        last.is_some_and(|(up, landing)| {
            landing.is_some_and(|long| (up..up + long + EVERY).contains(&t))
        })
    }

    /// 駒の画面での、直前の動き。
    pub fn recent(&self) -> Result<Dots, String> {
        self.recorded("直前の動き")
    }

    /// 図で直した後の並びを、書類の形で。
    pub fn written(&self, side: Side) -> Result<String, String> {
        let squad = match side {
            Side::Defense => &self.defense.squad,
            Side::Attack => &self.attack.as_ref().ok_or(ALONE)?.squad,
        };
        Ok(squad.data.text(&squad.who))
    }

    pub fn order(&mut self, order: &Order) -> Result<(), String> {
        let attacks = matches!(
            order,
            Order::Formation {
                side: Side::Attack,
                ..
            } | Order::Move { .. }
                | Order::Pass { .. }
                | Order::Swap
        );
        // シュートが終わると、始めた動きは消えるので、走り込んでいる間も待つ。
        // 必ず打つなら、持っている人がまだ打つほうへ変えられれば、待たない。踏み切る足が着いた後で変えると、もう見せた足と合わなくなる。
        let must = matches!(order, Order::Move { by, .. }
            if self.shoots(order) == Shoots::Always && by.is_none_or(|by| by == self.attacker));
        let waits = |a: &Attack| match order {
            Order::Move { .. } if !must => a.committed(),
            _ => a.leap().is_some() || (must && a.about_to_shoot()),
        };
        let settled = |a: &Attack| a.hold.is_none() && !waits(a);
        while attacks && !self.attack.as_ref().is_none_or(settled) {
            self.advance(TICK);
        }
        // 守っていた側の誰かが受けるまでは、出す相手も、攻守も決まっている。
        if self.restart.is_some() && matches!(order, Order::Pass { .. } | Order::Swap) {
            return Ok(());
        }
        match order {
            // 上で待つ間に、攻守が入れ替わることがある。
            Order::Move { by: Some(by), .. } if *by != self.attacker => {}
            Order::Formation { side, name } => {
                let squad = self.squad_mut(*side)?;
                let formation = squad.formation_named(name)?;
                squad.cycling = false;
                match side {
                    Side::Defense if formation == squad.current => {}
                    Side::Defense => self.defense.squad.go(formation),
                    Side::Attack => self.attack_mut()?.go(formation),
                }
            }
            Order::Cycle { side } => {
                self.squad_mut(*side)?.cycle();
                self.drop_move(*side)?;
            }
            Order::Circulate => {
                let attack = self.attack_mut()?;
                attack.circulating = !attack.circulating;
            }
            Order::Paces { steps } if *steps > MOST_STEPS => {
                return Err(format!("持って進めるのは {MOST_STEPS} 歩までです（7:3）"));
            }
            Order::Paces { steps } => self.attack_mut()?.paces = *steps,
            Order::Aim { to } => {
                let attack = self.attack_mut()?;
                (attack.aim, attack.feed) = (*to, None);
            }
            Order::Feed { to } => {
                let attack = self.attack_mut()?;
                attack.feed = Some(attack.squad.index(to)?);
            }
            Order::Guard {
                to: Aim::Wide | Aim::Lob,
            } => {
                return Err("キーパーが手を出す側は、4 つの隅から選びます".into());
            }
            Order::Guard { to } => self.guard = *to,
            Order::Move {
                must_shoot: true,
                no_shot: true,
                ..
            } => return Err("must_shoot と no_shot は、どちらかだけを書きます".into()),
            Order::Move { name, back, .. } => {
                let shoots = self.shoots(order);
                let must = shoots == Shoots::Always;
                let left = self.passes_left().filter(|_| must);
                let attack = self.attack.as_ref().ok_or(ALONE)?;
                let fits = self.moves.iter().enumerate().filter(|(_, m)| m.is(name));
                let far = |m: &CastMove| must && !attack.can_run(m);
                let late =
                    |m: &CastMove| left.is_some_and(|left| self.passes_for(attack, m) > left);
                let found = fits.min_by_key(|(_, m)| (late(m), far(m), attack.wait_for(m)));
                let (n, found) = found.ok_or_else(|| format!("動き {name} がありません"))?;
                let attack = self.attack.as_mut().ok_or(ALONE)?;
                if must && attack.can_insist() {
                    attack.insist();
                } else {
                    attack.start(found, shoots)?;
                }
                self.answer = back.then_some(n);
            }
            Order::Pass { to } => {
                let attack = self.attack_mut()?;
                attack.pass_to(attack.squad.index(to)?);
            }
            Order::Swap => self.swap()?,
            Order::Drag { side, who, to } => self.drag(*side, who, *to)?,
            Order::Drop { side } => self.squad_mut(*side)?.dragged = None,
            Order::Exchange => self.defense.exchange = !self.defense.exchange,
        }
        Ok(())
    }

    pub fn view(&mut self) -> View<'_> {
        let marks = self.attack.as_ref().map(|a| self.defense.marks(a));
        let end = self.end;
        let mut view = View {
            goal: on_court(end, [0.0; 2]),
            defense: six(end, &self.defense.squad, &self.keepers[0]),
            attack: None,
            referees: self
                .referees
                .iter()
                .flat_map(|r| r.at)
                .map(|p| on_court(end, p))
                .collect(),
            ball: None,
            prints: vec![],
            watching: vec![],
            circulating: false,
            exchange: self.defense.exchange,
            aim: self.attack.as_ref().map(|a| a.aim),
            guard: self.guard,
        };
        if let (Some(attack), Some(marks)) = (&self.attack, marks) {
            let squad = &attack.squad;
            view.attack = Some(six(end, squad, &self.keepers[1]));
            view.ball = Some(on_court(end, self.ball(attack)));
            view.prints = attack.prints.iter().map(|p| on_court(end, *p)).collect();
            view.watching = marks
                .iter()
                .zip(&self.defense.squad.who)
                .map(|(m, by)| Watching {
                    by,
                    whom: &squad.who[*m],
                    pivot: is_pivot(squad.at[*m]),
                })
                .collect();
            view.circulating = attack.circulating;
        }
        view
    }

    /// 守りは、攻めが動いた後の所を見て寄る。
    fn advance(&mut self, dt: f64) {
        let mut v = [[0.0; 2]; PEOPLE];
        let (passed, hurried) = (self.passing(), self.hurries());
        if let Some(attack) = &mut self.attack {
            let was = attack.squad.shown;
            // 守りが戻る途中か、決まった相手につくだけなら、守りの間は無い。
            let guards = &self.defense.squad;
            let lined = guards.formation().marks.is_none() && !guards.still_crossing();
            let marks = lined.then(|| self.defense.marks(attack));
            let foes = &self.defense.squad.shown;
            match &mut self.restart {
                Some(restart) => restart.step(dt, attack, &mut self.keepers[1], foes),
                None => attack.step(dt, foes, marks.as_ref(), hurried),
            }
            let now = attack.squad.shown;
            v = std::array::from_fn(|w| [0, 1].map(|i| (now[w][i] - was[w][i]) / dt));
            attack.tread(&v, dt);
        }
        self.block(dt);
        if !self.restart.as_ref().is_some_and(Restart::unnoticed) {
            let duty = match (&self.restart, &self.attack) {
                (Some(restart), _) => restart.duty(),
                (None, Some(Attack { hold: Some(h), .. })) => Duty::Hold(h.by),
                _ => Duty::Guard,
            };
            self.defense.step(dt, self.attack.as_ref(), duty);
        } else {
            self.defense.stand();
        }
        self.keep(dt, v);
        self.watch(dt);
        self.seize();
        self.count(dt, passed && !self.passing());
        self.remember(dt);
        if self.passive.as_ref().is_some_and(Passive::called) {
            self.end_passive(v);
        }
        if self.attack.as_ref().is_some_and(Attack::stopped) {
            self.end_hold(v);
        }
        let shot = self.attack.as_ref().and_then(|a| a.shot.as_ref());
        if shot.is_some_and(|s| s.ended.is_some()) {
            self.end_shot(v);
        }
        if self.restart.as_ref().is_some_and(Restart::taken) {
            self.restart = None;
        }
    }

    /// 数えるパスが飛んでいるか。競技が止まっている間に渡すのは、数えない。
    fn passing(&self) -> bool {
        self.flying() || self.restart.as_ref().is_some_and(Restart::thrown)
    }

    /// 今 `order` を頼むと、打つ人が、打つか出すか。
    fn shoots(&self, order: &Order) -> Shoots {
        match order {
            Order::Move { no_shot: true, .. } => Shoots::Never,
            // 予告合図の後は、打てないと見て回し直している間に、通せるパスが尽きる。
            Order::Move { must_shoot, .. } if *must_shoot || self.hurries() => Shoots::Always,
            _ => Shoots::IfOpen,
        }
    }

    /// 予告合図が出ていれば、あと何本のパスを通せるか。
    fn passes_left(&self) -> Option<usize> {
        self.passive.as_ref()?.left().map(usize::from)
    }

    /// 予告合図が出ていて、打つまでに通せるパスが限られているか。
    fn hurries(&self) -> bool {
        self.passes_left().is_some()
    }

    /// 今から `cast` を始めて、打つ人が持つまでの、パスの数。フリースローなども数え、誰へ投げるかが決まるまでは、始める人へ投げるとみなす。
    fn passes_for(&self, attack: &Attack, cast: &CastMove) -> usize {
        let (coming, stopped) = (self.passing(), self.restart.is_some());
        let wait = attack.wait_for(cast).0;
        let wait = wait.max(usize::from(stopped && !coming));
        wait.saturating_add(cast.steps.len() + usize::from(coming))
    }

    /// 今からどの動きを頼んでも、打つ前に、通せるパスが尽きるか。
    fn spent(&self, attack: &Attack) -> bool {
        self.passes_left().is_some_and(|left| {
            let moves = self.moves.iter().map(|m| self.passes_for(attack, m));
            moves.chain(attack.passes_to_shooter()).all(|n| n > left)
        })
    }

    /// 打たずにいる時間と、予告合図の後のパスを数える。
    fn count(&mut self, dt: f64, caught: bool) {
        let (Some(passive), Some(attack)) = (&mut self.passive, &mut self.attack) else {
            return;
        };
        if caught {
            passive.caught();
        }
        if self.restart.is_none() && !attack.squad.still_crossing() {
            passive.wait(dt, attack.idles());
        }
    }

    /// 踏み切る足が着く前に守りの手が届いたら、つかむ。
    fn seize(&mut self) {
        if let Some(attack) = &mut self.attack
            && let Some(by) = attack.reached(&self.defense.squad.shown)
        {
            attack.seize(by, self.defense.squad.rush[by].v);
        }
    }

    /// 打つ人が跳んだら、踏み切る足が着いたときの所から、手を出しに跳ぶ人を決める。
    /// 跳ぶと分かるのは踏み切ったときなので、覚えている動きをさかのぼる。
    fn block(&mut self, dt: f64) {
        let Some(attack) = &self.attack else { return };
        if !attack.leap().is_some_and(attack::Shot::just_left) {
            return;
        }
        let planted = self.clock + dt - jump::PLANT_TO_TAKEOFF;
        let Some(then) = self.seen.iter().rfind(|m| m.t <= planted) else {
            return;
        };
        let was = |attacks: bool, w: usize| {
            let team = if attacks {
                self.attacker
            } else {
                self.attacker.other()
            };
            let people = &then.people[usize::from(team == Team::Black)];
            from_court(shown_end(self.attacker), people[self.number(attacks, w)])
        };
        let foes = std::array::from_fn(|w| was(false, w));
        let Some(by) = block::jumper(was(true, attack.holder), &foes) else {
            return;
        };
        let shooter = attack.squad.shown[attack.holder];
        let block = Block::new(by, self.defense.squad.shown[by], shooter);
        if let Some(shot) = self.attack.as_mut().and_then(Attack::leap_mut) {
            shot.block = Some(block);
        }
    }

    /// 跳んだ守りに、ボールが当たったか。`v` は、攻めの 6 人の勢い。
    fn deflect(&mut self, dt: f64, v: [Point; PEOPLE]) {
        let Some(attack) = &self.attack else { return };
        let Some(shot) = attack.shot.as_ref().filter(|s| s.off.is_none()) else {
            return;
        };
        let Some(met) = shot.block.and_then(|block| block.meet(shot, dt)) else {
            return;
        };
        let chasers = Chasers {
            shooters: &attack.squad.shown,
            rush: momentum(shot, attack.holder, v),
            foes: &self.defense.squad.shown,
            keeper: self.keepers[0],
            support: self.keepers[1],
        };
        let saved = self.keepers[0].stops(&met);
        let off = Loose::new(met, saved, &chasers);
        if let Some(shot) = self.attack.as_mut().and_then(|a| a.shot.as_mut()) {
            shot.off = Some(off);
        }
    }

    /// キーパーを動かす。打つ人が投げ始めるまでは、ボールを追う。
    fn keep(&mut self, dt: f64, v: [Point; PEOPLE]) {
        let Some(attack) = &self.attack else { return };
        if let Some(shot) = attack.shot.as_ref().filter(|shot| shot.lobbed()) {
            self.keepers[0].drop_back(shot, dt);
        } else if self.keepers[0].save.is_none() || attack.shot.is_none() {
            let (ball, foes) = (self.ball(attack), &self.defense.squad.shown);
            let live = self.restart.is_none();
            let holder = live.then(|| (attack.holder, attack.squad.shown[attack.holder]));
            self.keepers[0].guard(ball, holder, foes, dt);
        }
        self.deflect(dt, v);
        let ball = self.attack.as_ref().map(|attack| self.ball(attack));
        if let (Some(ball), Some(shot)) = (ball, self.attack.as_mut().and_then(|a| a.shot.as_mut()))
        {
            self.keepers[0].face(shot, ball, self.guard, dt);
            shot.end();
        }
        if self.restart.is_none() {
            self.keepers[1].go(keeper::behind_attack(), dt);
        }
    }

    /// 審判は、選手が動いた後の所を見て動く。
    fn watch(&mut self, dt: f64) {
        let (Some(attack), Some(referees)) = (&self.attack, &mut self.referees) else {
            return;
        };
        let players: Vec<Point> = attack
            .squad
            .shown
            .iter()
            .chain(&self.defense.squad.shown)
            .copied()
            .chain(self.keepers.map(|keeper| keeper.at))
            .collect();
        referees.step(dt, &attack.squad, self.restart.as_ref(), &players);
    }

    fn ball(&self, attack: &Attack) -> Point {
        self.restart.as_ref().map_or(attack.ball(), |r| r.ball)
    }

    fn attack_mut(&mut self) -> Result<&mut Attack, String> {
        Ok(self.attack.as_mut().ok_or(ALONE)?)
    }

    fn squad_mut(&mut self, side: Side) -> Result<&mut Squad, String> {
        match side {
            Side::Defense => Ok(&mut self.defense.squad),
            Side::Attack => Ok(&mut self.attack_mut()?.squad),
        }
    }

    fn drop_move(&mut self, side: Side) -> Result<(), String> {
        if side == Side::Attack {
            self.attack_mut()?.drop_move();
        }
        Ok(())
    }

    fn flying(&self) -> bool {
        self.attack.as_ref().is_some_and(|a| a.flying.is_some())
    }

    fn busy(&self, limit: f64) -> bool {
        let defense = &self.defense.squad;
        let attack = self.attack.as_ref().is_some_and(Attack::busy);
        let moving = attack || defense.moving() || defense.still_crossing();
        (moving || self.restart.is_some()) && self.clock < limit
    }

    /// 守る人ごとの、攻めのときの人（attack_as）。
    fn becomes(&self) -> Result<[usize; PEOPLE], String> {
        let attack = self.attack.as_ref().ok_or(ALONE)?;
        let squad = &self.defense.squad;
        let names = squad.data.attack_as.as_ref();
        let names = names.ok_or("attack_as がありません")?;
        let mut becomes = [0; PEOPLE];
        for (w, to) in squad.who.iter().zip(&mut becomes) {
            *to = attack.squad.index(&names[w])?;
        }
        Ok(becomes)
    }

    /// 打たずに攻守を入れ替える。ボールは、持つ人を見ていた人が取る。
    fn swap(&mut self) -> Result<(), String> {
        let becomes = self.becomes()?;
        let attack = self.attack.as_mut().ok_or(ALONE)?;
        let marks = self.defense.marks(attack);
        let taker = marks.iter().position(|m| *m == attack.holder);
        let taker = becomes[taker.expect("全員が見られている")];
        let (back, forth) = turned(&self.defense.squad.shown, &attack.squad.shown, becomes);
        let still = [Rush::default(); PEOPLE];
        self.defense.squad.enter(back, still);
        attack.enter(forth, still, taker);
        self.change_ends();
        self.seen.clear();
        Ok(())
    }

    /// つかんで止めたので、笛が鳴り、フリースローから、同じ動きで攻め直す。`v` は、攻めの 6 人の勢い。
    fn end_hold(&mut self, v: [Point; PEOPLE]) {
        let (Some(attack), Some(referees)) = (&mut self.attack, &self.referees) else {
            return;
        };
        let Some(hold) = attack.hold.take() else {
            return;
        };
        let on = attack.holder;
        attack.win_back(v.map(Rush::going), on);
        if let Some(passive) = &mut self.passive {
            passive.fouled();
        }
        self.restart = Some(Restart::free_throw(attack, on, referees));
        if let Some((cast, shoots)) = hold.again {
            let started = attack.start(&cast, shoots);
            started.expect("今の並びでした動き");
        }
    }

    /// シュートが終わったので、次に攻める側がボールを拾いに行く。`v` は、攻めの 6 人の勢い。
    fn end_shot(&mut self, v: [Point; PEOPLE]) {
        let becomes = self.becomes().expect("check_against で確かめた");
        let Some(attack) = &mut self.attack else {
            return;
        };
        let Some(shot) = attack.shot.take() else {
            return;
        };
        let Some(ended) = shot.ended else { return };
        let rush = momentum(&shot, attack.holder, v);
        let ours = &attack.squad.shown;
        let loose = shot.off.filter(|_| matches!(ended.how, How::Block(_)));
        let since = shot.t - ended.at;
        let again = loose.as_ref();
        let again = again.and_then(|loose| Restart::again(loose, since, ours));
        if let Some(restart) = again {
            if let Some(passive) = &mut self.passive {
                if restart.scored() {
                    *passive = Passive::default();
                } else {
                    passive.rebounded(restart.out(), restart.stops());
                }
            }
            match restart.runner {
                Some(who) => attack.win_back(rush, who),
                None => {
                    attack.win_back(rush, attack.holder);
                    self.keepers[1].rush = restart::seen();
                }
            }
            self.restart = Some(restart);
            if let Some(n) = self.answer {
                let started = attack.start(&self.moves[n], Shoots::IfOpen);
                started.expect("今の並びでした動き");
            }
            return;
        }
        self.turn_over(rush, |_, keeper| match &loose {
            Some(loose) => Restart::lost(loose, since, becomes),
            None => Restart::new(ended.how, ended.point, keeper),
        });
    }

    /// パッシブプレーの笛が鳴ったので、持っていた人は止まってボールを落とし、守っていた側がそこから始める。`v` は、攻めの 6 人の勢い。
    fn end_passive(&mut self, v: [Point; PEOPLE]) {
        let Some(attack) = &self.attack else { return };
        let by = attack.holder;
        let mut rush = v.map(Rush::going);
        // 宙から最後のパスを出した人は、着地するまで向きを変えられない。
        if let Some(pass) = &attack.jump_pass {
            rush[pass.by].wait = pass.shot.airborne();
        }
        (rush[by].wait, rush[by].halts) = (PUT_DOWN, true);
        let stops = halted(attack.squad.shown[by], v[by]);
        let ball = ahead(stops, heading(stops, [0.0; 2]), AHEAD_OF_BODY);
        let ball = flip(loose::outside(ball, GOAL_AREA + CLEAR));
        self.turn_over(rush, |six, _| Restart::passive(ball, six));
    }

    /// 攻守が入れ替わる。`rush` は攻めていた 6 人の勢いで、`next` は、新しく攻める 6 人のいる所と、そのキーパーから、始め方を決める。
    fn turn_over(
        &mut self,
        rush: [Rush; PEOPLE],
        next: impl FnOnce(&[Point; PEOPLE], &Keeper) -> Restart,
    ) {
        let becomes = self.becomes().expect("check_against で確かめた");
        let Some(attack) = &mut self.attack else {
            return;
        };
        let (ours, foes) = (&attack.squad.shown, &self.defense.squad.shown);
        let (back, forth) = turned(foes, ours, becomes);
        let running = becomes.map(|a| rush[a].flipped());
        self.defense.squad.enter(back, running);
        let thrower = restart::thrower(&forth);
        attack.line_up(forth, [restart::seen(); PEOPLE], thrower);
        if let Some(n) = self.answer.take() {
            let started = attack.start(&self.moves[n], Shoots::IfOpen);
            started.expect("打った側が、同じ並びからした動き");
        }
        self.change_ends();
        let restart = next(&forth, &self.keepers[1]);
        if let (Some(w), Some(attack)) = (restart.runner, &mut self.attack) {
            attack.hand_to(w);
        }
        self.restart = Some(restart);
        self.keepers[1].rush = restart::seen();
    }

    fn change_ends(&mut self) {
        self.passive = self.passive.as_ref().map(|_| Passive::default());
        self.defense.forget_pairs();
        let [defending, attacking] = self.keepers;
        self.keepers = [attacking.flipped(), defending.flipped()];
        self.referees = self.referees.as_ref().map(Referees::flipped);
        self.end = self.end.other();
        self.attacker = self.attacker.other();
    }

    fn drag(&mut self, side: Side, who: &str, to: [f64; 2]) -> Result<(), String> {
        let [x, y] = from_court(self.end, to);
        let half = WIDTH / 2.0;
        let spot = to_spot([x.clamp(-half, half), y.max(0.0)]);
        let squad = self.squad_mut(side)?;
        let w = squad.index(who)?;
        if squad.dragged != Some(w) {
            if squad.moving() {
                return Ok(());
            }
            squad.dragged = Some(w);
            squad.cycling = false;
            self.drop_move(side)?;
        }
        // 0 を足すのは、書類に -0.0 と書かないため。
        let tenth = |v: f64| (v * 10.0).round() / 10.0 + 0.0;
        let spot = [
            tenth(spot[0].clamp(GOAL_AREA, LENGTH / 2.0)),
            tenth(spot[1]),
        ];
        // 角へ寄せすぎると、丸めた値がコートの外になる。
        if spot[1].abs() - HALF_GOAL > spot[0] {
            return Ok(());
        }
        let squad = self.squad_mut(side)?;
        let whose = squad.who[squad.place[w]].clone();
        squad.formation_mut().spots.insert(whose, spot);
        squad.at[w] = to_court(spot);
        Ok(())
    }

    fn remember(&mut self, dt: f64) {
        self.clock += dt;
        let (Some(attack), Some(referees)) = (&self.attack, &self.referees) else {
            return;
        };
        let end = shown_end(self.attacker);
        let [white, black] = [Team::White, Team::Black].map(|team| {
            let attacks = team == self.attacker;
            let squad = if attacks {
                &attack.squad
            } else {
                &self.defense.squad
            };
            let mut people = [self.keepers[usize::from(attacks)].at; PEOPLE + 1];
            for (w, at) in squad.shown.iter().enumerate() {
                people[self.number(attacks, w)] = *at;
            }
            people.map(|p| on_court(end, p))
        });
        let person = |team: Team, n: usize| Person {
            team,
            id: Id::Player(n as u8 + 1),
        };
        let holder = person(self.attacker, self.number(true, attack.holder));
        let foe = |w: usize| person(self.attacker.other(), self.number(false, w));
        let ball = match (&self.restart, &attack.shot) {
            (Some(r), _) => match r.stage {
                Stage::Loose => {
                    let [x, y] = on_court(end, r.ball);
                    Ball::Loose([x, y, r.high])
                }
                Stage::Kept if r.kept_live() => Ball::Held(person(self.attacker, 0)),
                Stage::Kept => Ball::Dead(person(self.attacker, 0)),
                Stage::Centre | Stage::Stopped | Stage::Carried | Stage::OnSpot => {
                    Ball::Dead(holder)
                }
                Stage::ToCentre(_) | Stage::ToThrower(_) | Stage::Thrown(_) => Ball::Flying(holder),
                Stage::Taken => Ball::Held(holder),
            },
            (None, Some(s)) => {
                let keeper = &self.keepers[0];
                let [missed, save] = [keeper.missed, keeper.save].map(|save| {
                    save.map(|save| steps::Save {
                        by: person(self.attacker.other(), 0),
                        sees: save.sees,
                        after: (save.sees == Cue::Release).then_some(save.start - s.release),
                        reach: save.reach,
                    })
                });
                Ball::Shot(Box::new(Flown {
                    by: holder,
                    shot: s.clone(),
                    save: missed.or(save),
                    again: missed.and(save),
                    block: s.block.map(|block| foe(block.by)),
                    end,
                }))
            }
            (None, None) if attack.flying.is_some() => Ball::Flying(holder),
            (None, None) => Ball::Held(holder),
        };
        let jump_pass = attack.jump_pass.as_ref();
        let jump_pass = jump_pass.map(|pass @ JumpPass { shot, .. }| {
            let takeoff = self.clock - shot.t;
            Aloft {
                by: person(self.attacker, self.number(true, pass.by)),
                asked: pass.asked,
                release: takeoff + shot.release,
                leap: Leap {
                    takeoff,
                    landing: takeoff + shot.landing.expect("跳んだときだけ"),
                },
                block: shot.block.map(|block| foe(block.by)),
            }
        });
        // 着地した所が、図の 1 コマに残るまで。
        let jump_pass = jump_pass.filter(|pass| self.clock < pass.leap.landing + EVERY);
        let awaited = self.restart.as_ref().and_then(Restart::awaited);
        let mut called = awaited.map(|(_, called)| called);
        let passive = self.passive.as_ref();
        let mut stopped = passive
            .filter(|p| p.called())
            .map(|_| referees.nearer(attack.ball()));
        let mut referees = referees.at;
        if self.attacker == Team::Black {
            referees.reverse();
            [called, stopped] = [called, stopped].map(|by| by.map(|n| 1 - n));
        }
        self.seen.push_back(Moment {
            t: self.clock,
            now: Now {
                attacker: self.attacker,
                playing: attack.playing(),
                aiming: attack.aiming().then(|| self.number(true, attack.holder)),
                committed: attack.hold.is_none() && attack.committed(),
                shooting: attack.shooting(),
                passes_left: passive.and_then(Passive::left),
                spent: self.spent(attack),
            },
            people: [white, black],
            referees: referees.map(|p| on_court(end, p)),
            ball,
            feeds: attack
                .feeds()
                .map(|to| person(self.attacker, self.number(true, to))),
            jump_pass,
            holds: attack.hold.as_ref().map(|hold| foe(hold.by)),
            screens: attack.screen.as_ref().and_then(|screen| {
                let by = person(self.attacker, self.number(true, screen.who));
                Some([by, foe(screen.blocks()?)])
            }),
            called,
            whistled: self.restart.as_ref().is_some_and(Restart::whistled),
            passive: stopped,
        });
    }

    /// 棒人形のプレーでの背番号より 1 小さい数。攻守が入れ替わっても、同じ人は同じ番号。
    fn number(&self, attacks: bool, w: usize) -> usize {
        let name = match (&self.attack, attacks) {
            (Some(attack), true) => &attack.squad.who[w],
            _ => {
                let squad = &self.defense.squad;
                let names = squad.data.attack_as.as_ref();
                &names.expect("check_against で確かめた")[&squad.who[w]]
            }
        };
        let place = NAMES.iter().position(|n| n == name);
        place.expect("攻めの名前は 6 つだけ") + 1
    }

    fn forget(&mut self, keep: f64) {
        let last = self.seen.back().map_or(0.0, |m| m.t);
        while self.seen.front().is_some_and(|m| m.t < last - keep) {
            self.seen.pop_front();
        }
    }

    /// 覚えている動きのうち、誰かが持って立っている所から、ボールが飛んでおらず、跳んだ人が着地している所まで。始めに図を開いたときに攻めていたのが白で、x = 40 へ攻める。
    fn recorded(&self, title: &str) -> Result<Dots, String> {
        let nothing = "見る動きがまだ無い";
        let from = self.seen.iter();
        let from = from.clone().position(Moment::stands);
        let from = from.ok_or(nothing)?;
        let to = self.seen.iter();
        let to = to.clone().rposition(|m| {
            let flies = matches!(m.ball, Ball::Flying(_) | Ball::Shot(_));
            !flies && !self.aloft(m.t) && m.jump_pass.is_none()
        });
        let part: Vec<&Moment> = self.seen.range(from..=to.ok_or(nothing)?).collect();
        let (first, last) = (part[0], part[part.len() - 1]);
        let Ball::Held(holder) = first.ball else {
            return Err(nothing.into());
        };
        if part.len() < 2 {
            return Err(nothing.into());
        }
        let ids = [Team::White, Team::Black].map(|team| {
            std::array::from_fn::<_, { PEOPLE + 1 }, _>(|n| Person {
                team,
                id: Id::Player(n as u8 + 1),
            })
        });
        let mut people: BTreeMap<Person, Vec<[f64; 2]>> = BTreeMap::new();
        let mut referees = vec![vec![]; 2];
        let (mut n, mut t) = (0, first.t);
        while t <= last.t {
            while part[n + 1].t < t {
                n += 1;
            }
            let (a, b) = (part[n], part[n + 1]);
            let s = (t - a.t) / (b.t - a.t);
            let at = a.people.iter().flatten().zip(b.people.iter().flatten());
            for (who, (a, b)) in ids.iter().flatten().zip(at) {
                people.entry(*who).or_default().push(on_way(*a, *b, s));
            }
            for (n, path) in referees.iter_mut().enumerate() {
                path.push(on_way(a.referees[n], b.referees[n], s));
            }
            t += EVERY;
        }
        let count = people[&holder].len();
        // 終わりの 1 コマに満たない分に、受けた所や拾った所や笛が入らないように。
        let end = (count - 1) as f64 * EVERY;
        let (mut passes, mut shots, mut fouls) = (passes(&part), shots(&part), fouls(&part));
        while passes.last().is_some_and(|p| p.catch > end) {
            passes.pop();
        }
        if let Some(shot) = shots.last_mut() {
            shot.restart.take_if(|r| r.at > end);
        }
        fouls.retain(|f| f.at <= end);
        let mut forewarnings = forewarnings(&part);
        if let Some(last) = forewarnings.last_mut() {
            last.passive.take_if(|_| last.to > end);
            let passive = last.passive.as_mut();
            passive.and_then(|p| p.restart.take_if(|r| r.at > end));
        }
        let attacks_as = |who: &Person| match who.id {
            Id::Player(n) if n > 1 => Some(NAMES[usize::from(n) - 2]),
            _ => None,
        };
        let names = |attacker: Team| {
            let named = ids.iter().flatten().map(|who| {
                let name = match attacks_as(who) {
                    None => KEEPER,
                    Some(name) if who.team == attacker => name,
                    Some(name) => self.defends_as(name),
                };
                (*who, name.to_string())
            });
            named.collect()
        };
        let left = |name: &str| {
            let attack = self.attack.as_ref();
            attack.is_some_and(|a| a.squad.data.left_handed.contains(name))
        };
        let left_handed = ids.iter().flatten();
        let left_handed = left_handed.filter(|who| attacks_as(who).is_some_and(left));
        Ok(Dots {
            title: title.into(),
            every: EVERY,
            attack: first.now.attacker,
            goal: on_court(shown_end(first.now.attacker), [0.0; 2]),
            holder,
            people,
            referees,
            names: names(first.now.attacker),
            turned_names: names(first.now.attacker.other()),
            left_handed: left_handed.copied().collect(),
            passes,
            shots,
            fouls,
            screens: screens(&part),
            forewarnings,
            before: None,
        })
    }

    /// 攻めの `name` の人の、守るときの名前。
    fn defends_as(&self, name: &str) -> &str {
        let names = self.defense.squad.data.attack_as.iter().flatten();
        let found = names.into_iter().find(|(_, to)| *to == name);
        found.expect("check_against で確かめた").0
    }
}

fn on_way(a: Point, b: Point, s: f64) -> Point {
    mix(a, b, s).map(|v| (v * 1000.0).round() / 1000.0)
}

/// 攻めの人の、背番号の順（2 番から）。
const NAMES: [&str; PEOPLE] = ["LW", "LB", "CB", "RB", "RW", "PV"];
const KEEPER: &str = "GK";

/// 棒人形で、`team` が攻めるゴール。
fn shown_end(team: Team) -> End {
    match team {
        Team::White => End::X40,
        Team::Black => End::X0,
    }
}

/// シュートが終わったときの、攻めの 6 人の勢い。打った人は、着地するまで向きを変えられない。
fn momentum(shot: &attack::Shot, shooter: usize, v: [Point; PEOPLE]) -> [Rush; PEOPLE] {
    let mut rush = v.map(Rush::going);
    rush[shooter].wait = shot.airborne();
    rush
}

/// 攻守が入れ替わった後の、新しい守りと攻めの、今いる所。
fn turned(
    defense: &[Point; PEOPLE],
    attack: &[Point; PEOPLE],
    becomes: [usize; PEOPLE],
) -> ([Point; PEOPLE], [Point; PEOPLE]) {
    let mut forth = [[0.0; 2]; PEOPLE];
    for (shown, a) in defense.iter().zip(becomes) {
        forth[a] = flip(*shown);
    }
    (becomes.map(|a| flip(attack[a])), forth)
}

const ALONE: &str = "攻めの並びがありません";

fn six<'a>(end: End, squad: &'a Squad, keeper: &Keeper) -> Six<'a> {
    let formation = squad.formation();
    let name = |w: usize| squad.who[w].as_str();
    let spots = squad.spots();
    Six {
        formation: &formation.name,
        cycling: squad.cycling,
        people: (0..PEOPLE)
            .map(|w| (name(w), on_court(end, squad.shown[w])))
            .collect(),
        keeper: on_court(end, keeper.at),
        dragged: squad.dragged.map(|w| (name(w), spots[squad.place[w]])),
    }
}

fn screens(part: &[&Moment]) -> Vec<Blocked> {
    let start = part[0].t;
    let runs = part.chunk_by(|a, b| a.screens == b.screens);
    let blocked = runs.filter_map(|run| {
        let [by, on] = run[0].screens?;
        let [from, to] = [run[0], run[run.len() - 1]].map(|m| m.t - start);
        Some(Blocked { by, on, from, to })
    });
    blocked.collect()
}

/// 予告合図が出ている間と、その終わりに笛が鳴ったなら、その後に拾った人と所。
fn forewarnings(part: &[&Moment]) -> Vec<Forewarning> {
    let start = part[0].t;
    let warned = |m: &Moment| m.now.passes_left.is_some();
    let mut next = 0;
    let runs = part.chunk_by(|a, b| warned(a) == warned(b));
    let all = runs.filter_map(|run| {
        let first = next;
        next += run.len();
        let last = run[run.len() - 1];
        if !warned(last) {
            return None;
        }
        let passive = match (last.passive, &last.ball) {
            (Some(referee), Ball::Held(by)) => Some(steps::Passive {
                by: *by,
                referee: Some(referee),
                restart: part[next - 1..]
                    .windows(2)
                    .find_map(|w| picked_up(w, start)),
            }),
            _ => None,
        };
        let goes_on = next == part.len() && passive.is_none();
        Some(Forewarning {
            from: if first == 0 { -EVER } else { run[0].t - start },
            to: last.t - start + if goes_on { EVER } else { 0.0 },
            passive,
        })
    });
    all.collect()
}

/// 続く 2 つの間に、誰も持っていないボールを拾ったなら、その人と所。
fn picked_up(pair: &[&Moment], start: f64) -> Option<steps::Restart> {
    match (&pair[0].ball, &pair[1].ball) {
        (Ball::Loose(point), Ball::Dead(by) | Ball::Held(by)) => Some(steps::Restart {
            by: *by,
            at: pair[1].t - start,
            point: *point,
            whistle: None,
        }),
        _ => None,
    }
}

fn passes(part: &[&Moment]) -> Vec<Pass> {
    let start = part[0].t;
    let mut passes: Vec<Pass> = vec![];
    for w in part.windows(2) {
        let (a, b) = (w[0], w[1]);
        match (&a.ball, &b.ball) {
            (Ball::Held(by) | Ball::Dead(by), Ball::Flying(to)) => {
                let leapt = a.jump_pass.filter(|pass| pass.by == *by);
                passes.push(Pass {
                    by: *by,
                    to: *to,
                    release: leapt.map_or(a.t, |pass| pass.release) - start,
                    catch: f64::INFINITY,
                    leap: leapt.map(|pass| Leap {
                        takeoff: pass.leap.takeoff - start,
                        landing: pass.leap.landing - start,
                    }),
                    block: leapt.and_then(|pass| pass.block),
                });
            }
            (Ball::Flying(was), ball) => {
                let Some(pass) = passes.last_mut() else {
                    continue;
                };
                match ball {
                    // 飛んでいる途中で相手を替えたら、始めからその人へ出したことにする。
                    Ball::Flying(to) if to != was => pass.to = *to,
                    Ball::Flying(_) => {}
                    _ => pass.catch = b.t - start,
                }
            }
            _ => {}
        }
    }
    passes
}

impl Flown {
    /// `takeoff` は、shot の時刻が 0 のとき。
    fn written(&self, takeoff: f64) -> Shot {
        let s = &self.shot;
        let court = |[x, y, z]: Point3| {
            let [x, y] = on_court(self.end, [x, y]);
            [x, y, z]
        };
        let placed = |save: steps::Save| steps::Save {
            reach: court(save.reach),
            ..save
        };
        let (ends, result) = match (&s.off, &s.ended) {
            (Some(Loose { met, .. }), _) => {
                let result = Ending::Touch {
                    by: self.block.expect("跳んだ人に当たった"),
                    point: court(met.path.at(0.0)),
                    with: met.with,
                };
                (met.at, result)
            }
            (None, Some(ended)) => {
                let result = match ended.how {
                    How::Goal => Ending::Goal,
                    How::Out => Ending::Out,
                    How::Save(with) | How::Block(with) => Ending::Touch {
                        by: self.save.expect("止めに行った人に当たった").by,
                        point: court(ended.point),
                        with,
                    },
                };
                (ended.at, result)
            }
            (None, None) => (s.arrives, Ending::Goal),
        };
        let off = s.off.as_ref().map(|loose| {
            let Loose { met, until, then } = loose;
            let bounces = met.path.bounces().take_while(|(t, _)| t < until);
            let how = match then {
                Then::Cross(Line::Goal) => Some(steps::Stop::Goal),
                Then::Cross(Line::OuterGoal) => Some(steps::Stop::OuterGoal),
                Then::Cross(Line::FarGoal) => Some(steps::Stop::FarGoal),
                Then::Cross(Line::FarOuterGoal) => Some(steps::Stop::FarOuterGoal),
                Then::Cross(Line::Side) => Some(steps::Stop::Side),
                Then::Save(with) => Some(steps::Stop::Save(*with)),
                Then::Kept { .. } | Then::Taken { .. } => None,
            };
            let end = how.map(|how| steps::OffEnd {
                at: takeoff + met.at + until,
                point: court(met.path.at(*until)),
                how,
            });
            let floor = |p: Point3| {
                let [x, y, _] = court(p);
                [x, y]
            };
            steps::Off {
                bounces: bounces
                    .map(|(t, p)| (takeoff + met.at + t, floor(p)))
                    .collect(),
                end,
            }
        });
        Shot {
            by: self.by,
            release: takeoff + s.release,
            aim: court(s.aim),
            ends: takeoff + ends,
            result,
            leap: s.landing.map(|landing| Leap {
                takeoff,
                landing: takeoff + landing,
            }),
            save: self.save.map(placed),
            again: self.again.map(placed),
            block: self.block,
            off,
            restart: None,
        }
    }
}

/// つかんで止めて、笛が鳴った所。
fn fouls(part: &[&Moment]) -> Vec<Foul> {
    let start = part[0].t;
    let mut grab = part[0].t;
    let mut fouls = vec![];
    for w in part.windows(2) {
        let [was, now] = [w[0], w[1]];
        if was.holds.is_none() && now.holds.is_some() {
            grab = now.t;
        }
        if let (Some(by), None, Ball::Dead(on)) = (was.holds, now.holds, &now.ball) {
            fouls.push(Foul {
                by,
                on: *on,
                grab: grab - start,
                at: now.t - start,
                referee: now.called,
            });
        }
    }
    fouls
}

/// シュートと、その後に拾った人と所と、笛。
fn shots(part: &[&Moment]) -> Vec<Shot> {
    let start = part[0].t;
    let mut shots: Vec<Shot> = vec![];
    for w in part.windows(2) {
        let (was, now, t) = (&w[0].ball, w[1], w[1].t - start);
        match (was, &now.ball) {
            (was, Ball::Shot(flown)) => {
                // 止めに行ったことと終わり方は、打った後に決まる。
                if matches!(was, Ball::Shot(_)) {
                    shots.pop();
                }
                shots.push(flown.written(t - flown.shot.t));
            }
            // 拾った後に、パッシブプレーの笛で落としたボールを拾うのは、このシュートの続きではない。
            _ => {
                if let Some(shot) = shots.last_mut().filter(|s| s.restart.is_none()) {
                    shot.restart = picked_up(w, start);
                }
            }
        }
        let restart = shots.last_mut().and_then(|s| s.restart.as_mut());
        if let Some(restart) = restart
            && now.whistled
        {
            restart.whistle.get_or_insert(t);
        }
    }
    shots
}

#[cfg(test)]
mod tests {
    use super::loose::Met;
    use super::place::{between, heading};
    use super::*;
    use crate::rebound::{Path, Surface};
    use crate::{moves, play, play_scene};

    fn opened() -> Floor {
        let read = |text| formation::parse(text).unwrap();
        let defense = read(include_str!("../../formations/defense.json"));
        let attack = read(include_str!("../../formations/attack.json"));
        let all = moves::parse(include_str!("../../formations/moves.json")).unwrap();
        let moves = moves::cast_all(&all, &attack).unwrap();
        Floor::new(vec![defense, attack], moves).unwrap()
    }

    /// 中央の人が跳んで打ち、前の守りも跳んだ所まで。
    fn blocking() -> Floor {
        let mut floor = opened();
        let (side, name) = (Side::Defense, "6-0".into());
        floor.foresee(&Order::Formation { side, name }).unwrap();
        floor.foresee(&Order::Circulate).unwrap();
        let name = "すぐ打つ（センター）".into();
        let by = None;
        floor
            .order(&Order::Move {
                name,
                back: false,
                by,
                must_shoot: false,
                no_shot: false,
            })
            .unwrap();
        let limit = floor.clock + LONGEST;
        let released = |floor: &Floor| {
            let shot = floor.attack.as_ref().and_then(|a| a.shot.as_ref());
            shot.is_some_and(|s| s.t >= s.release + TICK)
        };
        while !released(&floor) {
            floor.advance(TICK);
            assert!(floor.clock < limit, "打たない");
        }
        floor
    }

    /// 跳んだ守りの胴に当たったボールが、誰にも触れずに、打った側が守るゴールラインの `x` へ転がった後まで。
    fn rolled_to_the_far_line(x: f64) -> (Floor, Dots) {
        let mut floor = blocking();
        let limit = floor.clock + LONGEST;
        let shot = floor.attack.as_mut().unwrap().shot.as_mut().unwrap();
        assert!(shot.block.is_some() && shot.off.is_none());
        let p = shot.ball(shot.t);
        let [a, b] = heading([p[0], p[1]], [x, LENGTH]);
        let off = [a, b, 0.0];
        let path = Path::new(p, off.map(|o| -24.0 * o), Surface { off, mass: 37.0 });
        let cross = path.cross.unwrap();
        shot.off = Some(Loose {
            met: Met {
                at: shot.t,
                with: crate::scene::BodyPart::Allowed,
                path,
            },
            until: cross.at,
            then: Then::Cross(cross.line),
        });
        while floor.busy(limit) {
            floor.advance(TICK);
        }
        assert!(floor.clock < limit, "並び直さない");
        floor.linger(EVERY);
        let dots = floor.recorded("反対のゴールラインを越える").unwrap();
        (floor, dots)
    }

    /// 守りが `wall` で、打たずにパスを回し続け、パッシブプレーを取られる。
    fn circling(wall: &str) -> Floor {
        let mut floor = opened();
        let (side, name) = (Side::Defense, wall.into());
        floor.order(&Order::Formation { side, name }).unwrap();
        floor.order(&Order::Circulate).unwrap();
        floor.call_passive();
        floor
    }

    /// 裁いて出た、再開のスローと投げるチーム。
    fn restarts(dots: &Dots) -> Vec<[serde_json::Value; 2]> {
        let mut play = play::parse(&dots.play().to_string()).unwrap();
        let events = play_scene::events(&play);
        loop {
            let judged = play_scene::judge_events(&play, events.clone());
            let outcome = judged.unwrap().outcome;
            let outcome = serde_json::to_value(&outcome).unwrap();
            if outcome["status"] == "decided" {
                let rulings = outcome["rulings"].as_array().unwrap().iter();
                let given = rulings.map(|r| ["throw", "team"].map(|k| r["restart"][k].clone()));
                return given.collect();
            }
            let key = outcome["question"]["key"].as_str().unwrap();
            // 笛が鳴った後なので、有利にも、相手のボールにもなっていない。つかんでも、罰則は付けない。
            let (_, asks) = key.split_once('.').unwrap();
            let answer = match asks {
                "gains_advantage" | "loses_ball" | "attack_continues" | "clear_chance" => {
                    false.into()
                }
                "severity" => "none".into(),
                _ => panic!("{outcome}"),
            };
            play.judgments.insert(key.into(), answer);
        }
    }

    /// つかまれて、あと 1 本だけ通せるようになっても、フリースローがその 1 本になるので、もう打てない。
    #[test]
    fn the_free_throw_uses_up_the_last_pass() {
        let mut floor = opened();
        let (side, name) = (Side::Defense, "3-2-1".into());
        floor.order(&Order::Formation { side, name }).unwrap();
        let asked = Order::Move {
            name: "ユーゴ（左バックに預ける）".into(),
            back: false,
            by: None,
            must_shoot: false,
            no_shot: true,
        };
        floor.order(&asked).unwrap();
        floor.call_passive();
        let caught = |floor: &Floor| floor.attack.as_ref().unwrap().hold.is_some();
        while !caught(&floor) {
            assert!(floor.clock < LONGEST, "つかまれない");
            floor.advance(TICK);
        }
        let passive = floor.passive.as_mut().unwrap();
        passive.wait(f64::MAX, true);
        while passive.left() != Some(0) {
            passive.caught();
        }
        while floor.restart.is_none() {
            floor.advance(TICK);
        }
        while floor.restart.is_some() {
            assert_eq!(floor.passes_left(), Some(1));
            assert!(floor.spent(floor.attack.as_ref().unwrap()));
            floor.advance(TICK);
        }
        assert_eq!(floor.passes_left(), Some(0));
        assert!(floor.spent(floor.attack.as_ref().unwrap()));
    }

    /// 跳んでいる守りは、引っぱっても、シュートの当たる所から離れない。ほかの人は、指の下へ来る。
    #[test]
    fn a_jumping_guard_cannot_be_dragged_away() {
        let floor = blocking();
        let shot = floor.attack.as_ref().unwrap().shot.as_ref().unwrap();
        let by = shot.block.unwrap().by;
        for w in 0..PEOPLE {
            let mut floor = floor.clone();
            let was = floor.defense.squad.shown[w];
            let to = [was[0], was[1] + 3.0];
            let who = floor.defense.squad.who[w].clone();
            let (side, to) = (Side::Defense, on_court(floor.end, to));
            floor.order(&Order::Drag { side, who, to }).unwrap();
            floor.step(TICK);
            let squad = &floor.defense.squad;
            assert_eq!(squad.dragged, Some(w));
            let moved = between(was, squad.shown[w]);
            assert_eq!(moved < 0.5, w == by, "{w}: {moved:.1} m");
        }
    }

    /// 打った側が守るゴールラインを越えたら、攻守は入れ替わらず、打った側のキーパーが拾う。
    /// 枠の外なら、ゴールエリアの中から投げる（12:1・12:2）。枠の中なら守っていた側の得点で、打った側がスローオフをする（10:2）。
    #[test]
    fn the_shooting_side_restarts_from_its_own_goal_line() {
        let keeper = Person {
            team: Team::White,
            id: Id::Player(1),
        };
        for (x, how, throw) in [
            (8.5, steps::Stop::FarOuterGoal, "goalkeeper_throw"),
            (-3.0, steps::Stop::FarOuterGoal, "goalkeeper_throw"),
            (0.5, steps::Stop::FarGoal, "throw_off"),
        ] {
            let (floor, dots) = rolled_to_the_far_line(x);
            assert_eq!(floor.attacker, Team::White, "{x}");
            let shot = &dots.shots[0];
            assert_eq!(shot.off.as_ref().unwrap().end.unwrap().how, how, "{x}");
            let restart = shot.restart.as_ref().unwrap();
            assert_eq!(restart.by, keeper, "{x}");
            // 入るまでは、スローオフに並ばず、攻めの並びへ戻る。
            let over = (shot.off.as_ref().unwrap().end.unwrap().at / dots.every) as usize;
            let left = Person {
                team: Team::White,
                id: Id::Player(3),
            };
            let deep = dots.goal[0] - dots.people[&left][over][0];
            assert!(deep < 13.0, "{x}: {deep:.1} m");
            assert_eq!(restart.whistle.is_some(), throw == "throw_off", "{x}");
            let first = dots.passes.iter().find(|p| p.release > restart.at);
            assert_eq!(first.unwrap().by, keeper, "{x}");
            let expected = [[throw.into(), serde_json::json!("white")]];
            assert_eq!(restarts(&dots), expected, "{x}");
            for (who, path) in &dots.people {
                let fast = path.windows(2).map(|w| between(w[0], w[1]) / dots.every);
                let fast = fast.fold(0.0, f64::max);
                assert!(fast < 10.0, "{x}: {who} が {fast:.1} m/秒");
            }
        }
    }

    /// 打たずにパスを回し続けると、どちらのチームも、並んで 20 秒で予告合図が出て、5 本目のパスが通った時に笛が鳴り、相手がそこから投げる。
    /// 裁いても、同じパスで、同じフリースローになる（7:12）。
    #[test]
    fn an_idle_attack_loses_the_ball() {
        for wall in ["6-0", "5-1", "4-2", "3-2-1", "3-3"] {
            let mut floor = circling(wall);
            while floor.clock < 80.0 || floor.restart.is_some() {
                floor.advance(TICK);
            }
            let dots = floor.recorded("打たない").unwrap();
            steps::parse(&serde_json::to_string(&dots).unwrap()).unwrap();
            assert!(dots.shots.is_empty() && dots.fouls.is_empty(), "{wall}");
            let called = &dots.forewarnings;
            assert!(called.len() >= 2, "{wall}: {called:?}");
            for (n, warning) in called.iter().enumerate() {
                let Some(passive) = &warning.passive else {
                    assert_eq!(n + 1, called.len(), "{wall}");
                    continue;
                };
                let (team, other) = if n % 2 == 0 {
                    (Team::White, Team::Black)
                } else {
                    (Team::Black, Team::White)
                };
                assert_eq!(passive.by.team, team, "{wall}");
                let caught = |p: &&Pass| warning.from < p.catch && p.catch <= warning.to;
                let caught: Vec<&Pass> = dots.passes.iter().filter(caught).collect();
                assert_eq!(caught.len(), 5, "{wall}");
                let last = caught[4];
                assert_eq!((last.to, last.catch), (passive.by, warning.to), "{wall}");
                let restart = passive.restart.as_ref().unwrap();
                assert_eq!(restart.by.team, other, "{wall}");
                let late = restart.at - warning.to;
                assert!((0.9..3.0).contains(&late), "{wall}: {late:.1} 秒後に拾う");
                let at = |who: &Person, t: f64| dots.people[who][(t / EVERY) as usize];
                let [x, y, _] = restart.point;
                let rolled = between(at(&passive.by, warning.to), [x, y]);
                assert!(rolled < 1.5, "{wall}: {rolled:.1} m 先に落ちる");
                let next = dots.passes.iter().find(|p| p.release > restart.at).unwrap();
                assert_eq!(next.by, restart.by, "{wall}");
                assert!(between(at(&next.by, next.release), [x, y]) < 1.0, "{wall}");
                assert!(next.release - restart.at < 3.0, "{wall}");
            }
            assert!((19.9..23.0).contains(&called[0].from), "{wall}");
            let lost = called.iter().filter(|w| w.passive.is_some());
            let lost: Vec<f64> = lost.map(|w| w.to).collect();
            assert_eq!(dots.turns(), lost, "{wall}");
            let given = restarts(&dots);
            let teams = ["black", "white"].into_iter().cycle();
            let expected: Vec<[serde_json::Value; 2]> = teams
                .map(|team| ["free_throw".into(), team.into()])
                .take(lost.len())
                .collect();
            assert_eq!(given, expected, "{wall}");
            for (who, path) in &dots.people {
                let fast = path.windows(2).map(|w| between(w[0], w[1]) / dots.every);
                let fast = fast.fold(0.0, f64::max);
                assert!(fast < 10.0, "{wall}: {who} が {fast:.1} m/秒");
            }
        }
    }

    /// 打って終わった次の攻めがパッシブプレーを取られても、落としたボールを拾うのは、前のシュートの続きにならない。
    #[test]
    fn a_lost_ball_after_a_shot_is_not_picked_up_for_the_shot() {
        let mut floor = circling("6-0");
        let ask = serde_json::json!({"do": "move", "name": "すぐ打つ（センター）", "by": "white"});
        let ask: Order = serde_json::from_value(ask).unwrap();
        floor.order(&ask).unwrap();
        while floor.clock < 60.0 || floor.restart.is_some() {
            floor.advance(TICK);
        }
        let dots = floor.recorded("打った後に取られる").unwrap();
        steps::parse(&serde_json::to_string(&dots).unwrap()).unwrap();
        let [shot] = &dots.shots[..] else {
            panic!("{}", dots.shots.len());
        };
        let called = dots.forewarnings.iter().find(|w| w.passive.is_some());
        let called = called.expect("黒が取られる");
        assert_eq!(called.passive.as_ref().unwrap().by.team, Team::Black);
        let picked = shot.restart.as_ref().unwrap();
        assert!(picked.at < called.from, "{picked:?}");
        assert_eq!(dots.turns().len(), 2);
    }

    /// 予告合図の後に、つかまれてフリースローになっても、数えは裁いたものと同じ。
    #[test]
    fn free_throws_after_the_signal_are_counted_as_judged() {
        let (mut fouls, mut called) = (0, 0);
        for wall in ["5-1", "3-2-1", "3-3"] {
            for left in [4, 2, 1] {
                for name in ["ユーゴ（右バックに預ける）", "すぐ打つ（センター）"]
                {
                    let what = format!("{wall}・{left}・{name}");
                    let mut floor = circling(wall);
                    let now = |f: &Floor| f.passive.as_ref().and_then(Passive::left);
                    while now(&floor) != Some(left) {
                        floor.advance(TICK);
                    }
                    let ask: Order = serde_json::from_value(
                        serde_json::json!({"do": "move", "name": name, "by": "white"}),
                    )
                    .unwrap();
                    floor.order(&ask).unwrap();
                    let mut seized = false;
                    while floor.attacker == Team::White || floor.restart.is_some() {
                        floor.advance(TICK);
                        assert!(floor.clock < 90.0, "{what}");
                        let Some(attack) = floor.attack.as_mut().filter(|_| !seized) else {
                            continue;
                        };
                        if attack.aiming() && floor.attacker == Team::White {
                            let foes = &floor.defense.squad.shown;
                            let far = |f: &usize| between(foes[*f], attack.ball());
                            let by = (0..PEOPLE).min_by(|a, b| far(a).total_cmp(&far(b)));
                            let by = by.unwrap();
                            attack.seize(by, [0.0; 2]);
                            seized = true;
                        }
                    }
                    let dots = floor.recorded("予告の後").unwrap();
                    let passives = dots.forewarnings.iter().filter(|w| w.passive.is_some());
                    let passives = passives.count();
                    let given = restarts(&dots);
                    let free = |team: &str| {
                        let same =
                            |r: &&[serde_json::Value; 2]| r[0] == "free_throw" && r[1] == team;
                        given.iter().filter(same).count()
                    };
                    assert_eq!(free("white"), dots.fouls.len(), "{what}: {given:?}");
                    assert_eq!(free("black"), passives, "{what}: {given:?}");
                    assert_eq!(dots.forewarnings.len(), 1, "{what}");
                    (fouls, called) = (fouls + dots.fouls.len(), called + passives);
                }
            }
        }
        assert!(fouls > 3 && called > 3, "{fouls}・{called}");
    }
}
