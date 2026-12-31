//! 打つ人が、打つのと同じに跳んで、宙からパスを出す。守りは、放すまでシュートと見分けられない。

use super::attack::Shot;
use super::block::Block;
use super::place::Point;
use crate::formation::PEOPLE;

#[derive(Clone)]
pub struct JumpPass {
    pub by: usize,
    pub to: usize,
    /// 同じ所から打ったなら、したはずの動き。
    pub shot: Shot,
    /// 図で選ばれて出すか。打てないと見て出すなら false。
    pub asked: bool,
}

impl JumpPass {
    /// まだ放していないか。
    pub fn holds(&self) -> bool {
        self.shot.t < self.shot.release
    }

    /// 跳んだ人を進める。今放したなら、受ける人。
    pub fn step(&mut self, dt: f64, at: &mut Point, foes: &[Point; PEOPLE]) -> Option<usize> {
        let held = self.holds();
        self.shot.glide(dt, at, foes);
        (held && !self.holds()).then_some(self.to)
    }

    /// 打つと見て跳び、まだ着地していない守り。
    pub fn jumper(&self) -> Option<Block> {
        self.shot.block.filter(|block| block.aloft(self.shot.t))
    }

    /// 着地して、止まったか。
    pub fn over(&self) -> bool {
        self.shot.stopped()
    }
}
