//! ゴールキーパーが止めに行く動き。点の動き（src/dots）と、足と体の向き（src/steps.rs）が、同じものを使う。

use std::array::from_fn;

use serde::{Deserialize, Serialize};

use crate::blocking;
use crate::gait::{SHOT_SWING, jump};
use crate::play::{Contact, FOOT_LENGTH, Kind, Point3, Side};
use crate::pose::{turn, usual_open};
use crate::scene::{Id, Person, Team};
use crate::touch::{Solo, Touch};

/// 打つ人の、何を見て動き出すか。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Cue {
    /// 腰と胸を開き切るところ。
    #[default]
    Open,
    /// 踏み切る足が着くところ。近くで跳ぶ人には、投げ始めるのを待つと間に合わない。
    Plant,
}

impl Cue {
    pub fn is_open(&self) -> bool {
        *self == Cue::Open
    }

    /// それを見てから、動き出すまで（秒）。踏み切る足を見るのは、跳んで手を出す守りと同じ。
    pub fn after(self) -> f64 {
        match self {
            Cue::Open => AFTER,
            Cue::Plant => blocking::AFTER,
        }
    }

    /// 動き出す時刻。`takeoff` は、跳ぶ人が踏み切る時刻。
    pub fn start(self, release: f64, takeoff: f64) -> f64 {
        match self {
            Cue::Open => start(release),
            Cue::Plant => takeoff - jump::PLANT_TO_TAKEOFF + self.after(),
        }
    }
}

/// 打つ人が腰と胸を開き切るのを見てから、動き出すまで（秒）。
pub const AFTER: f64 = 0.21;
/// 動き出してから、手が伸び切るまで（秒）。
pub const REACH: f64 = 0.49;
/// これより高い球は手で、低い球は脚と手で止める（m。立ったときの腰の高さ）。
const WAIST: f64 = 1.0;

/// 動き出してから、腰が動き始めるまで（秒）。
const PUSHED: f64 = 0.17;

/// 足が床を離れて、着き直すまで。時刻は動き出してからの秒数。
#[derive(Debug)]
pub struct Footfall {
    /// 球の側の足か。
    pub near: bool,
    pub up: f64,
    pub down: f64,
    pub to: Landing,
}

/// 足が着く所。
#[derive(Debug, Clone, Copy)]
pub enum Landing {
    /// 球の側へ踏み出した所。
    Out,
    /// 腰が落ち着く所から、球と反対の側へ、これだけ離れた所（m）。それより近ければ、動かさない。
    Trailing(f64),
    /// 立つときの足の所。
    Under,
}

/// 止め方。時刻は動き出してからの秒数で、手が伸び切るのは、どれも `REACH`。
#[derive(Debug)]
pub struct Form {
    /// 着く順。始めが、踏み出す足。
    pub feet: &'static [Footfall],
    /// 止めた形を解き始める時刻と、そこから構えに戻るまでの長さ。
    pub hold: f64,
    pub rise: f64,
    /// 次へ動ける時刻。
    pub free: f64,
    /// 腰が横へ動く長さ（m）。伸び切るまでと、踏み出した足が着くまで。球が近ければ、これより短い。
    pub shift: [f64; 2],
    /// 踏み出した足が着いたときの、腰から見たその足の真ん中（前、球の側。m）。
    pub out: [f64; 2],
    /// 着いた足のつま先が、胸の向きから外へ開く角度と、かかとを残して上がる角度（度）。
    pub toe_out: f64,
    pub toe_up: f64,
    /// 腰の高さ（身長に対する比）。伸び切ったときと、踏み出した足が着いて落ち着いたとき。
    pub hips: [f64; 2],
    /// 胴の傾き（前、球の側。ラジアン）。手が届かなければ、もっと倒す。
    pub lean: [f64; 2],
    /// 球から遠い手の、腰から見た所（前、球の側、上。m）。上が無ければ、球と同じ高さ。
    pub far_hand: (f64, f64, Option<f64>),
}

