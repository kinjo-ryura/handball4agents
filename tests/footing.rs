//! 足から体を出す試し（src/footing.rs）。

use handball4agents::footing::{Contact, Eyes, Guard, Mover, Script, Shot, Walk, Wish, walk};
use handball4agents::pose::Joints;

const HEIGHT: f64 = 1.85;

fn walked(wishes: &[(f64, f64, f64)], duration: f64) -> Walk {
    watching(None, wishes, duration)
}

/// `watch` を向いたまま動く。
fn watching(watch: Option<[f64; 2]>, wishes: &[(f64, f64, f64)], duration: f64) -> Walk {
    walk(&script(watch, wishes, duration))
}

fn script(watch: Option<[f64; 2]>, wishes: &[(f64, f64, f64)], duration: f64) -> Script {
    let wish = |&(at, speed, deg)| Wish {
        at,
        speed,
        deg,
        watch,
    };
    Script {
        height: HEIGHT,
        start: [6.0, 12.0],
        facing: 0.0,
        wishes: wishes.iter().map(wish).collect(),
        shot: None,
        duration,
    }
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

/// 2 つの向きの間の角度（度）。
fn turned(a: f64, b: f64) -> f64 {
    ((b - a + 540.0).rem_euclid(360.0) - 180.0).abs()
}

fn apart(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}

#[test]
fn 脚は骨より長く描かれず_足は床に潜らず_腰は落ちない() {
    whole(&story());
}

#[test]
fn 跳んで打つ人も_骨の長さが変わらず_床に潜らない() {
    for (speed, hand) in [(2.5, 1), (4.5, 1), (4.5, 0), (5.5, 1)] {
        whole(&shooting(speed, hand));
    }
}

fn whole(w: &Walk) {
    for t in frames(w) {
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

/// `speed` で助走して跳んで打つ。
fn run_up(speed: f64, hand: usize) -> Script {
    Script {
        height: HEIGHT,
        start: [20.0, 10.0],
        facing: 0.0,
        wishes: vec![Wish {
            at: 0.3,
            speed,
            deg: 0.0,
            watch: None,
        }],
        shot: Some(Shot {
            at: 2.5,
            hand,
            aim: [40.0, 10.0, 0.5],
        }),
        duration: 8.0,
    }
}

fn shooting(speed: f64, hand: usize) -> Walk {
    walk(&run_up(speed, hand))
}

/// 踏み切る足の接地と、次に降りた足の接地。
fn leapt(w: &Walk) -> [Contact; 2] {
    w.leap().expect("跳んで降りる")
}

/// 腰が上がった高さと、宙で進んだ長さ（m）。
fn jumped(w: &Walk) -> [f64; 2] {
    let [leap, land] = leapt(w);
    let (off, down) = (w.sample(leap.up), w.sample(land.down));
    let high = w.jumped().expect("跳んで降りる");
    [high, down.at[0] - off.at[0]]
}

#[test]
fn 助走が速いほど_高く_遠くへ跳ぶ() {
    let jumps = [2.5, 3.5, 4.5].map(|speed| jumped(&shooting(speed, 1)));
    for (slow, fast) in jumps.iter().zip(&jumps[1..]) {
        assert!(fast[1] > slow[1] + 0.3, "遠さ {} → {} m", slow[1], fast[1]);
    }
    // 高さは、4 m/秒 あたりで頭打ちになる。
    for fast in &jumps[1..] {
        let slow = jumps[0][0];
        assert!(fast[0] > slow + 0.1, "高さ {slow} → {} m", fast[0]);
    }
}

#[test]
fn 跳んで打つ人の踏み切りは_実測の近く() {
    let w = shooting(4.5, 1);
    let [leap, land] = leapt(&w);
    let on = leap.up - leap.down;
    // 実測は 0.26〜0.31 秒。
    assert!((0.21..0.34).contains(&on), "床に着いている {on} 秒");
    let air = land.down - leap.up;
    // 実測は 0.65 秒。
    assert!((0.55..0.75).contains(&air), "宙にいる {air} 秒");
    let lost = speed(&w, leap.down) - speed(&w, leap.up);
    // 実測は 1.4〜2.0 m/秒。
    assert!((0.7..2.2).contains(&lost), "{lost} m/秒 遅くなる");
    let [high, _] = jumped(&w);
    // 実測は 0.40 m。
    assert!((0.33..0.5).contains(&high), "{high} m 跳ぶ");
}

#[test]
fn 受けてから_3_歩までで放す() {
    for speed in [2.5, 4.5] {
        let w = shooting(speed, 1);
        let s = w.throw.expect("跳んで打つ");
        let steps = w.contacts.iter();
        let steps = steps.filter(|c| (s.caught..=s.release).contains(&c.down));
        assert_eq!(steps.count(), 3, "{speed} m/秒");
        assert!(s.takeoff < s.release && s.release < s.landing);
    }
}

#[test]
fn 投げる手の逆の足で踏み切り_降りたら何歩かで止まる() {
    for hand in [0, 1] {
        let w = shooting(4.5, hand);
        let [leap, land] = leapt(&w);
        assert_eq!(leap.side, 1 - hand);
        let after = w.contacts.iter().filter(|c| c.down >= land.down).count();
        assert!((2..=5).contains(&after), "{after} 歩");
        assert!(speed(&w, 7.5) < 0.05, "{} m/秒", speed(&w, 7.5));
    }
}

#[test]
fn 降りた後にしたいことがあれば_止まらずに走る() {
    let back = Wish {
        at: 4.0,
        speed: 4.5,
        deg: 180.0,
        watch: None,
    };
    let mut script = run_up(4.5, 1);
    script.wishes.push(back);
    let w = walk(&script);
    let v = w.sample(7.5).velocity;
    assert!(v[0] < -3.5, "{} m/秒", v[0]);
}

#[test]
fn 立ったままか_踏み切る前に終わるなら_投げない() {
    for (speed, duration) in [(0.0, 5.0), (4.5, 2.9)] {
        let w = walk(&Script {
            duration,
            ..run_up(speed, 1)
        });
        assert!(w.throw.is_none());
        assert!(w.ball(duration).is_none());
        w.joints(duration);
    }
}

#[test]
fn 跳んで打つ間も_関節は飛ばない() {
    let straight = [(1.3, 1), (2.5, 1), (3.5, 1), (4.5, 1), (4.5, 0), (5.5, 1)];
    let straight = straight.map(|(speed, hand)| (speed, hand, 10.0));
    let aside = [(4.5, 1, 6.0), (4.5, 1, 14.0), (3.5, 0, 14.0)];
    for (speed, hand, lane) in straight.into_iter().chain(aside) {
        let w = walk(&Script {
            start: [20.0, lane],
            ..run_up(speed, hand)
        });
        let s = w.throw.expect("跳んで打つ");
        const STEP: f64 = 0.005;
        for n in 0..(w.duration() / STEP) as usize {
            let t = n as f64 * STEP;
            let (a, b) = (w.sample(t).pelvis, w.sample(t + STEP).pelvis);
            let v = turned(a, b) / STEP;
            assert!(
                v < 1000.0,
                "{speed} m/秒の {:.3} 秒で、腰が毎秒 {v} 度",
                t - s.plant
            );
            let (a, b) = (w.joints(t), w.joints(t + STEP));
            let arm = |j: &Joints| [j.hand[hand], j.elbow[hand]];
            let rest = |j: &Joints| {
                let (k, h, o) = (j.knee, j.ankle, 1 - hand);
                let feet = [
                    k[0], k[1], h[0], h[1], j.toe[0], j.toe[1], j.heel[0], j.heel[1],
                ];
                let body = [j.head, j.hips, j.hand[o], j.elbow[o]];
                feet.into_iter().chain(body).collect::<Vec<_>>()
            };
            for (a, b) in arm(&a).into_iter().zip(arm(&b)) {
                let v = apart(a, b) / STEP;
                assert!(
                    v < 30.0,
                    "{speed} m/秒の {:.3} 秒で、投げる腕が {v} m/秒",
                    t - s.plant
                );
            }
            for (k, (a, b)) in rest(&a).into_iter().zip(rest(&b)).enumerate() {
                let v = apart(a, b) / STEP;
                assert!(
                    v < 18.0,
                    "{speed} m/秒の {:.3} 秒で、{k} が {v} m/秒",
                    t - s.plant
                );
            }
        }
    }
}

#[test]
fn 宙の踏み切り足は_つま先が真下へ垂れない() {
    for speed in [2.5, 3.5, 4.5] {
        let w = shooting(speed, 1);
        let s = w.throw.expect("跳んで打つ");
        let j = w.joints(s.release);
        let drop = (j.heel[0][2] - j.toe[0][2]) / apart(j.heel[0], j.toe[0]);
        // 放す時の踏み切り足は、25 度下がっている。
        assert!(
            (drop.asin().to_degrees() - 25.0).abs() < 8.0,
            "{speed} m/秒"
        );
    }
}

#[test]
fn 降りた後に歩く人も_腰が落ちない() {
    for speed in [3.0, 3.5, 4.5] {
        let mut script = run_up(speed, 1);
        let takeoff = walk(&script).throw.expect("跳んで打つ").takeoff;
        script.wishes.push(Wish {
            at: takeoff + 0.1,
            speed: 1.3,
            deg: 0.0,
            watch: None,
        });
        whole(&walk(&script));
    }
}

#[test]
fn 踏み切る前に止まるか_遅すぎる人は_投げずに_ねじれずに立つ() {
    let plant = shooting(4.5, 1).throw.expect("跳んで打つ").plant;
    for before in [0.7, 0.5, 0.35, 0.2, 0.1, 0.03] {
        let mut script = run_up(4.5, 1);
        script.wishes.push(Wish {
            at: plant - before,
            speed: 0.0,
            deg: 0.0,
            watch: None,
        });
        let w = walk(&script);
        assert!(w.throw.is_none(), "踏み切る足が着く {before} 秒前に止まる");
        assert!(speed(&w, 7.5) < 0.05);
        let last = w.sample(7.5);
        assert_eq!(last.pelvis, last.facing);
        assert!(last.tilt[0].abs() < 0.02, "胴の傾き {}", last.tilt[0]);
    }
    let mut script = run_up(0.5, 1);
    script.wishes[0].deg = 180.0;
    let w = walk(&script);
    for c in &w.contacts {
        // 後ろへ歩く人の足は、体から大きく離れた所に着かない。
        let body = w.sample(c.down).at;
        let off = (c.spot[0] - body[0]).hypot(c.spot[1] - body[1]);
        assert!(off < 0.5, "{} 秒で {off} m", c.down);
    }
}

/// 守る人が見ている相手の所。
const FOE: [f64; 2] = [11.0, 12.0];

/// 胸の向きが、`to` への向きからずれている角度（度）。
fn off(w: &Walk, t: f64, to: [f64; 2]) -> f64 {
    let s = w.sample(t);
    let deg = (to[1] - s.at[1]).atan2(to[0] - s.at[0]).to_degrees();
    turned(s.facing, deg)
}

/// 相手を向いたまま、横へ寄る → 後ろへ下がる → 前へ詰める → 止まる → 間に合わない速さで横へ → 止まる。
fn guarding() -> Walk {
    let wishes = [
        (0.5, 2.5, 90.0),
        (1.9, 2.5, 180.0),
        (3.1, 3.0, 0.0),
        (4.3, 0.0, 0.0),
        (6.0, 4.5, -90.0),
        (7.7, 0.0, 0.0),
    ];
    watching(Some(FOE), &wishes, 10.5)
}

#[test]
fn 相手を見ている人は_横へも後ろへも_向いたまま_望んだ速さで動く() {
    for (pace, deg) in [
        (1.5, 90.0),
        (2.5, 90.0),
        (2.5, -90.0),
        (3.0, 90.0),
        (1.5, 180.0),
        (2.5, 180.0),
        (2.5, 135.0),
    ] {
        let w = watching(Some([40.0, 12.0]), &[(0.5, pace, deg)], 4.5);
        for t in frames(&w) {
            let off = off(&w, t, [40.0, 12.0]);
            assert!(off < 5.0, "{pace} m/秒で {deg} 度へ: {t} 秒で {off} 度");
        }
        let (a, b) = (w.sample(2.5).at, w.sample(4.5).at);
        let gone = [(b[0] - a[0]) / 2.0, (b[1] - a[1]) / 2.0];
        let (sin, cos) = f64::to_radians(deg).sin_cos();
        let miss = (gone[0] - pace * cos).hypot(gone[1] - pace * sin);
        assert!(miss < 0.35, "{pace} m/秒で {deg} 度へ: {gone:?} m/秒");
    }
}

#[test]
fn 横へ動く人の脚は_交わらない() {
    let paces = [0.8, 1.5, 2.0, 2.5, 3.0].map(|pace| (pace, 90.0));
    for (pace, deg) in paces.into_iter().chain([(2.5, -90.0), (2.5, 120.0)]) {
        let wishes = [(0.5, pace, deg), (3.5, 0.0, 0.0)];
        let w = watching(Some([40.0, 12.0]), &wishes, 6.0);
        for t in frames(&w) {
            let [left, right] = w.joints(t).ankle;
            let (sin, cos) = w.sample(t).facing.to_radians().sin_cos();
            let apart = (left[1] - right[1]) * cos - (left[0] - right[0]) * sin;
            assert!(apart > 0.0, "{pace} m/秒の {t} 秒で {apart} m");
        }
    }
}

#[test]
fn 横へ動く人は_後ろ側の足が体の後ろで押し_前側の足が体の前に着く() {
    let w = watching(Some([40.0, 12.0]), &[(0.5, 2.5, 90.0)], 5.0);
    let steps = || w.contacts.iter().filter(|c| 2.0 < c.down && c.up < 5.0);
    assert!(steps().count() >= 6);
    for c in steps() {
        let [on, left] = [c.down, c.up].map(|t| c.spot[1] - w.sample(t).at[1]);
        if c.side == 0 {
            assert!(on > 0.3 && left > -0.2, "{} 秒: {on} → {left} m", c.down);
        } else {
            assert!(on < 0.2 && left < -0.3, "{} 秒: {on} → {left} m", c.down);
        }
    }
}

#[test]
fn 向いたままでは間に合わない人は_向きを変えて走り_止まるとまた相手を向く() {
    let w = guarding();
    for n in 0..12 {
        let t = 0.5 + 0.45 * f64::from(n);
        assert!(off(&w, t, FOE) < 20.0, "{t} 秒で {} 度", off(&w, t, FOE));
    }
    let run = w.sample(7.6);
    assert!((run.facing + 90.0).abs() < 10.0, "{} 度", run.facing);
    assert!(speed(&w, 7.6) > 4.0, "{} m/秒", speed(&w, 7.6));
    assert!(off(&w, 10.5, FOE) < 10.0, "{} 度", off(&w, 10.5, FOE));
    assert!(speed(&w, 10.5) < 0.1, "{} m/秒", speed(&w, 10.5));
}

#[test]
fn 相手を向いたまま動く人も_骨の長さが変わらず_床に潜らず_関節は飛ばない() {
    let w = guarding();
    whole(&w);
    const STEP: f64 = 0.005;
    for n in 0..(w.duration() / STEP) as usize {
        let t = n as f64 * STEP;
        let (a, b) = (w.joints(t), w.joints(t + STEP));
        let all = |j: &Joints| {
            let pairs = [j.hand, j.elbow, j.knee, j.ankle, j.toe, j.heel];
            let pairs = pairs.into_iter().flatten();
            pairs.chain([j.head, j.hips]).collect::<Vec<_>>()
        };
        for (k, (a, b)) in all(&a).into_iter().zip(all(&b)).enumerate() {
            let v = apart(a, b) / STEP;
            assert!(v < 18.0, "{t} 秒で、{k} が {v} m/秒");
        }
    }
}

#[test]
fn 相手を見ていても_どこで止まると決めても_止まって立つ() {
    for deg in [90.0, -90.0, 180.0, 135.0, 0.0] {
        for late in 0..6 {
            let at = 1.5 + 0.1 * f64::from(late);
            let w = watching(Some(FOE), &[(0.5, 2.5, deg), (at, 0.0, 0.0)], at + 3.0);
            let v = speed(&w, at + 3.0);
            assert!(v < 0.1, "{deg} 度へ動いて {at} 秒で止まる: {v} m/秒");
        }
    }
}

#[test]
fn 相手を見て立っている人は_手を下げて構える() {
    let w = watching(Some(FOE), &[(0.0, 0.0, 0.0)], 4.0);
    let j = w.joints(4.0);
    for side in [0, 1] {
        // プレーの、立って構える守りの手は、肩から腕の長さの 0.80 倍だけ下にある。走る守りは 0.56 倍。
        let down = (j.shoulder[side][2] - j.hand[side][2]) / (0.402 * HEIGHT);
        assert!((0.77..0.83).contains(&down), "腕の長さの {down} 倍");
    }
}

/// 守る人の、後ろのゴールの中央。
const GOAL: [f64; 2] = [40.0, 10.0];

/// ゴールの口からの長さ（m）。
fn from_goal(at: [f64; 2]) -> f64 {
    let wide = ((at[1] - GOAL[1]).abs() - 1.5).max(0.0);
    (GOAL[0] - at[0]).hypot(wide)
}

/// `foe` とゴールの間に立っていた守りが、付いていく。
fn guarded(foe: &Walk) -> Walk {
    let start = Eyes::new(GOAL).see(foe.sample(0.0).at, GOAL).place;
    let mut guard = Guard::new(HEIGHT, start, GOAL);
    for n in 0..(foe.duration() / Mover::STEP) as usize {
        guard.step(foe.sample(n as f64 * Mover::STEP).at);
    }
    guard.finish()
}

/// 守りの前を動く攻め。
fn attacking(wishes: &[(f64, f64, f64)], duration: f64) -> Walk {
    walk(&Script {
        start: [26.5, 12.0],
        ..script(None, wishes, duration)
    })
}

/// 横へ動く → 走り込む → 切り返す → ゴールへ向かう。
const RUSH: [(f64, f64, f64); 4] = [
    (0.5, 2.6, -70.0),
    (1.4, 4.5, 40.0),
    (2.2, 4.5, -55.0),
    (2.8, 4.8, 12.0),
];

#[test]
fn 動く相手に付いていく守りも_骨の長さが変わらず_床に潜らず_腰は落ちない() {
    let around = [(0.3, 4.5, 60.0), (1.5, 4.5, -60.0), (2.6, 4.5, 160.0)];
    for wishes in [&RUSH[..], &around] {
        let w = guarded(&attacking(wishes, 6.0));
        whole(&w);
        for c in &w.contacts {
            let long = c.up - c.down;
            assert!(long > 0.095, "{} 秒に着いた足が {long} 秒で離れる", c.down);
            let body = w.sample(c.down).at;
            let off = (c.spot[0] - body[0]).hypot(c.spot[1] - body[1]);
            assert!(off < 0.85, "{} 秒に着く足が、体から {off} m", c.down);
        }
    }
}

#[test]
fn 守りは_横へ動いた相手とゴールの間へ_付いていく() {
    for deg in [80.0, -80.0] {
        let foe = attacking(&[(0.5, 3.5, deg), (2.5, 0.0, 0.0)], 6.5);
        let w = guarded(&foe);
        let from_line = |at: [f64; 2]| {
            let foe = foe.sample(6.5).at;
            let line = [foe[0] - GOAL[0], foe[1] - GOAL[1]];
            let across = (at[0] - GOAL[0]) * line[1] - (at[1] - GOAL[1]) * line[0];
            across.abs() / line[0].hypot(line[1])
        };
        assert!(from_line(w.sample(0.0).at) > 2.0);
        let at = w.sample(6.5).at;
        assert!(from_line(at) < 0.5, "{deg} 度: 線から {} m", from_line(at));
        let out = from_goal(at);
        assert!((8.0..9.0).contains(&out), "{deg} 度: ゴールから {out} m");
    }
}

#[test]
fn 攻めがゴールへ近づいても_守りは_ゴールエリアに入らず_重ならない() {
    // 正面からと、斜めから。攻めは 6m ラインの手前で止まる。
    for (start, deg) in [([28.5, 10.2], 0.0), ([31.0, 19.0], -45.0)] {
        let foe = walk(&Script {
            start,
            ..script(None, &[(0.5, 3.5, deg), (1.6, 0.0, 0.0)], 6.0)
        });
        let w = guarded(&foe);
        for t in frames(&w) {
            let at = w.sample(t).at;
            let out = from_goal(at);
            assert!(out > 5.8, "{start:?}: {t} 秒で、ゴールから {out} m");
        }
        let (foe, at) = (foe.sample(6.0).at, w.sample(6.0).at);
        assert!(from_goal(foe) < 8.0, "ゴールから {} m", from_goal(foe));
        let gap = (foe[0] - at[0]).hypot(foe[1] - at[1]);
        assert!((0.6..1.6).contains(&gap), "{start:?}: 間が {gap} m");
        assert!(from_goal(at) < from_goal(foe) + 0.2, "相手の後ろにいる");
    }
}

#[test]
fn 動き出す前に気が変われば_足を上げずに立ったまま() {
    let w = watching(Some(FOE), &[(1.0, 0.8, 90.0), (1.05, 0.0, 0.0)], 3.0);
    assert!(w.contacts.iter().all(|c| c.up.is_infinite()));
}

#[test]
fn 守りは_見てから遅れて動き_相手が止まれば止まって立つ() {
    let foe = attacking(&[(1.0, 4.0, 60.0), (2.0, 0.0, 0.0)], 7.0);
    let w = guarded(&foe);
    assert!(speed(&w, 1.2) < 0.05, "{} m/秒", speed(&w, 1.2));
    assert!(speed(&w, 7.0) < 0.1, "{} m/秒", speed(&w, 7.0));
    assert!(w.sample(7.0).square);
    let steps = w.contacts.iter().filter(|c| c.down > 6.0).count();
    assert_eq!(steps, 0, "止まった後も足を踏み替える");
}

#[test]
fn 回り込まれた守りは_向いたまま速すぎる後ろ走りを続けない() {
    // 相手が守りの横を抜けて、ゴールの側へ回り込む。
    let wishes = [(0.3, 4.8, 30.0), (1.8, 4.8, -20.0), (3.2, 4.8, -100.0)];
    let w = guarded(&attacking(&wishes, 6.0));
    for t in frames(&w) {
        let s = w.sample(t);
        let (sin, cos) = s.facing.to_radians().sin_cos();
        let back = -(s.velocity[0] * cos + s.velocity[1] * sin);
        assert!(back < 4.5, "{t} 秒で、後ろへ {back} m/秒");
    }
}
