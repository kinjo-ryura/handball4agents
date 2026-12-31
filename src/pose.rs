//! プレーの目印の間をつなぎ、時刻ごとの関節の位置を出す（棒人形）。
//!
//! 腰は足の接地と重力から、手足は腰と肩からの目標の位置から決め、膝と肘は骨の長さで解く。
//! 体の比率と姿勢の値は見た目のための仮のもので、測った値ではない。

use serde::Serialize;
use std::collections::BTreeMap;

use crate::catch_net;
use crate::court::End;
use crate::play::{
    BALL_RADIUS, Body, Contact, DrawPath, FOOT_LENGTH, GRAVITY, Kind, Play, Point3, Side, Sign,
    Signal, Throw,
};
use crate::saving;
use crate::scene::{Person, Phase, Team};

// 身長に対する比。
const THIGH: f64 = 0.245;
const SHANK: f64 = 0.246;
const TRUNK: f64 = 0.288;
const HEAD: f64 = 0.115;
const HALF_HIPS: f64 = 0.05;
const HALF_SHOULDERS: f64 = 0.11;
const UPPER_ARM: f64 = 0.186;
/// 肘から、握ったボールの中心まで。
const FOREARM: f64 = 0.216;
const ARM: f64 = UPPER_ARM + FOREARM;

/// ふだんの肘の側（前、外、上）。
const ELBOW_SIDE: Point3 = [-0.4, 0.5, -1.0];
/// 手が、動作の無い間の形から動作へ移る長さと、戻る長さ（秒）。
const FADE: f64 = 0.3;
const ANKLE_HEIGHT: f64 = 0.07;
const TOE_TO_ANKLE: f64 = 0.22;

/// 投げる連動の表。跳ぶか、床に足を着けたまま放すかで選ぶ。値はシュートの実測。
struct Linkage {
    chest: &'static [(f64, Point3)],
    pelvis: &'static [(f64, Point3)],
    trunk: &'static [(f64, Point3)],
    forearm: &'static [(f64, Point3)],
}

impl Linkage {
    fn of(throw: &Throw) -> Self {
        if throw.leap.is_some() {
            Linkage {
                chest: usual::CHEST,
                pelvis: usual::PELVIS,
                trunk: usual::TRUNK,
                forearm: usual::FOREARM,
            }
        } else {
            Linkage {
                chest: standing::CHEST,
                pelvis: standing::PELVIS,
                trunk: standing::TRUNK,
                forearm: standing::FOREARM,
            }
        }
    }
}

/// ジャンプシュートの、ふだんの連動。放す時刻を 0 とした秒と、角度（度）。
/// 腰・胸・前傾・脚・腕の `up` 以外は、トップ選手 14 人の平均の曲線を読み取った値。
mod usual {
    /// 腰の向き。投げる向きが 0、投げる手の側へ開くと負。
    pub const PELVIS: &[(f64, [f64; 3])] = &[
        (-0.40, [-33.0, 0.0, 0.0]),
        (-0.29, [-38.0, 0.0, 0.0]),
        (-0.20, [-26.0, 0.0, 0.0]),
        (-0.15, [-13.0, 0.0, 0.0]),
        (-0.10, [5.0, 0.0, 0.0]),
        (-0.04, [13.0, 0.0, 0.0]),
        (0.07, [-12.0, 0.0, 0.0]),
    ];
    /// 胸の向き。書き方は `PELVIS` と同じ。放すときは、投げる向きを行き過ぎる。
    pub const CHEST: &[(f64, [f64; 3])] = &[
        (-0.40, [-35.0, 0.0, 0.0]),
        (-0.30, [-55.0, 0.0, 0.0]),
        (-0.25, [-61.0, 0.0, 0.0]),
        (-0.20, [-60.0, 0.0, 0.0]),
        (-0.18, [-54.0, 0.0, 0.0]),
        (-0.10, [-20.0, 0.0, 0.0]),
        (-0.05, [16.0, 0.0, 0.0]),
        (0.00, [31.0, 0.0, 0.0]),
        (0.07, [15.0, 0.0, 0.0]),
    ];
    /// 胴の前傾と、横への傾きの割合（割合は仮の値）。
    pub const TRUNK: &[(f64, [f64; 3])] = &[
        (-0.40, [9.0, 0.0, 0.0]),
        (-0.30, [4.0, 0.1, 0.0]),
        (-0.20, [-3.0, 0.35, 0.0]),
        (-0.13, [-7.0, 0.6, 0.0]),
        (-0.10, [-3.0, 0.75, 0.0]),
        (-0.06, [10.0, 0.9, 0.0]),
        (-0.03, [24.0, 1.0, 0.0]),
        (0.00, [36.0, 1.0, 0.0]),
        (0.07, [43.0, 0.8, 0.0]),
    ];
    /// 踏み切った脚の、股関節と膝の曲がり。
    pub const TAKEOFF_LEG: &[(f64, [f64; 3])] = &[
        (-0.30, [5.0, 27.0, 0.0]),
        (-0.20, [-5.0, 43.0, 0.0]),
        (-0.16, [2.0, 40.0, 0.0]),
        (-0.10, [35.0, 28.0, 0.0]),
        (-0.02, [60.0, 22.0, 0.0]),
        (0.07, [52.0, 14.0, 0.0]),
    ];
    /// 反対の脚の、股関節と膝の曲がり。
    pub const FREE_LEG: &[(f64, [f64; 3])] = &[
        (-0.40, [67.0, 120.0, 0.0]),
        (-0.32, [77.0, 131.0, 0.0]),
        (-0.20, [50.0, 103.0, 0.0]),
        (-0.10, [3.0, 37.0, 0.0]),
        (-0.06, [-2.0, 19.0, 0.0]),
        (0.01, [7.0, 30.0, 0.0]),
        (0.07, [17.0, 25.0, 0.0]),
    ];
    /// 上腕の上がり（`arm_up` に対する割合。仮の値）と、両肩の線より前へ。
    pub const UPPER_ARM: &[(f64, [f64; 3])] = &[
        (-0.40, [0.15, -18.0, 0.0]),
        (-0.30, [0.30, -25.0, 0.0]),
        (-0.20, [0.50, -30.0, 0.0]),
        (-0.13, [0.70, -20.0, 0.0]),
        (-0.07, [0.90, 0.0, 0.0]),
        (-0.03, [1.0, 11.0, 0.0]),
        (0.00, [1.0, 8.0, 0.0]),
        (0.04, [0.85, 20.0, 0.0]),
        (0.07, [0.60, 40.0, 0.0]),
    ];
    /// 肘の曲がりと、前腕の前への倒れ。
    pub const FOREARM: &[(f64, [f64; 3])] = &[
        (-0.40, [83.0, 75.0, 0.0]),
        (-0.30, [90.0, 68.0, 0.0]),
        (-0.20, [88.0, 40.0, 0.0]),
        (-0.13, [75.0, 0.0, 0.0]),
        (-0.10, [80.0, -22.0, 0.0]),
        (-0.065, [90.0, -47.0, 0.0]),
        (-0.04, [75.0, -57.0, 0.0]),
        (0.00, [30.0, 20.0, 0.0]),
        (0.04, [47.0, 75.0, 0.0]),
        (0.07, [43.0, 45.0, 0.0]),
    ];
}

/// 床に足を着けたまま放すシュートの、ふだんの連動。書き方は `usual` と同じで、同じ 14 人の
/// 助走つきの投げの曲線を読み取った値。上腕は `usual` の仮の値を使う。
mod standing {
    pub const CHEST: &[(f64, [f64; 3])] = &[
        (-0.40, [-85.0, 0.0, 0.0]),
        (-0.30, [-88.0, 0.0, 0.0]),
        (-0.20, [-84.0, 0.0, 0.0]),
        (-0.17, [-76.0, 0.0, 0.0]),
        (-0.10, [-38.0, 0.0, 0.0]),
        (-0.06, [0.0, 0.0, 0.0]),
        (0.00, [27.0, 0.0, 0.0]),
        (0.07, [28.0, 0.0, 0.0]),
    ];
    pub const PELVIS: &[(f64, [f64; 3])] = &[
        (-0.40, [-77.0, 0.0, 0.0]),
        (-0.30, [-76.0, 0.0, 0.0]),
        (-0.20, [-65.0, 0.0, 0.0]),
        (-0.17, [-56.0, 0.0, 0.0]),
        (-0.13, [-39.0, 0.0, 0.0]),
        (-0.10, [-20.0, 0.0, 0.0]),
        (-0.055, [0.0, 0.0, 0.0]),
        (0.00, [10.0, 0.0, 0.0]),
        (0.07, [10.0, 0.0, 0.0]),
    ];
    /// 横への傾きは、別の 10 人の投げで放す 0.16 秒前から始まる。
    pub const TRUNK: &[(f64, [f64; 3])] = &[
        (-0.40, [10.0, 0.0, 0.0]),
        (-0.20, [4.0, 0.0, 0.0]),
        (-0.16, [0.0, 0.0, 0.0]),
        (-0.10, [-3.0, 0.4, 0.0]),
        (-0.07, [3.0, 0.65, 0.0]),
        (-0.03, [21.0, 0.95, 0.0]),
        (0.00, [32.0, 1.0, 0.0]),
        (0.07, [41.0, 0.8, 0.0]),
    ];
    pub const FOREARM: &[(f64, [f64; 3])] = &[
        (-0.40, [73.0, 82.0, 0.0]),
        (-0.30, [78.0, 70.0, 0.0]),
        (-0.20, [82.0, 45.0, 0.0]),
        (-0.10, [78.0, -30.0, 0.0]),
        (-0.065, [87.0, -50.0, 0.0]),
        (-0.04, [75.0, -57.0, 0.0]),
        (0.00, [30.0, 0.0, 0.0]),
        (0.035, [44.0, 75.0, 0.0]),
        (0.07, [42.0, 50.0, 0.0]),
    ];
    /// 床に残る前の膝の曲がり。腰の高さは、ここから決まる。
    pub const FRONT_KNEE: &[(f64, [f64; 3])] = &[
        (-0.28, [23.0, 0.0, 0.0]),
        (-0.20, [29.0, 0.0, 0.0]),
        (-0.17, [36.0, 0.0, 0.0]),
        (-0.10, [47.0, 0.0, 0.0]),
        (0.00, [28.0, 0.0, 0.0]),
        (0.07, [20.0, 0.0, 0.0]),
    ];
    /// 後ろの脚の、股関節と膝の曲がり。
    pub const BACK_LEG: &[(f64, [f64; 3])] = &[
        (-0.40, [37.0, 50.0, 0.0]),
        (-0.30, [36.0, 55.0, 0.0]),
        (-0.20, [19.0, 46.0, 0.0]),
        (-0.10, [-4.0, 31.0, 0.0]),
        (-0.07, [-3.0, 30.0, 0.0]),
        (0.00, [8.0, 44.0, 0.0]),
        (0.07, [20.0, 51.0, 0.0]),
    ];
    /// 腰が、前の足のつま先よりどれだけ後ろか（身長に対する比）。放すまでは別の 1 人の座標で、
    /// 膝の曲がりと両立するように、着いた直後を 5 cm ほど前へ寄せた。放した後は仮の値。
    pub const HIPS_BEHIND: &[(f64, f64)] = &[
        (-0.25, 0.420),
        (-0.20, 0.385),
        (-0.15, 0.345),
        (-0.10, 0.300),
        (-0.05, 0.265),
        (0.00, 0.2445),
        (0.07, 0.200),
        (0.20, 0.110),
        (0.35, 0.020),
    ];
}

/// 守る人のブロック。ハンドボールの実測は見つからず、バレーボールのその場のブロックで代える。
mod blocking {
    use super::Point3;
    pub use crate::blocking::TAKEOFF as ARMS_TO_TAKEOFF;

