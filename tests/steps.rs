//! 点の動きから作ったプレーが、読めて、歩数の規則を守り、体がちぎれないことを確かめる。

use handball4agents::gait::jump;
use handball4agents::play::{self, Contact, Kind, Play, Point3, Side, Throw};
use handball4agents::pose::{Joints, Motion};
use handball4agents::scene::Person;
use handball4agents::{play_scene, steps};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const EVERY: f64 = 0.04;

/// 3 人のバックが左右へ回す。受けた人は、次に出す人の方へ 1 m/秒で 0.5 m 歩いて放し、元の所へ戻る。
/// 端の 1 人（`white:3`）は、始めに 5 m/秒でゴールから離れてから戻る。守りは、ボールの側へ 1 m 寄る。
fn dots(hold: f64) -> Value {
    let home = BTreeMap::from([
        ("white:3", [30.0, 15.0]),
        ("white:4", [29.0, 10.0]),
        ("white:5", [30.0, 5.0]),
    ]);
    let line = ["white:4", "white:5", "white:4", "white:3"];
    let mut passes = Vec::new();
    let mut since = 0.0;
    for n in 0..8 {
        let (by, to) = (line[n % 4], line[(n + 1) % 4]);
        let release: f64 = since + hold;
        since = release + 0.33;
        passes.push(json!({"by": by, "to": to, "release": release, "catch": since}));
    }
    let count = (since / EVERY).ceil() as usize + 25;
    let mut people: BTreeMap<String, Vec<[f64; 2]>> = BTreeMap::new();
    let mut at = home.clone();
    let (mut holder, mut next, mut far) = ("white:4", 0, 0.0);
    let mut guard = 10.0;
    for i in 0..count {
        let t = i as f64 * EVERY;
        while next < passes.len() && passes[next]["catch"].as_f64().unwrap() <= t {
            holder = line[(next + 1) % 4];
            (next, far) = (next + 1, 0.0);
        }
        let to = home[line[(next + 1) % 4]];
        for (who, p) in &mut at {
            let has = *who == holder;
            let goal = if has { to } else { home[who] };
            let gap: [f64; 2] = [goal[0] - p[0], goal[1] - p[1]];
            let long = gap[0].hypot(gap[1]);
            let step = if has {
                (0.5_f64 - far).min(EVERY)
            } else {
                long.min(EVERY)
            };
            if has {
                far += step;
            }
            if long > 1e-9 {
                *p = [p[0] + gap[0] / long * step, p[1] + gap[1] / long * step];
            }
            let mut seen = *p;
            if *who == "white:3" && t < 2.0 {
                seen[0] -= 5.0 * t.min(2.0 - t);
            }
            people.entry(who.to_string()).or_default().push(seen);
        }
        let side: f64 = (at[holder][1] - 10.0).signum() + 10.0 - guard;
        guard += side.clamp(-3.0 * EVERY, 3.0 * EVERY);
        people
            .entry("black:4".to_string())
            .or_default()
            .push([33.5, guard]);
    }
    json!({
        "title": "パス回し", "every": EVERY, "attack": "white", "goal": [40.0, 10.0],
        "holder": "white:4", "people": people, "names": {"white:4": "CB"}, "passes": passes,
    })
}

/// パス回しの最後に受けた `white:4` が、ゴールへ走って打つ。跳ぶなら 3 歩まで走り込み、床からなら受けてすぐ放す。
fn shot(hold: f64, jump: bool) -> Value {
    let mut dots = dots(hold);
    let count = (dots["passes"][7]["catch"].as_f64().unwrap() / EVERY).ceil() as usize;
    let since = count as f64 * EVERY;
    let release = since + if jump { 0.88 } else { 0.48 };
    let stop = release + if jump { 0.64 } else { 1.1 };
    let more = ((stop - since) / EVERY).ceil() as usize + 10;
    for (who, path) in dots["people"].as_object_mut().unwrap() {
        let path = path.as_array_mut().unwrap();
        path.truncate(count + 1);
        let from: [f64; 2] = serde_json::from_value(path[count].clone()).unwrap();
        let mut x = from[0];
        for i in 0..more {
            let t = since + i as f64 * EVERY;
            if who == "white:4" {
                let speed = (3.5_f64).min(1.0 + 8.0 * (t - since));
                x += EVERY * speed * ((stop - t) / (stop - release)).clamp(0.0, 1.0);
            }
            path.push(json!([x, from[1]]));
        }
    }
    dots["shots"] = json!([{"by": "white:4", "release": release, "ends": release + 0.4, "aim": [40.0, 9.0, 0.5]}]);
    if jump {
        dots["shots"][0]["leap"] = json!({"takeoff": release - 0.41, "landing": release + 0.24});
    }
    dots
}

/// 放すまでの長さを変えて、足の並びを変えた、いくつかのシュート。
fn shots(jump: bool, hand: Side) -> Vec<Play> {
    (0..6)
        .map(|n| {
            let mut dots = shot(0.65 + 0.07 * f64::from(n), jump);
            if hand == Side::Left {
                dots["left_handed"] = json!(["white:4"]);
            }
            made(&dots)
        })
        .collect()
}

fn made(dots: &Value) -> Play {
    let dots = steps::parse(&dots.to_string()).unwrap();
    play::parse(&dots.play().to_string()).unwrap()
}

