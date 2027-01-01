//! 床の上の所と向き。原点と向きは mod.rs の頭に書いてある。

use std::array::from_fn;

use crate::court::{End, GOAL_AREA, HALF_GOAL, LENGTH, THROW_OFF_AREA, WIDTH};
use crate::play::Point3;

pub type Point = [f64; 2];

pub fn mix(a: Point, b: Point, s: f64) -> Point {
    from_fn(|i| a[i] + (b[i] - a[i]) * s)
}

pub fn length(v: Point) -> f64 {
    v[0].hypot(v[1])
}

pub fn between(a: Point, b: Point) -> f64 {
    length([b[0] - a[0], b[1] - a[1]])
}

/// `p` から、`others` の一番近い人まで。
pub fn nearest(p: Point, others: &[Point]) -> f64 {
    let gaps = others.iter().map(|other| between(p, *other));
    gaps.fold(f64::INFINITY, f64::min)
}

/// `from` から `to` への、長さ 1 の向き。同じ所なら 0。
pub fn heading(from: Point, to: Point) -> Point {
    let long = between(from, to);
    let long = if long == 0.0 { 1.0 } else { long };
    from_fn(|i| (to[i] - from[i]) / long)
}

pub fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

pub fn ahead(p: Point, dir: Point, m: f64) -> Point {
    from_fn(|i| p[i] + dir[i] * m)
}

/// ぶつかった 2 人の、体の中心どうしの間（m）。これより近くには入れない
/// （打つ人と守る人が一番近づいたときの実測で、近い方から 4 分の 1）。
pub const BODY: f64 = 0.4;

/// `from` から `least` より近ければ、そこまで離した `p`。
pub fn apart(p: Point, from: Point, least: f64) -> Point {
    if between(p, from) < least {
        ahead(from, heading(from, p), least)
    } else {
        p
    }
}

/// 正なら 1、負なら −1。0 なら、どちらでもない。
pub fn sign(v: f64) -> Option<f64> {
    (v != 0.0).then(|| v.signum())
}

/// 並びの `[ゴールからの距離, 横]` から。
pub fn to_court([out, side]: [f64; 2]) -> Point {
    let beyond = (side.abs() - HALF_GOAL).max(0.0);
    [side, (out * out - beyond * beyond).max(0.0).sqrt()]
}

pub fn to_spot(p: Point) -> [f64; 2] {
    [out(p), p[0]]
}

/// ゴールからの距離。
pub fn out([x, y]: Point) -> f64 {
    y.hypot((x.abs() - HALF_GOAL).max(0.0))
}

/// 一番近い、コートの線かゴールエリアの縁までの長さ。越えていれば負。
pub fn edge(p: Point) -> f64 {
    let [x, y] = p;
    let lines = (WIDTH / 2.0 - x.abs()).min(y).min(LENGTH - y);
    lines.min(out(p).min(out(flip(p))) - GOAL_AREA)
}

/// 同じ所を、反対のゴールから見る。
pub fn flip([x, y]: Point) -> Point {
    [-x, LENGTH - y]
}

/// コートの中央。
pub const CENTRE: Point = [0.0, LENGTH / 2.0];
/// 体の中心から、足が届く長さ（m）。円の内と外は、足の所で決まる。
pub const FEET: f64 = 0.7;

/// 正なら、`b` は `a` の左。
pub fn turn(a: Point, b: Point) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

/// `p` からゴールの中央への線で見た、`foe` までの前（ゴールの側が正）と横（線の左が正）。
pub fn from_line(p: Point, foe: Point) -> Point {
    along(p, [0.0; 2], foe)
}

/// `p` から `to` への線で見た、`foe` までの前と横（線の左が正）。
pub fn along(p: Point, to: Point, foe: Point) -> Point {
    let (line, off) = (heading(p, to), [foe[0] - p[0], foe[1] - p[1]]);
    [dot(off, line), turn(line, off)]
}

/// 速さ `v` を、`most` までの変化で `to` へ近づける。
pub fn toward(v: Point, to: Point, most: f64) -> Point {
    mix(v, to, (most / between(v, to).max(1e-9)).min(1.0))
}

/// `to` へ向かう向き。スローオフの円が間にあれば、足が入らないように脇を回る。
pub fn skirt(p: Point, to: Point) -> Point {
    let straight = heading(p, to);
    let side = sign(turn(heading(p, CENTRE), straight)).unwrap_or(1.0);
    graze(p, to, straight, (CENTRE, THROW_OFF_AREA + FEET), side)
}

/// `to` へ向かう向き。どちらかのゴールエリアが間にあれば、ゴールから `least` 離れて、コートの側を回る。
/// 今いる所か行き先がそれより近ければ、その近さまでは寄ってよい。
pub fn around(p: Point, to: Point, least: f64) -> Point {
    let near = around_goal(p, to, heading(p, to), least);
    around_goal(flip(p), flip(to), near.map(|d| -d), least).map(|d| -d)
}