    /// 沈み込みと、押し出しの長さ（秒）。
    pub const SINK: f64 = 0.18;
    pub const PUSH: f64 = 0.22;
    /// 一番沈んだときと、着地して一番曲げたときの腰の高さ（身長に対する比）。
    pub const CROUCH: f64 = 0.395;
    pub const LANDED: f64 = 0.435;
    /// 一番沈んだときの胴の前傾（度）。
    pub const LEAN: f64 = 25.0;
    /// 腕を上げ始めてから、伸び切るまで（秒）。
    pub const ARMS_TO_TOP: f64 = 0.26;
    /// 床を離れるときの手（仮の値）と、上げ切った手。上腕の角度だけが実測。
    pub const HANDS_AT_TAKEOFF: Point3 = [0.45, 0.05, 0.72];
    pub const HANDS_AT_TOP: Point3 = [0.42, -0.10, 0.86];
}

/// 審判の笛と合図。秒は、示すことが起きた時（`Signal::at`）から。手と肘の側は、肩から見た（前、外、上）。
pub(crate) mod signalling {
    use super::Point3;
    use crate::court::{End, LENGTH, WIDTH};
    use crate::play::Sign;

    /// 笛を口に当てる、鳴り始めの何秒前かと、その手。
    pub const LIFT: f64 = 0.4;
    pub const MOUTH: Point3 = [0.18, -0.27, 0.20];
    /// 投げる方向を指す腕が、水平から上がる角度（度）。
    pub const UP: f64 = 15.0;
    /// つかんだことを、胸の前で両肘を張り、両手の拳を突き合わせて示している間。
    pub const HELD: [f64; 2] = [2.6, 3.6];
    pub const FISTS: Point3 = [0.40, -0.21, -0.16];
    pub const ELBOWS_OUT: Point3 = [0.2, 1.0, 0.0];
    /// ゴールキーパースローで腕を向ける所。ゴールの中央から、コートの中へ（m）。
    const IN_AREA: f64 = 3.0;

    impl Sign {
        /// 笛の、鳴り始めと鳴り終わり。
        pub fn blasts(self) -> &'static [[f64; 2]] {
            match self {
                Sign::FreeThrow => &[[0.0, 0.7]],
                Sign::Goal => &[[1.10, 1.31], [1.84, 2.05]],
                Sign::ThrowOff => &[[0.0, 0.37]],
                Sign::ThrowIn | Sign::GoalkeeperThrow => &[],
            }
        }

        /// 腕で指している間。
        pub fn points(self) -> Option<[f64; 2]> {
            match self {
                Sign::FreeThrow => Some([0.3, 2.3]),
                Sign::Goal => Some([0.6, 1.3]),
                Sign::ThrowOff => None,
                Sign::ThrowIn => Some([0.5, 2.5]),
                Sign::GoalkeeperThrow => Some([0.6, 1.6]),
            }
        }

        /// `here` にいる審判が指す、床の上の方向（長さ 1）。`end` は、指すゴールの側。上を指すか、指さないなら無い。
        pub fn way(self, end: End, here: [f64; 2]) -> Option<[f64; 2]> {
            let (toward, line) = match end {
                End::X0 => (-1.0, 0.0),
                End::X40 => (1.0, LENGTH),
            };
            match self {
                Sign::FreeThrow | Sign::ThrowIn => Some([toward, 0.0]),
                Sign::GoalkeeperThrow => {
                    let [x, y] = [line - toward * IN_AREA - here[0], WIDTH / 2.0 - here[1]];
                    let long = x.hypot(y);
                    Some([x / long, y / long])
                }
                Sign::Goal | Sign::ThrowOff => None,
            }
        }

        /// 腕で指す間、胸を `way` からどこまで離してよいか（度）。
        pub fn chest_off(self) -> f64 {
            // 両腕を平行に伸ばすなら、真横までは回れない。
            if self == Sign::ThrowIn { 60.0 } else { 90.0 }
        }

        /// 笛か腕で示し始めてから、示し終えるまで。
        pub fn span(self) -> [f64; 2] {
            let held = (self == Sign::FreeThrow).then_some(HELD);
            let all = self.blasts().iter().copied().chain(self.points());
            all.chain(held)
                .fold([f64::MAX, f64::MIN], |[from, to], [a, b]| {
                    [from.min(a), to.max(b)]
                })
        }
    }
}

/// ボールが近いときの、守る人の構え。
struct Stance {
    /// 構え切るボールまでの長さと、構え始める長さ（m）。
    within: [f64; 2],
    /// 走る間は、構えを解く。
    only_still: bool,
    /// 腰の高さ（身長に対する比）と、胴の前傾（ラジアン）。
    hips: f64,
    lean: f64,
    /// 立つか歩いているときと、走っているときの手。
    hands: [Point3; 2],
}

/// 動作の無い間の姿。手は、使う時が近いほど上げておく。手の値は、肩から見た（前、外、上。腕の長さに対する比）。
/// 前傾はラジアン。
mod waiting {
    use super::{Point3, Stance};

    /// 床に立つ腰の高さ（身長に対する比）。
    pub const HIPS: f64 = 0.495;
    /// 立つか歩いているときと、走っているときの、手の真ん中と前傾。
    pub const HANGING: Point3 = [0.22, 0.16, -0.86];
    pub const LEAN: f64 = 0.06;
    pub const RUNNING: Point3 = [0.44, 0.10, -0.51];
    pub const RUNNING_LEAN: f64 = 0.14;
    /// 歩きから走りに変わる間の速さ（m/秒）。
    pub const RUN: [f64; 2] = [2.0, 3.5];
    /// 受けるまでの秒と、そのときの手。
    pub const CATCHING: [(f64, Point3); 3] = [
        (0.9, [0.46, 0.06, -0.60]),
        (0.5, [0.44, 0.07, -0.50]),
        (0.3, [0.65, -0.04, 0.10]),
    ];
    pub const GUARDING: Stance = Stance {
        within: [4.5, 6.0],
        only_still: false,
        hips: HIPS,
        lean: 0.18,
        hands: [[0.17, 0.29, -0.80], [0.24, 0.41, -0.56]],
    };
    /// 構えるか緩めるのにかける長さ（秒）。
    pub const SHIFT: f64 = 0.8;
}

/// キーパー。構えの手の高さと、重心の動き始めだけがハンドボールの実測で、ほかは仮の値。
mod keeping {
    use super::Stance;

    pub const READY: Stance = Stance {
        within: [15.0, 20.0],
        only_still: true,
        hips: 0.44,
        lean: 0.38,
        hands: [[0.35, 0.42, -0.62]; 2],
    };
    /// 動き出しからの秒と、腰が横へ動いた距離（m）・速さ（m/秒）。
    pub const SHIFT: &[(f64, f64, f64)] =
        &[(0.0, 0.0, 0.0), (0.09, 0.01, 0.09), (0.19, 0.02, 0.31)];
    /// 動き出しから伸び切るまでのうち、胴と手が動き始める割合。
    pub const TRUNK_FROM: f64 = 0.5;
    pub const HAND_FROM: f64 = 0.4;
}

/// 床の近くのボールを拾う姿。値は仮のもの。
mod stooping {
    /// これより低い（身長に対する比）ボールは、しゃがんで拾う。
    pub const BELOW: f64 = 0.35;
    /// 拾うときの腰の高さ（身長に対する比）と、胴の前傾（ラジアン。届かなければ、もっと倒す）。
    pub const HIPS: f64 = 0.36;
    /// 走りながら拾うときの腰の高さ。脚を畳めないので、胴を倒して届かせる。
    pub const RUNNING_HIPS: f64 = 0.45;
    pub const LEAN: f64 = 0.7;
    /// しゃがみ始めてから拾うまでと、拾ってから立つまで（秒）。
    pub const DOWN: f64 = 0.45;
    pub const UP: f64 = 0.5;
}

#[derive(Debug, Clone, Serialize)]
pub struct Joints {
    pub head: Point3,
    pub neck: Point3,
    pub hips: Point3,
    /// 左、右の順。
    pub shoulder: [Point3; 2],
    pub elbow: [Point3; 2],
    pub hand: [Point3; 2],
    pub hip: [Point3; 2],
    pub knee: [Point3; 2],
    pub ankle: [Point3; 2],
    pub heel: [Point3; 2],
    pub toe: [Point3; 2],
}

#[derive(Debug, Clone, Serialize)]
pub struct Frame {
    pub at: f64,
    pub people: BTreeMap<Person, Joints>,
    pub referees: Vec<Joints>,
    pub ball: Option<Point3>,
}

pub struct Motion<'a> {
    play: &'a Play,
    figures: BTreeMap<Person, Figure>,
    referees: Vec<Figure>,
    ball: Ball,
}

/// ボールが人の手に入ったか、離れた時刻と所。時刻の順。
struct Ball(Vec<(f64, Point3, Step)>);

enum Step {
    Free(Point3),
    Held(Person),
    /// 体に当たるか外へ出て、勢いを失って落ちる。
    Dropped(Point3),
}

impl<'a> Motion<'a> {
    pub fn new(play: &'a Play) -> Self {
        let whereabouts = Whereabouts::new(play);
        let figure = |who, body| Figure::new(play, &whereabouts, who, body);
        let people = play.people.iter();
        let mut figures: BTreeMap<Person, Figure> =
            people.map(|(p, b)| (*p, figure(Some(*p), b))).collect();
        let referees = play.referees.iter();
        let mut referees: Vec<_> = referees.map(|b| figure(None, b)).collect();
        for signal in &play.signals {
            referees[signal.referee].signals(signal, play.state.positions.end(signal.goal));
        }
        for a in &play.actions {
            if let Kind::Foul {
                by, on, grab, at, ..
            } = a.kind
            {
                let grips = figures[&by].grips(&figures[&on], grab, at);
                let arms = figures.get_mut(&by).map(|f| &mut f.arms);
                for (tracks, grip) in arms.into_iter().flatten().zip(grips) {
                    tracks.push(grip);
                }
            }
        }
        let ball = Ball::new(play, |s| {
            figures[&s.by].joints(s.release).hand[index(play.people[&s.by].throwing_hand)]
        });
        Motion {
            play,
            figures,
            referees,
            ball,
        }
    }

    pub fn at(&self, t: f64) -> Frame {
        let people: BTreeMap<Person, Joints> = self
            .figures
            .iter()
            .map(|(p, f)| (*p, f.joints(t)))
            .collect();
        let held = |by| people[&by].hand[self.throws_with(by)];
        let ball = self.ball.at(t, held);
        Frame {
            at: t,
            people,
            referees: self.referees.iter().map(|f| f.joints(t)).collect(),
            ball,
        }
    }

    /// ボールだけの所。
    pub fn ball_at(&self, t: f64) -> Option<Point3> {
        self.ball.at(t, |by| {
            self.figures[&by].joints(t).hand[self.throws_with(by)]
        })
    }

    fn throws_with(&self, who: Person) -> usize {
        index(self.play.people[&who].throwing_hand)
    }
}

impl Ball {
    /// `from` は、投げた時のボールの所。
    fn new(play: &Play, from: impl Fn(&Throw) -> Point3) -> Self {
        let mut ball: Vec<(f64, Point3, Step)> = Vec::new();
        if let Some((at, p)) = play.ball_from {
            ball.push((at, p, Step::Free(p)));
        } else if let Some(h) = &play.state.ball.handling
            && h.phase == Phase::Held
            && play.people.contains_key(&h.by)
        {
            // 始まる前から持っている人。
            ball.push((f64::MIN, [0.0; 3], Step::Held(h.by)));
        }
        for a in &play.actions {
            match &a.kind {
                Kind::Catch { by, at, point } => ball.push((*at, *point, Step::Held(*by))),
                Kind::Throw(s) => {
                    let from = from(s);
                    ball.push((s.release, from, Step::Free(from)))
                }
                Kind::Touch {
                    at,
                    point,
                    bounces: Some(bounces),
                    ..
                } => {
                    ball.push((*at, *point, Step::Free(*point)));
                    ball.extend(bounces.iter().map(|(at, [x, y])| {
                        let point = [*x, *y, BALL_RADIUS];
                        (*at, point, Step::Free(point))
                    }));
                }
                Kind::Touch { at, point, .. }
                | Kind::BallInGoal { at, point, .. }
                | Kind::BallOut { at, point, .. } => {
                    ball.push((*at, *point, Step::Dropped(*point)))
                }
                Kind::Block { .. }
                | Kind::Save { .. }
                | Kind::Whistle { .. }
                | Kind::Foul { .. } => {}
            }
        }
        ball.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut ball = Ball(ball);
        for a in &play.actions {
            if let Kind::BallInGoal { at, .. } = &a.kind {
                ball.catch(*at);
            }
        }
        ball
    }

