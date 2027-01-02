//! ボタンで頼んだ動きが、前の動きから切れ目なく続き、つかまれずにシュートまで行くことを確かめる。

use handball4agents::dots::{Floor, Now, Order};
use handball4agents::play::Sign;
use handball4agents::pose::{Frame, Joints};
use handball4agents::scene::Team;
use handball4agents::stream::{Call, Part, RATE, Stream};
use handball4agents::{formation, moves};
use serde_json::{Value, json};

const MOVES: [&str; 4] = [
    "ユーゴ（左バックに預ける）",
    "ユーゴ（左サイドに預ける）",
    "すぐ打つ",
    "スクリーン",
];
/// ポスト（PV）の、`Now::aiming` での番号。
const PIVOT: usize = 6;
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

fn must_shoot(name: &str) -> Order {
    order(json!({"do": "move", "name": name, "by": "white", "must_shoot": true}))
}

fn no_shot(name: &str) -> Order {
    order(json!({"do": "move", "name": name, "by": "white", "no_shot": true}))
}

/// 体の部分と、1 秒で動ける長さ（m）。
fn parts(j: &Joints) -> [(&'static str, [f64; 3], f64); 7] {
    [
        ("腰", j.hips, 11.0),
        ("頭", j.head, 12.0),
        ("手", j.hand[0], 30.0),
        ("手", j.hand[1], 30.0),
        ("かかと", j.heel[0], 25.0),
        ("かかと", j.heel[1], 25.0),
        ("ひざ", j.knee[0], 20.0),
    ]
}

fn apart(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|k| (b[k] - a[k]).powi(2)).sum::<f64>().sqrt()
}

/// 白の攻めるゴールに入っているか。
fn scored(p: &[f64; 3]) -> bool {
    p[0] >= 40.0 && (p[1] - 10.0).abs() < 1.5 && p[2] < 2.0
}

/// 選手と審判の体。
fn bodies(frame: &Frame) -> impl Iterator<Item = (String, &Joints)> {
    let people = frame.people.iter().map(|(who, j)| (who.to_string(), j));
    let referees = frame.referees.iter().enumerate();
    people.chain(referees.map(|(n, j)| (format!("審判 {n}"), j)))
}

fn unbroken(frames: &[Frame]) {
    for (n, w) in frames.windows(2).enumerate() {
        for ((who, was), (_, now)) in bodies(&w[0]).zip(bodies(&w[1])) {
            for ((part, a, fast), (_, b, _)) in parts(was).into_iter().zip(parts(now)) {
                let gone = apart(a, b) * RATE;
                assert!(
                    gone < fast,
                    "{n} コマ目に、{who} の{part}が秒速 {gone:.0} m"
                );
            }
        }
    }
}

