//! 床の上の向きと長さの計算。高さまで入るものは src/pose.rs のものを使う。

pub use crate::play::Point3;
pub(crate) use crate::pose::{
    add as add3, dot as dot3, length as length3, lerp as lerp3, scale as scale3, smooth,
    sub as sub3, unit as unit3, wrap,
};

pub type Point2 = [f64; 2];

pub fn heading(deg: f64) -> Point2 {
    let (s, c) = deg.to_radians().sin_cos();
    [c, s]
}

pub fn left_of(deg: f64) -> Point2 {
    heading(deg + 90.0)
}

pub fn degrees(v: Point2) -> f64 {
    v[1].atan2(v[0]).to_degrees()
}

pub fn add(a: Point2, b: Point2) -> Point2 {
    [a[0] + b[0], a[1] + b[1]]
}

pub fn sub(a: Point2, b: Point2) -> Point2 {
    [a[0] - b[0], a[1] - b[1]]
}

pub fn scale(a: Point2, k: f64) -> Point2 {
    [a[0] * k, a[1] * k]
}

pub fn dot(a: Point2, b: Point2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

pub fn length(a: Point2) -> f64 {
    a[0].hypot(a[1])
}

pub fn unit(a: Point2) -> Point2 {
    let l = length(a);
    if l < 1e-9 {
        [0.0; 2]
    } else {
        scale(a, 1.0 / l)
    }
}

pub fn lerp(a: Point2, b: Point2, s: f64) -> Point2 {
    add(scale(a, 1.0 - s), scale(b, s))
}

/// `want` へ、行き過ぎずに追いつく。`rate` は速さ（1/秒）。
pub fn follow(at: &mut f64, speed: &mut f64, want: f64, rate: f64, dt: f64) {
    let pull = rate * rate * (want - *at) - 2.0 * rate * *speed;
    *speed += pull * dt;
    *at += *speed * dt;
}

pub fn flat(v: Point2, z: f64) -> Point3 {
    [v[0], v[1], z]
}
