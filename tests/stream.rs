//! ボタンで頼んだ動きが、前の動きから切れ目なく続き、つかまれずにシュートまで行くことを確かめる。

use handball4agents::dots::{Floor, Order};
use handball4agents::pose::{Frame, Joints};
use handball4agents::stream::{Part, RATE, Stream};
use handball4agents::{formation, moves};
use serde_json::{Value, json};

const MOVES: [&str; 3] = [
    "ユーゴ（左バックに預ける）",
    "ユーゴ（左サイドに預ける）",
    "すぐ打つ（センター）",
];
/// 1 度に頼む長さ（秒）。
const PART: f64 = 0.2;

fn stream() -> Stream {
    let defense = formation::parse(include_str!("../formations/defense.json")).unwrap();
    let attack = formation::parse(include_str!("../formations/attack.json")).unwrap();
    let all = moves::parse(include_str!("../formations/moves.json")).unwrap();
    let moves = moves::cast_all(&all, &attack).unwrap();
    Stream::new(Floor::new(vec![defense, attack], moves).unwrap()).unwrap()
}

fn order(value: Value) -> Order {
    serde_json::from_value(value).unwrap()
}

fn move_of(name: &str) -> Order {
    order(json!({"do": "move", "name": name}))
}

/// 体の部分と、1 秒で動ける長さ（m）。
fn parts(j: &Joints) -> [(&'static str, [f64; 3], f64); 7] {
    [
        ("腰", j.hips, 10.0),
        ("頭", j.head, 12.0),
        ("手", j.hand[0], 30.0),
        ("手", j.hand[1], 30.0),
        ("かかと", j.heel[0], 25.0),
        ("かかと", j.heel[1], 25.0),
        ("ひざ", j.knee[0], 20.0),
    ]
}

fn unbroken(frames: &[Frame]) {
    for (n, w) in frames.windows(2).enumerate() {
        for (who, was) in &w[0].people {
            let now = parts(&w[1].people[who]);
            for ((part, a, fast), (_, b, _)) in parts(was).into_iter().zip(now) {
                let gone = (0..3).map(|k| (b[k] - a[k]).powi(2)).sum::<f64>().sqrt() * RATE;
                assert!(
                    gone < fast,
                    "{n} コマ目に、{who} の{part}が秒速 {gone:.0} m"
                );
            }
        }
    }
}

#[test]
fn a_button_carries_on_from_the_last_move() {
    let mut stream = stream();
    let mut frames = vec![];
    // 守りの並びを変えながら、動きの途中でも、得点の後でも押す。
    let defenses = ["5-1", "3-2-1", "6-0"];
    for turn in 0..150 {
        let mut orders = vec![];
        if turn % 50 == 20 {
            let name = defenses[turn / 50];
            orders.push(order(
                json!({"do": "formation", "side": "defense", "name": name}),
            ));
        }
        if turn % 35 == 5 {
            orders.push(move_of(MOVES[turn / 35 % 3]));
        }
        let Part {
            frames: next, ball, ..
        } = stream.more(&orders, PART).unwrap();
        assert_eq!(ball.len(), 2 * next.len());
        frames.extend(next);
    }
    assert!(frames.len() as f64 / RATE >= 150.0 * PART);
    unbroken(&frames);
}

/// 6-0 の守りなら、どのボタンも、1 回でシュートまで行く。
#[test]
fn every_button_ends_in_a_shot() {
    for name in MOVES {
        let mut stream = stream();
        stream.more(&[], 1.0).unwrap();
        let mut part = stream.more(&[move_of(name)], PART).unwrap();
        assert!(part.playing, "{name}: 始まらない");
        let mut ball = vec![];
        while part.playing {
            ball.extend(part.ball);
            assert!(ball.len() as f64 / RATE < 40.0, "{name}: 終わらない");
            part = stream.more(&[], PART).unwrap();
        }
        ball.extend(part.ball);
        let scored = |p: &[f64; 3]| p[0] >= 40.0 && (p[1] - 10.0).abs() < 1.5 && p[2] < 2.0;
        assert!(ball.iter().any(scored), "{name}: ゴールに入らない");
    }
}
