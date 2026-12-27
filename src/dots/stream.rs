//! 続けて見せるために、動きを少しずつ進める。

use super::{Attack, Ball, EVERY, Floor, Moment, TICK};
use crate::steps::Dots;

impl Floor {
    pub(crate) fn now(&self) -> f64 {
        self.clock
    }

    /// 1 コマ進める。つかまれても、同じ動きをくり返さない。
    pub(crate) fn tick(&mut self) {
        self.advance(TICK);
        if let Some(hold) = self.attack.as_mut().and_then(|a| a.hold.as_mut()) {
            hold.again = None;
        }
    }

    /// 決まった動きをしているか。
    pub(crate) fn playing(&self) -> bool {
        self.attack.as_ref().is_some_and(Attack::playing)
    }

    /// 誰かがボールを持っていて、つかまれてもいないか。パスもシュートもつかまれたことも、終わって 1 コマ経つまで点の動きに書けない。
    pub(crate) fn told(&self) -> bool {
        let held =
            |m: &Moment| matches!(m.ball, Ball::Held(_) | Ball::Dead(_)) && m.holds.is_none();
        let last = |m: &&Moment| m.t > self.clock - EVERY - TICK;
        self.seen.iter().rev().take_while(last).all(held)
    }

    /// `from` より後の、始まった時刻と、点の動き。それより前は忘れる。
    pub(crate) fn since(&mut self, from: f64) -> Result<(f64, Dots), String> {
        let held = |n: usize| matches!(self.seen[n].ball, Ball::Held(_));
        let caught = |n: &usize| held(*n) && (*n == 0 || !held(n - 1));
        let known = self.seen.partition_point(|m| m.t <= from);
        let first = (0..known)
            .rev()
            .find(caught)
            .or((0..self.seen.len()).find(caught));
        self.seen
            .drain(..first.ok_or("誰もボールを持っていません")?);
        Ok((self.seen[0].t, self.recorded("続けた動き")?))
    }
}