/// 狙う所を選べる印が消えた後、打たなかったコマ。打てば 2 秒以内に動きが終わり、味方へ出せば続く。
fn passed_up(shown: &[Now]) -> Option<usize> {
    let long = (2.0 * RATE) as usize;
    (1..shown.len().saturating_sub(long)).find(|&n| {
        let ends = shown[n - 1].aiming.is_some() && shown[n].aiming.is_none();
        let mut after = shown[n..n + long].iter();
        let next = after.find(|now| !now.playing || now.aiming.is_some());
        ends && next.is_none_or(|now| now.playing)
    })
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

/// 押した所まで戻して頼み直しても、見えているコマからは飛ばない。押した動きは、すぐ始まる。
#[test]
fn a_button_works_from_the_frame_on_screen() {
    for name in MOVES {
        for turn in 0..12 {
            let mut stream = stream();
            let mut frames = stream
                .more(&[], 1.0 + 0.3 * f64::from(turn))
                .unwrap()
                .frames;
            let on_screen = frames.len() - 10;
            stream.back(on_screen as u64);
            let part = stream.more(&[move_by(name, Team::White)], PART).unwrap();
            assert_eq!(part.first, on_screen as u64);
            assert!(part.shown[1].playing, "{name}: {turn}: まだ始まらない");
            frames.truncate(on_screen);
            frames.extend(part.frames);
            for _ in 0..15 {
                frames.extend(stream.more(&[], PART).unwrap().frames);
            }
            unbroken(&frames);
        }
    }
}

/// 打つ人がボールを持ってから踏み切るまでなら、どのコマからでも、狙う所とキーパーの手を選び直せる。
#[test]
fn a_shot_can_be_aimed_while_the_ball_is_in_hand() {
    let asks = MOVES.map(|name| (name, move_by(name, Team::White)));
    for (name, ask) in asks
        .into_iter()
        .chain([("必ず打つ", must_shoot("すぐ打つ"))])
    {
        let mut stream = stream();
        let before = stream.more(&[], 3.0).unwrap();
        stream.back(60);
        let first = stream.more(&[ask], PART).unwrap();
        let mut frames = before.frames[..60].to_vec();
        let mut shown = before.shown[..60].to_vec();
        frames.extend(first.frames);
        shown.extend(first.shown);
        let start = loop {
            let start = shown.iter().position(|now| now.aiming.is_some());
            if let Some(start) = start
                && shown.last().unwrap().aiming.is_none()
            {
                break start;
            }
            assert!(shown.len() as f64 / RATE < 90.0, "{name}: 狙えない");
            let part = stream.more(&[], PART).unwrap();
            frames.extend(part.frames);
            shown.extend(part.shown);
        };
        for n in 0.. {
            let from = start + n;
            let (mut stream, mut frames, mut shown) =
                (stream.clone(), frames.clone(), shown.clone());
            if shown[from].aiming.is_none() {
                assert!(n >= 8, "{name}: 選べるのが {n} コマしかない");
                break;
            }
            let same = n % 2 == 0;
            let (aim, guard) = ("left_high", if same { "left_high" } else { "right_low" });
            let orders = [
                order(json!({"do": "aim", "to": aim})),
                order(json!({"do": "guard", "to": guard})),
            ];
            stream.back(from as u64);
            let part = stream
                .more(&orders, PART)
                .unwrap_or_else(|e| panic!("{name}: {n}: {e}"));
            frames.truncate(from);
            frames.extend(part.frames);
            shown.truncate(from);
            shown.extend(part.shown);
            let mut ball = part.ball;
            let part = stream.more(&[], 5.0).unwrap();
            frames.extend(part.frames);
            shown.extend(part.shown);
            ball.extend(part.ball);
            unbroken(&frames);
            assert_eq!(passed_up(&shown), None, "{name}: {n}: 選んだのに打たない");
            let goal = ball.iter().any(scored);
            assert_eq!(goal, !same, "{name}: {n}: キーパーの手と結果が合わない");
        }
    }
}

/// 打つ人がボールを持ってから踏み切るまでなら、どのコマからでも、打たずにポストへ出すのを選べる。
/// 受けたポストが打つときも、狙う所を選べる。
#[test]
fn the_ball_can_be_dropped_while_it_is_in_hand() {
    let mut stream = stream();
    let before = stream.more(&[], 3.0).unwrap();
    stream.back(60);
    // ほかの人が打つときは、離れたポストに、隣の守りの手が届くことがある。
    let ask = must_shoot("スクリーン（センター）");
    let first = stream.more(&[ask], 6.0).unwrap();
    let frames = [&before.frames[..60], &first.frames].concat();
    let mut shown = before.shown[..60].to_vec();
    shown.extend(first.shown);
    let aimed = |shown: &[Now]| shown.iter().position(|now| now.aiming.is_some());
    let start = aimed(&shown).unwrap();
    let shooter = shown[start].aiming;
    let long = shown[start..]
        .iter()
        .take_while(|now| now.aiming == shooter);
    let long = long.count();
    assert!(long >= 8, "選べるのが {long} コマしかない");
    for n in 0..long {
        let (mut stream, mut frames) = (stream.clone(), frames.clone());
        stream.back((start + n) as u64);
        let feed = order(json!({"do": "feed", "to": "PV"}));
        let part = stream.more(&[feed], 1.5).unwrap();
        frames.truncate(start + n);
        frames.extend(part.frames);
        let still = part.shown.iter().take_while(|now| now.aiming == shooter);
        let left = still.count();
        assert_eq!(left, long - n, "{n}: 選んでも、踏み切るのは同じ時");
        // 受けたポストの番。
        let again = left + aimed(&part.shown[left..]).unwrap();
        assert_ne!(part.shown[again].aiming, shooter, "{n}");
        let from = start + n + again + 2;
        stream.back(from as u64);
        let orders = [
            order(json!({"do": "aim", "to": "left_high"})),
            order(json!({"do": "guard", "to": "right_low"})),
        ];
        let part = stream.more(&orders, 3.0).unwrap();
        frames.truncate(from);
        frames.extend(part.frames);
        unbroken(&frames);
        assert!(part.ball.iter().any(scored), "{n}: 入らない");
    }
}

/// 床から打つ人がポストへ出すのを選んでも、放すまでは、選び直せる印が残る。
#[test]
fn a_drop_from_the_floor_can_be_taken_back() {
    let attack = formation::parse(include_str!("../formations/attack.json")).unwrap();
    let defense = formation::parse(include_str!("../formations/defense.json")).unwrap();
    let all = include_str!("../formations/moves.json").replace("\"carry\": 3", "\"carry\": 1");
    let moves = moves::cast_all(&moves::parse(&all).unwrap(), &attack).unwrap();
    let floor = Floor::new(vec![defense, attack], moves).unwrap();
    let mut floors = 0;
    for wall in ["6-0", "5-1"] {
        for by in ["左バック", "センター", "右バック"] {
            let mut stream = Stream::new(floor.clone()).unwrap();
            let name = format!("すぐ打つ（{by}）");
            let ask = must_shoot(&name);
            let shown = stream.more(&[defend(wall), ask], 8.0).unwrap().shown;
            let start = shown.iter().position(|now| now.aiming.is_some()).unwrap();
            let same = |now: &&Now| now.aiming == shown[start].aiming;
            let long = shown[start..].iter().take_while(same).count();
            stream.back(start as u64);
            let feed = order(json!({"do": "feed", "to": "PV"}));
            let part = stream.more(&[feed], 1.5).unwrap();
            assert_eq!(
                part.shown.iter().take_while(same).count(),
                long,
                "{wall}・{name}"
            );
            floors += 1;
        }
    }
    assert!(floors > 0);
}

/// 宙からポストへ出した後、すぐに攻めの並びを替えても、出した人は、着地して止まるまで同じに動く。
#[test]
fn a_new_formation_waits_for_the_landing() {
    let mut stream = stream();
    let ask = must_shoot("スクリーン");
    let orders = [ask, order(json!({"do": "feed", "to": "PV"}))];
    let part = stream.more(&orders, 8.0).unwrap();
    let start = part
        .shown
        .iter()
        .position(|now| now.aiming.is_some())
        .unwrap();
    let by = part.shown[start].aiming.unwrap();
    let held = part.shown[start..]
        .iter()
        .take_while(|now| now.aiming == Some(by));
    // 踏み切ってから放すまでは 0.41 秒、着地までは 0.65 秒。
    let takeoff = start + held.count();
    let from = takeoff + (0.45 * RATE) as usize;
    stream.back(from as u64);
    let swap = order(json!({"do": "formation", "side": "attack", "name": "2-4"}));
    let after = stream.more(&[swap], 1.0).unwrap().frames;
    let hips = |frame: &Frame| frame.people.values().nth(by).unwrap().hips;
    let long = (0.5 * RATE) as usize;
    for (n, (a, b)) in after
        .iter()
        .zip(&part.frames[from..])
        .enumerate()
        .take(long)
    {
        let gap = apart(hips(a), hips(b));
        assert!(gap < 0.05, "放して {n} コマ後に {gap:.2} m ずれる");
    }
}

/// ポストへ出した後も、少しずつ頼むのと、まとめて頼むのとで、同じ時刻のコマが出る。すぐ近くのポストは、出した人が着地する前に受ける。
/// 選手の腰は足の合わせ方でも動くので、審判で比べる。ポストに狙う所を選べる印が付けば、つかまれずに打つ。
#[test]
fn a_drop_is_the_same_in_small_parts() {
    for wall in ["6-0", "5-1", "4-2", "3-2-1", "3-3"] {
        for name in MOVES {
            let ask = move_by(name, Team::White);
            let orders = [defend(wall), ask, order(json!({"do": "feed", "to": "PV"}))];
            let mut stream = stream();
            stream.more(&orders, 1.0).unwrap();
            let once = stream.clone().more(&[], 14.0).unwrap();
            let mut parts: Vec<Frame> = vec![];
            while parts.len() < once.frames.len() {
                parts.extend(stream.more(&[], PART).unwrap().frames);
            }
            unbroken(&once.frames);
            for (n, (a, b)) in once.frames.iter().zip(&parts).enumerate() {
                for (a, b) in a.referees.iter().zip(&b.referees) {
                    let gap = apart(a.hips, b.hips);
                    assert!(
                        gap < 0.1,
                        "{wall}・{name}: {n} コマ目の審判が {gap:.2} m ずれる"
                    );
                }
            }
            let caught = once.shown.iter().position(|now| now.aiming == Some(PIVOT));
            let after = &once.shown[caught.unwrap_or(once.shown.len())..];
            assert_eq!(
                passed_up(after),
                None,
                "{wall}・{name}: 印が付いたのに打たない"
            );
        }
    }
}

/// どの守りが相手でも、狙う所を選べる印は、本当に打つときだけ付く。
#[test]
fn only_a_real_shot_can_be_aimed() {
    for wall in ["6-0", "5-1", "4-2", "3-2-1", "3-3"] {
        for name in MOVES {
            let mut stream = stream();
            let orders = [defend(wall), move_of(name)];
            let mut shown = stream.more(&orders, PART).unwrap().shown;
            for _ in 0..200 {
                shown.extend(stream.more(&[], PART).unwrap().shown);
            }
            let n = passed_up(&shown);
            assert_eq!(n, None, "{wall}: {name}: 印が付いたのに打たない");
        }
    }
}

/// 打つのを待っている動きは、その前へ戻しても無くならない。
#[test]
fn a_waiting_move_outlives_going_back() {
    let aims = |then: Option<Order>| {
        let mut stream = stream();
        let mut shown = stream.more(&[move_of("すぐ打つ")], PART).unwrap().shown;
        let aimed = |shown: &[Now]| shown.iter().position(|now| now.aiming.is_some());
        while aimed(&shown).is_none() {
            shown.extend(stream.more(&[], PART).unwrap().shown);
        }
        let start = aimed(&shown).unwrap();
        stream.back(start as u64 - 3);
        let part = stream.more(then.as_slice(), PART).unwrap();
        assert!(part.shown[4].aiming.is_some());
        stream.back(start as u64 + 2);
        let aim = json!({"do": "aim", "to": "left_high"});
        let mut shown = stream.more(&[order(aim)], PART).unwrap().shown;
        while shown.len() < 1000 && shown.last().unwrap().playing {
            shown.extend(stream.more(&[], PART).unwrap().shown);
        }
        let aims = shown.chunk_by(|a, b| a.aiming.is_some() == b.aiming.is_some());
        aims.filter(|now| now[0].aiming.is_some()).count()
    };
    let waited = aims(Some(move_of(MOVES[0])));
    assert!(waited > aims(None), "待っていた動きが始まらない");
}

/// 必ず打つように頼めば、ほかの動きのどこで押しても、並び直さずに打つ。
#[test]
fn a_must_shoot_move_is_quick_from_anywhere() {
    let mut stream = stream();
    let first = move_by(MOVES[0], Team::White);
    let mut before = stream.more(&[first], PART).unwrap().frames;
    while before.len() < 270 {
        before.extend(stream.more(&[], PART).unwrap().frames);
        let pressed = before.len() - 10;
        // これより前へ戻すと、始めに頼んだ動きも無くなる。
        if pressed <= 40 {
            continue;
        }
        let mut stream = stream.clone();
        stream.back(pressed as u64);
        let (mut frames, mut shown) = (before[..pressed].to_vec(), vec![]);
        let mut orders = vec![must_shoot("すぐ打つ")];
        let shot = |shown: &[Now]| {
            shown.iter().any(|now| now.aiming.is_some()) && !shown.last().unwrap().playing
        };
        while !shot(&shown) {
            let long = shown.len() as f64 / RATE;
            assert!(long < 6.0, "{pressed}: まだ打たない");
            let part = stream.more(&orders, PART);
            let part = part.unwrap_or_else(|e| panic!("{pressed}: {e}"));
            frames.extend(part.frames);
            shown.extend(part.shown);
            orders.clear();
        }
        unbroken(&frames);
    }
}

/// 打たせないと頼めば、つかまれても、予告合図が出ても、同じ動きをくり返し、パッシブプレーを取られるまで誰も打たない。
#[test]
fn a_move_without_a_shot_goes_on_until_the_whistle() {
    let mut fouls = 0;
    for wall in ["6-0", "5-1", "4-2", "3-2-1", "3-3"] {
        for name in MOVES {
            let what = format!("{wall}・{name}");
            let mut stream = stream();
            let first = [defend(wall), no_shot(name)];
            let mut seen = Seen::default();
            seen.add(stream.more(&first, PART).unwrap());
            // 細切れに頼むと遅いので、つなぎ目を見るのは 1 つの守りだけにする。
            let long = if wall == "6-0" { PART } else { 1.0 };
            while seen.shown.last().unwrap().attacker == Team::White {
                assert!(seen.shown.len() < 60 * RATE as usize, "{what}: 終わらない");
                seen.add(stream.more(&[], long).unwrap());
            }
            unbroken(&seen.frames);
            let shots = |now: &Now| now.aiming.is_some() || now.shooting;
            assert!(!seen.shown.iter().any(shots), "{what}: 打つ");
            let from = seen.shown.iter().position(|now| now.playing).unwrap();
            let white = seen
                .shown
                .iter()
                .rposition(|now| now.attacker == Team::White);
            let all = &seen.shown[from..white.unwrap()];
            assert!(all.iter().all(|now| now.playing), "{what}: 途中で終わる");
            let runs = all.chunk_by(|a, b| a.committed == b.committed);
            let runs = runs.filter(|run| run[0].committed).count();
            assert!(runs >= 2, "{what}: 走り込むのが {runs} 回");
            let signs = same_signs(&seen.calls).filter_map(|same| Some(same[0]?.signal.shows));
            let signs: Vec<Sign> = signs.collect();
            assert_eq!(signs.last(), Some(&Sign::PassivePlay), "{what}");
            fouls += signs.len() - 1;
        }
    }
    assert!(fouls > 0);
}

/// 打たせないと頼んだ動きの、どこで「必ず打つ」を頼んでも、見えているコマから飛ばずに打つ。
/// 打つ前にパスが尽きるときは、`Now::spent` が付いていて、打つときは、踏み切るまで付かない。
#[test]
fn a_shot_can_be_asked_at_any_moment() {
    let mut caught = 0;
    for name in MOVES {
        let mut stream = stream();
        let mut seen = Seen::default();
        seen.add(stream.more(&[no_shot(name)], 1.0).unwrap());
        let mut turn = 0;
        while seen.shown.last().unwrap().attacker == Team::White {
            seen.add(stream.more(&[], 2.0 / RATE).unwrap());
            let pressed = seen.frames.len() - 5;
            let now = seen.shown[pressed];
            turn += 1;
            // 走り込んでいる間は、足の着く間際まで細かく見る。
            if !now.playing || now.attacker != Team::White || !now.committed && turn % 4 > 0 {
                continue;
            }
            let what = format!("{name}・{pressed}");
            let mut stream = stream.clone();
            stream.back(pressed as u64);
            let part = stream.more(&[must_shoot("すぐ打つ")], 5.0);
            let part = part.unwrap_or_else(|e| panic!("{what}: {e}"));
            let shot = part.shown.iter().position(|now| now.shooting);
            assert_eq!(shot.is_none(), now.spent, "{what}");
            let spent = part.shown.iter().take(shot.unwrap_or(0));
            assert!(!spent.into_iter().any(|now| now.spent), "{what}");
            // 受けてから踏み切るまでは 0.6 秒。
            caught += usize::from(shot.is_some_and(|shot| shot < 15));
            let before = &seen.frames[pressed - 1..pressed];
            unbroken(&[before, &part.frames[..]].concat());
        }
        assert!(seen.shown.iter().any(|now| now.spent), "{name}");
    }
    assert!(caught > 10, "{caught}");
}

/// 足を下ろしかけていた守りも、「必ず打つ」を頼まれて打つ人を、止めに跳べる。
#[test]
fn a_defender_in_mid_step_can_jump_to_block() {
    let mut stream = stream();
    let mut seen = Seen::default();
    seen.add(stream.more(&[defend("5-1")], 1.7).unwrap());
    seen.add(stream.more(&[no_shot("スクリーン")], 1.0).unwrap());
    let mut asked = 0;
    while seen.shown.last().unwrap().attacker == Team::White {
        seen.add(stream.more(&[], 1.0 / RATE).unwrap());
        let pressed = seen.frames.len() - 5;
        if seen.shown[pressed].passes_left.is_none() {
            continue;
        }
        asked += 1;
        let mut stream = stream.clone();
        stream.back(pressed as u64);
        let part = stream.more(&[must_shoot("すぐ打つ")], 2.0);
        let part = part.unwrap_or_else(|e| panic!("{pressed}: {e}"));
        let before = &seen.frames[pressed - 1..pressed];
        unbroken(&[before, &part.frames[..]].concat());
    }
    assert!(asked > 50, "{asked}");
}

/// 打たせないと頼んだ動きでは、「ポストへ」を選んでから取り消しても、打たない。
#[test]
fn a_feed_taken_back_is_not_a_shot() {
    let mut taken_back = 0;
    for name in MOVES {
        let mut stream = stream();
        let mut seen = Seen::default();
        seen.add(stream.more(&[no_shot(name)], 1.0).unwrap());
        while seen.shown.len() < 12 * RATE as usize {
            seen.add(stream.more(&[], 2.0 / RATE).unwrap());
            let pressed = seen.frames.len() - 5;
            if !seen.shown[pressed].committed {
                continue;
            }
            let mut stream = stream.clone();
            stream.back(pressed as u64);
            let feed = order(json!({"do": "feed", "to": "PV"}));
            let Ok(part) = stream.more(&[feed], 2.0 / RATE) else {
                continue;
            };
            let holds = |now: &Now| now.committed && !now.shooting;
            if !part.shown.iter().all(holds) {
                continue;
            }
            taken_back += 1;
            stream.back(pressed as u64 + 1);
            let aim = order(json!({"do": "aim", "to": "near_high"}));
            let part = stream.more(&[aim], 2.0).unwrap();
            let shot = part.shown.iter().position(|now| now.shooting);
            assert_eq!(shot, None, "{name}・{pressed}");
        }
    }
    assert!(taken_back > 10, "{taken_back}");
}

#[test]
fn a_move_cannot_both_shoot_and_not() {
    let both = json!({"do": "move", "name": MOVES[2], "must_shoot": true, "no_shot": true});
    assert!(stream().more(&[order(both)], PART).is_err());
}

/// 何も頼まずに戻しただけなら、同じ動きが続く。
#[test]
fn going_back_alone_changes_nothing() {
    let mut stream = stream();
    let mut frames = stream.more(&[], 2.0).unwrap().frames;
    let last = frames.len() - 10;
    stream.back(last as u64);
    let part = stream.more(&[], PART).unwrap();
    for (was, now) in frames.split_off(last).iter().zip(&part.frames) {
        for ((who, was), (_, now)) in bodies(was).zip(bodies(now)) {
            for ((part, a, _), (_, b, _)) in parts(was).into_iter().zip(parts(now)) {
                let off = apart(a, b);
                assert!(off < 0.02, "{who} の{part}が {off:.2} m ずれる");
            }
        }
    }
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
        // スクリーンでは、ポストを見る守りが跳んで届くことがあるので、その手が届かない隅を狙う。
        let aim = order(json!({"do": "aim", "to": "far_high"}));
        let mut part = stream.more(&[aim, move_of(name)], PART).unwrap();
        assert!(part.ahead.playing, "{name}: 始まらない");
        let (mut ball, mut shown) = (vec![], vec![]);
        while part.ahead.playing {
            ball.extend(part.ball);
            shown.extend(part.shown);
            assert!(ball.len() as f64 / RATE < 90.0, "{name}: 終わらない");
            part = stream.more(&[], PART).unwrap();
        }
        for _ in 0..20 {
            ball.extend(part.ball);
            shown.extend(part.shown);
            part = stream.more(&[], PART).unwrap();
        }
        let goal = ball.iter().position(scored);
        let goal = goal.unwrap_or_else(|| panic!("{name}: ゴールに入らない")) as f64 / 2.0;
        // 見えている攻守も、見えているゴールと一緒に替わる。
        let turned = shown.iter().position(|now| now.attacker == Team::Black);
        let late = turned.expect("攻守が替わらない") as f64 - goal;
        assert!(late.abs() / RATE < 0.2, "{name}: {late} コマずれる");
    }
}

