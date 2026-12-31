//! ゴールに入ったボールが、キャッチネットに当たって落ちるまでの道。
//!
//! キャッチネットは、ゴールの中に上から吊るして、下と横を留めない網。ゆるいので、ボールは跳ね返らずに、網を押して止まり、網が戻るのと一緒に落ちる。
//! 所は、コートの隅を原点にして、x がゴールラインからゴールラインへ、y が横、z が高さ（m）。

use crate::court::{GOAL_HEIGHT, HALF_GOAL, LENGTH, WIDTH};
use crate::play::{BALL_RADIUS, GRAVITY, Point3};
use crate::pose::{add, scale};

/// ゴールラインから網までの長さ（m）。60 cm 以上、約 70 cm（コートとゴールの付則の g）。
const NET: f64 = 0.65;
/// 網を押して止まるまでに進む長さを、当たる速さで割ったもの（秒。仮の値）。同じ強さで遅くなるので、止まるまでの時間は、この 2 倍。
const GIVE: f64 = 0.012;
/// 後ろにあるゴールの網の、ゴールラインからの長さ（m。付則の h）。上の端と、床。
const BACK_NET: [f64; 2] = [0.9, 1.1];
/// これより遅いボールは、網まで届かずに落ちる（m/秒。仮の値）。
const REACHES: f64 = 4.0;
/// 網から戻るのにかける時間の下限（秒。仮の値）。これより早く床に着いたら、残りは転がる。
const BACK: f64 = 0.4;

/// `entry` でゴールラインを `speed` で越えたボールが、網に当たる・網を押して止まる・床に落ちる・`rest` に落ち着く時と所。
/// 時は、越えてからの秒数。網まで届かないなら無い。
pub fn path(entry: Point3, speed: Point3, rest: Point3) -> Option<[(f64, Point3); 4]> {
    if speed[0].abs() < REACHES {
        return None;
    }
    let reach = (NET - BALL_RADIUS) / speed[0].abs();
    let hit = inside(add(entry, scale(speed, reach)));
    let pushed = inside(add(hit, scale(speed, GIVE)));
    let stop = reach + 2.0 * GIVE;
    let fall = (2.0 * (pushed[2] - BALL_RADIUS) / GRAVITY).sqrt();
    let back = fall.max(BACK);
    let floor = add(scale(pushed, 1.0 - fall / back), scale(rest, fall / back));
    Some([
        (reach, hit),
        (stop, pushed),
        (stop + fall, [floor[0], floor[1], BALL_RADIUS]),
        (stop + back, rest),
    ])
}

/// 高さ `z` での、ゴールの網の奥行き。
fn behind(z: f64) -> f64 {
    let [top, floor] = BACK_NET;
    floor + (top - floor) * z / GOAL_HEIGHT
}

/// ゴールの網の中に収めた所。
fn inside([x, y, z]: Point3) -> Point3 {
    let beside = HALF_GOAL - BALL_RADIUS;
    let middle = WIDTH / 2.0;
    let z = z.clamp(BALL_RADIUS, GOAL_HEIGHT - BALL_RADIUS);
    let deepest = behind(z) - BALL_RADIUS;
    [
        x.clamp(-deepest, LENGTH + deepest),
        y.clamp(middle - beside, middle + beside),
        z,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shot_pushes_the_net_and_falls_back() {
        let rest = [-0.12, 9.0, BALL_RADIUS];
        let path = path([0.0, 9.0, 1.6], [-23.0, 0.3, -4.0], rest).unwrap();
        let [(reach, hit), (stop, pushed), (floor, landed), (end, last)] = path;
        assert!((hit[0] + NET - BALL_RADIUS).abs() < 1e-9, "{hit:?}");
        assert!(pushed[0] < hit[0] - 0.2, "{pushed:?}");
        assert!(0.0 < reach && reach < stop && stop < floor, "{path:?}");
        assert_eq!((floor, landed), (end, last));
        assert_eq!(last, rest);
    }

    /// 低いボールは、網を押した高さから落ちて、残りを転がる。
    #[test]
    fn a_low_shot_falls_and_rolls_back() {
        let rest = [-0.12, 9.0, BALL_RADIUS];
        let [_, (stop, pushed), (floor, landed), (end, last)] =
            path([0.0, 9.0, 0.5], [-23.0, 0.0, -4.0], rest).unwrap();
        assert!(landed[2] == BALL_RADIUS && pushed[2] > BALL_RADIUS);
        assert!(pushed[0] < landed[0] && landed[0] < last[0], "{landed:?}");
        assert!((end - stop - BACK).abs() < 1e-9 && floor < end, "{floor}");
    }

    /// 端から斜めに入っても、反対のゴールでも、ゴールの網を突き抜けない。
    #[test]
    fn the_ball_stays_inside_the_goal() {
        let entry = [LENGTH, 11.3, 1.85];
        let path = path(entry, [30.0, 25.0, 6.0], entry).unwrap();
        for (_, [x, y, z]) in path {
            assert!(x >= LENGTH, "{x}");
            assert!(x - LENGTH + BALL_RADIUS <= behind(z) + 1e-9, "{x} {z}");
            assert!(y <= WIDTH / 2.0 + HALF_GOAL - BALL_RADIUS + 1e-9, "{y}");
            assert!(z <= GOAL_HEIGHT - BALL_RADIUS + 1e-9, "{z}");
        }
    }

    #[test]
    fn a_slow_ball_does_not_reach_the_net() {
        let entry = [0.0, 9.0, 0.1];
        assert_eq!(path(entry, [-2.0, 0.0, 0.0], entry), None);
    }
}