    /// `goal` にゴールへ入ったボールを、キャッチネットに当てて落とす。転がって入るか、網まで届かないなら、入った所で止まるまま。
    fn catch(&mut self, goal: f64) {
        let steps = &mut self.0;
        let Some(i) = steps.iter().position(|s| s.0 == goal) else {
            return;
        };
        let Some((start, from, Step::Free(_))) = i.checked_sub(1).map(|i| &steps[i]) else {
            return;
        };
        let entry = steps[i].1;
        if on_floor(*from, entry) {
            return;
        }
        let speed = arriving(*from, entry, goal - start);
        let (until, [x, y, _]) = steps.get(i + 1).map_or((f64::MAX, entry), |s| (s.0, s.1));
        let rest = [x, y, BALL_RADIUS];
        let Some(path) = catch_net::path(entry, speed, rest) else {
            return;
        };
        steps[i].2 = Step::Free(entry);
        let mut path = path.map(|(after, p)| (goal + after, p, Step::Free(p)));
        path[3].2 = Step::Dropped(rest);
        steps.splice(i + 1..i + 1, path.into_iter().filter(|s| s.0 < until));
    }

    /// 飛んでいる間は放物線、持っている間は `held`。
    fn at(&self, t: f64, held: impl Fn(Person) -> Point3) -> Option<Point3> {
        let steps = &self.0;
        let i = steps.iter().rposition(|s| s.0 <= t)?;
        match (&steps[i].2, steps.get(i + 1)) {
            (Step::Held(by), _) => Some(held(*by)),
            (Step::Free(from), Some((end, to, next))) => {
                let total = end - steps[i].0;
                let s = (t - steps[i].0) / total;
                // 弾んだ後、次に弾まずに床の高さで終わるなら、転がっている。
                if on_floor(*from, *to) && !matches!(next, Step::Free(_)) {
                    return Some(lerp(*from, *to, s));
                }
                Some(fly(*from, *to, total, s))
            }
            // 落ちた後は、次に拾われる所に止まっている。
            (Step::Free(from) | Step::Dropped(from), next) => {
                let dt = t - steps[i].0;
                let z = from[2] - GRAVITY / 2.0 * dt * dt;
                let fall = (2.0 * (from[2] - BALL_RADIUS).max(0.01) / GRAVITY).sqrt();
                let to = next.map_or(*from, |n| n.1);
                let p = lerp(*from, to, (dt / fall).min(1.0));
                Some([p[0], p[1], z.max(BALL_RADIUS)])
            }
        }
    }
}

/// `total` 秒で `from` から `to` へ飛ぶボールの、`s`（0〜1）まで来た所。
pub(crate) fn fly(from: Point3, to: Point3, total: f64, s: f64) -> Point3 {
    let mut p = lerp(from, to, s);
    p[2] += GRAVITY / 2.0 * total * total * s * (1.0 - s);
    p
}

/// どちらも床の高さか。
fn on_floor(a: Point3, b: Point3) -> bool {
    a[2].max(b[2]) <= BALL_RADIUS + 1e-3
}

/// `fly` で着いたときの速さ。
fn arriving(from: Point3, to: Point3, total: f64) -> Point3 {
    let mut v = scale(sub(to, from), 1.0 / total);
    v[2] -= GRAVITY / 2.0 * total;
    v
}

struct Key {
    at: f64,
    value: Point3,
    velocity: Option<Point3>,
}

/// 目印の間を、行き過ぎないようになめらかにつなぐ。
#[derive(Default)]
struct Track(Vec<Key>);

impl Track {
    fn push(&mut self, at: f64, value: Point3) {
        self.0.push(Key {
            at,
            value,
            velocity: None,
        });
    }

    fn push_moving(&mut self, at: f64, value: Point3, velocity: Point3) {
        self.0.push(Key {
            at,
            value,
            velocity: Some(velocity),
        });
    }

    fn from_table(table: &[(f64, Point3)]) -> Self {
        let mut track = Track::default();
        for (at, v) in table {
            track.push(*at, *v);
        }
        track
    }

    /// 時刻の順に並べ、同じ時刻なら後から足した方を残す。
    fn sorted(mut self) -> Self {
        self.0.sort_by(|a, b| a.at.total_cmp(&b.at));
        let mut keys: Vec<Key> = Vec::new();
        for k in self.0 {
            if keys.last().is_some_and(|l| k.at - l.at < 1e-6) {
                keys.pop();
            }
            keys.push(k);
        }
        Track(keys)
    }

    fn slope(&self, i: usize) -> Point3 {
        let k = &self.0;
        if let Some(v) = k[i].velocity {
            return v;
        }
        let secant =
            |a: usize, b: usize| scale(sub(k[b].value, k[a].value), 1.0 / (k[b].at - k[a].at));
        if k.len() < 2 {
            return [0.0; 3];
        }
        if i == 0 {
            return secant(0, 1);
        }
        if i == k.len() - 1 {
            return secant(i - 1, i);
        }
        let (a, b) = (secant(i - 1, i), secant(i, i + 1));
        std::array::from_fn(|n| {
            if a[n] * b[n] <= 0.0 {
                0.0
            } else {
                2.0 * a[n] * b[n] / (a[n] + b[n])
            }
        })
    }

    fn at(&self, t: f64) -> Point3 {
        let k = &self.0;
        let next = k.partition_point(|k| k.at <= t);
        if next == 0 {
            return k[0].value;
        }
        if next == k.len() {
            return k[next - 1].value;
        }
        let (a, b) = (&k[next - 1], &k[next]);
        let h = b.at - a.at;
        let s = (t - a.at) / h;
        let (va, vb) = (self.slope(next - 1), self.slope(next));
        let (s2, s3) = (s * s, s * s * s);
        std::array::from_fn(|n| {
            (2.0 * s3 - 3.0 * s2 + 1.0) * a.value[n]
                + (s3 - 2.0 * s2 + s) * h * va[n]
                + (3.0 * s2 - 2.0 * s3) * b.value[n]
                + (s3 - s2) * h * vb[n]
        })
    }
}

struct Jump {
    takeoff: f64,
    landing: f64,
    height: f64,
    /// 打つためではなく、手を出すために跳ぶ。
    blocks: bool,
}

struct Saving {
    start: f64,
    reach: f64,
    point: Point3,
}

struct Throwing {
    /// 腰の向きが、走る向きから連動の表へ移り始める時刻と、移る長さ。
    join: f64,
    joining: f64,
    /// 床に残して打つ、前の足が着く時刻。跳ぶなら無い。
    front_foot: Option<f64>,
    /// 着地か、床から打って勢いが収まり始める時刻。
    settle: f64,
    /// 腰を開く大きさ。実測のシュートが 1。
    turn: f64,
    /// 投げる向き（度）。
    aim: f64,
    beat: Beat,
    /// 投げる手の符号。
    hand: f64,
    pelvis: Track,
}

/// 連動の表での、腰と胸を開き切る時刻と、ボールが前へ動き始める時刻。
const OPEN: f64 = -0.40;
const SWING: f64 = -0.14;

/// ふつうに投げるときの、腰と胸を開き切る時刻。
pub(crate) fn usual_open(swing: f64, release: f64) -> f64 {
    release + OPEN * (swing - release) / SWING
}

/// 連動の表の時刻と、プレーの時刻の対応。`open` から `swing` までと、`swing` から後で、別々に延び縮みする。
#[derive(Clone, Copy)]
struct Beat {
    swing: f64,
    release: f64,
    /// 振り出す前と後の、表の 1 秒にかかる時間。
    before: f64,
    pace: f64,
}

impl Beat {
    fn new(s: &Throw) -> Self {
        Beat {
            swing: s.swing,
            release: s.release,
            before: (s.swing - s.open) / (SWING - OPEN),
            pace: (s.swing - s.release) / SWING,
        }
    }

    fn time(self, at: f64) -> f64 {
        if at < SWING {
            self.swing + (at - SWING) * self.before
        } else {
            self.release + at * self.pace
        }
    }

    fn table(self, t: f64) -> f64 {
        if t < self.swing {
            SWING + (t - self.swing) / self.before
        } else {
            (t - self.release) / self.pace
        }
    }
}

/// 投げる間の胸の向き。時刻と角度の並びで、腕を引き始める前の分は除く。
pub(crate) fn throwing_chest(s: &Throw, hand: Side) -> Vec<(f64, f64)> {
    let beat = Beat::new(s);
    Linkage::of(s)
        .chest
        .iter()
        .map(|(at, deg)| (beat.time(*at), s.aim_deg + hand.sign() * s.turn * deg[0]))
        .filter(|k| k.0 > s.draw + 0.1)
        .collect()
}

/// 胸の向き。
fn facing(body: &Body) -> Track {
    let mut track = Track::default();
    for (at, deg) in &body.facing {
        track.push(*at, [*deg, 0.0, 0.0]);
    }
    track.sorted()
}

/// 床に着いている足の、つま先の向き。
fn toe_deg(facing: &Track, c: &Contact) -> f64 {
    c.deg.unwrap_or_else(|| facing.at(c.down)[0])
}

/// 着いている足の、かかとの所。
pub fn heel(body: &Body, c: &Contact) -> [f64; 2] {
    let d = heading(toe_deg(&facing(body), c));
    [c.toe[0] - d[0] * FOOT_LENGTH, c.toe[1] - d[1] * FOOT_LENGTH]
}

/// 人とボールのおおよその所。体の形を決める前に、ボールまでの長さを知るために使う。
struct Whereabouts {
    people: BTreeMap<Person, Track>,
    ball: Ball,
    /// 攻めるチームが決まった時刻と、そのチーム。時刻の順。
    attacks: Vec<(f64, Team)>,
}

impl Whereabouts {
    fn new(play: &Play) -> Self {
        let course = |body: &Body| {
            let mut course = Track::default();
            for c in &body.feet {
                course.push(c.down + 0.1, [c.toe[0], c.toe[1], 0.0]);
                course.push(c.up - 0.1, [c.toe[0], c.toe[1], 0.0]);
            }
            course.sorted()
        };
        let people = play.people.iter().map(|(p, b)| (*p, course(b)));
        let people: BTreeMap<Person, Track> = people.collect();
        let ball = Ball::new(play, |s| people[&s.by].at(s.release));
        Whereabouts {
            people,
            ball,
            attacks: Self::attacks(play),
        }
    }

    /// ボールを受けるか投げたチームが攻める。シュートの後は、次に触る前に入れ替わることがある。
    fn attacks(play: &Play) -> Vec<(f64, Team)> {
        let turns = play.turns().into_iter().map(|at| (at, None));
        let mut told: Vec<(f64, Option<Team>)> = turns.collect();
        told.extend(play.actions.iter().filter_map(|a| match &a.kind {
            Kind::Catch { by, at, .. } => Some((*at, Some(by.team))),
            Kind::Throw(s) => Some((s.release, Some(s.by.team))),
            _ => None,
        }));
        told.sort_by(|a, b| a.0.total_cmp(&b.0));
        let handling = play.state.ball.handling.as_ref().map(|h| h.by.team);
        let first = handling.or(told.iter().find_map(|k| k.1));
        let Some(mut team) = play.state.possession().or(first) else {
            return Vec::new();
        };
        let mut attacks = vec![(f64::MIN, team)];
        for (at, by) in told {
            team = by.unwrap_or_else(|| team.other());
            attacks.push((at, team));
        }
        attacks
    }

    /// 時刻 `t` に、ボールがどれだけ近いか。`near` より近ければ 1、`far` より遠ければ 0。ボールが無ければ 1。
    fn close(&self, who: Person, t: f64, [near, far]: [f64; 2]) -> f64 {
        let ball = self.ball.at(t, |by| self.people[&by].at(t));
        ball.map_or(1.0, |ball| {
            let gap = sub(ball, self.people[&who].at(t));
            smooth((far - gap[0].hypot(gap[1])) / (far - near))
        })
    }