/// 同じことを示している間ごとに分ける。
fn same_signs(calls: &[Option<Call>]) -> impl Iterator<Item = &[Option<Call>]> {
    let shows = |call: &Option<Call>| call.map(|c| c.signal.shows);
    calls.chunk_by(move |a, b| shows(a) == shows(b))
}

/// 古いページにも渡す、反則の笛を吹いている審判。
fn fouls_called(part: &Part) -> Vec<Option<usize>> {
    // 1 人に 15 の関節が 2 人分と、笛。
    let numbers = part.referee_numbers();
    assert_eq!(numbers.len(), part.frames.len() * 91);
    let by = numbers.chunks(91).map(|frame| frame[90] as usize);
    by.map(|by| by.checked_sub(1)).collect()
}

/// 得点とスローオフの笛は、頼むのが細切れでも途中で消えない。反則の笛だけを知っている古いページには、鳴ったと伝えない。
#[test]
fn a_goal_is_called_without_calling_a_foul() {
    let mut stream = stream();
    let orders = [defend("6-0"), move_of("ユーゴ（左サイドに預ける）")];
    let mut part = stream.more(&orders, PART).unwrap();
    let mut calls = vec![];
    while calls.len() < 20 * RATE as usize {
        assert!(fouls_called(&part).iter().all(Option::is_none));
        let numbers = part.call_numbers();
        assert_eq!(numbers.len(), part.frames.len() * 4);
        for (call, n) in part.calls.iter().zip(numbers.chunks(4)) {
            let by = call.map_or(0, |c| c.signal.referee + 1);
            let blows = call.is_some_and(|c| c.blows);
            assert_eq!([n[0], n[2]], [by as f32, f32::from(blows)]);
        }
        calls.extend(part.calls);
        part = stream.more(&[], PART).unwrap();
    }
    // 同じことを示している間の、審判と秒数と、笛の鳴った回数。
    let mut all: Vec<(Sign, usize, f64, usize)> = vec![];
    for same in same_signs(&calls) {
        if let Some(Call { signal, since, .. }) = same[0] {
            // 起きてからの秒で、示し始める。
            let late = since - signal.shows.span()[0];
            assert!((0.0..1.0 / RATE + 1e-6).contains(&late), "{late}");
            let blows: Vec<bool> = same.iter().map(|call| call.unwrap().blows).collect();
            let blasts = blows.chunk_by(|a, b| a == b).filter(|blast| blast[0]);
            let long = same.len() as f64 / RATE;
            all.push((signal.shows, signal.referee, long, blasts.count()));
        }
    }
    let [goal, throw_off] = all[..] else {
        panic!("{all:?}")
    };
    assert_eq!((goal.0, goal.3), (Sign::Goal, 2), "{all:?}");
    assert_eq!((throw_off.0, throw_off.3), (Sign::ThrowOff, 1), "{all:?}");
    assert_eq!(goal.1, throw_off.1, "{all:?}");
    for (sign, _, long, _) in all {
        let [from, to] = sign.span();
        assert!((long - (to - from)).abs() < 0.06, "{sign:?}: {long}");
    }
}

