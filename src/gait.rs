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

/// 歩くか走る人の、速さ（m/秒）ごとの、1 歩にかかる時間（秒）。2 m/秒までは歩き、2.5 m/秒からは走る。
/// 歩きは試合の映像、走りは `CADENCE`。
const TREAD: [(f64, f64); 6] = [
    (0.40, 0.70),
    (0.70, 0.66),
    (1.25, 0.55),
    (1.75, 0.51),
    (2.10, 0.48),
    (2.50, QUICK),
];
/// 足が宙にある長さ（秒）。宙にある割合は公開データで、6 m/秒は延ばした仮の値。
const AIR: [(f64, f64); 8] = [
    (0.40, 0.46),
    (0.70, 0.45),
    (1.25, 0.40),
    (2.10, 0.40),
    (2.50, 0.43),
    (3.50, 0.45),
    (4.50, 0.46),
    (6.00, 0.48),
];

/// 表を直線でつないで読む。
pub fn along(table: &[(f64, f64)], x: f64) -> f64 {
    let next = table.partition_point(|k| k.0 <= x);
    if next == 0 {
        return table[0].1;
    }
    if next == table.len() {
        return table[next - 1].1;
    }
    let (a, b) = (table[next - 1], table[next]);
    a.1 + (x - a.0) / (b.0 - a.0) * (b.1 - a.1)
}

/// ボールに関わらない人の、1 歩にかかる時間（秒）。ボールを持つ人と打つ人は、歩数を数える `beat` で進む。
pub fn tread(speed: f64) -> f64 {
    along(&TREAD, speed)
}

/// 足が床を離れてから、次に着くまで（秒）。
pub fn in_air(speed: f64) -> f64 {
    along(&AIR, speed)
}

/// 動いている度合い（0〜1）。キーパーは、この分だけ構えを解く。
pub fn moving(speed: f64) -> f64 {
    ((speed - 0.5) / 1.5).clamp(0.0, 1.0)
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
