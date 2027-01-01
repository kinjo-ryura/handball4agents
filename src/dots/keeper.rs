//! ゴールキーパーの立つ所と、止めに行く動き。

use super::attack::{Aim, Ended, How, LURE, Shot, shaded};
use super::defense::AFTER;
use super::loose::Met;
use super::place::{
    Point, ahead, between, dot, facing, flip, from_court, from_goal, heading, mix, on_court,
    on_goal, out,
};
use super::restart::{NEAR, NOTICE};
use super::squad::{CROSS, Pace, Rush};
use crate::blocking;
use crate::court::{End, LENGTH};
use crate::gait::{self, jump};
use crate::play::Point3;
use crate::pose::{fly, stooping};
use crate::saving::{self, Cue, Dive, Form};
use crate::scene::BodyPart;

/// 守りが前にいる間、ボールのゴールからの長さごとの、ゴールラインから前へ出る長さ（m）。構え切る近さから、構え始める遠さまで。
const FORWARD: [(f64, f64); 2] = [(saving::WITHIN[0], 0.9), (saving::WITHIN[1], 0.65)];
/// ボールの向き（ゴールの中央から見て、正面が 0）が 1 ラジアン横になるごとに、横へ寄る長さ（m）。
const ASIDE: f64 = 1.1;
/// ボールを持つ人がこれよりゴールに近ければ、投げ始めるのを見てからでは間に合わない（m）。守りに邪魔されない人なら、前へも出て隠す。
const CLOSE: f64 = 7.5;
/// そのとき、ゴールの中央からその人の方へ出る長さ（m）。
const MEETS: f64 = 3.0;
/// 山なりのボールを取りに下がる所の、ボールの高さ（m。仮の値）。
const OVERHEAD: f64 = 2.15;
/// 立って手を伸ばして、届く高さ（m。身長との比の実測から）。
const TALL: f64 = 2.4;
/// 味方が攻めている間、自分のゴールから前へ出ている長さ（m。実測の中央値）。
const SUPPORT: f64 = 9.4;

#[derive(Debug, Clone, Copy, Default)]
pub struct Keeper {
    pub at: Point,
    pub rush: Rush,
    /// ボールを持つ人が、近くで守りに邪魔されていなければ、その人と、そうなってからの秒数。
    alone: Option<(usize, f64)>,
    /// 止めに行っている間だけある。
    pub save: Option<Save>,
    /// その前に、止めに行って、立て直したもの。
    pub missed: Option<Save>,
}

/// 腰が `from` から横へ動き、それまでの勢いで `glide` だけ前へも進んで、`rest` に落ち着く。手は `reach` へ出る。
#[derive(Debug, Clone, Copy)]
pub struct Save {
    /// 動き出した時刻（シュートの秒数）と、それからの秒数。
    pub start: f64,
    t: f64,
    pub sees: Cue,
    from: Point,
    /// 動き出したときのボールの所。体は、この向きのまま止めに行く。
    faces: Point,
    glide: f64,
    rest: Point,
    pub reach: Point3,
}

impl Keeper {
    pub fn new(at: Point) -> Self {
        Keeper {
            at,
            ..Keeper::default()
        }
    }

    /// 今いる所。止めに行っていたら、止まる所。
    pub fn settles(&self) -> Point {
        self.save.map_or(self.at, |save| save.rest)
    }

    /// 守っているゴールの前で、ボールに合わせて動く。`holder` は、ボールを持っているか、受ける人。
    pub fn guard(&mut self, ball: Point, holder: Option<(usize, Point)>, foes: &[Point], dt: f64) {
        let free = |p: Point| out(p) < CLOSE && !foes.iter().any(|foe| shaded(p, *foe));
        let rival = holder.filter(|(_, p)| free(*p));
        self.alone = rival.map(|(who, _)| match self.alone {
            Some((was, since)) if was == who => (who, since + dt),
            _ => (who, dt),
        });
        let to = match (rival, self.alone) {
            (Some((_, p)), Some((_, since))) if since > AFTER => {
                ahead([0.0; 2], heading([0.0; 2], p), MEETS)
            }
            _ => in_goal(ball),
        };
        self.go(to, dt);
    }

