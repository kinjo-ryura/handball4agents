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

#[test]
fn 着いている足は_脚の長さより遠くならず_腰は落ちない() {
    let w = walked(
        &[
            (0.5, 5.0, 0.0),
            (3.0, 0.0, 0.0),
            (5.4, 4.5, 0.0),
            (7.2, 4.5, -60.0),
        ],
        9.0,
    );
    for n in 0..=900 {
        let t = f64::from(n) * 0.01;
        let body = w.sample(t);
        assert!(body.height > 0.35 * HEIGHT, "{t} 秒で腰 {} m", body.height);
        for c in w.contacts.iter().filter(|c| c.down <= t && t < c.up) {
            let far = (c.spot[0] - body.at[0]).hypot(c.spot[1] - body.at[1]);
            let leg = far.hypot(body.height - 0.07);
            assert!(leg < 0.491 * HEIGHT + 0.2, "{t} 秒で脚 {leg} m");
        }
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