/// 放すまでの長さを変えた、いくつかのパス回し。
fn plays() -> Vec<Play> {
    (0..6)
        .map(|n| made(&dots(0.65 + 0.07 * f64::from(n))))
        .collect()
}

fn throws(play: &Play) -> impl Iterator<Item = &Throw> {
    play.actions.iter().filter_map(|a| match &a.kind {
        Kind::Throw(s) => Some(s),
        _ => None,
    })
}

fn down(play: &Play, who: Person, t: f64) -> Vec<&Contact> {
    let feet = &play.people[&who].feet;
    feet.iter().filter(|c| c.down <= t && t < c.up).collect()
}

/// 同じ動きを、左手で投げる `white:4` がする。
fn distance(a: Point3, b: Point3) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y).powi(2))
        .sum::<f64>()
        .sqrt()
}

/// 右から左への線を、時計回りに 90 度。
fn yaw(pair: [Point3; 2]) -> f64 {
    let d = [pair[0][0] - pair[1][0], pair[0][1] - pair[1][1]];
    (-d[0]).atan2(d[1]).to_degrees()
}

fn apart(a: f64, b: f64) -> f64 {
    ((a - b + 540.0).rem_euclid(360.0) - 180.0).abs()
}

#[test]
fn one_person_passes_again_and_again() {
    let play = made(&dots(0.65));
    let centre: Person = "white:4".parse().unwrap();
    assert_eq!(throws(&play).filter(|s| s.by == centre).count(), 4);
    assert_eq!(play.people[&centre].name.as_deref(), Some("CB"));
    let motion = Motion::new(&play);
    // 始めに持っている人の手にも、ボールがある。
    let first = motion.at(0.1);
    assert!(distance(first.ball.unwrap(), first.people[&centre].hand[1]) < 1e-6);
    for a in &play.actions {
        if let Kind::Catch { by, at, point } = &a.kind {
            let hands = motion.at(*at).people[by].hand;
            let gap = hands.map(|h| distance(h, *point));
            assert!(gap[0].min(gap[1]) < 0.05, "{}: {gap:?}", a.id);
        }
    }
}

/// 歩数（7:3）や時間（7:2）の違反が出ない。
#[test]
fn passing_around_is_legal() {
    for play in plays() {
        let judged = play_scene::judge(&play).unwrap();
        let outcome = serde_json::to_value(&judged.outcome).unwrap();
        assert_eq!(outcome["status"], "decided", "{outcome}");
        assert_eq!(outcome["rulings"], json!([]), "{outcome}");
    }
}

/// どの足で投げるかは決めていない。放すときに着いていた足で投げるので、3 つとも出る。
#[test]
fn the_foot_on_the_floor_throws() {
    let mut seen = std::collections::BTreeSet::new();
    for play in plays() {
        for s in throws(&play) {
            let feet = down(&play, s.by, s.release);
            assert!(!feet.is_empty(), "{:.2} 秒に両足が宙", s.release);
            seen.insert(match feet[..] {
                [c] if c.foot == play.people[&s.by].throwing_hand => "投げる手の側",
                [_] => "反対",
                _ => "両足",
            });
        }
    }
    assert_eq!(seen.len(), 3, "{seen:?}");
}

#[test]
fn feet_alternate_while_running() {
    let play = made(&dots(0.65));
    let feet = &play.people[&"white:3".parse().unwrap()].feet;
    let running: Vec<_> = feet
        .iter()
        .filter(|c| 0.2 < c.down && c.down < 1.8)
        .collect();
    assert!((4..=6).contains(&running.len()), "{} 歩", running.len());
    for w in running.windows(2) {
        assert!(w[0].foot != w[1].foot);
        let beat = w[1].down - w[0].down;
        assert!((beat - 1.0 / 3.0).abs() < 0.03, "{beat:.2} 秒");
    }
}

/// 跳んで打つときの時刻は、手で書いたジャンプシュートと同じ。
#[test]
fn jump_times_match_the_written_jump_shot() {
    let written = play::parse(include_str!("../plays/jump-shot.json")).unwrap();
    let shot = throws(&written).next().unwrap();
    let leap = shot.leap.unwrap();
    let feet = &written.people[&shot.by].feet;
    let second = feet.iter().find(|c| c.down > leap.landing).unwrap();
    for (what, written, used) in [
        ("引き始め", shot.plant - shot.draw, jump::DRAW_TO_PLANT),
        (
            "踏み切り",
            leap.takeoff - shot.plant,
            jump::PLANT_TO_TAKEOFF,
        ),
        (
            "放す",
            shot.release - leap.takeoff,
            jump::TAKEOFF_TO_RELEASE,
        ),
        (
            "着地",
            leap.landing - leap.takeoff,
            jump::TAKEOFF_TO_LANDING,
        ),
        (
            "もう片方の足",
            second.down - leap.landing,
            jump::LANDING_TO_SECOND_FOOT,
        ),
        ("高さ", leap.height, jump::HEIGHT),
    ] {
        assert!((written - used).abs() < 1e-9, "{what}: {written} と {used}");
    }
}