    /// 山なりのボールを見て、手の届く高さまで下りてくる所へ下がる。取りに出した手は、シュートが終わるまで続ける。
    pub fn drop_back(&mut self, shot: &Shot, dt: f64) {
        if self.save.is_some_and(|save| save.sees == Cue::Release) {
            return;
        }
        let [x, y, _] = shot.ball(shot.comes_down(OVERHEAD));
        self.run([x, y], LURE, dt);
    }

    pub fn go(&mut self, to: Point, dt: f64) {
        self.run(to, CROSS, dt);
    }

    /// 止めに行っている間は、次へ動けるようになり、走り出すと決めて、前への勢いも無くなるまで続ける。
    pub fn run(&mut self, to: Point, pace: Pace, dt: f64) {
        if let Some(save) = &mut self.save {
            save.t += dt;
            self.at = save.hips();
            if save.t > save.form().free {
                self.rush.wait -= dt;
                if self.rush.wait <= 0.0 && save.stopped() {
                    self.missed = self.save.take();
                }
            }
            return;
        }
        let (dir, long) = (heading(self.at, to), between(self.at, to));
        self.rush.on(&mut self.at, dir, long, pace, dt);
    }

    /// `stand` で床のボールを拾えるか。
    pub fn picks(&self, stand: Point) -> bool {
        // 走り出すまでの間に、しゃがみ終わる。
        const { assert!(stooping::DOWN <= NOTICE) };
        self.save.is_none() && self.rush.wait <= 0.0 && between(self.at, stand) < NEAR
    }

    /// 打つ人が投げ始めるか、近くで跳ぶのを見て、`guard` へ手を出す。ボールが体に当たれば、そこで終わる。
    /// 前の守りに当たっていても、出した手は止めない。その後のボールは、loose.rs が見る。
    pub fn face(&mut self, shot: &mut Shot, ball: Point, guard: Aim, dt: f64) {
        // 前のシュートに出した手が残っていても、次のシュートには、あらためて動く。
        if shot.t == 0.0 {
            (self.save, self.missed) = (None, None);
        }
        if self.save.is_none() {
            // 跳ぶと分かるのは踏み切ったときなので、踏み切る足を見て動き出すのは、少しさかのぼった所からになる。
            const { assert!(blocking::AFTER <= jump::PLANT_TO_TAKEOFF) };
            let (sees, start) = if shot.just_left() && out(ball) < CLOSE {
                (Cue::Plant, Cue::Plant.start(shot.release, 0.0))
            } else if !shot.lob {
                (Cue::Open, Cue::Open.start(shot.release, 0.0))
            } else if shot.lobbed() && self.reaches_up(shot) {
                (Cue::Release, shot.t)
            } else {
                return;
            };
            let late = shot.t - start;
            if late < 0.0 {
                return;
            }
            // さかのぼるのは、止めに行く間も残る、前への勢いの分だけ。横へもさかのぼると、そこへ跳んで戻る。
            let front = heading(self.at, ball);
            let speed = dot(self.rush.v, front).max(0.0);
            let at = ahead(self.at, front, -late * speed);
            self.save = Some(Save::new(at, speed, ball, shot, guard, sees, start));
            self.rush = Rush::default();
        }
        let Some(save) = &mut self.save else { return };
        let start = save.start;
        save.t = shot.t - start;
        self.at = save.hips();
        if shot.off.is_some() {
            return;
        }
        let [from, until] = shot.flew(dt);
        let ball = |t: f64| on_goal(shot.ball(start + t));
        let touch = save.dive().touch(ball, from - start, until - start);
        shot.ended = touch.map(|touch| Ended {
            at: start + touch.at,
            point: from_goal(touch.point),
            how: How::Save(touch.with),
        });
    }

    /// 今から手を出せば、山なりのボールが頭の上を通るときに、届くか。
    fn reaches_up(&self, shot: &Shot) -> bool {
        let over = shot.release + shot.gone(self.at[1]) * shot.flight();
        (over - saving::REACH..over).contains(&shot.t) && shot.ball(over)[2] < TALL
    }

    /// 前の守りに当たったボールが、出した手を止めないうちに体に当たるなら、当たってからの秒数と、体のどこか。
    pub fn stops(&self, met: &Met) -> Option<(f64, BodyPart)> {
        let save = self.save?;
        let from = met.at - save.start;
        let ball = |t: f64| on_goal(met.path.at(t - from));
        let until = save.form().free;
        let touch = save
            .dive()
            .touch(ball, from, until.min(from + met.path.ends()))?;
        Some((touch.at - from, touch.with))
    }

