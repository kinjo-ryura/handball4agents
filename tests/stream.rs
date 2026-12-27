//! ボタンで頼んだ動きが、前の動きから切れ目なく続き、つかまれずにシュートまで行くことを確かめる。

use handball4agents::dots::{Floor, Order};
use handball4agents::pose::{Frame, Joints};
use handball4agents::scene::Team;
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

fn defend(name: &str) -> Order {
    order(json!({"do": "formation", "side": "defense", "name": name}))
}

fn move_by(name: &str, by: Team) -> Order {
    order(json!({"do": "move", "name": name, "by": by}))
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
            orders.push(defend(defenses[turn / 50]));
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

/// 打つ人が走り込んだ後に頼むと、シュートが終わるまで待つので、攻守が入れ替わっている。
#[test]
fn a_move_for_one_team_is_never_done_by_the_other() {
    for wait in 0..12 {
        let mut stream = stream();
        stream
            .more(&[move_by("すぐ打つ（センター）", Team::White)], PART)
            .unwrap();
        for _ in 0..wait {
            stream.more(&[], 2.0 * PART).unwrap();
        }
        let mut part = stream
            .more(&[move_by("ユーゴ（左バックに預ける）", Team::White)], PART)
            .unwrap();
        for _ in 0..200 {
            if part.ahead.attacker == Team::Black {
                break;
            }
            part = stream.more(&[], PART).unwrap();
        }
        assert_eq!(part.ahead.attacker, Team::Black, "{wait}: 打たない");
        assert!(
            !part.ahead.playing,
            "{wait}: 相手が、頼んでいない動きをしている"
        );
    }
}

/// 見る人が守りの並びを選んでいる間、相手は自動で攻める。つかまれても、すぐ打つ動きに替えれば、いつかは打って終わる。
#[test]
fn every_defense_gets_the_ball_back() {
    for wall in ["6-0", "5-1", "4-2", "3-2-1", "3-3"] {
        let mut stream = stream();
        let first = move_of("ユーゴ（左サイドに預ける）");
        let mut part = stream.more(&[defend(wall), first], PART).unwrap();
        let mut frames = 0;
        while part.ahead.attacker == Team::White {
            frames += part.frames.len();
            assert!(frames as f64 / RATE < 60.0, "{wall}: 攻めが終わらない");
            let again = (!part.ahead.playing).then(|| move_of("すぐ打つ（センター）"));
            part = stream.more(again.as_slice(), PART).unwrap();
        }
    }
}

/// 6-0 の守りなら、どのボタンも、1 回でシュートまで行く。
#[test]
fn every_button_ends_in_a_shot() {
    for name in MOVES {
        let mut stream = stream();
        stream.more(&[], 1.0).unwrap();
        let mut part = stream.more(&[move_of(name)], PART).unwrap();
        assert!(part.ahead.playing, "{name}: 始まらない");
        let (mut ball, mut shown) = (vec![], vec![]);
        while part.ahead.playing {
            ball.extend(part.ball);
            shown.extend(part.shown);
            assert!(ball.len() as f64 / RATE < 40.0, "{name}: 終わらない");
            part = stream.more(&[], PART).unwrap();
        }
        for _ in 0..20 {
            ball.extend(part.ball);
            shown.extend(part.shown);
            part = stream.more(&[], PART).unwrap();
        }
        let scored = |p: &[f64; 3]| p[0] >= 40.0 && (p[1] - 10.0).abs() < 1.5 && p[2] < 2.0;
        let goal = ball.iter().position(scored);
        let goal = goal.unwrap_or_else(|| panic!("{name}: ゴールに入らない")) as f64 / 2.0;
        // 見えている攻守も、見えているゴールと一緒に替わる。
        let turned = shown.iter().position(|now| now.attacker == Team::Black);
        let late = turned.expect("攻守が替わらない") as f64 - goal;
        assert!(late.abs() / RATE < 0.2, "{name}: {late} コマずれる");
    }
}