/// 踏み出して、立ったまま両手を上げる。押した足は、後から付いてくる。
pub const STEPS: Form = Form {
    feet: &[
        Footfall {
            near: true,
            up: 0.34,
            down: 0.59,
            to: Landing::Out,
        },
        Footfall {
            near: false,
            up: 0.59,
            down: 0.90,
            to: Landing::Under,
        },
    ],
    hold: 0.64,
    rise: 0.25,
    free: 0.64,
    shift: [0.11, 0.23],
    out: [0.0, 0.44],
    toe_out: 0.0,
    toe_up: 0.0,
    hips: [0.41, 0.41],
    lean: [0.02, 0.14],
    far_hand: (0.31, -0.13, None),
};
/// 脚を伸ばして滑り込み、腰を落とす。立つときに、伸ばした足を引き寄せる。
pub const SLIDES: Form = Form {
    feet: &[
        Footfall {
            near: true,
            up: 0.27,
            down: 0.69,
            to: Landing::Out,
        },
        Footfall {
            near: false,
            up: 0.69,
            down: 0.90,
            to: Landing::Trailing(0.61),
        },
        Footfall {
            near: true,
            up: 0.94,
            down: 1.25,
            to: Landing::Under,
        },
    ],
    hold: 0.94,
    rise: 0.50,
    free: 1.44,
    shift: [0.10, 0.37],
    out: [0.38, 0.95],
    toe_out: 30.0,
    toe_up: 40.0,
    hips: [0.36, 0.185],
    lean: [0.07, 0.17],
    far_hand: (0.37, -0.18, Some(0.38)),
};

impl Form {
    /// `reach` へ手を出すときの止め方。
    pub fn of(reach: Point3) -> &'static Form {
        if reach[2] < WAIST { &SLIDES } else { &STEPS }
    }

    /// 最後の足が着く時刻。
    pub fn settled(&self) -> f64 {
        self.feet[self.feet.len() - 1].down
    }

    /// 動き出したときの腰から横へ `foot` の所に足を踏み出すとき、腰が横へ動く長さ。脚を伸ばすのが先で、足りない分だけ腰が動く。
    pub fn shifted(&self, foot: f64) -> f64 {
        (foot - self.out[1]).clamp(0.0, self.shift[1])
    }

    /// 動き出して `t` 秒の腰が、落ち着く所までのどれだけを動いたか（0〜1）。
    pub fn moved(&self, t: f64) -> f64 {
        let on = |from: f64, to: f64| ((t - from) / (to - from)).clamp(0.0, 1.0);
        let share = self.shift[0] / self.shift[1];
        let left = 1.0 - on(REACH, self.feet[0].down);
        share * on(PUSHED, REACH).powi(2) + (1.0 - share) * (1.0 - left * left)
    }

    /// 前へ `speed`（m/秒）で動きながら止めに行く人が、踏み出した足が着いて止まるまでに、前へ進む長さ。
    pub fn glide(&self, speed: f64) -> f64 {
        speed.max(0.0) * self.feet[0].down / 2.0
    }

    /// 動き出して `t` 秒で、そのうちのどれだけを進んだか（0〜1）。
    pub fn glided(&self, t: f64) -> f64 {
        let left = 1.0 - (t / self.feet[0].down).clamp(0.0, 1.0);
        1.0 - left * left
    }

    /// そのときに、進む長さの何倍の速さ（1 秒あたり）で動いているか。
    pub fn gliding(&self, t: f64) -> f64 {
        let down = self.feet[0].down;
        2.0 * (1.0 - (t / down).clamp(0.0, 1.0)) / down
    }
}

/// 打たれるのに構えているときの、体の真ん中から足までの横の長さ（m）。見えている足（src/steps.rs）も、これを使う。
/// 別に書くと、見えている体と、球が当たる体がずれる。
pub const STANCE: f64 = 0.46;
/// 構え切るボールまでの長さと、構え始める長さ（m）。
pub const WITHIN: [f64; 2] = [8.0, 13.0];
/// 踏み出す足は、球が横を通る所までの長さの、何倍の所に着くか。脚が届く所まで（仮の値）。
const BEYOND: f64 = 1.5;
/// 遠い足は、動かす長さがこれより短ければ、着いたままにする（m。仮の値）。
const STAYS: f64 = 0.05;

/// 放す時刻から、キーパーが動き出す時刻。
pub fn start(release: f64) -> f64 {
    usual_open(release - SHOT_SWING, release) + AFTER
}

/// 1 回止めに行く動き。所はコートの座標で、時刻は動き出してからの秒数。
#[derive(Debug, Clone, Copy)]
pub struct Dive {
    /// 動き出すときの、腰の所と胸の向き（度）。
    pub from: [f64; 2],
    pub deg: f64,
    /// 前へ動いていた勢いで、胸の向きへ進む長さ（m）。
    pub glide: f64,
    /// 手を出す所。
    pub reach: Point3,
}

impl Dive {
    /// 胸の左の向き。
    fn left(&self) -> [f64; 2] {
        let (sin, cos) = self.deg.to_radians().sin_cos();
        [-sin, cos]
    }

    /// 手を出す所までの、横の長さ。左が正。
    fn across(&self) -> f64 {
        let left = self.left();
        (self.reach[0] - self.from[0]) * left[0] + (self.reach[1] - self.from[1]) * left[1]
    }

