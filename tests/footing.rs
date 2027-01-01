//! 足から体を出す試し（src/footing.rs）。

use handball4agents::footing::{Script, Walk, Wish, walk};

const HEIGHT: f64 = 1.85;

fn walked(wishes: &[(f64, f64, f64)], duration: f64) -> Walk {
    walk(&Script {
        height: HEIGHT,
        start: [6.0, 12.0],
        facing: 0.0,
        wishes: wishes
            .iter()
            .map(|&(at, speed, deg)| Wish { at, speed, deg })
            .collect(),
        duration,
    })
}

fn speed(w: &Walk, t: f64) -> f64 {
    let v = w.sample(t).velocity;
    v[0].hypot(v[1])
}

#[test]
fn 走り出すと_望んだ速さの近くで走り続ける() {
    let w = walked(&[(0.5, 5.0, 0.0)], 6.0);
    for n in 0..20 {
        let v = speed(&w, 4.0 + f64::from(n) * 0.1);
        assert!((4.3..5.7).contains(&v), "{v} m/秒");
    }
}

#[test]
fn 走り出しの加速は_人に出せる大きさ() {
    let w = walked(&[(0.5, 5.0, 0.0)], 3.0);
    for n in 5..27 {
        let t = f64::from(n) * 0.1;
        let gained = (speed(&w, t + 0.3) - speed(&w, t)) / 0.3;
        assert!(gained < 8.0, "{t} 秒で {gained} m/秒²");
    }
}

#[test]
fn 止まると決めたら_何歩かで止まって_両足で立つ() {
    let w = walked(&[(0.5, 5.0, 0.0), (3.0, 0.0, 0.0)], 7.0);
    let from = w.sample(3.0).at[0];
    let to = w.sample(7.0).at[0];
    assert!(speed(&w, 7.0) < 0.1, "{} m/秒", speed(&w, 7.0));
    // 1 歩では止まれない。全力の実測は 5 m/秒から 2.8 m。
    assert!((2.0..6.0).contains(&(to - from)), "{} m", to - from);
    let last: Vec<_> = w.contacts.iter().filter(|c| c.up.is_infinite()).collect();
    assert_eq!(last.len(), 2);
    let braking = w.contacts.iter().filter(|c| c.down > 3.0).count();
    assert!(braking >= 4, "{braking} 歩");
}

#[test]
fn 切り返すと_何歩かで_望んだ向きへ走る() {
    let w = walked(&[(0.5, 4.5, 0.0), (3.0, 4.5, -60.0)], 6.0);
    let v = w.sample(5.5).velocity;
    let way = v[1].atan2(v[0]).to_degrees();
    assert!((way + 60.0).abs() < 12.0, "{way} 度");
    // 1 歩では曲がり切れない。
    let v = w.sample(3.2).velocity;
    let soon = v[1].atan2(v[0]).to_degrees();
    assert!(soon > -40.0, "{soon} 度");
}

/// 走る・止まる・切り返す・歩くを、ひととおり。
fn story() -> Walk {
    walked(
        &[
            (0.5, 5.0, 0.0),
            (2.5, 0.0, 0.0),
            (4.3, 4.5, 0.0),
            (6.0, 4.5, -60.0),
            (7.7, 4.5, 120.0),
            (9.9, 1.3, 120.0),
            (12.0, 4.5, 120.0),
        ],
        14.0,
    )
}

/// 画面の 1 コマずつ。
fn frames(w: &Walk) -> impl Iterator<Item = f64> {
    (0..=(w.duration() * 60.0) as usize).map(|n| n as f64 / 60.0)
}

fn apart(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}

#[test]
fn 脚は骨より長く描かれず_足は床に潜らず_腰は落ちない() {
    let w = story();
    for t in frames(&w) {
        let j = w.joints(t);
        assert!(j.hips[2] > 0.35 * HEIGHT, "{t} 秒で腰 {} m", j.hips[2]);
        for side in [0, 1] {
            for (bone, long) in [
                (apart(j.hip[side], j.knee[side]), 0.245 * HEIGHT),
                (apart(j.knee[side], j.ankle[side]), 0.246 * HEIGHT),
            ] {
                assert!((bone - long).abs() < 0.01, "{t} 秒で骨 {bone} m");
            }
            let sole = j.toe[side][2].min(j.heel[side][2]);
            assert!(sole > -0.001, "{t} 秒で足の裏 {sole} m");
        }
    }
}

#[test]
fn 足の裏の角度は_着く時も離れる時も飛ばない() {
    let w = story();
    let pitch = |t: f64, side: usize| {
        let j = w.joints(t);
        let (toe, heel) = (j.toe[side], j.heel[side]);
        (toe[2] - heel[2])
            .atan2((toe[0] - heel[0]).hypot(toe[1] - heel[1]))
            .to_degrees()
    };
    for t in frames(&w).skip(1) {
        for side in [0, 1] {
            let moved = (pitch(t, side) - pitch(t - 1.0 / 60.0, side)).abs();
            // 宙で振る足は、実測の曲線でも 1 コマに 17 度ほど回る。
            assert!(moved < 25.0, "{t} 秒で {moved} 度");
        }
    }
}

