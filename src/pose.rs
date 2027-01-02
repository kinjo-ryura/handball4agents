//! プレーの目印の間をつなぎ、時刻ごとの関節の位置を出す（棒人形）。
//!
//! 腰は足の接地と重力から、手足は腰と肩からの目標の位置から決め、膝と肘は骨の長さで解く。
//! 体の比率と姿勢の値は見た目のための仮のもので、測った値ではない。

use serde::Serialize;
use std::collections::BTreeMap;
use std::iter::successors;

use crate::catch_net;
use crate::court::End;
use crate::gait::moving;
use crate::play::{
    BALL_RADIUS, Body, Contact, DrawPath, FOOT_LENGTH, GRAVITY, Kind, PUT_DOWN, Play, Point3,
    ReleasePose, Side, Sign, Signal, Throw,
};
use crate::running;
use crate::saving::{self, Form};
use crate::scene::{Person, Phase, Team};

// 身長に対する比。
pub(crate) const THIGH: f64 = 0.245;
pub(crate) const SHANK: f64 = 0.246;
pub(crate) const TRUNK: f64 = 0.288;
pub(crate) const HEAD: f64 = 0.115;
pub(crate) const HALF_HIPS: f64 = 0.05;
pub(crate) const HALF_SHOULDERS: f64 = 0.11;
pub(crate) const UPPER_ARM: f64 = 0.186;
/// 肘から、握ったボールの中心まで。
pub(crate) const FOREARM: f64 = 0.216;
const ARM: f64 = UPPER_ARM + FOREARM;
/// 腕を伸ばして、手が届く長さ。
const REACHING_ARM: f64 = 0.98 * ARM;

/// 体の前で、両手でボールを持つ手（肩から。前、外、上。腕の長さに対する比）。
pub(crate) const HOLD: Point3 = [0.45, -0.21, -0.28];
/// ふだんの肘の側（前、外、上）。
const ELBOW_SIDE: Point3 = [-0.4, 0.5, -1.0];
/// 手が、動作の無い間の形から動作へ移る長さと、戻る長さ（秒）。
const FADE: f64 = 0.3;
pub(crate) const ANKLE_HEIGHT: f64 = 0.07;
pub(crate) const TOE_TO_ANKLE: f64 = 0.22;
/// かかとから着いた足の裏が、床に着き切るまで（秒。仮の値）。
const ROLL: f64 = 0.08;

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
/// 腰・胸・前傾・腕の `up` 以外は、トップ選手 14 人の平均の曲線を読み取った値。
/// 脚は、骨盤からではなく真下からの角度で、放す前後は試合の映像から推定した 23 本に合わせた値。
pub(crate) mod usual {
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
    /// 踏み切った脚の、腿の向き（真下から前へ）と、膝の曲がり。
    pub const TAKEOFF_LEG: &[(f64, [f64; 3])] = &[
        (-0.30, [-9.0, 27.0, 0.0]),
        (-0.20, [-12.0, 43.0, 0.0]),
        (-0.16, [-4.0, 40.0, 0.0]),
        (-0.10, [12.0, 32.0, 0.0]),
        (-0.02, [24.0, 32.0, 0.0]),
        (0.07, [28.0, 40.0, 0.0]),
    ];
    /// 反対の脚の、腿の向きと、膝の曲がりと、外への開き。
    pub const FREE_LEG: &[(f64, [f64; 3])] = &[
        (-0.40, [55.0, 120.0, 25.0]),
        (-0.32, [65.0, 125.0, 25.0]),
        (-0.20, [45.0, 95.0, 35.0]),
        (-0.10, [0.0, 37.0, 40.0]),
        (-0.06, [-8.0, 30.0, 32.0]),
        (0.01, [0.0, 43.0, 16.0]),
        (0.07, [12.0, 50.0, 10.0]),
    ];
    /// 宙にある足の、つま先の下がり（度）。
    pub const TAKEOFF_FOOT: f64 = 25.0;
    pub const FREE_FOOT: f64 = 40.0;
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
    /// 後ろの脚の、股関節と膝の曲がり。股関節は骨盤からの角度のままで、真下からとして使うと腿が前へ出すぎる。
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
    /// 方向を指した後、何の反則かを両手で示している間。
    pub const REASON: [f64; 2] = [2.6, 3.6];
    /// つかんだことは、胸の前で両肘を張り、両手の拳を突き合わせる。パッシブプレーは、頭の上で手首を交差させる。
    pub const FISTS: Point3 = [0.40, -0.21, -0.16];
    pub const CROSSED: Point3 = [0.15, -0.42, 0.80];
    pub const ELBOWS_OUT: Point3 = [0.2, 1.0, 0.0];
    /// パッシブプレーの予告合図で、上げておく手。
    pub const RAISED: Point3 = [0.12, 0.35, 0.78];
    /// ゴールキーパースローで腕を向ける所。ゴールの中央から、コートの中へ（m）。
    const IN_AREA: f64 = 3.0;

    impl Sign {
        /// 笛の、鳴り始めと鳴り終わり。
        pub fn blasts(self) -> &'static [[f64; 2]] {
            match self {
                Sign::FreeThrow | Sign::PassivePlay => &[[0.0, 0.7]],
                Sign::Goal => &[[1.10, 1.31], [1.84, 2.05]],
                Sign::ThrowOff => &[[0.0, 0.37]],
                Sign::ThrowIn | Sign::GoalkeeperThrow => &[],
            }
        }

        /// 腕で指している間。
        pub fn points(self) -> Option<[f64; 2]> {
            match self {
                Sign::FreeThrow | Sign::PassivePlay => Some([0.3, 2.3]),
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
                Sign::FreeThrow | Sign::PassivePlay | Sign::ThrowIn => Some([toward, 0.0]),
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

        /// 何の反則かを示す両手。反則でなければ無い。
        pub fn reason(self) -> Option<Point3> {
            match self {
                Sign::FreeThrow => Some(FISTS),
                Sign::PassivePlay => Some(CROSSED),
                Sign::Goal | Sign::ThrowOff | Sign::ThrowIn | Sign::GoalkeeperThrow => None,
            }
        }

        /// 笛か腕で示し始めてから、示し終えるまで。
        pub fn span(self) -> [f64; 2] {
            let reason = self.reason().map(|_| REASON);
            let all = self.blasts().iter().copied().chain(self.points());
            all.chain(reason)
                .fold([f64::MAX, f64::MIN], |[from, to], [a, b]| {
                    [from.min(a), to.max(b)]
                })
        }
    }
}

/// ボールが近いときの、守る人の構え。
pub(crate) struct Stance {
    /// 構え切るボールまでの長さと、構え始める長さ（m）。
    within: [f64; 2],
    /// 走る間は、構えを解く。
    only_still: bool,
    /// 腰の高さ（身長に対する比）と、胴の前傾（ラジアン）。
    hips: f64,
    pub lean: f64,
    /// 立つか歩いているときと、走っているときの手。
    pub hands: [Point3; 2],
    /// 守っていて、ボールがまだ遠いときの手。無ければ、下ろす。
    far: Option<Point3>,
}

/// 動作の無い間の姿。手は、使う時が近いほど上げておく。手の値は、肩から見た（前、外、上。腕の長さに対する比）。
/// 前傾はラジアン。
pub(crate) mod waiting {
    use super::{Point3, Stance};

    /// 床に立つ腰の高さ（身長に対する比）。
    pub const HIPS: f64 = 0.495;
    /// 立つときの手と、立つか歩いているときの前傾。
    pub const HANGING: Point3 = [0.22, 0.16, -0.86];
    pub const LEAN: f64 = 0.06;
    /// 歩きから走りに変わる間の速さ（m/秒）。
    pub const RUN: [f64; 2] = [2.0, 3.5];
    /// 受けるまでの秒と、そのときの手。
    pub const CATCHING: [(f64, Point3); 3] = [
        (0.9, [0.46, 0.06, -0.60]),
        (0.5, [0.44, 0.07, -0.50]),
        (0.3, [0.65, -0.04, 0.10]),
    ];
    pub(crate) const GUARDING: Stance = Stance {
        within: [4.5, 6.0],
        only_still: false,
        hips: HIPS,
        lean: 0.18,
        hands: [[0.17, 0.29, -0.80], [0.24, 0.41, -0.56]],
        far: None,
    };
    /// 構えるか緩めるのにかける長さ（秒）。
    pub const SHIFT: f64 = 0.8;
}

/// 歩くか走る人の腰と腕。長さは身長に対する比、角度は度。
pub(crate) mod going {
    use super::Point3;

    /// 歩く腰の上下の幅。速さ（m/秒）に比例する（実測）。
    pub const WAVE: f64 = 0.018;
    /// 走る人が、床を離れる時と着く時の腰の高さ。
    pub const RUNNING_HIPS: f64 = 0.475;
    /// 手の真ん中と、そこから、逆の足が前へ出たときに動く長さ。向きと単位は `waiting` の手と同じ。
    pub const WALKING: [Point3; 2] = [[0.31, 0.17, -0.78], [0.18, -0.06, 0.09]];
    pub const RUNNING: [Point3; 2] = [[0.30, 0.15, -0.58], [0.13, -0.08, 0.11]];
    /// 走る選手と審判の前傾（ラジアン）。
    pub const LEAN: f64 = 0.21;
    pub const REFEREE_LEAN: f64 = 0.02;
    /// 走る人の胸と腰が、互いに逆へねじれる角度。
    pub const CHEST_TWIST: f64 = 12.0;
    pub const HIPS_TWIST: f64 = 7.0;
    /// 斜めに走る人の腰が、胸より進む向きへ寄る角度。
    pub const HIPS_TURN: f64 = 15.0;
    /// 腕を振り切るのが、足が着くより早い分（1 歩に対する比）。
    pub const EARLY: f64 = 0.2;
    /// これより長く空いた 2 歩は、止まっていたとする（秒）。
    pub const LONGEST: f64 = 0.7;
}

/// 足で床を押して、進む向きを変える。
mod pushing {
    /// 押す力の向きを出すときの、腰の高さ（身長に対する比。仮の値）。
    pub const HIPS: f64 = 0.45;
    /// 腰の道筋を刻む長さ（秒）。
    pub const EVERY: f64 = 0.02;
    /// 両足で立ってから、止まり切るまで（秒。仮の値）。
    pub const STOP: f64 = 0.35;
    /// 抜くと見せて踏み出した足が着いたときの、その足の側への胴の傾き（度）。
    pub const SHOWING: f64 = 15.0;
    /// 切り返す足の膝の曲がり（度）。着いたときと、いちばん曲がるとき（接地の真ん中。時刻は仮の値）。
    pub const KNEE: [f64; 2] = [24.0, 63.0];
    /// 切り返す足が遠くても、腰をこれより下げず、膝を伸ばす（身長に対する比。仮の値）。
    pub const LOWEST: f64 = 0.32;
}

/// キーパー。
mod keeping {
    use super::Stance;
    use crate::saving;