/// 走る人は進む向き、立っている人はパスの相手を向く。
#[test]
fn the_chest_turns_to_the_run_or_to_the_pass() {
    let play = made(&dots(0.65));
    let motion = Motion::new(&play);
    let chest = |who: &str, t: f64| yaw(motion.at(t).people[&who.parse().unwrap()].shoulder);
    // ゴール（0 度）から離れて走り、戻る。
    assert!(apart(chest("white:3", 0.5), 180.0) < 25.0);
    assert!(apart(chest("white:3", 1.5), 0.0) < 25.0);
    for s in throws(&play) {
        let by = motion.at(s.release).people[&s.by].shoulder;
        assert!(apart(yaw(by), s.aim_deg) < 15.0, "{:.2} 秒", s.release);
    }
    // 守りは、ボールの方を向いたまま横へ動く。
    for n in 0..60 {
        assert!(apart(chest("black:4", f64::from(n) * 0.1), 180.0) < 75.0);
    }
}

/// 跳ぶ人も床からの人も、投げる手と反対の足で打ち、歩数の規則を守る。
#[test]
fn a_shot_goes_off_the_other_foot() {
    let hands = [Side::Left, Side::Right];
    for (jump, hand) in [true, false]
        .into_iter()
        .flat_map(|j| hands.map(|h| (j, h)))
    {
        for play in shots(jump, hand) {
            let s = throws(&play).last().unwrap();
            assert_eq!(play.people[&s.by].throwing_hand, hand);
            assert_eq!(s.leap.is_some(), jump);
            assert_eq!(s.foot, hand.other());
            assert_eq!(down(&play, s.by, s.release).is_empty(), jump);
            // 前の足は、後ろの足より前にある。
            let feet = &play.people[&s.by].feet;
            let front = feet.iter().position(|c| c.down == s.plant).unwrap();
            assert!(feet[front].toe[0] > feet[front - 1].toe[0] + 0.3);
            let judged = play_scene::judge(&play).unwrap();
            let outcome = serde_json::to_value(&judged.outcome).unwrap();
            assert_eq!(outcome["status"], "decided", "{outcome}");
            assert_eq!(outcome["rulings"][0]["goal"], "white", "{outcome}");
        }
    }
}

#[test]
fn only_people_there_are_left_handed() {
    let mut dots = dots(0.65);
    dots["left_handed"] = json!(["white:9"]);
    let e = steps::parse(&dots.to_string()).unwrap_err();
    assert!(e.contains("左手で投げる white:9"), "{e}");
}

#[test]
fn bodies_hold_together() {
    let shots = [Side::Left, Side::Right].map(|h| [shots(true, h), shots(false, h)].concat());
    for play in [plays(), shots.concat()].concat() {
        let motion = Motion::new(&play);
        let frames: Vec<_> = (0..=(play.duration * 100.0) as u32)
            .map(|n| motion.at(f64::from(n) / 100.0))
            .collect();
        for w in frames.windows(2) {
            for (who, j) in &w[1].people {
                let (h, was) = (play.people[who].height, &w[0].people[who]);
                for i in 0..2 {
                    let off = (distance(j.knee[i], j.ankle[i]) - 0.246 * h).abs();
                    assert!(
                        off < 0.06,
                        "{who} のすねが {:.2} 秒に {off:.2} m ずれる",
                        w[1].at
                    );
                    let speed = distance(was.ankle[i], j.ankle[i]) * 100.0;
                    assert!(
                        speed < 18.0,
                        "{who} の足が {:.2} 秒に {speed:.0} m/秒",
                        w[1].at
                    );
                }
                let speed = distance(was.head, j.head) * 100.0;
                assert!(
                    speed < 10.0,
                    "{who} の頭が {:.2} 秒に {speed:.0} m/秒",
                    w[1].at
                );
            }
        }
        for w in frames.windows(3) {
            for (who, j) in &w[2].people {
                let [first, middle] = [&w[0], &w[1]].map(|f| f.people[who].hips);
                let ahead = std::array::from_fn(|k| 2.0 * middle[k] - first[k]);
                let jerk = distance(ahead, j.hips) * 100.0;
                assert!(
                    jerk < 3.0,
                    "{who} の腰の速さが {:.2} 秒に {jerk:.1} m/秒 変わる",
                    w[1].at
                );
            }
        }
    }
}