    /// `who` がボールに備えている度合い（0〜1）。攻めている間は 0。どちらが攻めているか分からなければ、備える。
    fn alert(&self, duration: f64, who: Person, within: [f64; 2]) -> Track {
        const EVERY: f64 = 0.1;
        let half = (waiting::SHIFT / 2.0 / EVERY).round() as i32;
        let last = (duration / EVERY).ceil() as i32;
        let sharp = |n: i32| {
            let t = f64::from(n) * EVERY;
            // ボールが来ることは先に見えるが、攻守が入れ替わることは、入れ替わるまで分からない。
            let seen = t - waiting::SHIFT / 2.0;
            let attack = self.attacks.iter().rfind(|k| k.0 <= seen);
            if attack.is_none_or(|k| k.1 != who.team) {
                self.close(who, t, within)
            } else {
                0.0
            }
        };
        let sharp: Vec<f64> = (0..=last).map(sharp).collect();
        let mut track = Track::default();
        for n in 0..=last {
            let around = (n - half..=n + half).map(|k| sharp[k.clamp(0, last) as usize]);
            let even = around.sum::<f64>() / f64::from(2 * half + 1);
            track.push(f64::from(n) * EVERY, [even, 0.0, 0.0]);
        }
        track
    }
}

/// 持ち始めか持ち終わりが書かれていないときに、持っていることにする長さ（秒）。
const UNTOLD: f64 = 1e4;

struct Figure {
    height: f64,
    ready: Stance,
    /// ボールに備えている度合い（0〜1）。
    alert: Track,
    feet: Vec<Contact>,
    facing: Track,
    /// 腰の真ん中。
    floor: Track,
    /// 腰の高さ（m）と、構えて落とす分をどれだけ足すか（0〜1）。
    level: Track,
    /// 胴の傾き（前、右。ラジアン）と、`leaning` をどれだけ足すか（0〜1）。
    leans: Track,
    /// 足が宙にある間の、腰から見た足首（前、右、上。m）。
    swings: Vec<(Side, f64, f64, Track)>,
    /// 肩から見た手（前、外、上。腕の長さに対する比）。受けてから投げ終わるまでなど、続く動作ごとに 1 つ。
    /// 無い間は、走るか構える形にする。
    arms: [Vec<Track>; 2],
    /// 肩から見た肘の側（前、外、上）。`arms` と同じく動作ごとに 1 つで、無い間は `ELBOW_SIDE`。
    elbows: [Vec<Track>; 2],
    /// 放す順。
    throwing: Vec<Throwing>,
    saving: Vec<Saving>,
    /// しゃがんで拾う時刻と、ボールの所。
    stoops: Vec<(f64, Point3)>,
}

fn index(side: Side) -> usize {
    match side {
        Side::Left => 0,
        Side::Right => 1,
    }
}

const SIDES: [Side; 2] = [Side::Left, Side::Right];

impl Figure {
    /// `who` が無ければ、審判。
    fn new(play: &Play, known: &Whereabouts, who: Option<Person>, body: &Body) -> Self {
        let mut throws: Vec<&Throw> = play
            .actions
            .iter()
            .filter_map(|a| match &a.kind {
                Kind::Throw(s) if Some(s.by) == who => Some(s),
                _ => None,
            })
            .collect();
        throws.sort_by(|a, b| a.release.total_cmp(&b.release));
        let feet = with_steps_before(&body.feet);
        let braked: Vec<&Throw> = throws
            .iter()
            .filter(|s| brakes(s, body.throwing_hand, &feet))
            .copied()
            .collect();
        let mut jumps = Vec::new();
        for a in &play.actions {
            let (at, height, blocks) = match &a.kind {
                Kind::Throw(Throw {
                    by,
                    release,
                    leap: Some(leap),
                    ..
                }) if Some(*by) == who => (*release, leap.height, false),
                Kind::Block {
                    by,
                    raise,
                    lower,
                    jump_height,
                } if Some(*by) == who => ((raise + lower) / 2.0, *jump_height, true),
                _ => continue,
            };
            // 動作の真ん中をはさむ、両足が宙にある間。
            let takeoff = feet
                .iter()
                .map(|c| c.up)
                .filter(|t| *t <= at)
                .fold(f64::MIN, f64::max);
            let landing = feet
                .iter()
                .map(|c| c.down)
                .filter(|t| *t > at)
                .fold(f64::MAX, f64::min);
            if landing < f64::MAX && !feet.iter().any(|c| c.down <= at && at < c.up) {
                jumps.push(Jump {
                    takeoff,
                    landing,
                    height,
                    blocks,
                });
            }
        }
        let caught = play.actions.iter().filter_map(|a| match a.kind {
            Kind::Catch { by, at, point } if Some(by) == who => Some((at, point)),
            _ => None,
        });
        // しゃがんで拾うものと、立ったまま受けるもの。
        let (stoops, upright): (_, Vec<_>) =
            caught.partition(|(_, point)| point[2] < stooping::BELOW * body.height);
        let ready = if who.is_some_and(|who| play.state.is_goalkeeper(who)) {
            keeping::READY
        } else {
            waiting::GUARDING
        };
        let mut f = Figure {
            height: body.height,
            alert: match who {
                Some(who) => known.alert(play.duration, who, ready.within),
                None => Track::from_table(&[(0.0, [0.0; 3])]),
            },
            ready,
            feet,
            facing: facing(body),
            floor: Track::default(),
            level: Track::default(),
            leans: Track::default(),
            swings: Vec::new(),
            arms: [Vec::new(), Vec::new()],
            elbows: Default::default(),
            throwing: throws
                .iter()
                .map(|s| {
                    let linkage = Linkage::of(s);
                    let braked = braked.iter().any(|b| b.release == s.release);
                    let (join, joining) = match &s.leap {
                        Some(leap) => (s.plant - 0.1, leap.takeoff - s.plant),
                        // 横向きに踏み込む前の足が着くまでに、もう開いている。
                        None if braked => (s.plant - 0.35, 0.2),
                        None => (Beat::new(s).time(linkage.pelvis[0].0).max(s.draw), 0.2),
                    };
                    Throwing {
                        join,
                        joining,
                        front_foot: braked.then_some(s.plant),
                        // 止まらずに次の足が出るなら、腰は放した後すぐ胸に付いていく。
                        settle: if braked || s.leap.is_some() {
                            settle(s)
                        } else {
                            s.release - 0.1
                        },
                        turn: s.turn,
                        aim: s.aim_deg,
                        beat: Beat::new(s),
                        hand: body.throwing_hand.sign(),
                        pelvis: Track::from_table(linkage.pelvis),
                    }
                })
                .collect(),
            saving: play
                .actions
                .iter()
                .filter_map(|a| match a.kind {
                    Kind::Save {
                        by,
                        start,
                        reach,
                        reach_point: point,
                    } if Some(by) == who => Some(Saving {
                        start,
                        reach,
                        point,
                    }),
                    _ => None,
                })
                .collect(),
            stoops,
        };
        f.place_hips(&jumps, &braked);
        f.place_tilt(&throws, body.throwing_hand, &jumps, &upright);
        let legs: Vec<&Throw> = throws
            .iter()
            .filter(|s| s.leap.is_some() || braked.iter().any(|b| b.release == s.release))
            .copied()
            .collect();
        f.place_swings(&legs);
        f.place_arms(play, who, body.throwing_hand);
        f
    }

    fn middle(&self, c: &Contact) -> Point3 {
        let d = heading(toe_deg(&self.facing, c));
        [
            c.toe[0] - d[0] * FOOT_LENGTH / 2.0,
            c.toe[1] - d[1] * FOOT_LENGTH / 2.0,
            0.0,
        ]
    }

    fn place_hips(&mut self, jumps: &[Jump], braked: &[&Throw]) {
        let h = self.height;
        let (mut floor, mut level) = (Track::default(), Track::default());
        let mut standing = Vec::new();
        // 手を出しに跳ぶ前に足を寄せる間は、沈んだまま。
        let sunk = |t: f64| {
            let since = |j: &Jump| j.takeoff - blocking::PUSH - blocking::SINK;
            jumps
                .iter()
                .any(|j| j.blocks && since(j) < t && t < j.takeoff)
        };
        let mut times: Vec<f64> = self.feet.iter().flat_map(|c| [c.down, c.up]).collect();
        times.sort_by(f64::total_cmp);
        times.dedup_by(|a, b| *a - *b < 1e-6);
        let down: Vec<Vec<&Contact>> = times
            .windows(2)
            .map(|w| {
                let mid = (w[0] + w[1]) / 2.0;
                self.feet
                    .iter()
                    .filter(|c| c.down < mid && mid < c.up)
                    .collect()
            })
            .collect();
        for (i, w) in times.windows(2).enumerate() {
            let (a, b) = (w[0], w[1]);
            let mid = (a + b) / 2.0;
            let before_air = down.get(i + 1).is_none_or(|d| d.is_empty());
            let after_air = i == 0 || down[i - 1].is_empty();
            match down[i][..] {
                [] => match jumps.iter().find(|j| j.takeoff <= mid && mid < j.landing) {
                    Some(j) => {
                        let support = |feet: &[&Contact]| {
                            let sum = feet.iter().fold([0.0; 3], |s, c| add(s, self.middle(c)));
                            scale(sum, 1.0 / feet.len() as f64)
                        };
                        let (from, to) = (support(&down[i - 1]), support(&down[i + 1]));
                        let way = sub(to, from);
                        // 前へ跳ぶときは、足より前で離れ、足より少し後ろで着く。
                        let far = if length(way) > 0.5 { 1.0 } else { 0.0 };
                        let way = unit(way);
                        let from = add(from, scale(way, 0.28 * far));
                        let to = add(to, scale(way, -0.08 * far));
                        let total = b - a;
                        let v = scale(sub(to, from), 1.0 / total);
                        floor.push_moving(a, from, v);
                        floor.push_moving(b, to, v);
                        let up = (2.0 * GRAVITY * j.height).sqrt();
                        let z = (0.565 + 0.02 * far) * h;
                        level.push_moving(a, [z, 0.0, 0.0], [up, 0.0, 0.0]);
                        // 宙にいる間は重力だけなので、時刻を細かく刻まず式の通りに置く。
                        for n in 1..=8 {
                            let dt = total * n as f64 / 8.0;
                            level.push_moving(
                                a + dt,
                                [z + up * dt - GRAVITY / 2.0 * dt * dt, 0.0, 0.0],
                                [up - GRAVITY * dt, 0.0, 0.0],
                            );
                        }
                    }
                    None if b - a > 0.08 => level.push(mid, [0.52 * h, 0.0, 0.0]),
                    None => {}
                },
                [c] => {
                    // 片足だけ残して踏み替える間は、前後の両足の間を動く。
                    if before_air || after_air {
                        let v = heading(self.facing.at(mid)[0]);
                        let left = [-v[1], v[0], 0.0];
                        let inward = scale(left, 0.04 * h * c.foot.sign());
                        // 着いた足の少し前を通る。
                        let ahead = scale(v, 0.08);
                        floor.push(mid, add(add(self.middle(c), inward), ahead));
                        let landed = jumps.iter().any(|j| (j.landing - a).abs() < 1e-6);
                        level.push(mid, [if landed { 0.41 } else { 0.485 } * h, 0.0, 0.0]);
                    }
                }
                _ => {
                    let n = down[i].len() as f64;
                    let p = scale(
                        down[i].iter().fold([0.0; 3], |s, c| add(s, self.middle(c))),
                        1.0 / n,
                    );
                    let jumps_next = jumps.iter().any(|j| (j.takeoff - b).abs() < 1e-6);
                    let landed = jumps.iter().any(|j| (j.landing - a).abs() < 1e-6);
                    let bent = [blocking::LANDED * h, 0.0, 0.0];
                    if b - a > 0.3 {
                        floor.push(a + 0.1, p);
                        floor.push(b - 0.1, p);
                        let sink = b - blocking::PUSH - blocking::SINK;
                        if landed {
                            level.push(a + 0.1, bent);
                        } else if !jumps_next || sink > a + 0.1 {
                            standing.push(a + 0.1);
                        }
                        if jumps_next {
                            if sink > a + 0.1 {
                                standing.push(sink);
                            }
                            let crouch = [blocking::CROUCH * h, 0.0, 0.0];
                            level.push((b - blocking::PUSH).max(a + 0.11), crouch);
                        } else {
                            standing.push(b - 0.12);
                        }
                    } else {
                        floor.push(mid, p);
                        // 踏み替えの一瞬で立ち上がると、体が跳ね上がる。
                        if jumps_next {
                            let crouch = [blocking::CROUCH * h, 0.0, 0.0];
                            level.push(b - blocking::PUSH, crouch);
                        } else if b - a > 0.08 {
                            standing.push(mid);
                        }
                    }
                }
            }
        }
        self.floor = floor.sorted();
        for t in standing {
            level.push(t, [waiting::HIPS * h, 1.0, 0.0]);
        }
        let mut floor = std::mem::take(&mut self.floor);
        for s in &self.saving {
            self.shift_to_save(s, &mut floor, &mut level);
        }
        let stooped = |t: f64| {
            let near = |at: f64| at - stooping::DOWN < t && t < at + stooping::UP;
            self.stoops.iter().any(|s| near(s.0))
        };
        level.0.retain(|k| !stooped(k.at) && !sunk(k.at));
        for j in jumps.iter().filter(|j| j.blocks) {
            level.push(j.takeoff - blocking::PUSH, [blocking::CROUCH * h, 0.0, 0.0]);
        }
        for s in braked {
            self.brake_on_front_foot(s, &mut floor);
        }
        self.floor = floor.sorted();
        for (at, _) in &self.stoops {
            let running = self.running(*at);
            let hips = stooping::HIPS + running * (stooping::RUNNING_HIPS - stooping::HIPS);
            level.push(*at, [hips * h, 0.0, 0.0]);
        }
        // 足を前に着く瞬間は、脚が届く高さまで腰を落とす。
        for c in &self.feet {
            let mut saving = self.saving.iter();
            let saving = saving.any(|s| s.start < c.down && c.down < s.reach + 0.5);
            let stepped = c.down > times[0] && !saving && !sunk(c.down) && !stooped(c.down);
            if stepped && !jumps.iter().any(|j| (j.landing - c.down).abs() < 1e-6) {
                let hips = self.floor.at(c.down);
                let far = {
                    let gap = sub(hips, self.planted_ankle(c, 0.0));
                    gap[0].hypot(gap[1])
                };
                let leg = 0.99 * (THIGH + SHANK) * h;
                let z = (leg * leg - far * far).max(0.0).sqrt() + ANKLE_HEIGHT;
                let most = (waiting::HIPS + 0.01) * h - self.sink(c.down);
                level.push(c.down, [z.clamp(0.42 * h, most), 0.0, 0.0]);
            }
        }
        for s in braked {
            self.stand_on_front_knee(s, &mut level);
        }
        self.level = level.sorted();
    }