/// `around` のうち、y = 0 のゴールの分。`dir` は、そのゴールが無いときの向き。
fn around_goal(p: Point, to: Point, dir: Point, least: f64) -> Point {
    let least = least.min(out(p)).min(out(to));
    // 右へ行く人は左へ、左へ行く人は右へよければ、コートの側を回る。
    let Some(side) = sign(to[0] - p[0]) else {
        return dir;
    };
    [-HALF_GOAL, HALF_GOAL]
        .into_iter()
        .fold(dir, |dir, x| graze(p, to, dir, ([x, 0.0], least), side))
}

/// `dir` へ進む向き。`to` に着く前に円（中心と半径）に入るなら、縁をかすめる向きに変える。`side` が正なら、円の左を通る。
pub fn graze(p: Point, to: Point, dir: Point, circle: (Point, f64), side: f64) -> Point {
    let (centre, radius) = circle;
    let (toward, far) = (heading(p, centre), between(p, centre));
    let on = far * dot(dir, toward);
    let clear = far * turn(toward, dir).abs() >= radius;
    if on <= 0.0 || between(p, to) < on || clear {
        return dir;
    }
    edge_on(p, circle, side)
}

/// 円の縁をかすめる向き。`side` が正なら、円の左を通る。円の中にいれば、中心へ近づかない向き。
pub fn edge_on(p: Point, (centre, radius): (Point, f64), side: f64) -> Point {
    let (toward, far) = (heading(p, centre), between(p, centre));
    let (sin, cos) = (side * (radius / far).min(1.0).asin()).sin_cos();
    [
        toward[0] * cos - toward[1] * sin,
        toward[0] * sin + toward[1] * cos,
    ]
}

/// `end` のゴールを攻めているときの、コートの座標（src/court.rs）。
pub fn on_court(end: End, [x, y]: Point) -> [f64; 2] {
    match end {
        End::X0 => [y, WIDTH / 2.0 + x],
        End::X40 => [LENGTH - y, WIDTH / 2.0 - x],
    }
}

pub fn from_court(end: End, [x, y]: [f64; 2]) -> Point {
    match end {
        End::X0 => [y - WIDTH / 2.0, x],
        End::X40 => [WIDTH / 2.0 - y, LENGTH - x],
    }
}

/// 棒人形は、右と左が鏡に映らないよう、コートの座標で動かす。
pub fn on_goal([x, y, z]: Point3) -> Point3 {
    let [x, y] = on_court(End::X0, [x, y]);
    [x, y, z]
}

pub fn from_goal([x, y, z]: Point3) -> Point3 {
    let [x, y] = from_court(End::X0, [x, y]);
    [x, y, z]
}

/// `from` から `to` を向く、コートの座標での角度（度）。
pub fn facing(from: Point, to: Point) -> f64 {
    let [from, to] = [from, to].map(|p| on_court(End::X0, p));
    (to[1] - from[1]).atan2(to[0] - from[0]).to_degrees()
}

/// ゴールからこれより近い人は、ポストとみなす（m。仮の値）。
const PIVOT: f64 = 7.5;
/// ゴールの中央から見て、正面からこれより横は角度が無い（度。仮の値）。
const NARROW: f64 = 60.0;

pub fn is_pivot(p: Point) -> bool {
    out(p) < PIVOT
}

pub fn is_wide([x, y]: Point) -> bool {
    x.abs().atan2(y) > NARROW.to_radians()
}

/// 角度の無い所の相手は、同じ遠さのまま、角度のつく所まで回り込んで来ると見る。
pub fn entry(rival: Point) -> Point {
    if !is_wide(rival) {
        return rival;
    }
    let (sin, cos) = NARROW.to_radians().sin_cos();
    let far = length(rival);
    [far * sin * rival[0].signum(), far * cos]
}

/// 守りの脇を通るときの間（m。放すときの実測で、近い方から 4 分の 1）。
pub const BESIDE: f64 = 0.75;
/// 守る人が、相手との間に空ける長さ（m）。
pub const GUARD: f64 = 1.0;

/// 相手とゴールの中央を結ぶ線の上で、ゴールから `depth` の所。相手からは GUARD だけ離れる。
/// 相手が 6m ラインの近くにいて線の上に入れない分は、中央の側の横へ回る。
pub fn guard_spot(rival: Point, depth: f64) -> Point {
    let [x, y] = rival;
    let far = length(rival);
    // 線の上で、ゴールからの距離が d になる所（0 がゴールの中央、1 が相手）を、low と high の間に狭めていく。
    // 比べる相手を越えないと分かったら（`known`）、そこで止める。
    let reach = |d: f64, known: &dyn Fn(f64, f64) -> bool| {
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..25 {
            if known(low, high) {
                break;
            }
            let mid = (low + high) / 2.0;
            if out([x * mid, y * mid]) < d {
                low = mid;
            } else {
                high = mid;
            }
        }
        high
    };
    let s = 1.0 - GUARD / far;
    let s = s.max(reach(GOAL_AREA, &|_, high| high <= s));
    let s = s.min(reach(depth, &|low, _| low >= s));
    let back = (1.0 - s) * far;
    let round = (GUARD * GUARD - back * back).max(0.0).sqrt();
    let aside = if x < 0.0 { -round } else { round };
    let y_on_line = y * s + (x / far) * aside;
    [x * s - (y / far) * aside, y_on_line.max(0.0)]
}