#[test]
fn 宙の脚は_振る時間の限りより早く着かない() {
    let w = story();
    for side in [0, 1] {
        let mine: Vec<_> = w.contacts.iter().filter(|c| c.side == side).collect();
        for pair in mine.windows(2) {
            let swing = pair[1].down - pair[0].up;
            // 立った所から足を引く 1 歩は、脚を振り抜かない。
            let least = if speed(&w, pair[0].up) < 0.5 {
                0.19
            } else {
                0.32
            };
            assert!(swing > least, "{} 秒から {swing} 秒", pair[0].up);
        }
    }
}

#[test]
fn 立った所から_5_メートル毎秒まで_1_秒半かからない() {
    let w = walked(&[(0.5, 5.0, 0.0)], 3.0);
    assert!(speed(&w, 2.0) > 4.5, "{} m/秒", speed(&w, 2.0));
}

#[test]
fn 止まった後は_体が流れない() {
    let w = walked(&[(0.5, 5.0, 0.0), (2.5, 0.0, 0.0)], 6.0);
    for n in 0..=20 {
        let t = 4.0 + f64::from(n) * 0.1;
        assert!(speed(&w, t) < 0.5, "{t} 秒で {} m/秒", speed(&w, t));
    }
    let (at, rest) = (w.sample(5.0).at, w.sample(6.0).at);
    let slid = (at[0] - rest[0]).hypot(at[1] - rest[1]);
    assert!(slid < 0.03, "{slid} m");
}

#[test]
fn 真後ろへ切り返すと_踏みとどまってから_逆へ走る() {
    for late in [0.0, 0.1, 0.2, 0.3] {
        let w = walked(&[(0.5, 4.5, 0.0), (2.5 + late, 4.5, 180.0)], 6.0);
        let v = w.sample(5.2 + late).velocity;
        assert!(v[0] < -3.5 && v[1].abs() < 1.0, "{late}: {v:?} m/秒");
        let low = w.samples.iter().map(|s| s.height).fold(9.0, f64::min);
        assert!(low > 0.33 * HEIGHT, "{late}: 腰 {low} m");
    }
}

#[test]
fn 歩く人は_いつもどちらかの足が着いている() {
    for pace in [0.8, 1.3, 1.8] {
        let w = walked(&[(0.5, pace, 0.0)], 6.0);
        for t in frames(&w) {
            let down = w.contacts.iter().filter(|c| c.down <= t && t < c.up);
            assert!(down.count() > 0, "{pace} m/秒の {t} 秒で浮いた");
        }
        let gone = (w.sample(6.0).at[0] - w.sample(3.0).at[0]) / 3.0;
        assert!((gone - pace).abs() < 0.2, "{pace} のつもりが {gone} m/秒");
    }
}

#[test]
fn 加速する歩は_足を離すたびに_両足が宙に浮く() {
    let w = walked(&[(0.5, 5.0, 0.0)], 3.0);
    let run: Vec<_> = w.contacts.iter().filter(|c| c.down > 1.5).collect();
    assert!(run.len() >= 4, "{} 歩", run.len());
    for pair in run.windows(2) {
        let flight = pair[1].down - pair[0].up;
        // 全力の最初の 10 歩の実測は 0.084 秒。
        assert!(
            (0.03..0.2).contains(&flight),
            "{} 秒で {flight} 秒",
            pair[0].up
        );
    }
}

#[test]
fn 動き出す前に_立つと決め直したら_足を上げない() {
    let w = walked(&[(0.5, 5.0, 0.0), (0.6, 0.0, 0.0)], 2.0);
    assert_eq!(w.contacts.len(), 2, "{:?}", w.contacts);
}

/// 止まると決めて 3 秒たてば、どこから決めても止まっている。
fn stands_still(wishes: &[(f64, f64, f64)]) {
    let end = wishes[wishes.len() - 1].0 + 3.0;
    let w = walked(wishes, end);
    assert!(speed(&w, end) < 0.1, "{wishes:?}: {} m/秒", speed(&w, end));
    let low = w.samples.iter().map(|s| s.height).fold(9.0, f64::min);
    assert!(low > 0.3 * HEIGHT, "{wishes:?}: 腰 {low} m");
}

#[test]
fn 切り返す途中で止まると決めても_倒れていかない() {
    for (to, at) in [(-60.0, 3.18), (-150.0, 2.97), (-150.0, 3.46), (-90.0, 3.32)] {
        stands_still(&[(0.5, 4.5, 0.0), (2.5, 4.5, to), (at, 0.0, 0.0)]);
    }
}

#[test]
fn 歩き出した所で止まると決めても_歩き続けない() {
    stands_still(&[
        (0.4, 0.0, 30.0),
        (0.8, 1.3, -45.0),
        (0.85, 4.0, 60.0),
        (0.9, 0.0, 0.0),
    ]);
    stands_still(&[
        (0.4, 1.3, 150.0),
        (0.8, 0.8, -90.0),
        (1.8, 2.3, 60.0),
        (2.0, 0.0, 0.0),
    ]);
}

#[test]
fn 長く立っていた人のかかとは_動き出すまで床にある() {
    let w = walked(&[(0.5, 4.0, 0.0), (2.0, 0.0, 0.0), (6.0, 4.0, 0.0)], 7.0);
    for n in 0..10 {
        let t = 4.2 + f64::from(n) * 0.1;
        for heel in w.joints(t).heel {
            assert!(heel[2] < 0.01, "{t} 秒でかかと {} m", heel[2]);
        }
    }
}