    /// 床から打つ人の腰を、後ろの足の上から、前の足の手前へ運ぶ。
    fn brake_on_front_foot(&self, s: &Throw, floor: &mut Track) {
        let Some(front) = self.feet.iter().find(|c| c.down == s.plant) else {
            return;
        };
        let toe = [front.toe[0], front.toe[1], 0.0];
        let back = self
            .feet
            .iter()
            .rfind(|c| c.foot != front.foot && c.down < front.down);
        let beat = Beat::new(s);
        let from = back.map_or(s.plant, |c| c.down);
        let end = beat.time(standing::HIPS_BEHIND[standing::HIPS_BEHIND.len() - 1].0);
        floor.0.retain(|k| k.at < from || end + 0.05 < k.at);
        let way = match back {
            Some(c) => {
                floor.push(c.down, self.middle(c));
                unit(sub(toe, [c.toe[0], c.toe[1], 0.0]))
            }
            None => heading(self.chest(s.release)),
        };
        for (at, behind) in standing::HIPS_BEHIND {
            let t = beat.time(*at);
            if t > s.plant - 0.06 {
                floor.push(t, sub(toe, scale(way, behind * self.height)));
            }
        }
    }

    /// 前の膝の曲がりから、腰の高さを出す。
    fn stand_on_front_knee(&self, s: &Throw, level: &mut Track) {
        let Some(front) = self.feet.iter().find(|c| c.down == s.plant) else {
            return;
        };
        let h = self.height;
        let beat = Beat::new(s);
        let knee = Track::from_table(standing::FRONT_KNEE);
        let end = beat.time(0.07);
        level
            .0
            .retain(|k| k.at < s.plant - 0.01 || end + 0.05 < k.at);
        let ankle = self.planted_ankle(front, 0.0);
        for n in 0..=20 {
            let t = s.plant + (end - s.plant) * f64::from(n) / 20.0;
            let out = [0.0, HALF_HIPS * h * front.foot.sign(), 0.0];
            let hip = add(self.floor.at(t), turn(self.pelvis(t), out));
            let far = (hip[0] - ankle[0]).hypot(hip[1] - ankle[1]);
            let bend = knee.at(beat.table(t))[0];
            let leg = leg_length(bend) * h;
            let z = (leg * leg - far * far).max(0.0).sqrt() + ANKLE_HEIGHT;
            level.push(t, [z.clamp(0.42 * h, 0.505 * h), 0.0, 0.0]);
        }
    }

    /// 押した足から、踏み出した足の方へ腰を移す。放す前はほとんど動かない。
    fn shift_to_save(&self, s: &Saving, floor: &mut Track, level: &mut Track) {
        let h = self.height;
        let on_floor = |side: Side, t: f64| {
            let c = self.feet.iter().rfind(|c| c.foot == side && c.down <= t);
            c.map(|c| self.middle(c))
        };
        let (Some(left), Some(right)) = (
            on_floor(Side::Left, s.start),
            on_floor(Side::Right, s.start),
        ) else {
            return;
        };
        let from = lerp(left, right, 0.5);
        let across = turn_back(self.chest(s.reach), sub(s.point, from))[1];
        let (side, push) = if across < 0.0 {
            (Side::Left, right)
        } else {
            (Side::Right, left)
        };
        let Some(step) = on_floor(side, s.reach) else {
            return;
        };
        let to = lerp(push, step, saving::ONTO_STEP);
        let way = unit(sub(to, from));
        let end = s.reach + 0.15;
        // 足の所から出した腰へは、少しかけて戻る。
        let back = end + 0.25;
        for track in [&mut *floor, &mut *level] {
            track.0.retain(|k| k.at < s.start || back < k.at);
        }
        for (after, moved, speed) in keeping::SHIFT {
            if s.start + after < s.reach - 0.05 {
                let p = add(from, scale(way, *moved));
                floor.push_moving(s.start + after, p, scale(way, *speed));
            }
        }
        floor.push_moving(s.reach, to, [0.0; 3]);
        floor.push(end, to);
        // 低い球ほど腰を落とす。
        let high = ((s.point[2] / h - 0.3) / 0.7).clamp(0.0, 1.0);
        let low = [(0.36 + 0.09 * high) * h, 0.0, 0.0];
        level.push(s.start, [waiting::HIPS * h, 1.0, 0.0]);
        level.push(s.reach, low);
        level.push(end, low);
    }

    fn velocity(&self, t: f64) -> Point3 {
        scale(sub(self.floor.at(t + 0.02), self.floor.at(t - 0.02)), 25.0)
    }

    /// 動いている度合い（0〜1）。セーブの横への踏み出しは数えない。
    fn running(&self, t: f64) -> f64 {
        let run = ((length(self.velocity(t)) - 0.5) / 1.5).clamp(0.0, 1.0);
        self.saving.iter().fold(run, |run, s| {
            let begun = smooth((t - s.start) / 0.2 + 1.0);
            run * (1.0 - begun * smooth((s.reach + 1.0 - t) / 0.4))
        })
    }

    /// 立つか歩いていれば 0、走っていれば 1。
    fn fast(&self, t: f64) -> f64 {
        let [walk, run] = waiting::RUN;
        smooth((length(self.velocity(t)) - walk) / (run - walk))
    }

    /// 構えている度合い（0〜1）。
    fn alert(&self, t: f64) -> f64 {
        let alert = self.alert.at(t)[0];
        if self.ready.only_still {
            alert * (1.0 - self.running(t))
        } else {
            alert
        }
    }

    /// 構えて腰を落とす分（m）。
    fn sink(&self, t: f64) -> f64 {
        self.alert(t) * (waiting::HIPS - self.ready.hips) * self.height
    }

    /// 動作の無い間の、胴の前傾（ラジアン）。
    fn leaning(&self, t: f64) -> f64 {
        let easy = waiting::LEAN + self.fast(t) * (waiting::RUNNING_LEAN - waiting::LEAN);
        easy + self.alert(t) * (self.ready.lean - easy)
    }

    /// 胴の傾き（前、右。ラジアン）。
    fn tilt(&self, t: f64) -> Point3 {
        let [forward, right, share] = self.leans.at(t);
        [forward + share * self.leaning(t), right, 0.0]
    }

    /// つま先を床に残して、かかとを pitch だけ上げたときの足首。
    fn planted_ankle(&self, c: &Contact, pitch: f64) -> Point3 {
        let d = heading(toe_deg(&self.facing, c));
        let (s, k) = pitch.sin_cos();
        let back = TOE_TO_ANKLE * k - ANKLE_HEIGHT * s;
        let up = TOE_TO_ANKLE * s + ANKLE_HEIGHT * k;
        [c.toe[0] - d[0] * back, c.toe[1] - d[1] * back, up]
    }

    fn hips(&self, t: f64) -> Point3 {
        let p = self.floor.at(t);
        let [up, share, _] = self.level.at(t);
        [p[0], p[1], up - share * self.sink(t)]
    }

    fn chest(&self, t: f64) -> f64 {
        self.facing.at(t)[0]
    }

    /// 骨盤の向き。走っている間は胸より進む向きに寄り、シュートで跳ぶ間は連動の表に従う。
    fn pelvis(&self, t: f64) -> f64 {
        let (running, v) = (self.running(t), self.velocity(t));
        let chest = self.chest(t);
        let turn = (v[1].atan2(v[0]).to_degrees() - chest + 540.0).rem_euclid(360.0) - 180.0;
        // 後ろや横へ動く人は、体を回さない。
        let turn = turn * (1.0 - smooth((turn.abs() - 100.0) / 40.0));
        let run = chest + 0.6 * running * turn;
        self.throwing.iter().fold(run, |run, s| {
            let shoot = s.aim + s.hand * s.turn * s.pelvis.at(s.beat.table(t))[0];
            let on = smooth((t - s.join) / s.joining) * smooth((s.settle + 0.4 - t) / 0.3);
            run + on * (shoot - run)
        })
    }

    fn neck(&self, t: f64, tilt: Point3) -> Point3 {
        let up = trunk(self.chest(t), tilt);
        add(self.hips(t), scale(up, TRUNK * self.height))
    }

    fn shoulder(&self, side: Side, t: f64, tilt: Point3) -> Point3 {
        let [_, right, _] = trunk_axes(tilt);
        let out = scale(right, HALF_SHOULDERS * self.height * side.sign());
        add(self.neck(t, tilt), turn(self.chest(t), out))
    }

    /// 手が目標に届くまで、胴を目標の方へ傾ける。
    fn reach(&self, side: Side, t: f64, from: Point3, target: Point3) -> Point3 {
        let mut tilt = from;
        for _ in 0..60 {
            let gap = sub(target, self.shoulder(side, t, tilt));
            if length(gap) <= 0.98 * ARM * self.height {
                break;
            }
            let local = turn_back(self.chest(t), [gap[0], gap[1], 0.0]);
            tilt = add(tilt, scale(unit(local), 0.01));
        }
        tilt
    }