/// つかまれて止まると、審判の 1 人が笛を吹き、攻める方向を指して、つかんだしるしを出す。頼むのが細切れでも、途中で消えない。
#[test]
fn a_referee_calls_a_foul() {
    let mut stream = stream();
    let orders = [defend("3-2-1"), move_of("ユーゴ（右バックに預ける）")];
    let mut part = stream.more(&orders, PART).unwrap();
    let (mut frames, mut blowing) = (vec![], vec![]);
    while frames.len() < 12 * RATE as usize {
        blowing.extend(fouls_called(&part));
        frames.extend(part.frames);
        part = stream.more(&[], PART).unwrap();
    }
    unbroken(&frames);
    let from = blowing.iter().position(Option::is_some);
    let from = from.expect("笛が鳴らない");
    let calls = blowing[from].unwrap();
    let long = blowing[from..].iter().take_while(|b| **b == Some(calls));
    let long = long.count() as f64 / RATE;
    assert!((0.6..0.8).contains(&long), "笛が {long} 秒");
    let after = |seconds: f64| &frames[from + (seconds * RATE) as usize].referees[calls];
    let points = |j: &Joints| [0, 1].map(|n| j.hand[n][0] - j.shoulder[n][0]);
    let [left, right] = points(after(1.5));
    assert!(
        left.max(right) > 0.45,
        "指していない: {left:.2}・{right:.2}"
    );
    let fists = |seconds: f64| {
        let [left, right] = after(seconds).hand;
        apart(left, right)
    };
    let gaps = [1.5, 2.9, 3.4].map(fists);
    assert!(
        gaps[0] > 0.4 && gaps[1] < 0.2 && gaps[2] < 0.2,
        "{gaps:.2?}"
    );
}