    /// 打たれるのに構えた形。
    pub const READY: Stance = Stance {
        within: saving::WITHIN,
        only_still: true,
        hips: 0.395,
        lean: 0.22,
        hands: [[0.31, 0.54, -0.25]; 2],
        far: Some([0.32, 0.06, -0.67]),
    };
    /// 動き出しからの秒と、腰が横へ動いた距離（m）・速さ（m/秒）。
    pub const SHIFT: &[(f64, f64, f64)] =
        &[(0.0, 0.0, 0.0), (0.09, 0.01, 0.09), (0.19, 0.02, 0.31)];
    /// 動き出しから伸び切るまでのうち、胴と手が動き始める割合。
    pub const TRUNK_FROM: f64 = 0.5;
    pub const HAND_FROM: f64 = 0.4;
}

/// 床の近くのボールを拾う姿。値は仮のもの。
pub(crate) mod stooping {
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
pub(crate) struct Ball(Vec<(f64, Point3, Step)>);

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
        for referee in &mut referees {
            for between in &play.forewarnings {
                referee.forewarns(*between);
            }
        }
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
        let ball = Ball::new(play, |by, at| {
            figures[&by].joints(at).hand[index(play.people[&by].throwing_hand)]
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
    /// `hand` は、その人がその時に持っているボールの所。
    fn new(play: &Play, hand: impl Fn(Person, f64) -> Point3) -> Self {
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
                    let from = hand(s.by, s.release);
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
                Kind::Passive { by, at } => {
                    let at = at + PUT_DOWN;
                    let from = hand(*by, at);
                    ball.push((at, from, Step::Dropped(from)));
                }
                Kind::Touch { at, point, .. }
                | Kind::BallInGoal { at, point, .. }
                | Kind::BallOut { at, point, .. } => {
                    ball.push((*at, *point, Step::Dropped(*point)))
                }
                Kind::Block { .. }
                | Kind::Save { .. }
                | Kind::Feint { .. }
                | Kind::React { .. }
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

    /// `by` が受けて、投げて、ゴールに入るボール。どれも時刻と所で、順に、パスを放された・受けた・投げた・入った。
    pub(crate) fn shot(by: Person, keys: [(f64, Point3); 4]) -> Self {
        let [passed, caught, thrown, goal] = keys;
        let mut ball = Ball(vec![
            (passed.0, passed.1, Step::Free(passed.1)),
            (caught.0, caught.1, Step::Held(by)),
            (thrown.0, thrown.1, Step::Free(thrown.1)),
            (goal.0, goal.1, Step::Dropped(goal.1)),
        ]);
        ball.catch(goal.0);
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
    pub(crate) fn at(&self, t: f64, held: impl Fn(Person) -> Point3) -> Option<Point3> {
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

#[derive(Clone, Copy)]
struct Key {
    at: f64,
    value: Point3,
    velocity: Option<Point3>,
    /// 並べ終えた時に求めておく、この目印での傾き。
    slope: Option<Point3>,
}

/// 目印の間を、行き過ぎないようになめらかにつなぐ。
#[derive(Clone, Default)]
pub(crate) struct Track(Vec<Key>);

impl Track {
    fn push(&mut self, at: f64, value: Point3) {
        self.0.push(Key {
            at,
            value,
            velocity: None,
            slope: None,
        });
    }

    fn push_moving(&mut self, at: f64, value: Point3, velocity: Point3) {
        self.0.push(Key {
            at,
            value,
            velocity: Some(velocity),
            slope: None,
        });
    }

    pub(crate) fn from_table(table: &[(f64, Point3)]) -> Self {
        let mut track = Track::default();
        for (at, v) in table {
            track.push(*at, *v);
        }
        track.settled()
    }

    /// 順の揃っていない時刻と値から作る。
    pub(crate) fn of(keys: impl IntoIterator<Item = (f64, Point3)>) -> Self {
        let mut track = Track::default();
        for (at, v) in keys {
            track.push(at, v);
        }
        track.sorted()
    }

    fn span(&self) -> [f64; 2] {
        [self.0[0].at, self.0[self.0.len() - 1].at]
    }

    /// 時刻の順に並べ、同じ時刻なら後から足した方を残す。
    fn sorted(mut self) -> Self {
        self.0.sort_by(|a, b| a.at.total_cmp(&b.at));
        self.0.dedup_by(|later, kept| {
            let same = later.at - kept.at < 1e-6;
            if same {
                std::mem::swap(later, kept);
            }
            same
        });
        self.settled()
    }

    fn settled(mut self) -> Self {
        for i in 0..self.0.len() {
            self.0[i].slope = Some(self.slope(i));
        }
        self
    }

    /// 時刻 `t` の目印での傾き。
    fn slope_at(&self, t: f64) -> Point3 {
        let key = self.0.iter().position(|k| (k.at - t).abs() < 1e-6);
        key.map_or([0.0; 3], |i| self.slope(i))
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

    pub(crate) fn at(&self, t: f64) -> Point3 {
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
        let slope = |i: usize| k[i].slope.unwrap_or_else(|| self.slope(i));
        let (va, vb) = (slope(next - 1), slope(next));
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
    /// 止めに踏み出した足が着く時刻。踏み出さなければ無い。
    step: Option<f64>,
}

impl Saving {
    fn form(&self) -> &'static Form {
        Form::of(self.point)
    }

    /// `side` へ手を出す人の、胴の傾き（前、右）。
    fn lean(&self, side: Side) -> Point3 {
        let [forward, aside] = self.form().lean;
        [forward, side.sign() * aside, 0.0]
    }

    /// 踏み出した足が着く時刻。
    fn landed(&self) -> f64 {
        self.step.unwrap_or(self.reach)
    }

    /// 腰が沈み切る時刻。
    fn sunk(&self) -> f64 {
        (self.landed() + 0.2).min(self.hold())
    }

    /// 止めた形を解き始める時刻。
    fn hold(&self) -> f64 {
        self.reach + self.form().hold - saving::REACH
    }

    /// 動き出してから、構えに戻るまでの間か。
    fn during(&self, t: f64) -> bool {
        self.start < t && t < self.back()
    }

    /// 手と胴が、構えに戻り切る時刻。
    fn back(&self) -> f64 {
        self.hold() + self.form().rise + 0.1
    }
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

/// 着いている足ごとの、かかとの所。`Body::feet` と同じ順。
pub fn heels(body: &Body) -> Vec<[f64; 2]> {
    let facing = facing(body);
    let heel = |c: &Contact| {
        let d = heading(toe_deg(&facing, c));
        [c.toe[0] - d[0] * FOOT_LENGTH, c.toe[1] - d[1] * FOOT_LENGTH]
    };
    body.feet.iter().map(heel).collect()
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
        let ball = Ball::new(play, |by, at| people[&by].at(at));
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
        // パッシブプレーの笛は、最後のパスを受けたのと同じ時刻に鳴る。受けても、攻めるのは相手。
        told.extend(play.actions.iter().filter_map(|a| match &a.kind {
            Kind::Passive { by, at } => Some((*at, Some(by.team.other()))),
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

    /// `who` がボールに備えている度合いと、ボールの遠さによらず守っている度合い（0〜1）。攻めている間は 0。どちらが攻めているか分からなければ、備える。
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
                [self.close(who, t, within), 1.0, 0.0]
            } else {
                [0.0; 3]
            }
        };
        let sharp: Vec<Point3> = (0..=last).map(sharp).collect();
        let mut track = Track::default();
        for n in 0..=last {
            let around = (n - half..=n + half).map(|k| sharp[k.clamp(0, last) as usize]);
            let sum = around.fold([0.0; 3], add);
            track.push(
                f64::from(n) * EVERY,
                scale(sum, 1.0 / f64::from(2 * half + 1)),
            );
        }
        track.settled()
    }
}

/// 持ち始めか持ち終わりが書かれていないときに、持っていることにする長さ（秒）。
const UNTOLD: f64 = 1e4;

/// 歩くか走る人の、宙にある脚の運び。進む向きが体の前なら実測の表、後ろなら表を逆に回したもの、横なら床の近くを運ぶ。
struct Stride {
    speed: f64,
    /// 前・後ろ・横へ動いている割合。足して 1。
    ahead: f64,
    back: f64,
    aside: f64,
}

/// 後ろへ下がる人の膝の曲がりの、前へ進む人に対する割合。
const BACK_KNEE: f64 = 0.8;

/// 後ろへ下がる人の、宙の脚（前へ進む人の表を逆に回したもの）と、つま先の上がり（度）。つま先から着く。
pub(crate) fn backward(speed: f64, s: f64) -> (Point3, f64) {
    let [thigh, knee, sole] = running::swing(speed, 1.0 - s);
    (leg_shape(thigh, BACK_KNEE * knee), 0.5 * sole.min(0.0))
}

/// 横へ動く人が、足を上げる高さ（身長に対する比。仮の値）。
const SIDE_LIFT: f64 = 0.05;

pub(crate) fn side_lift(s: f64) -> f64 {
    SIDE_LIFT * (std::f64::consts::PI * s).sin()
}

/// 前・後ろ・横へ動いている割合（足して 1）。`way` は、進む向きの、腰から見た前への成分（-1〜1）。
pub(crate) fn shares(speed: f64, way: f64) -> [f64; 3] {
    // ほとんど動かない人は、歩くときのようには脚を振らず、足を少し上げて置き直す。
    let going = (speed / running::SLOWEST).min(1.0);
    let (ahead, back) = (way.max(0.0).powi(2), way.min(0.0).powi(2));
    let (ahead, back) = (going * ahead, going * back);
    [ahead, back, 1.0 - ahead - back]
}

impl Stride {
    fn new(figure: &Figure, t: f64) -> Self {
        let v = figure.velocity(t);
        let way = turn_back(figure.pelvis(t), unit(v))[0];
        let [ahead, back, aside] = shares(length(v), way);
        Stride {
            speed: length(v),
            ahead,
            back,
            aside,
        }
    }

    /// 離れた所と着く所をまっすぐ結んだ線から、足首がどれだけ離れるか（前、右、上。身長に対する比）。
    /// `aslant` は、股関節から足首への線が、真下から右へ開いている角度（ラジアン）。
    fn off_line(&self, s: f64, aslant: f64) -> Point3 {
        let ahead = |s: f64| {
            let [thigh, knee, _] = running::swing(self.speed, s);
            leg_shape(thigh, knee)
        };
        let back = |s: f64| backward(self.speed, s).0;
        let aside = |s: f64| [0.0, 0.0, side_lift(s)];
        let ways: [(f64, &dyn Fn(f64) -> Point3); 3] = [
            (self.ahead, &ahead),
            (self.back, &back),
            (self.aside, &aside),
        ];
        let ways = ways.iter().filter(|(share, _)| *share >= 1e-3);
        let foot = ways.fold([0.0; 3], |off, (share, shape)| {
            let line = lerp(shape(0.0), shape(1.0), s);
            add(off, scale(sub(shape(s), line), *share))
        });
        open_leg(foot, aslant)
    }

    /// かかとの上がり（ラジアン）。
    fn pitch(&self, s: f64) -> f64 {
        let sole = |s: f64| -running::swing(self.speed, s)[2].to_radians();
        let back = -backward(self.speed, s).1.to_radians();
        // 横へも、つま先から着く。
        self.ahead * sole(s) + self.back * back + self.aside * 0.3
    }
}

/// 足が着く時に、股関節から足首までを伸ばせる長さと、そのときに落とせる腰の高さ（身長に対する比）。
const REACHING: f64 = 0.99 * (THIGH + SHANK);
pub(crate) const LOWEST: f64 = 0.42;

/// ある時刻の腰の真ん中と、骨盤の向き。
struct Seat {
    hips: Point3,
    pelvis: f64,
    /// 腰の真ん中から股関節まで（m）。
    half: f64,
}

impl Seat {
    fn hip(&self, side: Side) -> Point3 {
        self.world([0.0, self.half * side.sign(), 0.0])
    }

    /// 腰から見た所（前、右、上）を、世界の点に直す。
    fn world(&self, local: Point3) -> Point3 {
        add(self.hips, turn(self.pelvis, local))
    }

    fn local(&self, world: Point3) -> Point3 {
        turn_back(self.pelvis, sub(world, self.hips))
    }
}

/// 足が宙にある間。
struct Swing {
    foot: Side,
    from: f64,
    to: f64,
    /// 腰から見た足首（前、右、上。m）。
    ankle: Track,
    /// かかとの上がり（ラジアン。つま先が上なら負）。
    pitch: Track,
    /// 離れる時と着く時の、つま先の向き（度）。その時の腰から半周以内の値。
    toes: [f64; 2],
}

struct Figure {
    height: f64,
    ready: Stance,
    running_lean: f64,
    /// ボールに備えている度合いと、守っている度合い（0〜1）。
    alert: Track,
    feet: Vec<Contact>,
    facing: Track,
    /// 腰の真ん中。
    floor: Track,
    /// 腰の高さ（m）と、構えて落とす分をどれだけ足すか（0〜1）。
    level: Track,
    /// 胴の傾き（前、右。ラジアン）と、`leaning` をどれだけ足すか（0〜1）。
    leans: Track,
    swings: Vec<Swing>,
    /// 歩くか走って前へ出た足が着く時刻と、そのときのつま先の上がり（ラジアン）。
    rolls: Vec<(Side, f64, f64)>,
    /// どちらの足が前か（右が 1、左が −1）。横へ動く間は 0、後ろへ動く間は逆。
    gait: Track,
    /// 走る人の胸と腰をねじらない間。腕の動作を置き終えるまでは無く、その間はねじらない。
    twisting: Option<Vec<[f64; 2]>>,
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
    /// 床を押して向きを変え始める時刻。フェイントの見せ始めと、相手を見て動き出す時。時刻の順。
    pushes: Vec<f64>,
    /// 抜くと見せ始める時刻と、踏み出して逆へ切り返す足。
    feints: Vec<(f64, Contact)>,
}

/// 床に着いている足が変わらない間。
struct Span<'a> {
    from: f64,
    to: f64,
    feet: &'a [&'a Contact],
}

/// ある時刻の、腰の所と速さ。
struct Passing {
    at: f64,
    hips: Point3,
    velocity: Point3,
}

/// 跳ぶ・床から打つ・止めるのどれかで、腰の運びが決まっている間。
struct Taken {
    from: Passing,
    until: f64,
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
        let feints = play.actions.iter().filter_map(|a| match a.kind {
            Kind::Feint { by, show, cut } if Some(by) == who => {
                let mut feet = feet.iter();
                Some((show, *feet.find(|c| (c.down - cut).abs() < 1e-6)?))
            }
            _ => None,
        });
        let feints = feints.collect();
        let pushes = play.actions.iter().filter_map(|a| match a.kind {
            Kind::Feint {
                by, show: start, ..
            }
            | Kind::React { by, start }
                if Some(by) == who =>
            {
                Some(start)
            }
            _ => None,
        });
        let mut pushes: Vec<f64> = pushes.collect();
        pushes.sort_by(f64::total_cmp);
        let mut f = Figure {
            height: body.height,
            alert: match who {
                Some(who) => known.alert(play.duration, who, ready.within),
                None => Track::from_table(&[(0.0, [0.0; 3])]),
            },
            ready,
            running_lean: if who.is_some() {
                going::LEAN
            } else {
                going::REFEREE_LEAN
            },
            feet,
            facing: facing(body),
            floor: Track::default(),
            level: Track::default(),
            leans: Track::default(),
            swings: Vec::new(),
            rolls: Vec::new(),
            gait: Track::default(),
            twisting: None,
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
                    } if Some(by) == who => {
                        let mut save = Saving {
                            start,
                            reach,
                            point,
                            step: None,
                        };
                        // 動き出す前から宙にあった足は、踏み出した足ではない。
                        let steps = body.feet.iter().filter_map(|c| {
                            let mut before = body.feet.iter();
                            let left = before.rfind(|b| b.foot == c.foot && b.down < c.down)?;
                            (start <= left.up && c.down < save.hold()).then_some([left.up, c.down])
                        });
                        // 手が伸び切るときに宙にある足。それより前に着くのは、前へ動きながら踏み替えた足。
                        let step = steps.min_by_key(|[up, down]| reach < *up || *down < reach);
                        save.step = step.map(|[_, down]| down);
                        Some(save)
                    }
                    _ => None,
                })
                .collect(),
            stoops,
            pushes,
            feints,
        };
        let legs: Vec<&Throw> = throws
            .iter()
            .filter(|s| s.leap.is_some() || braked.iter().any(|b| b.release == s.release))
            .copied()
            .collect();
        f.place_hips(&jumps, &braked, &legs);
        f.place_tilt(&throws, body.throwing_hand, &jumps, &upright);
        f.place_gait();
        f.place_arms(play, who, body.throwing_hand);
        // 腕の動作は胸から見た向きで置いてあるので、その間は胸をねじらない。
        let busy = f.arms.iter().flatten().map(Track::span);
        f.twisting = Some(busy.collect());
        f.place_swings(&legs);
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

    /// 続けて歩くか走る間、`c` で立つときの、反対の足のある側。前に着いた所と、次に着く所の真ん中。
    fn opposite(&self, c: &Contact) -> Option<Point3> {
        let near = |o: &&Contact| o.foot != c.foot && (o.down - c.down).abs() < going::LONGEST;
        let was = self.feet.iter().rfind(|o| near(o) && o.down < c.down)?;
        let next = self.feet.iter().find(|o| near(o) && o.down > c.down)?;
        Some(lerp(self.middle(was), self.middle(next), 0.5))
    }

    /// `legs` は `place_swings` と同じ。
    fn place_hips(&mut self, jumps: &[Jump], braked: &[&Throw], legs: &[&Throw]) {
        let h = self.height;
        let (mut floor, mut level) = (Track::default(), Track::default());
        let mut standing = Vec::new();
        // 走って両足が宙にある間と、片足で支える間（続く 2 歩の間に、両足が着くかどうかを問わない）。
        let (mut flights, mut stances) = (Vec::new(), Vec::new());
        let mut doubles = Vec::new();
        let mut changing = Vec::new();
        // 手を出しに跳ぶ前に足を寄せる間は、沈んだまま。
        let sunk = |t: f64| {
            let since = |j: &Jump| j.takeoff - blocking::PUSH - blocking::SINK;
            jumps
                .iter()
                .any(|j| j.blocks && since(j) < t && t < j.takeoff)
        };
        let lands = |t: f64| jumps.iter().any(|j| (j.landing - t).abs() < 1e-6);
        let leaves = |t: f64| jumps.iter().any(|j| (j.takeoff - t).abs() < 1e-6);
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
            // 着く時の高さは別に置くので、すぐ隣に置くと、その間で跳ねる。
            let long = b - a > 0.1;
            match down[i][..] {
                [] => match jumps.iter().find(|j| j.takeoff <= mid && mid < j.landing) {
                    Some(j) => {
                        let (from, to) = (self.between(&down[i - 1]), self.between(&down[i + 1]));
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
                    None => flights.push((a, b)),
                },
                [c] => {
                    // 片足だけ残して踏み替える間は、前後の両足の間を動く。
                    if before_air || after_air {
                        let v = heading(self.facing.at(mid)[0]);
                        let left = [-v[1], v[0], 0.0];
                        // 横へは両足が寄って着くので、足の上だけを通すと、腰が 1 歩ごとに止まる。
                        let inward = match self.opposite(c) {
                            Some(there) if !lands(a) && !leaves(b) => {
                                dot(sub(there, self.middle(c)), left) / 2.0
                            }
                            _ => 0.04 * h * c.foot.sign(),
                        };
                        // 着いた足の少し前を通る。
                        let ahead = scale(v, 0.08);
                        floor.push(mid, add(add(self.middle(c), scale(left, inward)), ahead));
                    }
                    if lands(a) {
                        level.push(mid, [0.41 * h, 0.0, 0.0]);
                    } else if leaves(b) {
                        level.push(mid, [0.485 * h, 0.0, 0.0]);
                    } else if long {
                        stances.push((a, b));
                    }
                }
                _ => {
                    let p = self.between(&down[i]);
                    let (landed, jumps_next) = (lands(a), leaves(b));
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
                        changing.push((mid, p));
                        // 踏み替えの一瞬で立ち上がると、体が跳ね上がる。
                        if jumps_next {
                            let crouch = [blocking::CROUCH * h, 0.0, 0.0];
                            level.push(b - blocking::PUSH, crouch);
                        } else if long {
                            doubles.push(mid);
                        }
                    }
                }
            }
        }
        // 片足の上に置いた腰のすぐ隣で両足の間に置くと、その間で腰が飛ぶ。
        changing.retain(|(t, _)| floor.0.iter().all(|k| (k.at - t).abs() >= 0.15));
        for (t, p) in &changing {
            floor.push(*t, *p);
        }
        self.floor = floor.sorted();
        let mut pushed = Vec::new();
        if !self.pushes.is_empty() {
            (self.floor, pushed) = self.push_off(&self.taken(jumps, braked), &times, &down);
        }
        let leaning = |t: f64| pushed.iter().any(|[from, to]| *from < t && t < *to);
        self.rolls = self.heel_first(legs);
        let mut closer = self.close_to_landings(times[0], &lands);
        closer.retain(|(t, _)| !leaning(*t));
        let mut floor = std::mem::take(&mut self.floor);
        floor.0.retain(|k| {
            let near = closer.iter().any(|(t, _)| (k.at - t).abs() < 0.15);
            !near || changing.iter().all(|(t, _)| *t != k.at)
        });
        for (t, hips) in closer {
            floor.push(t, hips);
        }
        self.floor = floor.sorted();
        let bent = |c: &Contact, t: f64, knee: f64| {
            self.height_over(c.foot, self.planted_ankle(c, 0.0), t, leg_length(knee) * h)
        };
        // 床を押して腰が足から離れている間は、着いている脚が届く高さより上に立てない。
        let stand = |t: f64, high: f64| {
            let down = self.feet.iter().filter(|c| c.down <= t && t < c.up);
            let down = down.filter(|_| leaning(t));
            let most = down.map(|c| bent(c, t, 0.0)).fold(f64::MAX, f64::min);
            if high - self.sink(t) > most {
                [most, 0.0, 0.0]
            } else {
                [high, 1.0, 0.0]
            }
        };
        for t in standing {
            level.push(t, stand(t, waiting::HIPS * h));
        }
        for t in doubles {
            level.push(t, [(waiting::HIPS - self.rise(t)) * h, 1.0, 0.0]);
        }
        // 走る人の腰は、両足が宙にある間は重力だけで動き、片足で支える間は沈んで跳ね返る。
        // `t` に床を離れるか着く時の、上下の速さ。
        let fall = |t: f64| {
            let mut near = flights.iter();
            let near = near.find(|(a, b)| (a - t).abs() < 1e-6 || (b - t).abs() < 1e-6);
            near.map_or(0.0, |(a, b)| GRAVITY * (b - a) / 2.0)
        };
        let light = |t: f64| {
            let low = self.fast(t) * (waiting::HIPS - going::RUNNING_HIPS);
            (waiting::HIPS - low) * h
        };
        let cuts = || self.feints.iter().map(|(_, foot)| foot);
        let low = pushing::LOWEST * h;
        for (a, b) in &flights {
            let z = (light(*b) - self.sink(*b)).min(self.reachable(*b));
            let left = cuts().find(|c| (c.up - a).abs() < 1e-6);
            let from = left.map_or(z, |c| z.min(self.leaving(c).max(low)));
            // 低く押し出した体は、まだ低いまま次の足に着く。
            let risen = from + GRAVITY / 2.0 * (b - a).powi(2);
            let landed = cuts().find(|c| (c.down - b).abs() < 1e-6);
            let to = z.min(landed.map_or(risen, |c| bent(c, *b, pushing::KNEE[0]).max(low)));
            let up = GRAVITY * (b - a) / 2.0 + (to - from) / (b - a);
            level.push_moving(*a, [from, 0.0, 0.0], [up, 0.0, 0.0]);
            level.push_moving(*b, [to, 0.0, 0.0], [up - GRAVITY * (b - a), 0.0, 0.0]);
        }
        for (a, b) in stances {
            let mid = (a + b) / 2.0;
            if let Some(c) = cuts().find(|c| c.down <= mid && mid < c.up) {
                level.push(mid, [bent(c, mid, pushing::KNEE[1]).max(low), 0.0, 0.0]);
                continue;
            }
            let sunk = (fall(a) + fall(b)) / 2.0 * (b - a) / std::f64::consts::PI;
            if sunk > 0.0 {
                level.push(mid, [light(mid) - self.sink(mid) - sunk, 0.0, 0.0]);
            } else {
                level.push(mid, stand(mid, (waiting::HIPS + self.rise(mid)) * h));
            }
        }
        let mut floor = self.floor.clone();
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
            let stepped = c.down > times[0]
                && !self.saving.iter().any(|s| s.during(c.down))
                && !sunk(c.down)
                && !stooped(c.down);
            let running = flights.iter().any(|(_, b)| (b - c.down).abs() < 1e-6);
            if stepped && !running && !lands(c.down) {
                let most = (waiting::HIPS - 0.7 * self.rise(c.down)) * h - self.sink(c.down);
                let z = self.reachable(c.down).min(most);
                level.push(c.down, [z, 0.0, 0.0]);
            }
        }
        for s in braked {
            self.stand_on_front_knee(s, &mut level);
        }
        self.level = level.sorted();
    }

    /// 向きを変える間の腰を、足で床を押す力から出し、置き直した間と一緒に返す。
    /// 床は、着いている足から腰へ向かってしか押し返さないので、逆へ切り返せるのは、腰より外に足を着いたときだけで、
    /// 宙にいる間は向きを変えられない。`down` は、`times` の間ごとの着いている足。
    fn push_off(
        &self,
        taken: &[Taken],
        times: &[f64],
        down: &[Vec<&Contact>],
    ) -> (Track, Vec<[f64; 2]>) {
        let spans = times.windows(2).zip(down).map(|(w, feet)| Span {
            from: w[0],
            to: w[1],
            feet,
        });
        let spans: Vec<Span> = spans.collect();
        let stands = |s: &Span| s.feet.len() > 1 && s.to - s.from > 0.3;
        let alone = |s: &Span| s.feet.len() == 1;
        let middle = |s: &Span| (s.from + s.to) / 2.0;
        let carried = |t: f64| Passing {
            at: t,
            hips: self.floor.at(t),
            velocity: self.velocity(t),
        };
        let still = |t: f64, s: &Span| Passing {
            at: t,
            hips: self.between(s.feet),
            velocity: [0.0; 3],
        };
        // 両足で立って、次に動き出すまでに、止まり切るか。
        let stops = |i: usize| {
            let s = &spans[i];
            let mut pushes = self.pushes.iter();
            let next = pushes.find(|t| s.from <= **t && **t < s.to);
            let goes = next.map_or(s.to - pushing::STOP, |t| *t);
            stands(s) && (i + 1 == spans.len() || goes - s.from >= pushing::STOP)
        };
        let mut floor = self.floor.clone();
        let mut pushed: Vec<[f64; 2]> = Vec::new();
        for &start in &self.pushes {
            let mut busy = taken.iter();
            let busy = busy.find(|t| t.from.at <= start && start < t.until);
            let start = busy.map_or(start, |t| t.until);
            if pushed.last().is_some_and(|p| start < p[1]) {
                continue;
            }
            let Some(now) = spans.iter().position(|s| s.from <= start && start < s.to) else {
                continue;
            };
            // 立っていれば動き出す時から、走っていれば、その前の足で立つ時から。
            let free = taken.iter().map(|t| t.until).filter(|t| *t <= start);
            let free = free.fold(0.0, f64::max);
            let before = spans[..now].iter().rfind(|s| alone(s) || stands(s));
            let from = match before {
                _ if stands(&spans[now]) && spans[now].from + 0.1 < start => {
                    still(start, &spans[now])
                }
                Some(s) if stands(s) && free < s.to => still(s.to, s),
                Some(s) if alone(s) => carried(middle(s).max(free)),
                _ => carried(start),
            };
            let stop = (now + 1..spans.len()).find(|i| stops(*i));
            let stop =
                stop.map(|i| still((spans[i].from + pushing::STOP).min(spans[i].to), &spans[i]));
            let last = || spans.iter().rfind(|s| alone(s)).map(|s| carried(middle(s)));
            let to = stop.or_else(last);
            let next = taken.iter().map(|t| &t.from).filter(|t| start < t.at);
            let Some(to) = next.chain(&to).min_by(|a, b| a.at.total_cmp(&b.at)) else {
                continue;
            };
            if to.at - from.at < 5.0 * pushing::EVERY {
                continue;
            }
            floor.0.retain(|k| k.at < from.at || to.at < k.at);
            for (t, p) in self.pushed_path(&spans, &from, to) {
                floor.push(t, p);
            }
            pushed.push([from.at, to.at]);
        }
        (floor.sorted(), pushed)
    }

    fn taken(&self, jumps: &[Jump], braked: &[&Throw]) -> Vec<Taken> {
        let jumps = jumps.iter().map(|j| Taken {
            from: Passing {
                at: j.takeoff,
                hips: self.floor.at(j.takeoff),
                velocity: self.floor.slope_at(j.takeoff),
            },
            until: j.landing,
        });
        let braked = braked.iter().filter_map(|s| {
            let (path, until) = self.braking(s)?;
            let [(at, hips), (next, there)] = [path[0], path[1]];
            let velocity = scale(sub(there, hips), 1.0 / (next - at));
            Some(Taken {
                from: Passing { at, hips, velocity },
                until,
            })
        });
        let saved = self.saving.iter().map(|s| {
            let hips = self.floor.at(s.start);
            let (_, glide) = self.lunges(s, hips);
            Taken {
                from: Passing {
                    at: s.start,
                    hips,
                    velocity: scale(glide, s.form().gliding(0.0)),
                },
                until: s.hold() + s.form().rise,
            }
        });
        jumps.chain(braked).chain(saved).collect()
    }

    /// 足の真ん中どうしの、真ん中。
    fn between(&self, feet: &[&Contact]) -> Point3 {
        let sum = feet.iter().fold([0.0; 3], |s, c| add(s, self.middle(c)));
        scale(sum, 1.0 / feet.len() as f64)
    }

    /// `from` から `to` までの腰の道筋。床を押す力の向きが、着いている足からいちばん外れないもの。
    fn pushed_path(&self, spans: &[Span], from: &Passing, to: &Passing) -> Vec<(f64, Point3)> {
        let n = ((to.at - from.at) / pushing::EVERY).round() as usize;
        let every = (to.at - from.at) / n as f64;
        let at = |i: usize| from.at + every * i as f64;
        let mut path: Vec<Point3> = vec![[0.0; 3]; n + 1];
        path[0] = from.hips;
        path[1] = add(from.hips, scale(from.velocity, every));
        path[n - 1] = sub(to.hips, scale(to.velocity, every));
        path[n] = to.hips;
        // 続く 3 点の加速が、床を押す力と釣り合う式。両端の 2 点ずつを決めて、外れの二乗の和が最も小さくなるように解く。
        // 係数は対角の前後 2 つまでしか無いので、`row` 行の `row + k - 2` 列を `left[row][k]` に置く。
        let side = every.powi(-2);
        let free = n - 3;
        let (mut left, mut right) = (vec![[0.0; 5]; free], vec![[0.0; 3]; free]);
        for first in 0..n - 1 {
            let t = at(first + 1);
            let (strength, point) = self.pushes_at(spans, t, [from.at, to.at]);
            let share = [side, -2.0 * side - strength, side];
            let rest = (0..3).fold(scale(point, -strength), |r, k| {
                sub(r, scale(path[first + k], share[k]))
            });
            let own = |k: &usize| (2..n - 1).contains(&(first + k));
            for a in (0..3).filter(own) {
                let row = first + a - 2;
                right[row] = add(right[row], scale(rest, share[a]));
                for b in (0..3).filter(own) {
                    left[row][b + 2 - a] += share[a] * share[b];
                }
            }
        }
        for i in 0..free {
            let pivot = left[i];
            for j in i + 1..(i + 3).min(free) {
                let part = left[j][i + 2 - j] / pivot[2];
                for k in i..(i + 3).min(free) {
                    left[j][k + 2 - j] -= part * pivot[k + 2 - i];
                }
                right[j] = sub(right[j], scale(right[i], part));
            }
        }
        for i in (0..free).rev() {
            let after = (i + 1..(i + 3).min(free)).fold(right[i], |r, k| {
                sub(r, scale(path[k + 2], left[i][k + 2 - i]))
            });
            path[i + 2] = scale(after, 1.0 / left[i][2]);
        }
        let path = path.into_iter().enumerate();
        path.map(|(i, p)| (at(i), p)).collect()
    }

    /// 時刻 `t` に床を押す強さ（腰が足から 1 m 離れているときの加速。m/秒²）と、押す所。宙にいる間は押せない。
    fn pushes_at(&self, spans: &[Span], t: f64, [from, to]: [f64; 2]) -> (f64, Point3) {
        let air = |s: &&Span| s.feet.is_empty();
        let now = spans.iter().position(|s| s.from <= t && t < s.to);
        let Some(i) = now.filter(|i| !air(&&spans[*i])) else {
            return (0.0, [0.0; 3]);
        };
        // 宙にいる間の分まで、床にいる間に体を支える。
        let before = spans[..i].iter().rfind(air);
        let after = spans[i..].iter().find(air);
        let flown = [before, after].into_iter().flatten();
        let flown = flown.map(|s| s.to - s.from).sum::<f64>() / 2.0;
        let landed = before.map_or(spans[0].from, |s| s.to);
        let left = after.map_or(spans[spans.len() - 1].to, |s| s.from);
        let long = left - landed;
        let strength = GRAVITY / (pushing::HIPS * self.height) * (1.0 + flown / long);
        // 両足が着いている間に、前に立っていた足から、次に立つ足へ移る。
        let here = &spans[i];
        let alone = |span: Option<&Span>| {
            let span = span.filter(|s| s.feet.len() == 1);
            self.between(span.unwrap_or(here).feet)
        };
        let was = alone(spans[..i].last().filter(|_| here.from > from));
        let (begun, done) = (here.from.max(from), here.to.min(to));
        let share = ((t - begun) / (done - begun)).clamp(0.0, 1.0);
        let point = match here.feet {
            [c] => self.middle(c),
            _ => lerp(was, alone(spans.get(i + 1)), share),
        };
        (strength, point)
    }

    /// 歩く人の腰が、片足で立つときに上がり、両足が着くときに下がる長さ（身長に対する比）。
    fn rise(&self, t: f64) -> f64 {
        going::WAVE * length(self.velocity(t)).min(waiting::RUN[0]) / 2.0
    }

    /// 足が着く時に、腰をいちばん落としても脚が届かなければ、届く所まで腰を進める。その時刻と、腰の所。
    fn close_to_landings(&self, first: f64, lands: &dyn Fn(f64) -> bool) -> Vec<(f64, Point3)> {
        let feet = self.feet.iter();
        let feet = feet.filter(|c| c.down > first && !lands(c.down));
        let closer = feet.filter_map(|c| {
            let ankle = self.planted_ankle(c, -self.toe_up(c));
            let seat = self.seat_on_floor(c.down);
            let gap = sub(ankle, seat.hip(c.foot));
            let up = LOWEST * self.height - ankle[2];
            let most = ((REACHING * self.height).powi(2) - up * up).sqrt();
            let over = gap[0].hypot(gap[1]) - most;
            let way = unit([gap[0], gap[1], 0.0]);
            (over > 0.0).then(|| (c.down, add(seat.hips, scale(way, over))))
        });
        closer.collect()
    }

    /// `t` に着く足に、脚が届く腰の高さ（m）。
    fn reachable(&self, t: f64) -> f64 {
        let leg = REACHING * self.height;
        let landing = self.feet.iter().filter(|c| (c.down - t).abs() < 1e-6);
        let high = landing.map(|c| {
            let ankle = self.planted_ankle(c, -self.toe_up(c));
            self.height_over(c.foot, ankle, t, leg)
        });
        high.fold(f64::MAX, f64::min).max(LOWEST * self.height)
    }

    /// `c` が床を離れる時に、かかとを上げて伸ばした脚が届く腰の高さ（m）。
    fn leaving(&self, c: &Contact) -> f64 {
        let pitch = Stride::new(self, c.up).pitch(0.0);
        let ankle = self.planted_ankle(c, pitch);
        self.height_over(c.foot, ankle, c.up, REACHING * self.height)
    }

    /// 長さ `leg`（m）の脚で、足首が `ankle` にある足の上に立つ腰の高さ（m）。
    fn height_over(&self, foot: Side, ankle: Point3, t: f64, leg: f64) -> f64 {
        let gap = sub(ankle, self.seat_on_floor(t).hip(foot));
        let far = gap[0].hypot(gap[1]);
        ankle[2] + (leg * leg - far * far).max(0.0).sqrt()
    }

    /// かかとから着く足の、着いた時のつま先の上がり（ラジアン）。
    fn toe_up(&self, c: &Contact) -> f64 {
        let mut rolls = self.rolls.iter();
        let own = rolls.find(|(foot, down, _)| *foot == c.foot && *down == c.down);
        own.map_or(0.0, |r| r.2)
    }

    /// 床から打つ人の腰を、後ろの足の上から、前の足の手前へ運ぶ道筋と、放した後に動き出せる時刻。
    fn braking(&self, s: &Throw) -> Option<(Vec<(f64, Point3)>, f64)> {
        let front = self.feet.iter().find(|c| c.down == s.plant)?;
        let toe = [front.toe[0], front.toe[1], 0.0];
        let back = self
            .feet
            .iter()
            .rfind(|c| c.foot != front.foot && c.down < front.down);
        let beat = Beat::new(s);
        let way = match back {
            Some(c) => unit(sub(toe, [c.toe[0], c.toe[1], 0.0])),
            None => heading(self.chest(s.release)),
        };
        let mut path: Vec<_> = back.map(|c| (c.down, self.middle(c))).into_iter().collect();
        for (at, behind) in standing::HIPS_BEHIND {
            let t = beat.time(*at);
            if t > s.plant - 0.06 {
                path.push((t, sub(toe, scale(way, behind * self.height))));
            }
        }
        // 放した後は、止まった所から次の足の上まで、時間をかけて動く。
        let until = path.last()?.0 + 0.25;
        Some((path, until))
    }

    fn brake_on_front_foot(&self, s: &Throw, floor: &mut Track) {
        let Some((path, until)) = self.braking(s) else {
            return;
        };
        floor.0.retain(|k| k.at < path[0].0 || until < k.at);
        for (t, hips) in path {
            floor.push(t, hips);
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
            let bend = knee.at(beat.table(t))[0];
            let z = self.height_over(front.foot, ankle, t, leg_length(bend) * h);
            level.push(t, [z.clamp(0.42 * h, 0.505 * h), 0.0, 0.0]);
        }
    }

    /// 今いる所から、踏み出した足が着く所の手前へ腰を移す。放す前はほとんど動かない。
    fn shift_to_save(&self, s: &Saving, floor: &mut Track, level: &mut Track) {
        let h = self.height;
        let from = self.floor.at(s.start);
        let form = s.form();
        let (aside, glide) = self.lunges(s, from);
        let gone = |after: f64, moved: Point3| {
            let on = scale(glide, form.glided(after));
            add(from, add(moved, on))
        };
        let to = gone(saving::REACH, scale(aside, form.moved(saving::REACH)));
        let way = unit(aside);
        let end = s.hold();
        // 立ったら、足の所から出した腰へ戻る。
        let back = end + form.rise;
        for track in [&mut *floor, &mut *level] {
            track.0.retain(|k| k.at < s.start || back < k.at);
        }
        for (after, moved, speed) in keeping::SHIFT {
            if s.start + after < s.reach - 0.05 {
                let p = gone(*after, scale(way, *moved));
                let on = scale(glide, form.gliding(*after));
                floor.push_moving(s.start + after, p, add(scale(way, *speed), on));
            }
        }
        if s.landed() > s.reach {
            floor.push(s.reach, to);
        }
        for t in [s.landed(), end] {
            let after = t - s.start;
            floor.push_moving(t, gone(after, aside), scale(glide, form.gliding(after)));
        }
        let up = self.stretch(s, to);
        let [low, sunk] = form.hips.map(|hips| [hips * h + up, 0.0, 0.0]);
        floor.push(back, self.floor.at(back));
        let stands = [waiting::HIPS * h, 1.0, 0.0];
        level.push(s.start, stands);
        level.push(back, stands);
        level.push(s.reach, low);
        level.push(s.sunk(), sunk);
        level.push(end, sunk);
    }

    /// 胴を傾けても手が届かない高い球へ、脚を伸ばして腰を上げる分（m）。立った高さより上へは伸ばさない。
    fn stretch(&self, s: &Saving, [x, y, _]: Point3) -> f64 {
        let (h, chest) = (self.height, self.chest(s.reach));
        let low = s.form().hips[0] * h;
        if s.point[2] < low + TRUNK * h {
            return 0.0;
        }
        let side = side_of(chest, sub(s.point, [x, y, 0.0]));
        let bending = self.bending(side, [x, y, low], chest, s.lean(side), s.point);
        let short = bending.filter_map(|(_, [x, y, z])| {
            let left = (REACHING_ARM * h).powi(2) - x * x - y * y;
            (left >= 0.0).then(|| z - left.sqrt())
        });
        // ちょうどの高さだと、計算の丸めで、傾けても届かないことになる。
        let short = short.fold(f64::MAX, f64::min) + 1e-6;
        short.clamp(0.0, waiting::HIPS * h - low)
    }

    /// `from` から止めに行く人の腰が、横へ動く分と、それまでの勢いで前へ進む分。どちらも、踏み出した足が着く所から決まる。
    fn lunges(&self, s: &Saving, from: Point3) -> (Point3, Point3) {
        let Some(c) = self.feet.iter().find(|c| s.step == Some(c.down)) else {
            return ([0.0; 3], [0.0; 3]);
        };
        let (form, chest, side) = (s.form(), self.chest(s.reach), c.foot.sign());
        let [front, aside, _] = turn_back(chest, sub(self.middle(c), from));
        let aside = side * form.shifted(side * aside);
        let glide = (front - form.out[0]).max(0.0) / form.landed();
        (
            turn(chest, [0.0, aside, 0.0]),
            turn(chest, [glide, 0.0, 0.0]),
        )
    }

    fn velocity(&self, t: f64) -> Point3 {
        scale(sub(self.floor.at(t + 0.02), self.floor.at(t - 0.02)), 25.0)
    }

    /// 動いている度合い（0〜1）。セーブの横への踏み出しは数えない。
    fn running(&self, t: f64) -> f64 {
        let run = moving(length(self.velocity(t)));
        self.saving.iter().fold(run, |run, s| {
            let begun = smooth((t - s.start) / 0.2 + 1.0);
            run * (1.0 - begun * smooth((s.back() + 0.5 - t) / 0.4))
        })
    }

    /// 立つか歩いていれば 0、走っていれば 1。
    fn fast(&self, t: f64) -> f64 {
        fast(self.velocity(t))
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
        let easy = waiting::LEAN + self.fast(t) * (self.running_lean - waiting::LEAN);
        easy + self.alert(t) * (self.ready.lean - easy)
    }

    /// 胴の傾き（前、右。ラジアン）。
    fn tilt(&self, t: f64) -> Point3 {
        let [forward, right, share] = self.leans.at(t);
        [forward + share * self.leaning(t), right, 0.0]
    }

    fn planted_ankle(&self, c: &Contact, pitch: f64) -> Point3 {
        ankle_on(c, heading(toe_deg(&self.facing, c)), pitch)
    }

    fn hips(&self, t: f64) -> Point3 {
        let p = self.floor.at(t);
        let [up, share, _] = self.level.at(t);
        [p[0], p[1], up - share * self.sink(t)]
    }

    fn chest(&self, t: f64) -> f64 {
        let front = self.facing.at(t)[0];
        // 腰の道筋を置く前にも呼ばれるので、ねじらない間は速さを見ない。
        match self.twist(t) {
            0.0 => front,
            twist => front - going::CHEST_TWIST * self.fast(t) * twist,
        }
    }

    /// 前へ出る足と逆の肩を前へ出している度合い（右足が前なら正）。走っている度合いを掛けて使う。
    fn twist(&self, t: f64) -> f64 {
        let Some(busy) = &self.twisting else {
            return 0.0;
        };
        let busy = busy.iter().map(|span| within(*span, t));
        self.gait.at(t)[0] * (1.0 - busy.fold(0.0, f64::max))
    }

    fn place_gait(&mut self) {
        let mut gait = Track::default();
        for c in &self.feet {
            let last = gait.0.last();
            let (before, was) = last.map_or((f64::MIN, [0.0; 3]), |k| (k.at, k.value));
            let step = (c.down - before).min(going::LONGEST);
            // 着地の両足のように、続けて着く足は数えない。
            if step < 0.15 {
                continue;
            }
            let at = c.down - going::EARLY * step;
            if at - before > going::LONGEST {
                gait.push_moving(at - going::LONGEST, was, [0.0; 3]);
            }
            let ahead = turn_back(self.chest(c.down), unit(self.velocity(c.down)))[0];
            gait.push_moving(at, [ahead * c.foot.sign(), 0.0, 0.0], [0.0; 3]);
        }
        self.gait = gait;
    }

    /// 骨盤の向き。速く走る間は胸より少し進む向きに寄り、シュートで跳ぶ間は連動の表に従う。
    /// 歩くか構えて動く人は、横や後ろへでも、胸と同じ向きのまま。
    fn pelvis(&self, t: f64) -> f64 {
        let v = self.velocity(t);
        let front = self.facing.at(t)[0];
        let turn = wrap(v[1].atan2(v[0]).to_degrees() - front);
        let aside = smooth(turn.abs() / 45.0) * (1.0 - smooth((turn.abs() - 75.0) / 30.0));
        let run = front
            + fast(v) * going::HIPS_TURN * aside * turn.signum()
            + going::HIPS_TWIST * fast(v) * self.twist(t);
        self.throwing.iter().fold(run, |run, s| {
            let shoot = s.aim + s.hand * s.turn * s.pelvis.at(s.beat.table(t))[0];
            let on = smooth((t - s.join) / s.joining) * smooth((s.settle + 0.4 - t) / 0.3);
            run + on * (shoot - run)
        })
    }

    fn neck(&self, hips: Point3, chest: f64, tilt: Point3) -> Point3 {
        add(hips, scale(trunk(chest, tilt), TRUNK * self.height))
    }

    fn shoulder_on(&self, side: Side, neck: Point3, chest: f64, tilt: Point3) -> Point3 {
        let [_, right, _] = trunk_axes(tilt);
        let out = scale(right, HALF_SHOULDERS * self.height * side.sign());
        add(neck, turn(chest, out))
    }

    fn shoulder(&self, side: Side, t: f64, tilt: Point3) -> Point3 {
        let chest = self.chest(t);
        self.shoulder_on(side, self.neck(self.hips(t), chest, tilt), chest, tilt)
    }

    /// 手が目標に届くまで、胴を目標の方へ傾ける。届かなければ、いちばん近づく所まで。傾けすぎると、肩が下がって離れる。
    fn reach(&self, side: Side, t: f64, from: Point3, target: Point3) -> Point3 {
        let (mut best, mut least) = (from, f64::MAX);
        for (tilt, gap) in self.bending(side, self.hips(t), self.chest(t), from, target) {
            let far = length(gap);
            if far < least {
                (best, least) = (tilt, far);
            }
            if least <= REACHING_ARM * self.height {
                break;
            }
        }
        best
    }

    /// 腰が `hips` にある人が、胴を `from` から `target` の方へ傾けていくときの、傾きと、肩から `target` まで。
    fn bending(
        &self,
        side: Side,
        hips: Point3,
        chest: f64,
        from: Point3,
        target: Point3,
    ) -> impl Iterator<Item = (Point3, Point3)> {
        let bent = move |tilt: Point3| {
            let shoulder = self.shoulder_on(side, self.neck(hips, chest, tilt), chest, tilt);
            (tilt, sub(target, shoulder))
        };
        let more = move |(tilt, gap): &(Point3, Point3)| {
            let local = turn_back(chest, [gap[0], gap[1], 0.0]);
            Some(bent(add(*tilt, scale(unit(local), 0.01))))
        };
        successors(Some(bent(from)), more).take(61)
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
            for (at, lean) in trunk {
                let [forward, aside] = throwing_slope(*at, *lean, last, pose);
                let side = -hand.sign() * aside;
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
            let bent = self.reach(side, s.reach, s.lean(side), s.point);
            tilt.push(s.start + keeping::TRUNK_FROM * (s.reach - s.start), ready);
            tilt.push(s.reach, bent);
            tilt.push(s.hold(), bent);
            // 戻り切る前に拾うなら、起き上がらずに拾う。
            let stoops = |(at, _): &(f64, Point3)| at - stooping::DOWN < s.back() && s.hold() < *at;
            if !self.stoops.iter().any(stoops) {
                tilt.push(s.back(), ready);
            }
        }
        // 倒す前と起きた後が、投げている途中なら、投げる動きのほうに任せる。
        let throwing = |t: f64| throws.iter().any(|s| s.draw < t && t < settle(s) + 0.1);
        for (show, out) in &self.feints {
            let cut = out.down;
            let mut feet = self.feet.iter();
            let Some(stood) = feet.rfind(|c| c.foot != out.foot && c.down < cut) else {
                continue;
            };
            let way = unit(sub(self.middle(out), self.middle(stood)));
            let way = turn_back(self.chest(cut), way);
            // 抜ける側の足が着くまでに起こす。
            let next = self.feet.iter().find(|c| c.down > cut);
            let keys = [
                Some((*show, ready)),
                Some((cut, scale(way, pushing::SHOWING.to_radians()))),
                next.map(|c| (c.down, ready)),
            ];
            for (t, lean) in keys.into_iter().flatten().filter(|(t, _)| !throwing(*t)) {
                tilt.push(t, lean);
            }
        }
        let mut bend = |at: f64, bent: Point3| {
            let keys = [
                (at - stooping::DOWN, ready),
                (at, bent),
                (at + stooping::UP, ready),
            ];
            let free =
                |t: f64| !throwing(t) && (at <= t || !self.saving.iter().any(|s| s.during(t)));
            for (t, lean) in keys.into_iter().filter(|(t, _)| free(*t)) {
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
            let arm = REACHING_ARM * self.height;
            let down = (arm * arm - gap[0].powi(2) - gap[1].powi(2)).max(0.0);
            let short = -gap[2] - down.sqrt();
            for k in self.level.0.iter_mut().filter(|k| k.at == *at) {
                k.value[0] -= short.max(0.0);
            }
        }
        self.level = std::mem::take(&mut self.level).settled();
        self.leans = tilt.sorted();
    }

    fn near_hand(&self, t: f64, target: Point3) -> Side {
        side_of(self.chest(t), sub(target, self.hips(t)))
    }

    fn seat(&self, t: f64) -> Seat {
        Seat {
            hips: self.hips(t),
            ..self.seat_on_floor(t)
        }
    }

    /// 高さを決める前の腰。
    fn seat_on_floor(&self, t: f64) -> Seat {
        Seat {
            hips: self.floor.at(t),
            pelvis: self.pelvis(t),
            half: HALF_HIPS * self.height,
        }
    }

    /// 滑り込んで伸ばした脚の、かかとを床に残してつま先が上がる角度（ラジアン）。立てば下ろす。ほかの足は 0。
    fn on_heel(&self, c: &Contact, t: f64) -> f64 {
        let save = self.saving.iter().find(|s| s.step == Some(c.down));
        save.map_or(0.0, |s| {
            let risen = smooth((t - s.hold()) / s.form().rise);
            (1.0 - risen) * s.form().toe_up.to_radians()
        })
    }

    /// 床に着いている足。脚が届かなければ、つま先を残してかかとを上げる。
    /// `seat` は、時刻 `t` の腰。
    fn planted(&self, c: &Contact, t: f64, seat: &Seat) -> (Point3, f64) {
        let hip = seat.hip(c.foot);
        let reach = 0.995 * (THIGH + SHANK) * self.height;
        let way = heading(toe_deg(&self.facing, c));
        let ankle = |pitch: f64| ankle_on(c, way, pitch);
        let on_heel = self.on_heel(c, t);
        if on_heel > 0.0 {
            return (ankle(-on_heel), -on_heel);
        }
        if t < c.down + ROLL {
            let toe_up = self.toe_up(c);
            if toe_up > 0.0 {
                let pitch = -toe_up * (1.0 - smooth((t - c.down) / ROLL));
                return (ankle(pitch), pitch);
            }
        }
        // 着いた直後は、脚を前に伸ばして足の裏で受ける。
        // 真上から着くときは、つま先から着く。
        let flat = sub(hip, ankle(0.0));
        let behind = self.back_knee(c, t);
        let on_toes = behind.is_some() || t > (c.down + c.up) / 2.0 || flat[0].hypot(flat[1]) < 0.4;
        let reach = behind.unwrap_or(reach);
        let far = |step: u32| length(sub(hip, ankle(0.01 * f64::from(step))));
        // 腰がつま先より後ろにあると、かかとを上げきっても届かず、足首が腰から離れていく。
        let short = |step: u32| far(step) > reach && far(step + 1) < far(step);
        let (mut step, mut end) = (0, if on_toes && short(0) { 120 } else { 0 });
        while step < end {
            let middle = (step + end) / 2;
            if short(middle) {
                step = middle + 1;
            } else {
                end = middle;
            }
        }
        let pitch = 0.01 * f64::from(step);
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

    /// 前へ歩くか走って、かかとから着く足。
    fn heel_first(&self, throws: &[&Throw]) -> Vec<(Side, f64, f64)> {
        let moving = |c: &&Contact| {
            let near = |from: f64, to: f64| from - 0.5 < c.down && c.down < to;
            let throws = throws.iter().any(|s| near(s.draw, settle(s) + 0.5));
            let saves = self.saving.iter().any(|s| near(s.start, s.back()));
            !throws && !saves
        };
        let feet = self.feet.iter().filter(moving);
        let feet = feet.map(|c| {
            let stride = Stride::new(self, c.down);
            let toe_up = -stride.ahead * stride.pitch(1.0);
            (c.foot, c.down, toe_up * smooth(2.0 * stride.speed - 1.0))
        });
        feet.filter(|(.., toe_up)| *toe_up > 0.0).collect()
    }

    /// `throws` は、脚も連動の表で動かすもの（跳ぶか、前の足で止まる）だけ。
    fn place_swings(&mut self, throws: &[&Throw]) {
        let k = self.height / 1.85;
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
                let out = 0.05 * self.height * side.sign();
                let (mut track, mut stride, mut hang) = (Track::default(), None, None);
                let (seat_off, seat_on) = (self.seat(a), self.seat(b));
                let (leaving, left) = self.planted(from, a, &seat_off);
                let (landing, lands) = self.planted(to, b, &seat_on);
                let (off, on) = (seat_off.local(leaving), seat_on.local(landing));
                track.push(a, off);
                track.push(b, on);
                // 腿の向きと膝の曲がりから、腰から見た足首を出す。
                let mut bend = |table: &[(f64, Point3)], beat: Beat, takeoff: f64| {
                    let table = Track::from_table(table);
                    let [first, last] = table.span();
                    let (first, last) = (beat.time(first).max(takeoff), beat.time(last));
                    let shape = |t: f64| {
                        let [thigh, knee, open] = table.at(beat.table(t));
                        let [forward, _, up] = scale(leg_shape(thigh, knee), self.height);
                        open_leg([forward, out, up], side.sign() * open.to_radians())
                    };
                    // 走りながら投げる人の足は、表より後ろで離れるので、そこから寄せていく。
                    // 所だけを寄せると、途中の脚が短くなって膝が曲がりすぎるので、脚の長さも合わせる。
                    let left = sub(off, shape(a));
                    let longer = length(off) - length(shape(a));
                    for n in 0..=24 {
                        let t = first + (last - first) * f64::from(n) / 24.0;
                        if t < a + 0.07 || b - 0.07 < t {
                            continue;
                        }
                        let still = 1.0 - smooth((t - a) / 0.25);
                        let p = add(shape(t), scale(left, still));
                        let leg = length(shape(t)) + still * longer;
                        track.push(t, scale(p, leg / length(p)));
                    }
                };
                let takeoff = throw.and_then(|s| s.leap).map(|l| l.takeoff);
                let from_floor = throw.filter(|s| s.leap.is_none());
                match (throw, takeoff) {
                    (Some(s), Some(takeoff)) if (a - takeoff).abs() < 1e-6 => {
                        bend(usual::TAKEOFF_LEG, Beat::new(s), takeoff);
                        hang = Some(usual::TAKEOFF_FOOT.to_radians());
                    }
                    (Some(s), Some(takeoff)) if a < takeoff && takeoff < b => {
                        bend(usual::FREE_LEG, Beat::new(s), takeoff);
                        hang = Some(usual::FREE_FOOT.to_radians());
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
                        || self.saving.iter().any(|s| s.start < b && a < s.back()) =>
                    {
                        // 横へ踏み出す足と、横向きのまま前へ出す足は、床の近くをまっすぐ運ぶ。
                        let lunge = self.saving.iter().find(|s| s.step == Some(b));
                        for n in 1..8 {
                            let s = f64::from(n) / 8.0;
                            let t = a + s * (b - a);
                            // 打つ前の足は、早めに前へ出して待つ。
                            let far = if from_floor.is_some() {
                                s.powf(0.75)
                            } else if let Some(save) = lunge {
                                // 手が伸び切るときに、脚も伸び切る。
                                ((t - a) / (save.reach.min(b) - a)).min(1.0)
                            } else {
                                s
                            };
                            let mut p = lerp(leaving, landing, smooth(far));
                            p[2] += 0.08 * (std::f64::consts::PI * s).sin();
                            track.push(t, self.seat(t).local(p));
                        }
                    }
                    _ => {
                        // 離れる所と着く所は床の足で決まっているので、その間を、実測の脚の運びに沿わせる。
                        let stride = stride.insert(Stride::new(self, (a + b) / 2.0));
                        let mut cuts = self.feints.iter().map(|(_, foot)| foot.down);
                        let cutting = cuts.any(|cut| a < cut && cut < b);
                        for n in 1..10 {
                            let s = f64::from(n) / 10.0;
                            let t = a + s * (b - a);
                            let mut line = lerp(off, on, s);
                            if cutting {
                                line[2] = lerp(leaving, landing, s)[2] - self.hips(t)[2];
                            }
                            let hip = seat_off.half * side.sign();
                            let aslant = (line[1] - hip).atan2(-line[2]);
                            let mut bow = scale(stride.off_line(s, aslant), self.height);
                            // 切り返しで腰が沈む間も、宙の足は床から上げて運ぶ。
                            if cutting {
                                bow[2] = bow[2].max(side_lift(s) * self.height);
                            }
                            track.push(t, add(line, bow));
                        }
                    }
                }
                let mut pitch = Track::default();
                for n in 0..=10 {
                    let s = f64::from(n) / 10.0;
                    let own = match (&stride, hang) {
                        (Some(stride), _) => left + smooth(5.0 * s) * (stride.pitch(s) - left),
                        (None, Some(hang)) => left + smooth(3.0 * s) * (hang - left),
                        // かかとで着いていた足は、つま先で押さずに離れる。
                        (None, None) if left < 0.0 => left * (1.0 - smooth(5.0 * s)),
                        (None, None) => 0.9 * (1.0 - s) * (1.0 - s * s),
                    };
                    let own = own + smooth(5.0 * s - 4.0) * (lands - own);
                    pitch.push(a + s * (b - a), [own, 0.0, 0.0]);
                }
                // 腰との差は床にある時に決める。宙で決め直すと、真後ろを越えたときに裏返る。
                let toes = [(from, &seat_off), (to, &seat_on)]
                    .map(|(c, seat)| wrap(toe_deg(&self.facing, c) - seat.pelvis) + seat.pelvis);
                swings.push(Swing {
                    foot: side,
                    from: a,
                    to: b,
                    ankle: track.sorted(),
                    pitch: pitch.settled(),
                    toes,
                });
            }
        }
        self.swings = swings;
    }

    /// 足首と、かかとの上がり（ラジアン）と、つま先の向き。
    fn foot(&self, side: Side, t: f64, seat: &Seat) -> (Point3, f64, f64) {
        if let Some(c) = self
            .feet
            .iter()
            .find(|c| c.foot == side && c.down <= t && t < c.up)
        {
            let (ankle, pitch) = self.planted(c, t, seat);
            return (ankle, pitch, toe_deg(&self.facing, c));
        }
        let mut swings = self.swings.iter();
        if let Some(swing) = swings.find(|s| s.foot == side && s.from <= t && t < s.to) {
            let (a, b) = (swing.from, swing.to);
            let mut ankle = seat.world(swing.ankle.at(t));
            let hip = seat.hip(side);
            let gap = sub(ankle, hip);
            let leg = 0.995 * (THIGH + SHANK) * self.height;
            ankle = add(hip, scale(gap, (leg / length(gap)).min(1.0)));
            let s = (t - a) / (b - a);
            let pitch = swing.pitch.at(t)[0];
            ankle[2] = ankle[2].max(ankle_from(TOE_TO_ANKLE - FOOT_LENGTH, pitch.min(0.0))[1]);
            // 離れた足の向きから、次に着く足の向きへ、腰に付いて回る。
            let pelvis = seat.pelvis;
            let [left, next] = swing.toes.map(|deg| deg - pelvis);
            let yaw = pelvis + smooth(1.0 - 3.0 * s) * left + smooth(3.0 * s - 2.0) * next;
            return (ankle, above_floor(ankle, pitch), yaw);
        }
        // 最後の接地の後。
        let last = self.feet.iter().rfind(|c| c.foot == side);
        match last {
            Some(c) if t >= c.up => {
                let left = self.seat(c.up);
                let ankle = seat.world(left.local(self.planted(c, c.up, &left).0));
                (ankle, above_floor(ankle, 0.6), seat.pelvis)
            }
            _ => {
                let rest = [0.0, HALF_HIPS * side.sign(), -0.47];
                (seat.world(scale(rest, self.height)), 0.0, seat.pelvis)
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

    fn place_arms(&mut self, play: &Play, who: Option<Person>, hand: Side) {
        let (throwing, other) = (index(hand), index(hand.other()));
        let mut elbow = Track::default();
        let mut own: Vec<(f64, &Kind)> = play
            .actions
            .iter()
            .filter_map(|a| match &a.kind {
                Kind::Catch { by, at, .. } if Some(*by) == who => Some((*at, &a.kind)),
                Kind::Throw(s) if Some(s.by) == who => Some((s.release, &a.kind)),
                Kind::Block { by, raise, .. } if Some(*by) == who => Some((*raise, &a.kind)),
                Kind::Save { by, start, .. } if Some(*by) == who => Some((*start, &a.kind)),
                Kind::Passive { by, at } if Some(*by) == who => Some((at + PUT_DOWN, &a.kind)),
                _ => None,
            })
            .collect();
        own.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut found: Vec<[Vec<(f64, Point3)>; 2]> = Vec::new();
        // 始まる前から持っていた人と、終わりに持っている人は、いつ受けたか、いつ投げるかが書かれていない。
        let handling = play.state.ball.handling.as_ref();
        if handling.is_some_and(|h| Some(h.by) == who && h.phase == Phase::Held)
            && let None | Some((_, Kind::Throw(_) | Kind::Passive { .. })) = own.first()
        {
            let mut held = vec![(-UNTOLD, HOLD)];
            if own.is_empty() {
                held.push((UNTOLD, HOLD));
            }
            found.push([held.clone(), held]);
        }
        for (i, (_, kind)) in own.iter().enumerate() {
            // 受けた人が投げるか落とすまでは、ボールを持ち続ける 1 つの動作。
            let holding = matches!(kind, Kind::Throw(_) | Kind::Passive { .. })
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
                        arms[index(side)].push((at + 0.18, HOLD));
                        if i + 1 == own.len() {
                            arms[index(side)].push((at + UNTOLD, HOLD));
                        }
                    }
                }
                Kind::Throw(s) => {
                    let thrown = throwing_arms(s, hand.sign(), |t| self.tilt(t));
                    arms[throwing].extend(thrown.throwing);
                    arms[other].extend(thrown.other);
                    for (at, v) in thrown.elbow {
                        elbow.push(at, v);
                    }
                }
                Kind::Passive { at, .. } => {
                    for arm in arms.iter_mut() {
                        arm.push((at + PUT_DOWN, HOLD));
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
                Kind::Save { start, .. } => {
                    let Some(s) = self.saving.iter().find(|s| s.start == *start) else {
                        continue;
                    };
                    let near = self.near_hand(s.reach, s.point);
                    let hips = self.hips(s.reach);
                    let (ahead, aside, up) = s.form().far_hand;
                    let off = turn(self.chest(s.reach), [ahead, near.sign() * aside, 0.0]);
                    let mut far = add(hips, off);
                    far[2] = up.map_or(s.point[2], |up| hips[2] + up);
                    // 手は、放す頃に出始める。
                    let from = s.start + keeping::HAND_FROM * (s.reach - s.start);
                    let back = s.back();
                    let far = self.hand_at(near.other(), s.reach, far);
                    // 球を待つ手は、腰が沈んでも、球の来る所に残す。
                    let waits = [s.reach, s.landed(), s.sunk(), s.hold()];
                    let waits = waits.map(|at| at.max(s.reach));
                    let waits = waits.map(|at| (at, self.hand_at(near, at, s.point)));
                    arms[index(near)].extend(waits);
                    arms[index(near.other())].extend([(s.reach, far), (s.hold(), far)]);
                    for side in SIDES {
                        let rests = [from, back].map(|at| (at, self.rest(side, at)));
                        arms[index(side)].extend(rests);
                    }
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
        use signalling::{ELBOWS_OUT, LIFT, MOUTH, REASON, UP};
        let Signal { at, shows, .. } = *signal;
        let still = |[from, to]: [f64; 2], v| Track::from_table(&[(at + from, v), (at + to, v)]);
        let raised = if shows.reason().is_some() { UP } else { 0.0 };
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
        if let Some(hands) = shows.reason() {
            for side in SIDES {
                self.arms[index(side)].push(still(REASON, hands));
                self.elbows[index(side)].push(still(REASON, ELBOWS_OUT));
            }
        }
    }

    /// 審判が、パッシブプレーの予告合図で、`from` から `to` まで右腕を上げておく。
    fn forewarns(&mut self, [from, to]: [f64; 2]) {
        use signalling::{ELBOWS_OUT, RAISED};
        let up = from + FADE;
        let still = |v| Track::from_table(&[(up, v), (to.max(up + 0.01), v)]);
        let right = index(Side::Right);
        self.arms[right].push(still(RAISED));
        self.elbows[right].push(still(ELBOWS_OUT));
    }

    /// `held` の胴を、両脇からつかむ手。
    fn grips(&self, held: &Figure, grab: f64, at: f64) -> [Track; 2] {
        let parts = ((at - grab) / 0.05).ceil();
        SIDES.map(|side| {
            let mut track = Track::default();
            for n in 0..=parts as u32 {
                let t = grab + (at - grab) * f64::from(n) / parts;
                let hips = held.hips(t);
                let middle = lerp(held.neck(hips, held.chest(t), held.tilt(t)), hips, 0.4);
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
        let (hand, swing) = self.idle(t);
        add(hand, scale(swing, -side.sign()))
    }

    /// 動作の無い間の手と、右足が前に出ているときに左手が前へ出る分。
    fn idle(&self, t: f64) -> (Point3, Point3) {
        let (moving, fast) = (self.running(t), self.fast(t));
        let walking = lerp(waiting::HANGING, going::WALKING[0], moving);
        let guarding = self.alert.at(t)[1];
        let walking = self
            .ready
            .far
            .map_or(walking, |far| lerp(walking, far, guarding));
        let easy = lerp(walking, going::RUNNING[0], fast);
        let ready = lerp(self.ready.hands[0], self.ready.hands[1], fast);
        let hand = lerp(easy, ready, self.alert(t));
        let swing = lerp(scale(going::WALKING[1], moving), going::RUNNING[1], fast);
        (hand, scale(swing, self.gait.at(t)[0]))
    }

    fn joints(&self, t: f64) -> Joints {
        let h = self.height;
        let tilt = self.tilt(t);
        let (chest, seat) = (self.chest(t), self.seat(t));
        let neck = self.neck(seat.hips, chest, tilt);
        let head = add(neck, scale(trunk(chest, scale(tilt, 0.5)), HEAD * h));
        let shoulder = SIDES.map(|s| self.shoulder_on(s, neck, chest, tilt));
        let hip = SIDES.map(|s| seat.hip(s));
        let (idle, swing) = self.idle(t);
        let hand = SIDES.map(|s| {
            let v = blend(add(idle, scale(swing, -s.sign())), &self.arms[index(s)], t);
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
        let feet = SIDES.map(|s| self.foot(s, t, &seat));
        let knee = SIDES.map(|s| {
            // 膝は、腰の向きとつま先の向きの間を向く。同じ重さだと、逆を向いたときに裏返る。
            let bend = add(
                turn(seat.pelvis, [1.5, 0.18 * s.sign(), 0.15]),
                heading(feet[index(s)].2),
            );
            bent(hip[index(s)], feet[index(s)].0, THIGH * h, SHANK * h, bend)
        });
        let sole = |(ankle, pitch, yaw): (Point3, f64, f64), forward: f64| {
            let [ahead, up] = ankle_from(forward, pitch);
            add(ankle, turn(yaw, [-ahead, 0.0, -up]))
        };
        Joints {
            head,
            neck,
            hips: seat.hips,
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

pub(crate) fn fast(velocity: Point3) -> f64 {
    let [walk, run] = waiting::RUN;
    smooth((length(velocity) - walk) / (run - walk))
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

/// 腿の、真下から前への角度と、膝の曲がり（度）から、股関節から見た足首（前、右、上。身長に対する比）を出す。
pub(crate) fn leg_shape(thigh: f64, knee: f64) -> Point3 {
    let (hs, hc) = thigh.to_radians().sin_cos();
    let (ks, kc) = (thigh - knee).to_radians().sin_cos();
    [THIGH * hs + SHANK * ks, 0.0, -THIGH * hc - SHANK * kc]
}

/// 脚を `aslant`（ラジアン）だけ右へ開いたときの足首。膝を曲げた脚は、脚の線に沿って縮む。
/// 真上へ上げると、横へ開いた脚が、開いたまま跳ね上がる。
pub(crate) fn open_leg([forward, right, up]: Point3, aslant: f64) -> Point3 {
    let (out, down) = aslant.sin_cos();
    [forward, right - up * out, up * down]
}

/// つま先（向きは `way`）を床に残して、かかとを `pitch` だけ上げたときの足首。負なら、かかとを残してつま先を上げる。
fn ankle_on(c: &Contact, way: Point3, pitch: f64) -> Point3 {
    let (back, up) = if pitch < 0.0 {
        let [ahead, up] = ankle_from(TOE_TO_ANKLE - FOOT_LENGTH, pitch);
        (FOOT_LENGTH - ahead, up)
    } else {
        let [ahead, up] = ankle_from(TOE_TO_ANKLE, pitch);
        (-ahead, up)
    };
    [c.toe[0] - way[0] * back, c.toe[1] - way[1] * back, up]
}

/// 足首から `forward` だけ前の足の裏を床に着けて、かかとを `pitch` だけ上げたときの、その点から見た足首（前、上）。
pub(crate) fn ankle_from(forward: f64, pitch: f64) -> [f64; 2] {
    let (s, k) = pitch.sin_cos();
    [
        ANKLE_HEIGHT * s - forward * k,
        forward * s + ANKLE_HEIGHT * k,
    ]
}

/// かかとの上がりを、つま先が床に潜らない所までにする。
fn above_floor(ankle: Point3, mut pitch: f64) -> f64 {
    while pitch > 0.0 && ankle_from(TOE_TO_ANKLE, pitch)[1] > ankle[2] {
        pitch = (pitch - 0.01).max(0.0);
    }
    pitch
}

/// 最初の接地より前は書かれていないので、同じ歩幅で走ってきたことにする。両足が同時に着いていれば、立っていた。
fn with_steps_before(feet: &[Contact]) -> Vec<Contact> {
    let mut feet = feet.to_vec();
    if feet.len() < 3
        || feet[0].foot != feet[2].foot
        || feet[0].foot == feet[1].foot
        || feet[0].down == feet[1].down
    {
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
                // 長く立っていた足だと、次に着く時より後になる。
                up: (next.up - stride).min(next.down - 0.2),
            },
        );
    }
    feet
}

/// 動作の間は 1、その前後の `FADE` で 0 になる。
fn within([first, last]: [f64; 2], t: f64) -> f64 {
    smooth((t - first + FADE) / FADE) * smooth((last + FADE - t) / FADE)
}

/// 動作の無い間の `rest` から、動作の間だけ、その動作の形へ移る。
pub(crate) fn blend(rest: Point3, tracks: &[Track], t: f64) -> Point3 {
    tracks.iter().fold(rest, |rest, track| {
        lerp(rest, track.at(t), within(track.span(), t))
    })
}

/// 骨 2 本の間の関節（膝・肘）。bend の側へ曲げる。
pub(crate) fn bent(from: Point3, to: Point3, upper: f64, lower: f64, bend: Point3) -> Point3 {
    let gap = sub(to, from);
    let d = length(gap).clamp((upper - lower).abs() + 1e-6, upper + lower);
    let way = unit(gap);
    let along = (upper * upper - lower * lower + d * d) / (2.0 * d);
    let off = (upper * upper - along * along).max(0.0).sqrt();
    let side = unit(sub(bend, scale(way, dot(bend, way))));
    add(from, add(scale(way, along), scale(side, off)))
}

/// 投げる間に胴を倒す角度の正接（前と、投げる手の逆の側）。`lean` は連動の表の `at` の値、`last` は放す時の前傾。
pub(crate) fn throwing_slope(at: f64, lean: Point3, last: f64, pose: &ReleasePose) -> [f64; 2] {
    let [forward, share, _] = lean;
    // 放すときに、書かれた傾きになるように寄せていく。
    let own = smooth((at + 0.13) / 0.13) * (pose.trunk_forward - last);
    [
        (forward + own).to_radians().tan(),
        (share * pose.trunk_side).to_radians().tan(),
    ]
}

/// 投げる間の、両手（肩から。前、外、上。腕の長さに対する比）と、投げる腕の肘の側。時刻ごと。
pub(crate) struct ThrowingArms {
    pub throwing: Vec<(f64, Point3)>,
    pub other: Vec<(f64, Point3)>,
    pub elbow: Vec<(f64, Point3)>,
}

/// `hand` は投げる手の符号、`tilt` はその時刻の、胸から見た胴の傾き。
pub(crate) fn throwing_arms(s: &Throw, hand: f64, tilt: impl Fn(f64) -> Point3) -> ThrowingArms {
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
    let mut moves = drawing(&path);
    let end = beat.time(0.07);
    let steps = ((end - set_at) / 0.01).ceil() as u32;
    for n in 1..=steps {
        let t = set_at + (end - set_at) * f64::from(n) / f64::from(steps);
        moves.push((t, usual_arm(t)));
    }
    moves.push((s.release, usual_arm(s.release)));
    let mut elbow = vec![(s.draw, ELBOW_SIDE)];
    let mut throwing = vec![(s.draw, HOLD)];
    for (at, arm) in &moves {
        let (out, held) = elbow_and_hand(tilt(*at), hand, arm);
        elbow.push((*at, unit(out)));
        throwing.push((*at, held));
    }
    elbow.push((s.release + 0.24, ELBOW_SIDE));
    throwing.push((s.release + 0.24, [0.42, -0.45, -0.60]));
    throwing.push((s.release + 0.55, [0.20, 0.10, -0.75]));
    // 逆の手は投げる向きへ伸ばし、胸が回る前に引く。測ったものが無く、仮の値。
    let mut other = vec![(s.draw, HOLD), (set_at, [0.42, 0.72, 0.15])];
    let keys = [
        (-0.22, [0.40, 0.72, 0.20]),
        (-0.12, [0.22, 0.50, -0.10]),
        (-0.05, [0.12, 0.30, -0.35]),
        (0.0, [0.10, 0.22, -0.42]),
        (0.24, [-0.10, 0.35, -0.60]),
        (0.55, [0.20, 0.10, -0.75]),
    ];
    let keys = keys.map(|(at, v)| (beat.time(at), v));
    other.extend(keys.into_iter().filter(|k| k.0 > set_at));
    ThrowingArms {
        throwing,
        other,
        elbow,
    }
}

/// 引く間は、手の位置ではなく腕の角度の方をつなぐ。位置をつなぐと、途中で肘が畳まれる。
fn drawing(path: &[(f64, Arm)]) -> Vec<(f64, Arm)> {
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
            (at, arm)
        })
        .collect()
}

/// 上腕と前腕の角度から、肩から見た肘と手（前、外、上。腕の長さに対する比）を出す。
fn elbow_and_hand(tilt: Point3, side: f64, arm: &Arm) -> (Point3, Point3) {
    // 右を外に読み替える。
    let [forward, right, up] = trunk_axes(tilt).map(|v| [v[0], v[1] * side, v[2]]);
    let out = scale(right, side);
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
pub(crate) fn turn(deg: f64, v: Point3) -> Point3 {
    let d = heading(deg);
    [d[0] * v[0] + d[1] * v[1], d[1] * v[0] - d[0] * v[1], v[2]]
}

fn turn_back(deg: f64, v: Point3) -> Point3 {
    let d = heading(deg);
    [d[0] * v[0] + d[1] * v[1], d[1] * v[0] - d[0] * v[1], v[2]]
}

/// 胸が `deg` を向く人から見て、`v` がどちら側か。
fn side_of(deg: f64, v: Point3) -> Side {
    if turn_back(deg, v)[1] < 0.0 {
        Side::Left
    } else {
        Side::Right
    }
}

/// −180〜180 度。
pub(crate) fn wrap(deg: f64) -> f64 {
    (deg + 540.0).rem_euclid(360.0) - 180.0
}

pub(crate) fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

pub(crate) fn add(a: Point3, b: Point3) -> Point3 {
    std::array::from_fn(|i| a[i] + b[i])
}

pub(crate) fn sub(a: Point3, b: Point3) -> Point3 {
    std::array::from_fn(|i| a[i] - b[i])
}

pub(crate) fn scale(a: Point3, k: f64) -> Point3 {
    a.map(|x| x * k)
}

pub(crate) fn dot(a: Point3, b: Point3) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

pub(crate) fn length(a: Point3) -> f64 {
    dot(a, a).sqrt()
}

pub(crate) fn unit(a: Point3) -> Point3 {
    let l = length(a);
    if l < 1e-9 {
        [0.0; 3]
    } else {
        scale(a, 1.0 / l)
    }
}

pub(crate) fn lerp(a: Point3, b: Point3, s: f64) -> Point3 {
    add(scale(a, 1.0 - s), scale(b, s))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::play::{self, Action};

    /// パッシブプレーの笛は、最後のパスを受けたのと同じ時刻に鳴る。拾われる前から、相手が攻めている。
    #[test]
    fn the_other_team_attacks_from_the_passive_whistle() {
        let text = include_str!("../plays/yugo-pass-shot.json");
        let mut play = play::parse(text).unwrap();
        let caught = play.actions.iter().find_map(|a| match &a.kind {
            Kind::Catch { by, at, .. } => Some((*by, *at)),
            _ => None,
        });
        let (by, at) = caught.unwrap();
        let (id, kind) = ("passive".into(), Kind::Passive { by, at });
        play.actions.insert(0, Action { id, kind });
        let attacks = Whereabouts::attacks(&play);
        let now = attacks.iter().rfind(|k| k.0 <= at).unwrap();
        assert_eq!(now.1, by.team.other());
    }
}