    /// `upright` は、立ったまま受ける時刻と、ボールの所。
    fn place_tilt(
        &mut self,
        throws: &[&Throw],
        hand: Side,
        jumps: &[Jump],
        upright: &[(f64, Point3)],
    ) {
        let mut tilt = Track::default();
        let ready = [0.0, 0.0, 1.0];
        // 投げている途中から始まるなら、0 秒はもう構えていない。
        if throws.first().is_none_or(|s| s.draw > 0.0) {
            tilt.push(0.0, ready);
        }
        for (i, s) in throws.iter().enumerate() {
            let pose = &s.release_pose;
            let beat = Beat::new(s);
            tilt.push(s.draw, [0.10, 0.0, 0.0]);
            let trunk = Linkage::of(s).trunk;
            let last = trunk.iter().find(|k| k.0 == 0.0).map_or(0.0, |k| k.1[0]);
            for (at, [forward, share, _]) in trunk {
                // 放すときに、書かれた傾きになるように寄せていく。
                let own = smooth((at + 0.13) / 0.13) * (pose.trunk_forward - last);
                let forward = (forward + own).to_radians().tan();
                let side = -hand.sign() * (share * pose.trunk_side).to_radians().tan();
                let slope = forward.hypot(side);
                let way = unit([forward, side, 0.0]);
                if beat.time(*at) > s.draw + 0.1 {
                    tilt.push(beat.time(*at), scale(way, slope.atan()));
                }
            }
            let next = throws.get(i + 1).map_or(f64::MAX, |n| n.draw);
            for (at, v) in [(0.1, [0.30, 0.0, 0.0]), (0.5, ready)] {
                if settle(s) + at < next {
                    tilt.push(settle(s) + at, v);
                }
            }
        }
        for j in jumps.iter().filter(|j| j.blocks) {
            let upright = [0.05, 0.0, 0.0];
            let bottom = j.takeoff - blocking::PUSH;
            tilt.push(bottom - blocking::SINK, ready);
            tilt.push(bottom, [blocking::LEAN.to_radians(), 0.0, 0.0]);
            tilt.push(j.takeoff, upright);
            tilt.push(j.landing + 0.1, upright);
            tilt.push(j.landing + 0.5, ready);
        }
        for s in &self.saving {
            let side = self.near_hand(s.reach, s.point);
            let bent = self.reach(side, s.reach, [0.14, 0.0, 0.0], s.point);
            tilt.push(s.start + keeping::TRUNK_FROM * (s.reach - s.start), ready);
            tilt.push(s.reach, bent);
            tilt.push(s.reach + 0.15, bent);
            tilt.push(s.reach + 0.5, ready);
        }
        // 倒す前と起きた後が、投げている途中なら、投げる動きのほうに任せる。
        let throwing = |t: f64| throws.iter().any(|s| s.draw < t && t < settle(s) + 0.1);
        let mut bend = |at: f64, bent: Point3| {
            let keys = [
                (at - stooping::DOWN, ready),
                (at, bent),
                (at + stooping::UP, ready),
            ];
            for (t, lean) in keys.into_iter().filter(|(t, _)| !throwing(*t)) {
                tilt.push(t, lean);
            }
        };
        for (at, point) in upright {
            let from = [self.leaning(*at), 0.0, 0.0];
            let bent = self.reach(self.near_hand(*at, *point), *at, from, *point);
            if bent != from {
                bend(*at, bent);
            }
        }
        for (at, point) in &self.stoops {
            let side = self.near_hand(*at, *point);
            let bent = self.reach(side, *at, [stooping::LEAN, 0.0, 0.0], *point);
            bend(*at, bent);
            // 肩がボールの真上に来ても届かなければ、届くまで腰を落とす。
            let gap = sub(*point, self.shoulder(side, *at, bent));
            let arm = 0.98 * ARM * self.height;
            let down = (arm * arm - gap[0].powi(2) - gap[1].powi(2)).max(0.0);
            let short = -gap[2] - down.sqrt();
            for k in self.level.0.iter_mut().filter(|k| k.at == *at) {
                k.value[0] -= short.max(0.0);
            }
        }
        self.leans = tilt.sorted();
    }

    fn near_hand(&self, t: f64, target: Point3) -> Side {
        let local = turn_back(self.chest(t), sub(target, self.hips(t)));
        if local[1] < 0.0 {
            Side::Left
        } else {
            Side::Right
        }
    }

    fn hip(&self, side: Side, t: f64) -> Point3 {
        let out = [0.0, HALF_HIPS * self.height * side.sign(), 0.0];
        add(self.hips(t), turn(self.pelvis(t), out))
    }

    /// 床に着いている足。脚が届かなければ、つま先を残してかかとを上げる。
    fn planted(&self, c: &Contact, t: f64) -> (Point3, f64) {
        let hip = self.hip(c.foot, t);
        let reach = 0.995 * (THIGH + SHANK) * self.height;
        let ankle = |pitch: f64| self.planted_ankle(c, pitch);
        let mut pitch: f64 = 0.0;
        // 着いた直後は、脚を前に伸ばして足の裏で受ける。
        // 真上から着くときは、つま先から着く。
        let flat = sub(hip, ankle(0.0));
        let behind = self.back_knee(c, t);
        let on_toes = behind.is_some() || t > (c.down + c.up) / 2.0 || flat[0].hypot(flat[1]) < 0.4;
        let reach = behind.unwrap_or(reach);
        let far = |pitch: f64| length(sub(hip, ankle(pitch)));
        // 腰がつま先より後ろにあると、かかとを上げきっても届かず、足首が腰から離れていく。
        while on_toes && pitch < 1.2 && far(pitch) > reach && far(pitch + 0.01) < far(pitch) {
            pitch += 0.01;
        }
        (ankle(pitch), pitch)
    }

    /// 床から打つ人の後ろの脚が、連動の表の膝の曲がりになる、股関節から足首までの長さ。
    fn back_knee(&self, c: &Contact, t: f64) -> Option<f64> {
        let s = self.throwing.iter().find(|s| {
            let last = s
                .front_foot
                .and_then(|plant| self.feet.iter().rfind(|c| c.down < plant));
            last.is_some_and(|last| last.down == c.down && last.foot == c.foot)
        })?;
        let bend = Track::from_table(standing::BACK_LEG).at(s.beat.table(t))[1];
        let full = 0.995 * (THIGH + SHANK);
        let bent = leg_length(bend);
        let on = smooth((t - c.down) / 0.15);
        Some((full + on * (bent - full)) * self.height)
    }

    /// `throws` は、脚も連動の表で動かすもの（跳ぶか、前の足で止まる）だけ。
    fn place_swings(&mut self, throws: &[&Throw]) {
        let k = self.height / 1.85;
        let leg = (THIGH + SHANK) * self.height;
        let mut swings = Vec::new();
        for side in SIDES {
            let own: Vec<&Contact> = self.feet.iter().filter(|c| c.foot == side).collect();
            for w in own.windows(2) {
                let (from, to) = (w[0], w[1]);
                let (a, b) = (from.up, to.down);
                let throw = throws.iter().copied().find(|s| match s.leap {
                    Some(l) => (a - l.takeoff).abs() < 1e-6 || (a < l.takeoff && l.takeoff < b),
                    None => s.plant <= b && a < s.release + 0.07,
                });
                let local = |c: &Contact, t: f64| {
                    turn_back(self.pelvis(t), sub(self.planted(c, t).0, self.hips(t)))
                };
                let out = 0.05 * self.height * side.sign();
                let mut track = Track::default();
                track.push(a, local(from, a));
                track.push(b, local(to, b));
                // 股関節と膝の曲がりから、腰から見た足首を出す。
                let mut bend = |table: &[(f64, Point3)], beat: Beat, takeoff: f64| {
                    let table = Track::from_table(table);
                    let (first, last) = (table.0[0].at, table.0[table.0.len() - 1].at);
                    let (first, last) = (beat.time(first).max(takeoff), beat.time(last));
                    for n in 0..=24 {
                        let t = first + (last - first) * f64::from(n) / 24.0;
                        if t < a + 0.07 || b - 0.07 < t {
                            continue;
                        }
                        let [hip, knee, _] = table.at(beat.table(t));
                        let (hs, hc) = hip.to_radians().sin_cos();
                        let (ks, kc) = (hip - knee).to_radians().sin_cos();
                        let h = self.height;
                        let (forward, up) = (THIGH * hs + SHANK * ks, -THIGH * hc - SHANK * kc);
                        track.push(t, [forward * h, out, up * h]);
                    }
                };
                let takeoff = throw.and_then(|s| s.leap).map(|l| l.takeoff);
                let from_floor = throw.filter(|s| s.leap.is_none());
                match (throw, takeoff) {
                    (Some(s), Some(takeoff)) if (a - takeoff).abs() < 1e-6 => {
                        bend(usual::TAKEOFF_LEG, Beat::new(s), takeoff);
                    }
                    (Some(s), Some(takeoff)) if a < takeoff && takeoff < b => {
                        bend(usual::FREE_LEG, Beat::new(s), takeoff);
                        track.push((a + takeoff) / 2.0, [-0.15 * k, out, -0.62 * k]);
                    }
                    (Some(s), None) if s.plant < b && a < s.release + 0.07 => {
                        bend(standing::BACK_LEG, Beat::new(s), a);
                        // 前の足の横を、床をこすらない高さで通す。
                        let mid = (s.release + 0.07 + b) / 2.0;
                        if a + 0.07 < mid && mid < b - 0.07 {
                            track.push(mid, [0.0, out, -0.40 * self.height]);
                        }
                    }
                    _ if from_floor.is_some_and(|s| s.plant == b)
                        || self.saving.iter().any(|s| s.start < b && a < s.reach + 0.5) =>
                    {
                        // 横へ踏み出す足と、横向きのまま前へ出す足は、床の近くをまっすぐ運ぶ。
                        let (from, to) = (self.planted(from, a).0, self.planted(to, b).0);
                        for n in 1..8 {
                            let s = f64::from(n) / 8.0;
                            let t = a + s * (b - a);
                            // 打つ前の足は、早めに前へ出して待つ。
                            let far = if from_floor.is_some() {
                                s.powf(0.75)
                            } else {
                                s
                            };
                            let mut p = lerp(from, to, smooth(far));
                            p[2] += 0.08 * (std::f64::consts::PI * s).sin();
                            track.push(t, turn_back(self.pelvis(t), sub(p, self.hips(t))));
                        }
                    }
                    _ => {
                        let step = (to.toe[0] - from.toe[0]).hypot(to.toe[1] - from.toe[1]);
                        let far = (step / 1.5).min(1.0);
                        let mut key = |t: f64, forward: f64, up: f64| {
                            if a + 0.03 < t && t < b - 0.03 {
                                track.push(t, [forward * k, out, up * k]);
                            }
                        };
                        key(
                            a + 0.45 * (b - a),
                            -0.12 * far,
                            -leg / k * (0.98 - 0.36 * far),
                        );
                        key(
                            a + 0.75 * (b - a),
                            0.32 * far,
                            -leg / k * (0.98 - 0.20 * far),
                        );
                    }
                }
                swings.push((side, a, b, track.sorted()));
            }
        }
        self.swings = swings;
    }

    /// 足首と、かかとの上がり（ラジアン）と、つま先の向き。
    fn foot(&self, side: Side, t: f64) -> (Point3, f64, f64) {
        if let Some(c) = self
            .feet
            .iter()
            .find(|c| c.foot == side && c.down <= t && t < c.up)
        {
            let (ankle, pitch) = self.planted(c, t);
            return (ankle, pitch, toe_deg(&self.facing, c));
        }
        if let Some((_, a, b, track)) = self
            .swings
            .iter()
            .find(|(s, a, b, _)| *s == side && *a <= t && t < *b)
        {
            let mut ankle = add(self.hips(t), turn(self.pelvis(t), track.at(t)));
            let hip = self.hip(side, t);
            let gap = sub(ankle, hip);
            let leg = 0.995 * (THIGH + SHANK) * self.height;
            ankle = add(hip, scale(gap, (leg / length(gap)).min(1.0)));
            ankle[2] = ankle[2].max(ANKLE_HEIGHT);
            let s = (t - a) / (b - a);
            let pitch = 0.9 * (1.0 - s) * (1.0 - s * s);
            // 離れた足の向きから、次に着く足の向きへ、腰に付いて回る。
            let off = |c: Option<&Contact>| {
                c.map_or(0.0, |c| {
                    let gap = toe_deg(&self.facing, c) - self.pelvis(t);
                    (gap + 540.0).rem_euclid(360.0) - 180.0
                })
            };
            let own = || self.feet.iter().filter(|c| c.foot == side);
            let (from, to) = (own().find(|c| c.up == *a), own().find(|c| c.down == *b));
            let yaw = self.pelvis(t)
                + off(from) * smooth(1.0 - 3.0 * s)
                + off(to) * smooth(3.0 * s - 2.0);
            return (ankle, above_floor(ankle, pitch), yaw);
        }
        // 最後の接地の後。
        let last = self.feet.iter().rfind(|c| c.foot == side);
        match last {
            Some(c) if t >= c.up => {
                let local = turn_back(
                    self.pelvis(c.up),
                    sub(self.planted(c, c.up).0, self.hips(c.up)),
                );
                let ankle = add(self.hips(t), turn(self.pelvis(t), local));
                (ankle, above_floor(ankle, 0.6), self.pelvis(t))
            }
            _ => {
                let rest = [0.0, HALF_HIPS * side.sign(), -0.47];
                let ankle = add(self.hips(t), turn(self.pelvis(t), scale(rest, self.height)));
                (ankle, 0.0, self.pelvis(t))
            }
        }
    }

