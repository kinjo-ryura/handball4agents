//! コートの寸法（1 条）と、点がどこにあるか・何 m 離れているか。
//!
//! 座標は m。原点はコートの角の外側の縁で、x が長さ 0〜40、y が幅 0〜20。y = 0 は交代ベンチのある側。
//! ラインはそれが囲むエリアに含む（1:3）ので、ライン上の点はエリアの中になる。

use serde::{Deserialize, Serialize};

pub const LENGTH: f64 = 40.0;
pub const WIDTH: f64 = 20.0;
/// ゴールの内側の幅の半分（1:2）。6m と 9m の円弧の中心は、柱の内側の後ろの角。
pub const HALF_GOAL: f64 = 1.5;
/// ゴールの内側の高さ（1:2）。
pub const GOAL_HEIGHT: f64 = 2.0;
/// ゴールエリアライン（1:4）。ゴールラインの後ろの縁から、ラインの前の縁まで。
pub const GOAL_AREA: f64 = 6.0;
/// フリースローライン（1:5。ゴールエリアラインの 3m 外）。
pub const FREE_THROW: f64 = 9.0;
/// 7m ライン（1:6）。長さは 1m。
pub const SEVEN_METRE: f64 = 7.0;
const HALF_SEVEN_METRE_LINE: f64 = 0.5;
/// ゴールキーパーの制限ライン（1:7）。
pub const RESTRAINING: f64 = 4.0;
/// スローオフエリアの半径（1:9）。
pub const THROW_OFF_AREA: f64 = 2.0;
/// 交代ラインの長さ（1:10）。センターラインから測る。
pub const SUBSTITUTION_LINE: f64 = 4.5;
/// ゴールラインの柱の間を除く、ラインの幅（1:3）。
pub const LINE_WIDTH: f64 = 0.05;

/// 小数の計算の誤差。ラインのちょうど縁の点を、ライン上として扱うため。
const EPS: f64 = 1e-9;

const CENTRE: Point = Point(LENGTH / 2.0, WIDTH / 2.0);

/// 床の上の点。JSON では `[x, y]`。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point(pub f64, pub f64);

impl Point {
    pub fn distance(self, other: Point) -> f64 {
        (self.0 - other.0).hypot(self.1 - other.1)
    }

    /// コートと、その周り 5m の中か。外なら単位か原点の書き間違いとみなす。
    pub fn is_plausible(self) -> bool {
        (-5.0..=LENGTH + 5.0).contains(&self.0) && (-5.0..=WIDTH + 5.0).contains(&self.1)
    }

    pub fn in_throw_off_area(self) -> bool {
        at_most(self.distance(CENTRE), THROW_OFF_AREA)
    }

    pub fn on_centre_line(self) -> bool {
        at_most((self.0 - CENTRE.0).abs(), LINE_WIDTH / 2.0)
    }

    pub fn on_side_line(self) -> bool {
        let from_edge = self.1.min(WIDTH - self.1);
        from_edge >= -EPS && at_most(from_edge, LINE_WIDTH)
    }

    /// コートの中央から、横（幅の向き）に何 m ずれているか。
    pub fn sideways_from_centre(self) -> f64 {
        (self.1 - CENTRE.1).abs()
    }
}

fn at_most(value: f64, limit: f64) -> bool {
    value <= limit + EPS
}

/// value が limit に届かない（ちょうどなら届いている）。
pub fn closer_than(value: f64, limit: f64) -> bool {
    value < limit - EPS
}

/// コートのどちらの端か。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    #[default]
    X0,
    X40,
}

impl End {
    pub fn other(self) -> End {
        match self {
            End::X0 => End::X40,
            End::X40 => End::X0,
        }
    }

    /// この端のゴールラインの後ろの縁から、何 m 前か。
    pub fn depth(self, p: Point) -> f64 {
        match self {
            End::X0 => p.0,
            End::X40 => LENGTH - p.0,
        }
    }

    /// この端のゴール（柱の間）から radius m の線の中か。線を含む。
    fn within(self, p: Point, radius: f64) -> bool {
        let depth = self.depth(p);
        let beside = (p.sideways_from_centre() - HALF_GOAL).max(0.0);
        depth >= -EPS && (-EPS..=WIDTH + EPS).contains(&p.1) && at_most(depth.hypot(beside), radius)
    }

    pub fn in_goal_area(self, p: Point) -> bool {
        self.within(p, GOAL_AREA)
    }

    /// フリースローラインの上か、内側か（ゴールエリアも含む）。
    pub fn in_free_throw_line(self, p: Point) -> bool {
        self.within(p, FREE_THROW)
    }

    /// センターラインを含む、この端の側の半分か。
    pub fn in_half(self, p: Point) -> bool {
        at_most(self.depth(p), LENGTH / 2.0 + LINE_WIDTH / 2.0)
    }

    /// 7m ラインに触れているか、越えている。
    pub fn at_or_past_seven_metre_line(self, p: Point) -> bool {
        at_most(self.depth(p), SEVEN_METRE)
    }

    /// 7m ラインから後ろへ behind m までか（ラインを越えた側も含む）。
    pub fn within_behind_seven_metre_line(self, p: Point, behind: f64) -> bool {
        at_most(self.depth(p), SEVEN_METRE + behind)
    }

    pub fn distance_to_seven_metre_line(self, p: Point) -> f64 {
        let depth = self.depth(p);
        let along = depth - depth.clamp(SEVEN_METRE - LINE_WIDTH, SEVEN_METRE);
        let beside = (p.sideways_from_centre() - HALF_SEVEN_METRE_LINE).max(0.0);
        along.hypot(beside)
    }