    /// 攻守が入れ替わって、反対のゴールから見た所にする。
    pub fn flipped(self) -> Self {
        Keeper {
            rush: self.rush.flipped(),
            save: self.save.map(|save| Save {
                from: flip(save.from),
                faces: flip(save.faces),
                rest: flip(save.rest),
                ..save
            }),
            ..Keeper::new(flip(self.at))
        }
    }
}

impl Save {
    /// 手は、打つ人の手と `guard` を結ぶボールの道が、`speed` で前へ動いていた勢いで進んだ後の自分の横を通る所へ出す。
    fn new(
        at: Point,
        speed: f64,
        ball: Point,
        shot: &Shot,
        guard: Aim,
        sees: Cue,
        start: f64,
    ) -> Self {
        let (to, flight) = match sees {
            Cue::Release => (shot.aim, shot.flight()),
            // 山なりに打たれるとは、まだ分からない。
            Cue::Plant if shot.lob => {
                let to = guard.on_line(shot.far);
                (to, shot.usual_flight(to))
            }
            Cue::Plant | Cue::Open => (guard.on_line(shot.far), shot.flight()),
        };
        let beside = |at: Point| {
            let gone = shot.gone(at[1]);
            let when = shot.release + gone * flight;
            (fly(shot.from, to, flight, gone), when - start)
        };
        let front = heading(at, ball);
        let glide = |reach: Point3| Form::of(reach).glide(speed);
        // 進むほどボールと早くすれ違うので、すれ違う時刻と所を、交互に決め直す。
        let (reach, _) = (0..3).fold(beside(at), |(reach, t), _| {
            let on = glide(reach) * Form::of(reach).glided(t);
            beside(ahead(at, front, on))
        });
        let mut save = Save {
            start,
            t: 0.0,
            sees,
            from: at,
            faces: ball,
            glide: glide(reach),
            rest: at,
            reach,
        };
        save.rest = from_court(End::X0, save.dive().rest());
        save
    }

    fn dive(&self) -> Dive {
        Dive {
            from: on_court(End::X0, self.from),
            deg: facing(self.from, self.faces),
            glide: self.glide,
            reach: on_goal(self.reach),
        }
    }

    fn form(&self) -> &'static Form {
        Form::of(self.reach)
    }

    /// 前への勢いが無くなったか。
    fn stopped(&self) -> bool {
        self.glide * self.form().gliding(self.t) == 0.0
    }

    fn hips(&self) -> Point {
        let (form, front) = (self.form(), heading(self.from, self.faces));
        let moved = form.moved(self.t);
        let on = self.glide * (form.glided(self.t) - moved);
        ahead(mix(self.from, self.rest, moved), front, on)
    }
}

/// 守りが前にいる間、守っているゴールの前で立つ所。
pub fn in_goal(ball: Point) -> Point {
    let [x, y] = ball;
    let aside = ASIDE * x.atan2(y.max(0.0));
    [aside, gait::along(&FORWARD, out(ball))]
}

/// 味方が攻めている間に立つ所。
pub fn behind_attack() -> Point {
    [0.0, LENGTH - SUPPORT]
}

#[cfg(test)]
mod tests {
    use super::super::TICK;
    use super::*;

    /// 近くで空いた人どうしのパスでも、受ける人の方へは、見てから遅れて出る。
    #[test]
    fn a_new_receiver_is_watched_from_the_start() {
        let mut keeper = Keeper::new([0.0, 0.9]);
        let mut aside = |who: usize, p: Point, sec: f64| {
            let from = keeper.at[0];
            for _ in 0..(sec / TICK) as usize {
                keeper.guard([0.0, 7.0], Some((who, p)), &[], TICK);
            }
            keeper.at[0] - from
        };
        assert!(aside(1, [0.0, 7.0], 1.0).abs() < 1e-9);
        assert!(aside(2, [3.0, 6.0], 0.9 * AFTER).abs() < 1e-9);
        assert!(aside(2, [3.0, 6.0], 0.5) > 0.1);
    }
}