    /// 世界の点を、その時刻の肩から見た位置（腕の長さに対する比）に直す。
    fn hand_at(&self, side: Side, t: f64, target: Point3) -> Point3 {
        let from = self.shoulder(side, t, self.tilt(t));
        let local = turn_back(self.chest(t), sub(target, from));
        let local = [local[0], local[1] * side.sign(), local[2]];
        scale(local, 1.0 / (ARM * self.height))
    }

    /// 上腕と前腕の角度から、肩から見た肘と手（前、外、上。腕の長さに対する比）を出す。
    fn arm(&self, side: Side, t: f64, arm: &Arm) -> (Point3, Point3) {
        // 右を外に読み替える。
        let [forward, right, up] =
            trunk_axes(self.tilt(t)).map(|v| [v[0], v[1] * side.sign(), v[2]]);
        let out = scale(right, side.sign());
        let mix = |x: f64, a: Point3, y: f64, b: Point3| add(scale(a, x), scale(b, y));
        let (rise, flat) = arm.up.to_radians().sin_cos();
        let (ahead, level) = arm.ahead.to_radians().sin_cos();
        let upper = mix(flat, mix(level, out, ahead, forward), rise, up);
        // 前腕が、上腕から体の上の側へ曲がる向きと、体の前へ倒れる向き。
        let over = mix(-rise, mix(level, out, ahead, forward), flat, up);
        let front = mix(level, forward, -ahead, out);
        let (fall, stand) = arm.forearm_forward.to_radians().sin_cos();
        let (bend, straight) = arm.bend.to_radians().sin_cos();
        let fore = mix(straight, upper, bend, mix(stand, over, fall, front));
        let elbow = scale(upper, UPPER_ARM / ARM);
        (elbow, add(elbow, scale(fore, FOREARM / ARM)))
    }

    /// 引く間は、手の位置ではなく腕の角度の方をつなぐ。位置をつなぐと、途中で肘が畳まれる。
    fn draw(&self, side: Side, path: &[(f64, Arm)]) -> Vec<(f64, (Point3, Point3))> {
        let (mut upper, mut fore) = (Track::default(), Track::default());
        for (at, a) in path {
            upper.push(*at, [a.up, a.ahead, 0.0]);
            fore.push(*at, [a.bend, a.forearm_forward, 0.0]);
        }
        let (first, last) = (path[0].0, path[path.len() - 1].0);
        (0..=30)
            .map(|n| {
                let at = first + (last - first) * f64::from(n) / 30.0;
                let (u, l) = (upper.at(at), fore.at(at));
                let arm = Arm {
                    up: u[0],
                    ahead: u[1],
                    bend: l[0],
                    forearm_forward: l[1],
                };
                (at, self.arm(side, at, &arm))
            })
            .collect()
    }

    fn place_arms(&mut self, play: &Play, who: Option<Person>, hand: Side) {
        let (throwing, other) = (index(hand), index(hand.other()));
        let mut elbow = Track::default();
        // 体の前で、両手でボールを持つ。
        let hold = [0.45, -0.21, -0.28];
        let mut own: Vec<(f64, &Kind)> = play
            .actions
            .iter()
            .filter_map(|a| match &a.kind {
                Kind::Catch { by, at, .. } if Some(*by) == who => Some((*at, &a.kind)),
                Kind::Throw(s) if Some(s.by) == who => Some((s.release, &a.kind)),
                Kind::Block { by, raise, .. } if Some(*by) == who => Some((*raise, &a.kind)),
                Kind::Save { by, start, .. } if Some(*by) == who => Some((*start, &a.kind)),
                _ => None,
            })
            .collect();
        own.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut found: Vec<[Vec<(f64, Point3)>; 2]> = Vec::new();
        // 始まる前から持っていた人と、終わりに持っている人は、いつ受けたか、いつ投げるかが書かれていない。
        let handling = play.state.ball.handling.as_ref();
        if handling.is_some_and(|h| Some(h.by) == who && h.phase == Phase::Held)
            && let None | Some((_, Kind::Throw(_))) = own.first()
        {
            let mut held = vec![(-UNTOLD, hold)];
            if own.is_empty() {
                held.push((UNTOLD, hold));
            }
            found.push([held.clone(), held]);
        }
        for (i, (_, kind)) in own.iter().enumerate() {
            // 受けた人が投げるまでは、ボールを持ち続ける 1 つの動作。
            let holding = matches!(kind, Kind::Throw(_))
                && match i {
                    0 => !found.is_empty(),
                    _ => matches!(own[i - 1].1, Kind::Catch { .. }),
                };
            // 前の動作が終わった時刻。
            let ends = found.last().into_iter().flatten().flatten().map(|k| k.0);
            let busy = ends.fold(f64::MIN, f64::max);
            if !holding {
                found.push([Vec::new(), Vec::new()]);
            }
            let Some(arms) = found.last_mut() else {
                continue;
            };
            match kind {
                Kind::Catch { at, point, .. } => {
                    // 床のボールは、しゃがみながら手を下ろす。
                    let high = point[2] >= stooping::BELOW * self.height;
                    let raised = waiting::CATCHING.map(|(before, hand)| (at - before, hand));
                    let raised = raised.into_iter().filter(|k| high && k.0 > busy);
                    for arm in arms.iter_mut() {
                        arm.extend(raised.clone());
                    }
                    for side in SIDES {
                        arms[index(side)].push((*at, self.hand_at(side, *at, *point)));
                        arms[index(side)].push((at + 0.18, hold));
                        if i + 1 == own.len() {
                            arms[index(side)].push((at + UNTOLD, hold));
                        }
                    }
                }
                Kind::Throw(s) => {
                    let pose = &s.release_pose;
                    let beat = Beat::new(s);
                    let (upper, fore) = (
                        Track::from_table(usual::UPPER_ARM),
                        Track::from_table(Linkage::of(s).forearm),
                    );
                    let (at_upper, at_fore) = (upper.at(0.0), fore.at(0.0));
                    let usual_arm = |t: f64| {
                        let at = beat.table(t);
                        let (u, l) = (upper.at(at), fore.at(at));
                        // 放すときに、書かれた姿勢になるように寄せて、離れていく。
                        let own = smooth(1.0 - at.abs() / 0.07);
                        Arm {
                            up: u[0] * pose.arm_up,
                            ahead: u[1] + own * (pose.arm_ahead - at_upper[1]),
                            bend: l[0] + own * (pose.elbow_bend - at_fore[0]),
                            forearm_forward: l[1] + own * (pose.forearm_forward - at_fore[1]),
                        }
                    };
                    let long = match s.draw_path {
                        DrawPath::Circle => 0.40,
                        DrawPath::Straight => 0.25,
                    };
                    let set_at = (s.draw + long).min(s.draw + 0.85 * (s.swing - s.draw));
                    let on_way = |f: f64| s.draw + f * (set_at - s.draw);
                    let arm = |up, ahead, bend, forearm_forward| Arm {
                        up,
                        ahead,
                        bend,
                        forearm_forward,
                    };
                    let path = match s.draw_path {
                        // 下へ伸ばし、後ろへ回し、上げながら曲げる。
                        DrawPath::Circle => vec![
                            (on_way(0.4), arm(-75.0, -20.0, 40.0, 90.0)),
                            (on_way(0.7), arm(-30.0, -35.0, 45.0, 85.0)),
                            (set_at, usual_arm(set_at)),
                        ],
                        DrawPath::Straight => vec![
                            (on_way(0.5), arm(-20.0, -10.0, 105.0, 80.0)),
                            (set_at, usual_arm(set_at)),
                        ],
                    };
                    let mut moves = self.draw(hand, &path);
                    let end = beat.time(0.07);
                    let steps = ((end - set_at) / 0.01).ceil() as u32;
                    for n in 1..=steps {
                        let t = set_at + (end - set_at) * f64::from(n) / f64::from(steps);
                        moves.push((t, self.arm(hand, t, &usual_arm(t))));
                    }
                    moves.push((s.release, self.arm(hand, s.release, &usual_arm(s.release))));
                    elbow.push(s.draw, ELBOW_SIDE);
                    arms[throwing].push((s.draw, hold));
                    for (at, (out, hand)) in &moves {
                        elbow.push(*at, unit(*out));
                        arms[throwing].push((*at, *hand));
                    }
                    elbow.push(s.release + 0.24, ELBOW_SIDE);
                    arms[throwing].push((s.release + 0.24, [0.42, -0.45, -0.60]));
                    arms[throwing].push((s.release + 0.55, [0.20, 0.10, -0.75]));
                    // 逆の手は投げる向きへ伸ばし、胸が回る前に引く。測ったものが無く、仮の値。
                    arms[other].push((s.draw, hold));
                    arms[other].push((set_at, [0.42, 0.72, 0.15]));
                    for (at, v) in [
                        (-0.22, [0.40, 0.72, 0.20]),
                        (-0.12, [0.22, 0.50, -0.10]),
                        (-0.05, [0.12, 0.30, -0.35]),
                        (0.0, [0.10, 0.22, -0.42]),
                        (0.24, [-0.10, 0.35, -0.60]),
                        (0.55, [0.20, 0.10, -0.75]),
                    ] {
                        if beat.time(at) > set_at {
                            arms[other].push((beat.time(at), v));
                        }
                    }
                }
                Kind::Block { raise, lower, .. } => {
                    let up = blocking::HANDS_AT_TOP;
                    let top = raise + blocking::ARMS_TO_TOP;
                    for side in SIDES {
                        let arm = &mut arms[index(side)];
                        arm.push((*raise, self.rest(side, *raise)));
                        arm.push((
                            raise + blocking::ARMS_TO_TAKEOFF,
                            blocking::HANDS_AT_TAKEOFF,
                        ));
                        arm.push((top, up));
                        arm.push((lower.max(top + 0.01), up));
                        arm.push((lower + 0.35, self.rest(side, lower + 0.35)));
                    }
                }
                Kind::Save {
                    start,
                    reach,
                    reach_point,
                    ..
                } => {
                    let side = self.near_hand(*reach, *reach_point);
                    let to = self.hand_at(side, *reach, *reach_point);
                    let arm = &mut arms[index(side)];
                    // 足が先に出て、手は後から出る。
                    let from = start + keeping::HAND_FROM * (reach - start);
                    arm.push((from, self.rest(side, from)));
                    arm.push((*reach, to));
                    arm.push((reach + 0.15, to));
                    arm.push((reach + 0.5, self.rest(side, reach + 0.5)));
                }
                _ => {}
            }
        }
        if !elbow.0.is_empty() {
            self.elbows[throwing].push(elbow.sorted());
        }
        for arms in found {
            for (track, keys) in self.arms.iter_mut().zip(arms) {
                if keys.is_empty() {
                    continue;
                }
                let mut keyed = Track::default();
                for (at, v) in keys {
                    keyed.push(at, v);
                }
                track.push(keyed.sorted());
            }
        }
    }