    /// 4m ラインか、その左右の延長の上か後ろ（14:9・5:11）。
    pub fn on_or_behind_restraining_line(self, p: Point) -> bool {
        at_most(self.depth(p), RESTRAINING)
    }

    /// この端を守るチームの交代ライン（サイドラインの一部）の上か。
    pub fn on_substitution_line(self, p: Point) -> bool {
        let from_centre = LENGTH / 2.0 - self.depth(p);
        p.1 < WIDTH / 2.0
            && p.on_side_line()
            && from_centre >= -EPS
            && at_most(from_centre, SUBSTITUTION_LINE)
    }
}

/// 足などの幅が、7m ラインの正面にかかっているか。
pub fn faces_seven_metre_line(points: &[Point]) -> bool {
    let low = points.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    let high = points.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
    at_most(low, CENTRE.1 + HALF_SEVEN_METRE_LINE)
        && at_most(CENTRE.1 - HALF_SEVEN_METRE_LINE, high)
}

/// 床に触れている点どうしの、一番近い距離。どちらかが宙にいれば無い。
pub fn gap(a: &[Point], b: &[Point]) -> Option<f64> {
    a.iter()
        .flat_map(|p| b.iter().map(move |q| p.distance(*q)))
        .min_by(f64::total_cmp)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MM: f64 = 0.001;

    #[test]
    fn the_goal_area_includes_its_line() {
        assert!(End::X0.in_goal_area(Point(6.0, 10.0)));
        assert!(!End::X0.in_goal_area(Point(6.0 + MM, 10.0)));
        assert!(End::X40.in_goal_area(Point(34.0, 11.5)));
        assert!(!End::X40.in_goal_area(Point(34.0 - MM, 11.5)));
        // 円弧の中心は柱の内側の後ろの角 (0, 8.5)。ゴールラインとは (0, 2.5) で交わる。
        assert!(End::X0.in_goal_area(Point(0.0, 2.5)));
        assert!(!End::X0.in_goal_area(Point(0.0, 2.5 - MM)));
        let diagonal = 6.0 / 2f64.sqrt();
        assert!(End::X0.in_goal_area(Point(diagonal, 8.5 - diagonal)));
        assert!(!End::X0.in_goal_area(Point(diagonal + MM, 8.5 - diagonal)));
        // ゴールラインの後ろはコートの外。
        assert!(!End::X0.in_goal_area(Point(-MM, 10.0)));
    }

    #[test]
    fn the_free_throw_line_stops_at_the_side_line() {
        assert!(End::X0.in_free_throw_line(Point(9.0, 10.0)));
        assert!(!End::X0.in_free_throw_line(Point(9.0 + MM, 10.0)));
        let at_side_line = (81.0f64 - 72.25).sqrt();
        assert!(End::X0.in_free_throw_line(Point(at_side_line, 0.0)));
        assert!(!End::X0.in_free_throw_line(Point(at_side_line + MM, 0.0)));
        assert!(!End::X0.in_free_throw_line(Point(1.0, -0.1)));
    }

    #[test]
    fn seven_and_four_metre_lines() {
        assert!(End::X0.at_or_past_seven_metre_line(Point(7.0, 10.0)));
        assert!(!End::X0.at_or_past_seven_metre_line(Point(7.0 + MM, 10.0)));
        assert!(End::X40.at_or_past_seven_metre_line(Point(33.0, 10.0)));
        assert!(End::X0.on_or_behind_restraining_line(Point(4.0, 12.0)));
        assert!(!End::X0.on_or_behind_restraining_line(Point(4.0 + MM, 12.0)));
        assert_eq!(End::X0.distance_to_seven_metre_line(Point(10.0, 10.3)), 3.0);
        assert_eq!(End::X0.distance_to_seven_metre_line(Point(7.0, 13.5)), 3.0);
        assert!(faces_seven_metre_line(&[Point(7.2, 9.7), Point(7.6, 10.9)]));
        assert!(faces_seven_metre_line(&[Point(7.2, 10.5)]));
        assert!(!faces_seven_metre_line(&[Point(7.2, 10.5 + MM)]));
    }

    #[test]
    fn centre_and_side_lines() {
        assert!(Point(20.025, 3.0).on_centre_line());
        assert!(!Point(20.025 + MM, 3.0).on_centre_line());
        assert!(End::X0.in_half(Point(20.025, 3.0)));
        assert!(!End::X0.in_half(Point(20.025 + MM, 3.0)));
        assert!(End::X40.in_half(Point(19.975, 3.0)));
        assert!(Point(22.0, 10.0).in_throw_off_area());
        assert!(!Point(22.0 + MM, 10.0).in_throw_off_area());
        for y in [0.0, 0.05, 19.95, 20.0] {
            assert!(Point(12.0, y).on_side_line(), "{y}");
        }
        for y in [-MM, 0.05 + MM, 19.95 - MM, 20.0 + MM] {
            assert!(!Point(12.0, y).on_side_line(), "{y}");
        }
        assert!(End::X0.on_substitution_line(Point(15.5, 0.0)));
        assert!(!End::X0.on_substitution_line(Point(15.5 - MM, 0.0)));
        assert!(!End::X0.on_substitution_line(Point(24.0, 0.0)));
        assert!(End::X40.on_substitution_line(Point(24.5, 0.0)));
        assert!(!End::X0.on_substitution_line(Point(18.0, 20.0)));
    }

    #[test]
    fn distance_is_between_the_nearest_points() {
        let a = [Point(10.0, 10.0), Point(10.5, 10.0)];
        let b = [Point(13.5, 10.0), Point(14.0, 10.0)];
        assert_eq!(gap(&a, &b), Some(3.0));
        assert!(!closer_than(3.0, 3.0));
        assert!(closer_than(3.0 - MM, 3.0));
        assert_eq!(gap(&a, &[]), None);
    }
}