/// 跳んだ `black:4` に当たって跳ね返り、`end` のとおりになった後、`by` が `point` で拾って `to` へ出す。
fn deflected(end: Option<(Value, Point3)>, [by, to]: [&str; 2], point: Point3) -> Value {
    let mut dots = shot(0.65, true);
    let ends = dots["shots"][0]["ends"].as_f64().unwrap();
    let people = dots["people"].as_object_mut().unwrap();
    let count = people["black:4"].as_array().unwrap().len();
    people.insert("black:1".to_string(), json!(vec![[39.0, 10.0]; count]));
    people.insert("white:1".to_string(), json!(vec![[7.0, 10.0]; count]));
    for (who, path) in people.iter_mut() {
        let path = path.as_array_mut().unwrap();
        let from: [f64; 2] = serde_json::from_value(path[count - 1].clone()).unwrap();
        for i in count..count + 200 {
            let gone = ((i - count) as f64 * EVERY / 1.4).min(1.0);
            let gone = if who == by { gone } else { 0.0 };
            path.push(json!([0, 1].map(|n| from[n] + gone * (point[n] - from[n]))));
        }
    }
    let end = end.map(|(how, point)| json!({"at": ends + 1.0, "point": point, "how": how}));
    let shot = &mut dots["shots"][0];
    shot["block"] = json!("black:4");
    shot["save"] = json!({"by": "black:1", "reach": [39.0, 9.0, 1.0]});
    shot["result"] =
        json!({"touch": {"by": "black:4", "point": [33.8, 9.8, 2.4], "with": "allowed"}});
    shot["off"] = json!({"bounces": [[ends + 0.4, [35.0, 13.0]], [ends + 0.8, [36.0, 16.0]]]});
    if let Some(end) = end {
        shot["off"]["end"] = end;
    }
    shot["restart"] = json!({"by": by, "at": ends + 2.4, "point": point});
    dots["passes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"by": by, "to": to, "release": ends + 4.0, "catch": ends + 4.8}));
    dots
}

/// 裁いて出た、再開のスローと投げるチーム。
fn restarts(dots: &Value) -> Vec<[Value; 2]> {
    let mut written = steps::parse(&dots.to_string()).unwrap().play();
    written["judgments"] = json!({});
    loop {
        let play = play::parse(&written.to_string()).unwrap();
        let outcome = play_scene::judge(&play).unwrap().outcome;
        let outcome = serde_json::to_value(&outcome).unwrap();
        if outcome["status"] == "decided" {
            let rulings = outcome["rulings"].as_array().unwrap().iter();
            let given = rulings.map(|r| [&r["restart"]["throw"], &r["restart"]["team"]]);
            return given.map(|r| r.map(Value::clone)).collect();
        }
        let key = outcome["question"]["key"].as_str().unwrap();
        let answer = match key.split_once('.').unwrap().1 {
            "gains_advantage" | "attack_continues" | "clear_chance" => json!(false),
            "severity" => json!("none"),
            _ => panic!("{outcome}"),
        };
        written["judgments"][key] = answer;
    }
}

/// 跳んだ守りに当たったボールは、書いた所で弾んで進み、行った先の競技規則で続く。
#[test]
fn a_deflected_ball_goes_on() {
    let mates = ["white:3", "white:4"];
    let keeper = ["black:1", "black:4"];
    let support = ["white:1", "white:4"];
    let side = Some((json!("side"), [37.0, 20.0, 0.6]));
    let goal = Some((json!("goal"), [40.0, 10.5, 0.8]));
    let far_goal = Some((json!("far_goal"), [0.0, 10.5, 0.8]));
    let far_outer_goal = Some((json!("far_outer_goal"), [0.0, 12.5, 0.6]));
    let save = Some((json!({"save": "allowed"}), [38.9, 10.0, 1.0]));
    let floor = 0.095;
    for (end, who, point, restart, turned) in [
        (
            side,
            mates,
            [37.0, 20.12, floor],
            Some(["throw_in", "white"]),
            false,
        ),
        (
            save,
            keeper,
            [38.2, 10.5, floor],
            Some(["goalkeeper_throw", "black"]),
            true,
        ),
        (
            None,
            keeper,
            [37.5, 12.0, 1.0],
            Some(["goalkeeper_throw", "black"]),
            true,
        ),
        (None, mates, [33.0, 17.0, 1.0], None, false),
        // 打った側のキーパーは、ゴールエリアの外なら続け、中ならゴールキーパースローになる。
        (None, support, [8.5, 12.0, 1.0], None, false),
        (
            None,
            support,
            [4.5, 10.5, 1.0],
            Some(["goalkeeper_throw", "white"]),
            false,
        ),
        (None, ["black:4", "black:1"], [33.0, 17.0, 1.0], None, true),
        (goal, mates, [0.0; 3], Some(["throw_off", "black"]), true),
        // 打った側が守るゴールラインを越えても、攻守は入れ替わらない。
        (
            far_outer_goal,
            support,
            [0.3, 12.5, floor],
            Some(["goalkeeper_throw", "white"]),
            false,
        ),
        (
            far_goal,
            support,
            [0.0; 3],
            Some(["throw_off", "white"]),
            false,
        ),
    ] {
        let scored = point == [0.0; 3];
        let mut dots = deflected(end.clone(), who, point);
        if scored {
            // スローオフまでは書かない。
            dots["passes"].as_array_mut().unwrap().pop();
            dots["shots"][0].as_object_mut().unwrap().remove("restart");
        }
        let at = format!("{end:?}・{}", who[0]);
        let expected: Vec<_> = restart.iter().map(|r| r.map(|v| json!(v))).collect();
        assert_eq!(restarts(&dots), expected, "{at}");
        let ends = dots["shots"][0]["ends"].as_f64().unwrap();
        let play = made(&dots);
        let over = if end.is_some() { ends + 1.0 } else { ends };
        let turns = play.turns();
        assert_eq!(turns.len(), usize::from(turned), "{at}");
        assert!(turns.iter().all(|t| (t - over).abs() < 1e-9), "{at}");
        let motion = Motion::new(&play);
        let mut marks = vec![
            (ends, [33.8, 9.8, 2.4]),
            (ends + 0.4, [35.0, 13.0, play::BALL_RADIUS]),
            (ends + 0.8, [36.0, 16.0, play::BALL_RADIUS]),
        ];
        marks.extend(end.map(|(_, point)| (ends + 1.0, point)));
        for (t, point) in marks {
            // ちょうどの時刻は、丸めで前後に振れる。
            let ball = motion.at(t + 1e-6).ball.unwrap();
            assert!(distance(ball, point) < 0.01, "{at}: {t} 秒に {ball:?}");
        }
    }
}

/// スローインは、片足のつま先をサイドラインに着けて投げる（11:4）。
#[test]
fn a_throw_in_has_a_foot_on_the_line() {
    let side = Some((json!("side"), [37.0, 20.0, 0.6]));
    let dots = deflected(side, ["white:3", "white:4"], [37.0, 20.12, 0.095]);
    let play = made(&dots);
    let throw = throws(&play).last().unwrap();
    let mut feet = down(&play, throw.by, throw.release).into_iter();
    assert!(feet.any(|c| (19.95..=20.0).contains(&c.toe[1])));
}

/// パス回しの最後に受けた `white:4` を、`black:4` がつかんで止める。笛の後、`white:3` に渡し、`white:3` がフリースローを投げる。
fn held() -> Value {
    let mut dots = dots(0.65);
    let count = (dots["passes"][7]["catch"].as_f64().unwrap() / EVERY).ceil() as usize;
    let grab = count as f64 * EVERY + 0.2;
    let at = grab + 1.0;
    let people = dots["people"].as_object_mut().unwrap();
    let on: [f64; 2] = serde_json::from_value(people["white:4"][count].clone()).unwrap();
    for (who, path) in people.iter_mut() {
        let path = path.as_array_mut().unwrap();
        path.truncate(count + 1);
        let from: [f64; 2] = serde_json::from_value(path[count].clone()).unwrap();
        let near = [on[0] + 0.5, on[1]];
        let mix = |a: [f64; 2], b: [f64; 2], t: f64| {
            [0, 1].map(|i| a[i] + (b[i] - a[i]) * t.clamp(0.0, 1.0))
        };
        for i in 1..=200 {
            let t = (count + i) as f64 * EVERY;
            path.push(json!(match who.as_str() {
                "black:4" if t < at => mix(from, near, (t - grab + 1.0) / 1.0),
                "black:4" => mix(near, from, (t - at) / 2.0),
                _ => from,
            }));
        }
    }
    dots["fouls"] = json!([{"by": "black:4", "on": "white:4", "grab": grab, "at": at}]);
    let passes = dots["passes"].as_array_mut().unwrap();
    passes.push(json!({"by": "white:4", "to": "white:3", "release": at + 1.0, "catch": at + 1.8}));
    passes.push(json!({"by": "white:3", "to": "white:4", "release": at + 3.0, "catch": at + 3.8}));
    dots
}

/// つかんだ手は体の脇にあり、笛の後は、ボールを渡された人のフリースローで続く。
#[test]
fn a_held_player_gets_a_free_throw() {
    let dots = held();
    assert_eq!(restarts(&dots), [["free_throw", "white"].map(|v| json!(v))]);
    let play = made(&dots);
    let Some((by, on, grab, at)) = play.actions.iter().find_map(|a| match &a.kind {
        Kind::Foul {
            by, on, grab, at, ..
        } => Some((*by, *on, *grab, *at)),
        _ => None,
    }) else {
        panic!("つかむ動作が無い")
    };
    let now = Motion::new(&play).at((grab + at) / 2.0);
    let (hips, neck) = (now.people[&on].hips, now.people[&on].neck);
    let chest: Point3 = std::array::from_fn(|i| (hips[i] + neck[i]) / 2.0);
    for hand in now.people[&by].hand {
        assert!(distance(hand, chest) < 0.4, "{hand:?} と {chest:?}");
    }
}

/// 笛を吹いた審判だけが、笛を口に当て、投げる側が攻める方を腕で指し、胸の前で両拳を合わせる。
#[test]
fn a_referee_signals_the_free_throw() {
    let mut dots = held();
    let count = dots["people"]["white:4"].as_array().unwrap().len();
    let points = |man: &Joints, s: usize| {
        let to: Point3 = std::array::from_fn(|i| man.hand[s][i] - man.shoulder[s][i]);
        to[0] > 0.6 && to[2] > 0.0
    };
    // ゴールラインの後ろと、攻めの後ろ。残りは、指している間に、ボールが背中・指す腕の線・真横を越える所。
    for (by, here) in [
        (0, [40.3, 3.8]),
        (1, [26.0, 15.4]),
        (0, [36.0, 11.0]),
        (1, [26.0, 12.5]),
        (1, [29.7, 8.0]),
    ] {
        let there = [40.3 - here[0] + 26.0, 20.0 - here[1]];
        let men = if by == 0 {
            [here, there]
        } else {
            [there, here]
        };
        dots["referees"] = json!(men.map(|at| vec![at; count]));
        dots["fouls"][0]["referee"] = json!(by);
        let at = dots["fouls"][0]["at"].as_f64().unwrap();
        let play = made(&dots);
        let motion = Motion::new(&play);
        let signs = |n: usize| {
            let [blown, shown, shows] =
                [0.0, 1.5, 3.0].map(|t| motion.at(at + t).referees[n].clone());
            let mouth = blown
                .hand
                .iter()
                .any(|hand| distance(*hand, blown.head) < 0.2);
            let ahead = [0, 1].map(|s| points(&shown, s));
            let fists = distance(shows.hand[0], shows.hand[1]) < 0.15;
            (mouth, ahead.iter().filter(|on| **on).count(), fists)
        };
        assert_eq!(signs(by), (true, 1, true), "{here:?}");
        assert_eq!(signs(1 - by), (false, 0, false), "{here:?}");
        // 指す腕（+x）は、ボールがどう動いても、胸の真横より後ろへ行かず、胸の前も横切らない。
        for n in 6..=22 {
            let t = f64::from(n) / 10.0;
            let man = &motion.at(at + t).referees[by];
            let s = usize::from(points(man, 1));
            let across = man.shoulder[s][0] - man.shoulder[1 - s][0];
            let [left, right] = man.shoulder;
            assert!(points(man, s) && across > -0.05, "{here:?} {t}: {across}");
            assert!(left[1] - right[1] > -0.05, "{here:?} {t}");
        }
    }
    dots["fouls"][0]["referee"] = json!(2);
    let e = steps::parse(&dots.to_string()).unwrap_err();
    assert!(e.contains("何番目"), "{e}");
}

#[test]
fn a_hold_is_written_in_order() {
    let good = held();
    steps::parse(&good.to_string()).unwrap();
    for (at, to, why) in [
        ("/fouls/0/on", json!("white:3"), "ボールを持っている"),
        ("/fouls/0/by", json!("white:3"), "つかんで"),
        ("/fouls/0/grab", json!(99.0), "つかんで"),
        ("/passes/8/by", json!("white:3"), "ボールを持っている"),
    ] {
        let mut dots = good.clone();
        *dots.pointer_mut(at).unwrap() = to;
        let e = steps::parse(&dots.to_string()).unwrap_err();
        assert!(e.contains(why), "{at}: {e}");
    }
}

#[test]
fn a_deflection_is_written_in_order() {
    let save = Some((json!({"save": "allowed"}), [38.9, 10.0, 1.0]));
    let good = deflected(save, ["black:1", "black:4"], [38.2, 10.5, 0.095]);
    steps::parse(&good.to_string()).unwrap();
    for (at, to, why) in [
        ("/shots/0/off/bounces/0/0", json!(0.0), "起きた順"),
        ("/shots/0/off/end/at", json!(0.0), "起きた順"),
        ("/shots/0/result", json!("goal"), "当たった後"),
        ("/shots/0/save", Value::Null, "save）が要る"),
    ] {
        let mut dots = good.clone();
        *dots.pointer_mut(at).unwrap() = to;
        let e = steps::parse(&dots.to_string()).unwrap_err();
        assert!(e.contains(why), "{at}: {e}");
    }
}

/// 動き出して `speed`（m/秒）で 3 秒進み、止まる人の体。0.01 秒ごと。`turn` は、体の向きから見た進む向き（度）。
fn mover(speed: f64, turn: f64, referee: bool) -> Vec<Joints> {
    let way = turn.to_radians();
    let mut at = [15.0, 10.0];
    let path: Vec<[f64; 2]> = (0..125)
        .map(|i| {
            let t = f64::from(i) * EVERY;
            let v = speed * (2.0 * (t - 0.5)).min(2.0 * (4.5 - t)).clamp(0.0, 1.0);
            at = [at[0] + v * way.cos() * EVERY, at[1] + v * way.sin() * EVERY];
            at
        })
        .collect();
    let still = vec![[39.0, 10.0]; path.len()];
    let mut dots = json!({
        "title": "走る", "every": EVERY, "attack": "white", "goal": [40.0, 10.0], "holder": "white:3",
        "people": {"white:3": still}, "passes": [],
    });
    if referee {
        dots["referees"] = json!([path, still]);
    } else {
        dots["people"]["white:4"] = json!(path);
    }
    let play = made(&dots);
    let motion = Motion::new(&play);
    let who = "white:4".parse::<Person>().ok();
    let body = |t: f64| {
        let mut frame = motion.at(t);
        if referee {
            frame.referees.swap_remove(0)
        } else {
            frame.people.remove(&who.unwrap()).unwrap()
        }
    };
    (0..480).map(|n| body(f64::from(n) / 100.0)).collect()
}

/// 一定の速さで進んでいる間。
fn steady(bodies: &[Joints]) -> &[Joints] {
    &bodies[150..350]
}

fn knee_bend(j: &Joints, side: usize) -> f64 {
    let [thigh, shank] = [(j.hip, j.knee), (j.knee, j.ankle)]
        .map(|(a, b)| -> Point3 { std::array::from_fn(|k| b[side][k] - a[side][k]) });
    let dot: f64 = (0..3).map(|k| thigh[k] * shank[k]).sum();
    let long = distance(thigh, [0.0; 3]) * distance(shank, [0.0; 3]);
    (dot / long).clamp(-1.0, 1.0).acos().to_degrees()
}

/// 走りと歩きを分けるのは、両足が宙にある間があるかどうか。走る人は、宙で膝を深く畳む。
#[test]
fn runners_leave_the_floor_and_walkers_do_not() {
    for referee in [false, true] {
        let read = |speed: f64| {
            let bodies = mover(speed, 0.0, referee);
            let some = steady(&bodies);
            let low = |j: &Joints, s: usize| j.toe[s][2].min(j.heel[s][2]) < 0.02;
            let flying = some.iter().filter(|j| !low(j, 0) && !low(j, 1)).count();
            let bends = some.iter().map(|j| knee_bend(j, 0));
            (flying as f64 / some.len() as f64, bends.fold(0.0, f64::max))
        };
        let (flying, bend) = read(1.3);
        assert!(flying < 0.02, "歩く人が宙にいる割合 {flying:.2}");
        assert!((45.0..75.0).contains(&bend), "歩く人の膝 {bend:.0} 度");
        let (flying, bend) = read(5.0);
        assert!(
            (0.15..0.5).contains(&flying),
            "走る人が宙にいる割合 {flying:.2}"
        );
        assert!((95.0..130.0).contains(&bend), "走る人の膝 {bend:.0} 度");
    }
}

/// 走る選手は前へ倒れ、審判は胴を立てたまま走る。
#[test]
fn a_referee_runs_upright() {
    let lean = |referee: bool| {
        let bodies = mover(5.0, 0.0, referee);
        let some = steady(&bodies);
        let leans = some
            .iter()
            .map(|j| (j.neck[0] - j.hips[0]).atan2(j.neck[2] - j.hips[2]));
        (leans.sum::<f64>() / some.len() as f64).to_degrees()
    };
    let (player, referee) = (lean(false), lean(true));
    assert!((8.0..16.0).contains(&player), "選手 {player:.1} 度");
    assert!(referee.abs() < 4.0, "審判 {referee:.1} 度");
}

/// 走り出しから止まるまで、腰の速さが急に変わらない。どの向きへ動いても、足は床に潜らない。
#[test]
fn starting_and_stopping_do_not_jerk() {
    for referee in [false, true] {
        for speed in [1.0, 2.2, 3.5, 5.5] {
            // 速い人は進む向きを向くので、横と後ろは遅い人だけ見る。
            let turns: &[f64] = if speed < 3.0 {
                &[0.0, 90.0, 180.0]
            } else {
                &[0.0]
            };
            for turn in turns {
                let bodies = mover(speed, *turn, referee);
                let speeds: Vec<Point3> = bodies
                    .windows(2)
                    .map(|w| std::array::from_fn(|k| 100.0 * (w[1].hips[k] - w[0].hips[k])))
                    .collect();
                for (n, w) in speeds.windows(2).enumerate() {
                    let jerk = distance(w[0], w[1]);
                    assert!(
                        jerk < 1.5,
                        "{speed} m/秒・{turn} 度の {n} コマ目で、腰が {jerk:.1} m/秒 変わる"
                    );
                }
                for (n, j) in bodies.iter().enumerate() {
                    let lowest = j.toe.iter().chain(&j.heel).map(|p| p[2]);
                    let lowest = lowest.fold(f64::MAX, f64::min);
                    assert!(
                        lowest > -0.01,
                        "{speed} m/秒・{turn} 度の {n} コマ目で、足が {lowest:.2} m"
                    );
                }
            }
        }
    }
}

/// 横へ動く人は、足を寄せて進む間も、腰が 1 歩ごとに止まらない。
#[test]
fn moving_sideways_does_not_stop_at_each_step() {
    for referee in [false, true] {
        for speed in [1.5, 2.2] {
            for turn in [-90.0, 60.0, 90.0, 120.0] {
                let bodies = mover(speed, turn, referee);
                let gone = steady(&bodies).windows(11).map(|w| {
                    let [a, b] = [w[0].hips, w[10].hips];
                    (b[0] - a[0]).hypot(b[1] - a[1]) / 0.1 / speed
                });
                let (slow, fast) = gone.fold((f64::MAX, 0.0_f64), |(slow, fast), v| {
                    (slow.min(v), fast.max(v))
                });
                assert!(
                    slow > 0.6 && fast < 1.5,
                    "{speed} m/秒・{turn} 度で、腰の速さが {slow:.2}〜{fast:.2} 倍"
                );
            }
        }
    }
}

/// 走りながら受けて、いちばん早く次へ出す。放す時刻が、1 歩のどこに当たっても読める。
#[test]
fn a_runner_passes_on_as_soon_as_caught() {
    for n in 0..70 {
        let caught = 0.8 + 0.01 * f64::from(n);
        let release = caught + 0.451;
        let path = |from: f64, speed: f64| -> Vec<[f64; 2]> {
            let at = |i: i32| [5.0 + speed * f64::from(i) * EVERY, from];
            (0..90).map(at).collect()
        };
        let dots = json!({
            "title": "すぐ次へ", "every": EVERY, "attack": "white", "goal": [40.0, 10.0], "holder": "white:3",
            "people": {"white:3": path(15.0, 0.0), "white:4": path(10.0, 8.0), "white:5": path(5.0, 8.0)},
            "passes": [
                {"by": "white:3", "to": "white:4", "release": caught - 0.4, "catch": caught},
                {"by": "white:4", "to": "white:5", "release": release, "catch": release + 0.4},
            ],
        });
        made(&dots);
    }
}

#[test]
fn mistakes_are_refused() {
    let good = dots(0.65);
    for (at, to, why) in [
        ("/every", json!(1.0), "every"),
        ("/holder", json!("white:5"), "ボールを持っている"),
        ("/holder", json!("white:9"), "people にありません"),
        ("/passes/0/to", json!("white:9"), "people にありません"),
        ("/passes/1/release", json!(1.1), "0.45 秒以上"),
        ("/passes/7/catch", json!(99.0), "最後のパス"),
        ("/people/white:4", json!([[1.0, 2.0]]), "同じ数"),
    ] {
        let mut dots = good.clone();
        *dots.pointer_mut(at).unwrap() = to;
        let e = steps::parse(&dots.to_string()).unwrap_err();
        assert!(e.contains(why), "{at}: {e}");
    }
    let mut good = shot(0.65, true);
    good["shots"][0]["block"] = json!("black:4");
    good["shots"][0]["result"] = json!("goal");
    steps::parse(&good.to_string()).unwrap();
    let touched =
        json!({"touch": {"by": "black:1", "point": [34.0, 10.0, 2.0], "with": "allowed"}});
    for (at, to, why) in [
        ("/shots/0/block", json!("white:4"), "手を出せる"),
        ("/shots/0/block", json!("black:9"), "手を出せる"),
        ("/shots/0/result", touched, "止めに行く人"),
        ("/shots/0/by", json!("white:5"), "ボールを持っていません"),
        ("/shots/0/leap/takeoff", json!(0.0), "0.40 秒より後"),
        ("/shots/0/leap/landing", json!(99.0), "着地する"),
        ("/shots/0/ends", json!(0.0), "放す"),
    ] {
        let mut dots = good.clone();
        *dots.pointer_mut(at).unwrap() = to;
        let e = steps::parse(&dots.to_string()).unwrap_err();
        assert!(e.contains(why), "{at}: {e}");
    }
    // 跳んで打つところを、宙から出すパスに替えたもの。
    let mut fed = shot(0.65, true);
    let shot_of = fed["shots"][0].take();
    fed["shots"] = json!([]);
    let release = shot_of["release"].as_f64().unwrap();
    fed["passes"].as_array_mut().unwrap().push(json!({
        "by": "white:4", "to": "white:5", "release": release, "catch": release + 0.3,
        "leap": shot_of["leap"], "block": "black:4",
    }));
    let play = steps::parse(&fed.to_string()).unwrap().play();
    let has = |id: &str| {
        let mut actions = play["actions"].as_array().unwrap().iter();
        actions.any(|a| a["id"] == id)
    };
    assert!(has("pass9") && has("pass_block9"));
    for (at, to, why) in [
        ("/passes/8/block", json!("white:3"), "手を出せる"),
        ("/passes/8/block", json!("black:9"), "手を出せる"),
        ("/passes/8/leap", json!(null), "手を出せる"),
        ("/passes/8/leap/takeoff", json!(0.0), "0.40 秒より後"),
        ("/passes/8/leap/landing", json!(0.0), "着地する"),
    ] {
        let mut dots = fed.clone();
        *dots.pointer_mut(at).unwrap() = to;
        let e = steps::parse(&dots.to_string()).unwrap_err();
        assert!(e.contains(why), "{at}: {e}");
    }
    for (jump, at) in [(true, "/shots/0/leap/takeoff"), (false, "/shots/0/release")] {
        let mut dots = shot(0.65, jump);
        dots["holder"] = dots["shots"][0]["by"].clone();
        dots["passes"] = json!([]);
        steps::parse(&dots.to_string()).unwrap();
        *dots.pointer_mut(at).unwrap() = json!(0.0);
        let e = steps::parse(&dots.to_string()).unwrap_err();
        assert!(e.contains("始まりより後"), "{at}: {e}");
    }
    let goal = good["shots"][0]["ends"].as_f64().unwrap();
    for path in good["people"].as_object_mut().unwrap().values_mut() {
        let path = path.as_array_mut().unwrap();
        let last = path[path.len() - 1].clone();
        path.resize(path.len() + 100, last);
    }
    good["people"]["black:1"] = good["people"]["black:4"].clone();
    good["shots"][0]["restart"] = json!({"by": "black:1", "at": goal + 1.0, "point": [40.1, 9.0, 0.1], "whistle": goal + 3.0});
    good["passes"].as_array_mut().unwrap().push(
        json!({"by": "black:1", "to": "black:4", "release": goal + 2.0, "catch": goal + 2.8}),
    );
    steps::parse(&good.to_string()).unwrap();
    for (at, to, why) in [
        ("/shots/0/restart", Value::Null, "restart）が要る"),
        ("/shots", json!([]), "ボールを持っている"),
        ("/shots/0/restart/at", json!(goal - 0.1), "終わった後に拾う"),
        ("/shots/0/restart/by", json!("white:5"), "守っていた側"),
        ("/shots/0/restart/whistle", json!(goal + 2.5), "笛は"),
        ("/passes/8/by", json!("black:4"), "ボールを持っている"),
    ] {
        let mut dots = good.clone();
        *dots.pointer_mut(at).unwrap() = to;
        let e = steps::parse(&dots.to_string()).unwrap_err();
        assert!(e.contains(why), "{at}: {e}");
    }
}