    /// 審判が、`signal` を笛と腕で示す。笛は、指す腕と反対の手で持つ。`end` は、腕で指すゴールの側。
    fn signals(&mut self, signal: &Signal, end: End) {
        use signalling::{ELBOWS_OUT, FISTS, HELD, LIFT, MOUTH, UP};
        let Signal { at, shows, .. } = *signal;
        let still = |[from, to]: [f64; 2], v| Track::from_table(&[(at + from, v), (at + to, v)]);
        let raised = if shows == Sign::FreeThrow { UP } else { 0.0 };
        let (up, flat) = raised.to_radians().sin_cos();
        let way = |f: &Self, t: f64| {
            let [x, y, _] = f.hips(t);
            let way = shows.way(end, [x, y]);
            way.map_or([0.0, 0.0, 1.0], |[x, y]| [flat * x, flat * y, up])
        };
        let mut blows = Side::Right;
        if let Some([from, to]) = shows.points() {
            // 示すことが起きてから指すまでに、体が回る。
            let turned = at + from;
            let near = self.near_hand(turned, add(self.hips(turned), way(self, turned)));
            blows = near.other();
            for side in SIDES {
                if side == blows && shows != Sign::ThrowIn {
                    continue;
                }
                // 指している間に体が回っても、腕は同じ方向を指す。
                let mut arm = Track::default();
                for n in 0..=20 {
                    let t = turned + (to - from) * f64::from(n) / 20.0;
                    let [ahead, right, up] = turn_back(self.chest(t), way(self, t));
                    arm.push(t, [ahead, right * side.sign(), up]);
                }
                self.arms[index(side)].push(arm);
            }
        }
        if let [[from, _], ..] = shows.blasts()
            && let Some([_, to]) = shows.blasts().last()
        {
            self.arms[index(blows)].push(still([from - LIFT, *to], MOUTH));
        }
        if shows == Sign::FreeThrow {
            for side in SIDES {
                self.arms[index(side)].push(still(HELD, FISTS));
                self.elbows[index(side)].push(still(HELD, ELBOWS_OUT));
            }
        }
    }

    /// `held` の胴を、両脇からつかむ手。
    fn grips(&self, held: &Figure, grab: f64, at: f64) -> [Track; 2] {
        let parts = ((at - grab) / 0.05).ceil();
        SIDES.map(|side| {
            let mut track = Track::default();
            for n in 0..=parts as u32 {
                let t = grab + (at - grab) * f64::from(n) / parts;
                let middle = lerp(held.neck(t, held.tilt(t)), held.hips(t), 0.4);
                let [x, y, _] = sub(middle, self.hips(t));
                let way = unit([x, y, 0.0]);
                let right = [way[1], -way[0], 0.0];
                let out = scale(right, HALF_SHOULDERS * held.height * side.sign());
                let flank = add(sub(middle, scale(way, 0.1)), out);
                track.push(t, self.hand_at(side, t, flank));
            }
            track
        })
    }

    /// 動作の無い間の手。ふだんは下ろし、走れば上げて、脚と逆に振る。守る人は、ボールが近いと広げて構える。
    fn rest(&self, side: Side, t: f64) -> Point3 {
        let (moving, fast) = (self.running(t), self.fast(t));
        let easy = lerp(waiting::HANGING, waiting::RUNNING, fast);
        let ready = lerp(self.ready.hands[0], self.ready.hands[1], fast);
        let [ahead, out, up] = lerp(easy, ready, self.alert(t));
        if moving == 0.0 {
            return [ahead, out, up];
        }
        let ankle = turn_back(self.pelvis(t), sub(self.foot(side, t).0, self.hips(t)));
        [ahead - 0.7 * moving * ankle[0], out, up]
    }

    fn hand(&self, side: Side, t: f64) -> Point3 {
        blend(self.rest(side, t), &self.arms[index(side)], t)
    }

    fn joints(&self, t: f64) -> Joints {
        let h = self.height;
        let tilt = self.tilt(t);
        let (chest, pelvis) = (self.chest(t), self.pelvis(t));
        let neck = self.neck(t, tilt);
        let head = add(neck, scale(trunk(chest, scale(tilt, 0.5)), HEAD * h));
        let shoulder = SIDES.map(|s| self.shoulder(s, t, tilt));
        let hip = SIDES.map(|s| self.hip(s, t));
        let hand = SIDES.map(|s| {
            let v = self.hand(s, t);
            let v = scale(v, (0.99 / length(v)).min(1.0) * ARM * h);
            add(
                shoulder[index(s)],
                turn(chest, [v[0], v[1] * s.sign(), v[2]]),
            )
        });
        let elbow = SIDES.map(|s| {
            let bend = blend(ELBOW_SIDE, &self.elbows[index(s)], t);
            let bend = turn(chest, [bend[0], bend[1] * s.sign(), bend[2]]);
            bent(
                shoulder[index(s)],
                hand[index(s)],
                UPPER_ARM * h,
                FOREARM * h,
                bend,
            )
        });
        let feet = SIDES.map(|s| self.foot(s, t));
        let knee = SIDES.map(|s| {
            // 膝は、腰の向きとつま先の向きの間を向く。
            let bend = add(
                turn(pelvis, [1.0, 0.12 * s.sign(), 0.1]),
                heading(feet[index(s)].2),
            );
            bent(hip[index(s)], feet[index(s)].0, THIGH * h, SHANK * h, bend)
        });
        let sole = |(ankle, pitch, yaw): (Point3, f64, f64), forward: f64| {
            let (s, k) = pitch.sin_cos();
            let along = forward * k - ANKLE_HEIGHT * s;
            let up = -forward * s - ANKLE_HEIGHT * k;
            add(ankle, turn(yaw, [along, 0.0, up]))
        };
        Joints {
            head,
            neck,
            hips: self.hips(t),
            shoulder,
            elbow,
            hand,
            hip,
            knee,
            ankle: feet.map(|f| f.0),
            heel: feet.map(|f| sole(f, TOE_TO_ANKLE - FOOT_LENGTH)),
            toe: feet.map(|f| sole(f, TOE_TO_ANKLE)),
        }
    }
}

/// シュートの勢いが収まり始める時刻。床から打つときは、跳ぶときの着地と同じころとする。
fn settle(s: &Throw) -> f64 {
    s.leap.map_or(s.release + 0.24, |l| l.landing)
}

/// 床から投げる人が、引き始めた後に投げる手と反対の足を大きく踏み込み、その足で勢いを止めるか。
/// ほかの足で放すときと、歩幅が小さいか、すぐ次の足が出るか、次の足が大きく先へ出るときは、脚は歩くときのまま。
fn brakes(s: &Throw, hand: Side, feet: &[Contact]) -> bool {
    let front = feet.iter().find(|c| c.foot == s.foot && c.down == s.plant);
    let back = feet.iter().rfind(|c| c.foot == hand && c.down < s.plant);
    let (Some(front), Some(back)) = (front, back) else {
        return false;
    };
    let long = |a: &Contact, b: &Contact| (a.toe[0] - b.toe[0]).hypot(a.toe[1] - b.toe[1]);
    let next = feet.iter().find(|c| c.foot == hand && c.down > s.plant);
    s.leap.is_none()
        && s.foot != hand
        && s.draw < s.plant
        && long(front, back) > 0.7
        && next.is_none_or(|next| long(front, next) < 1.0)
        && front.up - s.release > 0.25
}

/// 膝の曲がり（度）から、股関節から足首までの長さ（身長に対する比）を出す。
fn leg_length(bend: f64) -> f64 {
    let folded = 2.0 * THIGH * SHANK * bend.to_radians().cos();
    (THIGH * THIGH + SHANK * SHANK + folded).sqrt()
}

/// かかとの上がりを、つま先が床に潜らない所までにする。
fn above_floor(ankle: Point3, mut pitch: f64) -> f64 {
    while pitch > 0.0 && TOE_TO_ANKLE * pitch.sin() + ANKLE_HEIGHT * pitch.cos() > ankle[2] {
        pitch = (pitch - 0.01).max(0.0);
    }
    pitch
}

/// 最初の接地より前は書かれていないので、同じ歩幅で走ってきたことにする。
fn with_steps_before(feet: &[Contact]) -> Vec<Contact> {
    let mut feet = feet.to_vec();
    if feet.len() < 3 || feet[0].foot != feet[2].foot || feet[0].foot == feet[1].foot {
        return feet;
    }
    let stride = feet[2].down - feet[0].down;
    let way = [
        feet[2].toe[0] - feet[0].toe[0],
        feet[2].toe[1] - feet[0].toe[1],
    ];
    // 0 秒に宙にある足も、離れた所から描けるように 1 歩分前まで。
    while feet[0].down > -stride {
        let next = feet[1];
        feet.insert(
            0,
            Contact {
                foot: next.foot,
                toe: [next.toe[0] - way[0], next.toe[1] - way[1]],
                deg: next.deg,
                down: next.down - stride,
                up: next.up - stride,
            },
        );
    }
    feet
}

/// 動作の無い間の `rest` から、動作の間だけ、その動作の形へ移る。
fn blend(rest: Point3, tracks: &[Track], t: f64) -> Point3 {
    tracks.iter().fold(rest, |rest, track| {
        let (first, last) = (track.0[0].at, track.0[track.0.len() - 1].at);
        let on = smooth((t - first + FADE) / FADE) * smooth((last + FADE - t) / FADE);
        lerp(rest, track.at(t), on)
    })
}

/// 骨 2 本の間の関節（膝・肘）。bend の側へ曲げる。
fn bent(from: Point3, to: Point3, upper: f64, lower: f64, bend: Point3) -> Point3 {
    let gap = sub(to, from);
    let d = length(gap).clamp((upper - lower).abs() + 1e-6, upper + lower);
    let way = unit(gap);
    let along = (upper * upper - lower * lower + d * d) / (2.0 * d);
    let off = (upper * upper - along * along).max(0.0).sqrt();
    let side = unit(sub(bend, scale(way, dot(bend, way))));
    add(from, add(scale(way, along), scale(side, off)))
}

/// 投げる腕の角度（度）。意味は `ReleasePose` の同じ項目と同じ。
#[derive(Clone, Copy)]
struct Arm {
    up: f64,
    ahead: f64,
    bend: f64,
    forearm_forward: f64,
}

/// 傾いた胴の前・右・上を、胸の向きの（前、右、上）で。
fn trunk_axes(tilt: Point3) -> [Point3; 3] {
    let up = turn_back(0.0, trunk(0.0, tilt));
    let forward = unit(sub([1.0, 0.0, 0.0], scale(up, up[0])));
    let right = [0.0, 1.0, 0.0];
    let right = sub(right, scale(up, up[1]));
    [
        forward,
        unit(sub(right, scale(forward, dot(right, forward)))),
        up,
    ]
}

fn trunk(yaw: f64, tilt: Point3) -> Point3 {
    let angle = tilt[0].hypot(tilt[1]);
    let flat = scale(unit([tilt[0], tilt[1], 0.0]), angle.sin());
    turn(yaw, [flat[0], flat[1], angle.cos()])
}

fn heading(deg: f64) -> Point3 {
    let (s, c) = deg.to_radians().sin_cos();
    [c, s, 0.0]
}

/// 体から見た（前、右、上）を、コートの向きに直す。
fn turn(deg: f64, v: Point3) -> Point3 {
    let d = heading(deg);
    [d[0] * v[0] + d[1] * v[1], d[1] * v[0] - d[0] * v[1], v[2]]
}

fn turn_back(deg: f64, v: Point3) -> Point3 {
    let d = heading(deg);
    [d[0] * v[0] + d[1] * v[1], d[1] * v[0] - d[0] * v[1], v[2]]
}

fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

pub(crate) fn add(a: Point3, b: Point3) -> Point3 {
    std::array::from_fn(|i| a[i] + b[i])
}

fn sub(a: Point3, b: Point3) -> Point3 {
    std::array::from_fn(|i| a[i] - b[i])
}

pub(crate) fn scale(a: Point3, k: f64) -> Point3 {
    a.map(|x| x * k)
}

fn dot(a: Point3, b: Point3) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn length(a: Point3) -> f64 {
    dot(a, a).sqrt()
}

fn unit(a: Point3) -> Point3 {
    let l = length(a);
    if l < 1e-9 {
        [0.0; 3]
    } else {
        scale(a, 1.0 / l)
    }
}

fn lerp(a: Point3, b: Point3, s: f64) -> Point3 {
    add(scale(a, 1.0 - s), scale(b, s))
}
