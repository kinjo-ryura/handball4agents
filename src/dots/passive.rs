//! パッシブプレー: 打たずに攻め続けると、審判が予告合図を出し、そこから決まった数のパスまでに打たなければ、笛が鳴る（7:11・7:12）。
//! パスの数え方は、付属の解釈 4。

use crate::scene::Forewarning;

/// 攻めが並んでから、予告合図を出すまで（秒。仮の値）。
const PATIENCE: f64 = 20.0;
/// フリースローの後、予告合図を出さずに待つ間（秒。仮の値）。組み立て直す間を与える。
const REBUILD: f64 = 5.0;
/// 予告合図の後に通せるパス。
const PASSES: u8 = 4;

/// 片方のチームの、ひと続きの攻め。
#[derive(Debug, Clone, Default)]
pub struct Passive {
    /// 並んでから、打たずにいる秒数。
    idle: f64,
    /// 予告合図が出ていれば、その後のパスの数。
    signal: Option<Forewarning>,
}

impl Passive {
    /// 予告合図が出ていれば、あと何本通せるか。
    pub fn left(&self) -> Option<u8> {
        let signal = self.signal.as_ref()?;
        Some(signal.left(PASSES).unwrap_or(0))
    }

    /// 通せる数を超えて、笛が鳴ったか。
    pub fn called(&self) -> bool {
        let signal = self.signal.as_ref();
        signal.is_some_and(|signal| signal.left(PASSES).is_none())
    }

    /// 並んで攻めている間の時間を進める。`idles` は、誰かが持っていて、まだ仕掛けていないか。
    pub fn wait(&mut self, dt: f64, idles: bool) {
        self.idle += dt;
        if idles && self.idle >= PATIENCE {
            self.signal.get_or_insert_default();
        }
    }

    /// 味方が受けた。
    pub fn caught(&mut self) {
        if let Some(signal) = &mut self.signal {
            signal.caught(false, PASSES);
        }
    }

    /// 守りがつかんで止めて、フリースローになった。
    pub fn fouled(&mut self) {
        self.idle = self.idle.min(PATIENCE - REBUILD);
        if let Some(signal) = &mut self.signal {
            signal.restarted(PASSES);
        }
    }

    /// 打ったボールが守りに当たって、攻めていた側のものになった。`out` は線を越えて、`stops` は線を越えるか自分のキーパーが持って、止まったか。
    pub fn rebounded(&mut self, out: bool, stops: bool) {
        self.idle = 0.0;
        let Some(signal) = &mut self.signal else {
            return;
        };
        if !out {
            signal.caught(true, PASSES);
        }
        if stops {
            signal.restarted(PASSES);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn warned() -> Passive {
        let mut passive = Passive::default();
        passive.wait(PATIENCE, true);
        assert_eq!(passive.left(), Some(PASSES));
        passive
    }

    #[test]
    fn the_signal_waits_until_nobody_is_attacking() {
        let mut passive = Passive::default();
        passive.wait(PATIENCE - 0.1, true);
        assert_eq!(passive.left(), None);
        passive.wait(1.0, false);
        assert_eq!(passive.left(), None);
        passive.wait(0.1, true);
        assert_eq!(passive.left(), Some(PASSES));
    }

    #[test]
    fn the_fifth_pass_is_called() {
        let mut passive = warned();
        for _ in 0..PASSES {
            passive.caught();
            assert!(!passive.called());
        }
        assert_eq!(passive.left(), Some(0));
        passive.caught();
        assert!(passive.called());
    }

    #[test]
    fn a_free_throw_gives_time_or_one_more_pass() {
        let mut early = Passive::default();
        early.wait(PATIENCE, false);
        early.fouled();
        early.wait(REBUILD - 0.1, true);
        assert_eq!(early.left(), None);
        let mut passive = warned();
        passive.fouled();
        assert_eq!(passive.left(), Some(PASSES));
        for _ in 0..PASSES {
            passive.caught();
        }
        passive.fouled();
        assert_eq!(passive.left(), Some(1));
    }

    #[test]
    fn a_blocked_shot_counts_as_a_pass_unless_it_goes_out() {
        let mut passive = warned();
        passive.rebounded(true, true);
        assert_eq!(passive.left(), Some(PASSES));
        for left in (0..PASSES).rev() {
            passive.rebounded(false, false);
            assert_eq!(passive.left(), Some(left));
        }
        passive.rebounded(false, false);
        assert_eq!(passive.left(), Some(1));
        assert!(!passive.called());
    }

    #[test]
    fn a_blocked_shot_kept_by_the_own_goalkeeper_counts_and_restarts() {
        let mut passive = warned();
        for left in [3, 2, 1, 1] {
            passive.rebounded(false, true);
            assert_eq!(passive.left(), Some(left));
        }
    }
}
