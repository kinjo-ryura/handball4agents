//! 1 歩の長さと時間・跳んで打つときの時刻。点の動き（src/dots）と、足と体の向き（src/steps.rs）が、同じものを使う。

/// 1 秒の歩数。走る速さが変わっても、ほとんど変わらない（実測と文献）。
pub const CADENCE: f64 = 3.0;
/// 遅くても、1 歩はこれより短くならない（m。実測の中央値）。
const SHORTEST: f64 = 0.5;
/// 1 歩にかかる時間（秒）。ゆっくりなら、1 歩が短くなりすぎない分だけ、SLOW まで長くなる。
pub const QUICK: f64 = 1.0 / CADENCE;
pub const SLOW: f64 = 0.5;

/// 1 歩の長さ（m）。
pub fn stride(speed: f64) -> f64 {
    SHORTEST.max(speed / CADENCE)
}

/// 1 歩にかかる時間（秒）。
pub fn beat(speed: f64) -> f64 {
    (SHORTEST / speed.max(1e-9)).clamp(QUICK, SLOW)
}

/// シュートで、腕を振り出してから放すまで（秒）。
pub const SHOT_SWING: f64 = 0.14;

/// パスで、腰と胸を開き切ってから放すまで（秒。実測）。守りは、開き切ったのを見て動き出す。
pub const PASS_OPEN: f64 = 0.33;

/// 跳んで打つときの時刻（秒）と、跳ぶ高さ（m）。plays/jump-shot.json と同じ。
pub mod jump {
    /// 腕を引き始めてから、踏み切る足が着くまで。
    pub const DRAW_TO_PLANT: f64 = 0.14;
    /// 踏み切る足が着いてから、床を離れるまで。
    pub const PLANT_TO_TAKEOFF: f64 = 0.26;
    /// 床を離れてから、放すまで。
    pub const TAKEOFF_TO_RELEASE: f64 = 0.41;
    /// 床を離れてから、着地するまで。
    pub const TAKEOFF_TO_LANDING: f64 = 0.65;
    /// 着地してから、もう片方の足が着くまで。
    pub const LANDING_TO_SECOND_FOOT: f64 = 0.30;
    /// 重心が上がる高さ。
    pub const HEIGHT: f64 = 0.40;
}