/// `Now::committed` の間は、どの動きを頼んでも、今のシュートが同じに終わる。その前なら、頼んだ動きになる。
#[test]
fn a_move_asked_while_committed_does_not_start() {
    let ask = |name: &str| match name {
        "すぐ打つ" | "スクリーン" => must_shoot(name),
        _ => move_by(name, Team::White),
    };
    let mut shots = 0;
    for name in MOVES {
        let mut stream = stream();
        let part = stream.more(&[ask(name)], 12.0).unwrap();
        for (now, late) in part.shown.iter().zip(part.committed_numbers()) {
            assert_eq!([now.committed, now.shooting], [late >= 1.0, late == 2.0]);
        }
        let shown = &part.shown;
        let start = shown.iter().position(|now| now.committed).unwrap();
        let ends = shown[start..].iter().position(|now| !now.committed);
        let end = start + ends.unwrap();
        // 味方へ出すかもしれない間は、出した後で、頼んだ動きが始まることがある。
        let aims = (start..end).filter(|k| shown[*k].aiming.is_some());
        shots += usize::from(shown[start..end].iter().any(|now| now.shooting));
        for k in (0..start).step_by(20).chain(aims.step_by(4)) {
            let mut before = stream.clone();
            before.back(k as u64);
            let count = if k < start {
                3 * RATE as usize
            } else {
                end - k
            };
            for pair in MOVES.chunks(2) {
                let made = |name: &&str| {
                    let mut stream = before.clone();
                    let part = stream.more(&[ask(name)], count as f64 / RATE).unwrap();
                    part.ball[..2 * count].to_vec()
                };
                let same = made(&pair[0]) == made(&pair[1]);
                assert_eq!(same, k >= start, "{name}・{k}・{pair:?}");
            }
        }
    }
    assert!(shots > 1, "{shots}");
}

