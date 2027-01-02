//! 続けて見せるために、動きを少しずつ進める。

use super::attack::Shoots;
use super::passive::Passive;
use super::{Aloft, Ball, EVERY, Floor, Moment, TICK};
use crate::scene::Team;
use crate::steps::Dots;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Now {
    /// 攻めているチーム。
    pub attacker: Team,
    /// 決まった動きの途中か。シュートなら、入るか、止められるか、外れるまで。
    pub playing: bool,
    /// 打つ人がボールを持ってから、踏み切る（床からなら、放す）までは、狙う所とキーパーの手を替えられる。
    /// その間だけ、打つ人の、背番号より 1 小さい数を入れる。味方へ出すか、打つかまだ分からなければ、入れない。
    pub aiming: Option<usize>,
    /// 打つ人がもう走り込んでいるか、打ったシュートが終わっていないか。この間に動きを頼んでも、始まるのは、早くてその後。
    pub committed: bool,
    /// 打ったシュートが終わっていないか。`committed` でも、これが付くまでは、打つ動きを頼めば、走り込んでいる人が打つ。
    pub shooting: bool,
    /// パッシブプレーの予告合図が出ていれば、あと何本のパスを通せるか。
    pub passes_left: Option<u8>,
    /// パッシブプレーの予告合図の後で、どの動きを頼んでも、打つ前に笛が鳴るか。
    pub spent: bool,
}

impl Floor {
    /// 打たずに攻め続けると、審判がパッシブプレーの予告合図を出すようにする。
    pub(crate) fn call_passive(&mut self) {
        self.passive = Some(Passive::default());
    }

    pub(crate) fn now(&self) -> f64 {
        self.clock
    }

    /// 1 コマ進める。つかまれても、打たせるまで続ける動きのほかは、くり返さない。
    pub(crate) fn tick(&mut self) {
        self.advance(TICK);
        if let Some(hold) = self.attack.as_mut().and_then(|a| a.hold.as_mut()) {
            hold.again.take_if(|(_, shoots)| *shoots != Shoots::Never);
        }
    }

    /// 覚えている中で、時刻 `t` のこと。
    pub(crate) fn at(&self, t: f64) -> Now {
        let known = self.seen.partition_point(|m| m.t <= t).saturating_sub(1);
        let now = self.seen[known].now;
        // 打つか味方へ出すかは、踏み切る直前に決まるので、続きを見る。
        let after = self.seen.range(known..);
        let mut steps = after.clone().zip(after.skip(1));
        let last = steps.find(|(_, m)| m.now.aiming != now.aiming);
        let shoots = last.is_some_and(|(was, m)| match &m.ball {
            Ball::Shot(_) => true,
            Ball::Flying(to) => was.feeds == Some(*to),
            _ => {
                let leaps = |pass: &Aloft| pass.asked && m.t < pass.release;
                m.jump_pass.as_ref().is_some_and(leaps)
            }
        });
        let aiming = now.aiming.filter(|_| shoots);
        Now { aiming, ..now }
    }

    /// 誰かがボールを持っていて、跳んでもつかまれてもいないか。パスもシュートもつかまれたことも、終わって 1 コマ経つまで点の動きに書けない。
    pub(crate) fn told(&self) -> bool {
        let held = |m: &Moment| {
            let has = matches!(m.ball, Ball::Held(_) | Ball::Dead(_));
            has && m.holds.is_none() && m.jump_pass.is_none()
        };
        let last = |m: &&Moment| m.t > self.clock - EVERY - TICK;
        self.seen.iter().rev().take_while(last).all(held)
    }

    /// 後で `back_to` で戻るための、今の所。
    pub(crate) fn mark(&mut self) -> Floor {
        let seen = std::mem::take(&mut self.seen);
        let mark = self.clone();
        self.seen = seen;
        mark
    }

    /// `mark` を取った所まで戻し、同じ動きで時刻 `at` まで進める。
    pub(crate) fn back_to(&mut self, mark: Floor, at: f64) {
        let mut seen = std::mem::take(&mut self.seen);
        seen.truncate(seen.partition_point(|m| m.t <= mark.clock));
        *self = Floor { seen, ..mark };
        while self.clock + TICK <= at {
            self.tick();
        }
    }

    /// `from` より後の、始まった時刻と、点の動き。それより前は忘れる。
    pub(crate) fn since(&mut self, from: f64) -> Result<(f64, Dots), String> {
        let held = |n: usize| self.seen[n].stands();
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