    pub fn form(&self) -> &'static Form {
        Form::of(self.reach)
    }

    /// 踏み出す足。
    pub fn side(&self) -> Side {
        if self.across() > 0.0 {
            Side::Left
        } else {
            Side::Right
        }
    }

    /// 動き出すときの腰から見て、前へ `ahead`、踏み出す側へ `aside` の所。
    fn beside(&self, ahead: f64, aside: f64) -> [f64; 2] {
        let out = turn(self.deg, [ahead, self.side().sign() * aside, 0.0]);
        from_fn(|i| self.from[i] + out[i])
    }

    /// 踏み出した足の真ん中が着く所までの、横の長さ。
    fn foot(&self) -> f64 {
        let form = self.form();
        (BEYOND * self.across().abs()).clamp(STANCE, form.shift[1] + form.out[1])
    }

    /// 踏み出した足が着いて、腰が落ち着く所。
    pub fn rest(&self) -> [f64; 2] {
        self.beside(self.glide, self.form().shifted(self.foot()))
    }

    /// 着く順の、どちらの足か。
    pub fn feet(&self) -> impl Iterator<Item = (Side, &'static Footfall)> {
        let near = self.side();
        let feet = self.form().feet.iter();
        feet.map(move |f| (if f.near { near } else { near.other() }, f))
    }

    /// 着く足の、つま先の所と向き（度）。`stood` と `was` は、離れる前のもので、動かさない足なら、それをそのまま返す。
    /// 立つときの足の所なら無い。
    pub fn lands(&self, to: Landing, (stood, was): ([f64; 2], f64)) -> Option<([f64; 2], f64)> {
        let form = self.form();
        let (middle, deg) = match to {
            Landing::Out => (
                self.beside(self.glide + form.out[0], self.foot()),
                was - self.side().sign() * form.toe_out,
            ),
            Landing::Trailing(off) => {
                let near = self.left().map(|v| -self.side().sign() * v);
                let middle = toe(stood, was + 180.0);
                let aside = (0..2).map(|i| (middle[i] - self.from[i]) * near[i]);
                let left = form.shifted(self.foot()) - off - aside.sum::<f64>();
                let on = turn(self.deg, [self.glide, 0.0, 0.0]);
                let [x, y] = from_fn(|i| left.max(0.0) * near[i] + on[i]);
                if x.hypot(y) < STAYS {
                    return Some((stood, was));
                }
                return Some(([stood[0] + x, stood[1] + y], was));
            }
            Landing::Under => return None,
        };
        Some((toe(middle, deg), deg))
    }

    /// `from` から `to` までの間に、ボールが体に当たったか。`ball` は、その時刻のボールの所。
    pub fn touch(&self, ball: impl Fn(f64) -> Point3, from: f64, to: f64) -> Option<Touch> {
        self.solo().touch(ball, from, to)
    }

    fn solo(&self) -> Solo {
        let by = Person {
            team: Team::White,
            id: Id::Player(1),
        };
        let left = self.left();
        let stand = |foot: Side, hips: [f64; 2]| {
            let middle = from_fn(|i| hips[i] - foot.sign() * STANCE * left[i]);
            (toe(middle, self.deg), self.deg)
        };
        let end = self.form().free + 1.0;
        let contact = |foot: Side, (toe, deg): ([f64; 2], f64), down: f64| Contact {
            foot,
            toe,
            deg: Some(deg),
            down,
            up: end,
        };
        let mut feet = vec![
            contact(Side::Left, stand(Side::Left, self.from), f64::MIN),
            contact(Side::Right, stand(Side::Right, self.from), f64::MIN),
        ];
        for (foot, fall) in self.feet() {
            let was = feet.iter_mut().rfind(|c| c.foot == foot);
            let was = was.expect("両足とも、始めから着いている");
            let to = self.lands(fall.to, (was.toe, self.deg));
            if to == Some((was.toe, self.deg)) {
                continue;
            }
            was.up = fall.up;
            let to = to.unwrap_or_else(|| stand(foot, self.rest()));
            feet.push(contact(foot, to, fall.down));
        }
        Solo::new(by, feet, self.deg, end, |start| Kind::Save {
            by,
            start,
            reach: start + REACH,
            reach_point: self.reach,
        })
    }
}

/// 足の真ん中が `middle` にあるときの、つま先の所。
fn toe(middle: [f64; 2], deg: f64) -> [f64; 2] {
    let (sin, cos) = deg.to_radians().sin_cos();
    from_fn(|i| middle[i] + FOOT_LENGTH / 2.0 * [cos, sin][i])
}