/// 始めからのコマと、`Part` の中身。
#[derive(Default)]
struct Seen {
    frames: Vec<Frame>,
    shown: Vec<Now>,
    ball: Vec<[f64; 3]>,
    calls: Vec<Option<Call>>,
}

impl Seen {
    fn add(&mut self, part: Part) {
        self.frames.extend(part.frames);
        self.shown.extend(part.shown);
        self.ball.extend(part.ball);
        self.calls.extend(part.calls);
    }

    /// 予告合図の後、あと `left` 本になったコマ。
    fn left(&self, left: u8) -> Option<usize> {
        let same = |now: &Now| now.passes_left == Some(left);
        self.shown.iter().position(same)
    }
}

/// 何も頼まなければ、並んで 20 秒で審判が 2 人とも片腕を上げ、5 本目のパスが通ると笛が鳴って、相手の番になる。
#[test]
fn an_idle_attack_is_forewarned_and_loses_the_ball() {
    for part in [PART, 1.7] {
        let mut stream = stream();
        let mut seen = Seen::default();
        while seen.frames.len() < 36 * RATE as usize {
            let more = stream.more(&[], part).unwrap();
            let left = more.passive_numbers();
            assert_eq!(left.len(), more.frames.len());
            for (now, left) in more.shown.iter().zip(left) {
                assert_eq!(now.passes_left.map_or(0, |n| n + 1), left as u8);
            }
            // 反則の笛だけを知っている古いページには、鳴ったと伝えない。
            assert!(fouls_called(&more).iter().all(Option::is_none));
            seen.add(more);
        }
        unbroken(&seen.frames);
        let lefts = seen.shown.chunk_by(|a, b| a.passes_left == b.passes_left);
        let lefts: Vec<_> = lefts.map(|same| same[0].passes_left).collect();
        let down = [4, 3, 2, 1, 0].map(Some);
        assert_eq!(lefts, [&[None], &down[..], &[None]].concat(), "{part}");
        let warned = seen.left(4).unwrap();
        let ends = seen.shown.iter().rposition(|now| now.passes_left.is_some());
        let ends = ends.unwrap() + 1;
        assert!((16.0..20.0).contains(&(warned as f64 / RATE)), "{warned}");
        let turned = |now: &Now| now.attacker == Team::Black;
        let turned = seen.shown.iter().position(turned).unwrap();
        assert!(turned.abs_diff(ends) <= 1, "{turned}・{ends}");
        let raised = |j: &Joints| j.hand.iter().filter(|h| h[2] > j.head[2] - 0.15).count();
        let up = |n: usize| [0, 1].map(|by| raised(&seen.frames[n].referees[by]));
        assert_eq!(up(warned - 20), [0, 0]);
        for n in warned + 10..ends - 10 {
            // 笛を吹く人は、鳴る前に、もう片方の手を口へ運ぶ。
            assert!(up(n).iter().all(|up| *up >= 1), "{n}: 腕が下りている");
        }
        let called = seen.calls.iter().position(Option::is_some).unwrap();
        assert!(called.abs_diff(ends) <= 1, "{called}・{ends}");
        let first = seen.calls[called].unwrap();
        assert_eq!(first.signal.shows, Sign::PassivePlay);
        let (by, [from, to]) = (first.signal.referee, first.signal.shows.span());
        let same = |call: &&Option<Call>| call.is_some_and(|c| c.signal.referee == by);
        let long = seen.calls[called..].iter().take_while(same).count();
        assert!((long as f64 / RATE - (to - from)).abs() < 0.06, "{long}");
        // 方向を指してから、頭の上で手首を交差させる。
        let crossed = &seen.frames[called + (3.1 * RATE) as usize].referees[by];
        assert_eq!(raised(crossed), 2);
        let across = |points: [[f64; 3]; 2]| [0, 1].map(|k| points[1][k] - points[0][k]);
        let [hands, shoulders] = [crossed.hand, crossed.shoulder].map(across);
        let over = hands[0] * shoulders[0] + hands[1] * shoulders[1];
        assert!(over < 0.0, "手首が交差していない: {hands:?}");
        // 持っていた人は、ボールを床へ落とす。
        let fell = seen.ball[2 * (called + (1.3 * RATE) as usize)];
        assert!(fell[2] < 0.15, "{fell:?}");
    }
}

/// 予告合図が出てから動きを頼んでも、間に合う本数が残っていれば、打って終わる。遅すぎれば、取られる。
#[test]
fn a_move_asked_after_the_forewarning_races_the_passes() {
    // 出てすぐならどれも間に合い、あと 1 本でも、1 本のパスで打つ動きは間に合う。
    let quick = ["すぐ打つ", "スクリーン"];
    let asks = MOVES.map(|name| (name, 4, true)).into_iter();
    let asks = asks.chain(quick.map(|name| (name, 1, true)));
    // ページは、足りない本数になった動きのボタンを消す。
    let needs = [(MOVES[0], 2), (MOVES[1], 3)];
    let asks = asks.chain(needs.map(|(name, needs)| (name, needs, true)));
    let asks = asks.chain(needs.map(|(name, needs)| (name, needs - 1, false)));
    for (name, left, shoots) in asks {
        for wall in ["6-0", "3-2-1"] {
            let mut stream = stream();
            let mut seen = Seen::default();
            seen.add(stream.more(&[defend(wall)], 17.0).unwrap());
            while seen.left(left).is_none() {
                seen.add(stream.more(&[], PART).unwrap());
            }
            let from = seen.left(left).unwrap() + 1;
            seen.frames.truncate(from);
            stream.back(from as u64);
            let mut part = stream.more(&[move_by(name, Team::White)], PART).unwrap();
            let (mut shot, mut lost) = (false, false);
            while !shot && !lost {
                shot = part.shown.iter().any(|now| now.shooting);
                let passive = |call: &Call| call.signal.shows == Sign::PassivePlay;
                lost = part.calls.iter().flatten().any(passive);
                seen.frames.extend(part.frames);
                assert!(seen.frames.len() as f64 / RATE < 60.0, "{wall}・{name}");
                part = stream.more(&[], PART).unwrap();
            }
            assert_eq!(shot, shoots, "{wall}・{name}・あと {left} 本");
            unbroken(&seen.frames);
        }
    }
}
