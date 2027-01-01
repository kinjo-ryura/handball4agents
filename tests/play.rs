//! plays/ のデータが書き方どおりに読め、つないだ姿勢が書いた値と食い違わないことを確かめる。

use handball4agents::blocking;
use handball4agents::play::{self, Kind, Play, Point3, Side};
use handball4agents::pose::Motion;
use handball4agents::saving::{self, Cue, Dive, Form};
use std::path::Path;

fn plays() -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("plays");
    let found: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|f| {
            let path = f.unwrap().path();
            let text = std::fs::read_to_string(&path).unwrap();
            (path.display().to_string(), text)
        })
        .collect();
    assert!(!found.is_empty());
    found
}

fn jump_shot() -> (String, Play) {
    written("jump-shot")
}

fn step_shot() -> (String, Play) {
    written("step-shot")
}

/// 左へ見せて右へ抜くインフェイントと、右へ見せて左へ抜くアウトフェイント。右が負。
fn feints() -> [(Play, f64); 2] {
    [("in-feint", 1.0), ("out-feint", -1.0)].map(|(name, shown)| (written(name).1, shown))
}

/// ユーゴの最後のパスからシュートまで。
fn pass_and_shot() -> (String, Play) {
    written("yugo-pass-shot")
}

fn written(name: &str) -> (String, Play) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("plays/{name}.json"));
    let text = std::fs::read_to_string(path).unwrap();
    let play = play::parse(&text).unwrap();
    (text, play)
}

fn distance(a: Point3, b: Point3) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y).powi(2))
        .sum::<f64>()
        .sqrt()
}

#[test]
fn every_play_can_be_read() {
    for (path, text) in plays() {
        play::parse(&text).unwrap_or_else(|e| panic!("{path}: {e}"));
    }
}

#[test]
fn a_play_becomes_one_page() {
    let (text, _) = jump_shot();
    let title = "左 8m からのジャンプシュート";
    assert!(text.contains(title));
    let play = play::parse(&text.replace(title, "</script>")).unwrap();
    let page = handball4agents::viewer::html(&play);
    assert!(page.contains(r#""shot.release",2.51"#));
    assert!(!page.contains("__PLAY__"));
    assert_eq!(page.matches("</script>").count(), 2);
}

#[test]
fn times_can_follow_a_mark() {
    let (text, play) = jump_shot();
    assert_eq!(mark(&play, "shot.takeoff"), 2.10);
    assert_eq!(mark(&play, "shot.plant"), 1.84);
    assert_eq!(mark(&play, "shot.landing"), 2.75);
    assert!((mark(&play, "block.lower") - mark(&play, "block.raise") - 0.66).abs() < 1e-9);

    let later = play::parse(&text.replace("\"release\": 2.51", "\"release\": 2.60")).unwrap();
    let raise = mark(&later, "block.raise");
    assert_eq!(raise, mark(&play, "block.raise"));
    // 踏み切る足が遅れて着けば、守りも遅れて跳ぶ。
    let from = "\"down\": 1.84, \"up\": 2.10";
    assert!(text.contains(from));
    let later = play::parse(&text.replace(from, "\"down\": 1.90, \"up\": 2.10")).unwrap();
    assert!((mark(&later, "block.raise") - raise - 0.06).abs() < 1e-9);

    let implied = play::parse(&text.replace("\"draw\": 1.70, ", "")).unwrap();
    assert!((mark(&implied, "shot.draw") - 1.70).abs() < 1e-9);
}

const GOAL: &str = r#""ball_in_goal", "goal": "black", "at": 2.85"#;

/// 跳ね返ったボールは、書いた所で弾む。弾んだ後に床の高さで終わるなら、その間は転がる。
#[test]
fn a_deflected_ball_bounces_and_rolls() {
    let (text, _) = jump_shot();
    let deflected = r#""touch", "by": "black:5", "at": 2.60, "point": [33.3, 12.1, 2.6],
        "bounces": [{"at": 2.8, "point": [34.0, 15.0]}, {"at": 2.9, "point": [34.4, 16.0]}]},
        {"id": "out", "type": "ball_out", "line": "side", "at": 3.3, "point": [35.0, 20.0, 0.095]"#;
    let play = play::parse(&text.replace(GOAL, deflected)).unwrap();
    let motion = Motion::new(&play);
    let ball = |t: f64| motion.at(t).ball.unwrap();
    let floor = play::BALL_RADIUS;
    for (t, point) in [(2.8, [34.0, 15.0, floor]), (2.9, [34.4, 16.0, floor])] {
        assert!(distance(ball(t), point) < 1e-6, "{t}: {:?}", ball(t));
    }
    assert!(ball(2.85)[2] > floor + 0.01, "{:?}", ball(2.85));
    assert!((ball(3.1)[2] - floor).abs() < 1e-6, "{:?}", ball(3.1));
}

/// 弾んだ後に転がって入るボールは、床を離れない。
#[test]
fn a_ball_rolls_into_the_goal() {
    let (text, _) = jump_shot();
    let rolls = r#""touch", "by": "black:5", "at": 2.60, "point": [33.3, 12.1, 2.6],
        "bounces": [{"at": 2.8, "point": [37.0, 11.0]}]},
        {"id": "in", "type": "ball_in_goal", "goal": "black", "at": 3.3, "point": [40.0, 10.5, 0.095]"#;
    let play = play::parse(&text.replace(GOAL, rolls)).unwrap();
    let motion = Motion::new(&play);
    for t in [2.9, 3.05, 3.2, 3.4] {
        let high = motion.at(t).ball.unwrap()[2];
        assert!((high - play::BALL_RADIUS).abs() < 1e-6, "{t}: {high}");
    }
}

/// 入ったボールは、キャッチネットまで飛んでから落ちる。外れたボールは、越えた所の真下に落ちる。
#[test]
fn a_goal_reaches_the_catch_net() {
    let (text, scored) = jump_shot();
    let out = r#""ball_out", "end": "black", "at": 2.85, "point": [40.0, 8.0, 0.5]"#;
    let missed = play::parse(&text.replace(GOAL, out)).unwrap();
    let deepest = |play: &Play| {
        let motion = Motion::new(play);
        let after = (0..20).map(|i| motion.at(2.85 + f64::from(i) / 100.0).ball.unwrap()[0]);
        after.fold(0.0, f64::max)
    };
    assert!(deepest(&scored) > 40.6, "{}", deepest(&scored));
    assert!(
        (deepest(&missed) - 40.0).abs() < 1e-6,
        "{}",
        deepest(&missed)
    );
}

/// 攻守が入れ替わるのは、ボールが守る側へ移ったとき。守りのコートプレーヤーに当たって出たなら、打った側が続ける。
#[test]
fn possession_turns_when_the_other_team_gets_the_ball() {
    let (text, _) = jump_shot();
    let blocked = r#""touch", "by": "black:5", "at": 2.60, "point": [33.3, 12.1, 2.6]"#;
    let then = |next: &str| format!(r#"{blocked}}}, {{"id": "then", "type": {next}"#);
    let point = r#""point": [40.0, 9.0, 0.5]"#;
    for (end, turns) in [
        (GOAL.to_string(), vec![2.85]),
        (
            r#""ball_out", "end": "black", "at": 2.85"#.to_string(),
            vec![2.85],
        ),
        (blocked.replace("black:5", "black:1"), vec![2.60]),
        (blocked.to_string(), vec![]),
        (
            then(&format!(
                r#""ball_out", "end": "black", "at": 2.95, {point}"#
            )),
            vec![],
        ),
        (
            then(&format!(
                r#""ball_in_goal", "goal": "black", "at": 2.95, {point}"#
            )),
            vec![2.95],
        ),
        (
            then(r#""catch", "by": "white:9", "at": 3.2, "point": [34, 12, 1]"#),
            vec![],
        ),
        (
            then(r#""catch", "by": "black:1", "at": 3.2, "point": [38, 11, 1]"#),
            vec![2.60],
        ),
    ] {
        let play = play::parse(&text.replace(GOAL, &end)).unwrap();
        assert_eq!(play.turns(), turns, "{end}");
    }
}

/// パスを奪われたら、奪った側は手を下ろし、奪われた側が構える。攻めるチームは、書かれていなければボールを持つ人で決まる。
#[test]
fn the_other_team_guards_after_a_steal() {
    let stands = |who: &str, x: f64, y: f64| {
        format!(
            r#""{who}": {{"height": 1.85, "facing": [{{"at": 0, "deg": 0}}], "feet": [
                {{"foot": "left", "toe": [{x}, {}], "down": 0, "up": 4}},
                {{"foot": "right", "toe": [{x}, {}], "down": 0, "up": 4}}]}}"#,
            y + 0.15,
            y - 0.15
        )
    };
    let people = [
        stands("white:5", 28.0, 10.0),
        stands("white:9", 28.0, 13.0),
        stands("black:4", 31.0, 11.0),
        stands("black:6", 31.0, 13.0),
    ];
    let play = play::parse(&format!(
        r#"{{"format": 1, "title": "奪う",
            "state": {{"ball": {{"handling": {{"by": "white:5", "phase": "held"}}}}}},
            "people": {{{}}},
            "actions": [
                {{"id": "pass", "type": "throw", "by": "white:5", "to": "white:9", "aim": [28, 13, 1.4],
                  "draw": 0.9, "swing": 1.3, "release": 1.5, "draw_path": "straight", "turn": 0.6,
                  "release_pose": {{"arm_up": 25, "trunk_forward": 18, "trunk_side": 8, "elbow_bend": 50, "forearm_forward": 0}}}},
                {{"id": "steal", "type": "catch", "by": "black:4", "at": 1.8, "point": [30.6, 11, 1.4]}}]}}"#,
        people.join(",")
    ))
    .unwrap();
    let motion = Motion::new(&play);
    let spread = |who: &str, t: f64| {
        let people = motion.at(t).people;
        let hand = people[&who.parse().unwrap()].hand;
        distance(hand[0], hand[1])
    };
    for (who, before, after) in [("white:9", false, true), ("black:6", true, false)] {
        for (t, guards) in [(0.2, before), (3.5, after)] {
            let wide = spread(who, t);
            assert_eq!(wide > 0.75, guards, "{who} {t}: {wide:.2} m");
        }
    }
}

#[test]
fn mistakes_are_refused() {
    let (text, _) = jump_shot();
    for (from, to, why) in [
        ("\"format\": 1", "\"format\": 2", "形の版"),
        (
            "\"trunk_side\": 20",
            "\"trunk_side\": 20, \"trunk_sied\": 1",
            "trunk_sied",
        ),
        ("block.raise+0.66", "block.raize+0.66", "raize"),
        ("block.raise+0.66", "blokc.raise+0.66", "blokc"),
        ("\"swing\": 2.37", "\"swing\": 2.55", "順"),
        ("\"swing\": 2.37", "\"open\": 2.40, \"swing\": 2.37", "open"),
        (
            "{\"sees\": \"shot.open\", \"after\": 0.21}",
            "\"shot.release-0.19\"",
            "sees",
        ),
        (
            "\"sees\": \"shot.open\"",
            "\"sees\": \"shot.release-0.4\"",
            "ずらせない",
        ),
        ("\"after\": 0.21", "\"after\": -0.19", "0 秒より長い"),
        ("\"arm_up\": 35", "\"arm_up\": 165", "arm_up"),
        ("\"release\": 2.51", "\"release\": \"block.raise\"", "輪"),
        (
            "\"down\": 1.84, \"up\": 2.10",
            "\"down\": 1.84, \"up\": 2.60",
            "jump_height は書けません",
        ),
        (
            "\"by\": \"black:1\"",
            "\"by\": \"black:2\"",
            "people にありません",
        ),
        (GOAL, r#""ball_out", "at": 2.85"#, "end は"),
        (
            GOAL,
            r#""ball_out", "line": "side", "end": "black", "at": 2.85"#,
            "end は",
        ),
        (
            GOAL,
            r#""touch", "by": "black:5", "point": [33.3, 12.1, 2.6], "at": 2.6, "bounces": [{"at": 2.5, "point": [35, 16]}]"#,
            "弾んだ順",
        ),
        (
            GOAL,
            r#""foul", "by": "black:5", "on": "white:9", "grab": 2.8, "at": 2.7"#,
            "つかんだ（grab）後",
        ),
        (
            GOAL,
            r#""foul", "by": "black:5", "on": "black:1", "grab": 2.8, "at": 2.9"#,
            "相手",
        ),
    ] {
        assert!(text.contains(from), "{from}");
        let e = play::parse(&text.replace(from, to)).unwrap_err();
        assert!(e.contains(why), "{to}: {e}");
    }
}

/// 跳んだかどうかは足で決まり、`jump_height` と食い違えば読まない。
#[test]
fn the_feet_decide_whether_it_is_a_jump() {
    let (text, play) = step_shot();
    let names: Vec<_> = play.marks.iter().map(|m| m.0.as_str()).collect();
    assert!(names.contains(&"shot.plant"));
    assert!(!names.contains(&"shot.takeoff") && !names.contains(&"shot.landing"));
    let implied = play::parse(&text.replace("\"draw\": 1.20, ", "")).unwrap();
    let draw = implied.marks.iter().find(|m| m.0 == "shot.draw").unwrap().1;
    assert!((draw - 1.19).abs() < 1e-9);

    let path = "\"draw_path\": \"circle\",";
    let jumping = format!("{path} \"jump_height\": 0.4,");
    let (jump, _) = jump_shot();
    for (text, from, to, why) in [
        (&text, path, jumping.as_str(), "jump_height は書けません"),
        (
            &text,
            "\"up\": 2.50",
            "\"up\": 1.95",
            "jump_height が要ります",
        ),
        (
            &text,
            "\"at\": 2.41",
            "\"at\": \"shot.takeoff\"",
            "takeoff はありません",
        ),
        (
            &jump,
            "\"jump_height\": 0.40,",
            "",
            "jump_height が要ります",
        ),
    ] {
        assert!(text.contains(from), "{from}");
        let e = play::parse(&text.replace(from, to)).unwrap_err();
        assert!(e.contains(why), "{to}: {e}");
    }
}

#[test]
fn the_body_goes_where_the_play_says() {
    for (_, play) in [jump_shot(), step_shot(), pass_and_shot()] {
        check_places(&play);
    }
}

fn check_places(play: &Play) {
    let motion = Motion::new(play);
    for a in &play.actions {
        let (by, at, point) = match &a.kind {
            Kind::Catch { by, at, point } => (*by, *at, *point),
            Kind::Save {
                by,
                reach,
                reach_point,
                ..
            } => (*by, *reach, *reach_point),
            _ => continue,
        };
        let hands = motion.at(at).people[&by].hand;
        let gap = hands
            .iter()
            .map(|h| distance(*h, point))
            .fold(f64::MAX, f64::min);
        assert!(gap < 0.02, "{}: 手が {gap:.3} m 離れている", a.id);
    }
    for (who, body) in &play.people {
        for c in &body.feet {
            let toe =
                motion.at((c.down + c.up) / 2.0).people[who].toe[(c.foot == Side::Right) as usize];
            assert!(
                distance(toe, [c.toe[0], c.toe[1], 0.0]) < 0.001,
                "{who} {c:?}: {toe:?}"
            );
        }
    }
}

/// 上から打つ 1 本と、値だけを変えた、横から打つ・左手で打つ・まっすぐ引く 1 本。
fn shots() -> Vec<Play> {
    let (text, play) = jump_shot();
    let pose = r#""arm_up": 35, "trunk_forward": 15, "trunk_side": 20"#;
    let side = r#""arm_up": 5, "trunk_forward": 15, "trunk_side": -10"#;
    let hand = r#""throwing_hand": "right""#;
    assert!(text.contains(pose) && text.contains(hand));
    let left = text.replace(hand, r#""throwing_hand": "left""#);
    let mut found = vec![play];
    let straight = text.replace(r#""circle""#, r#""straight""#);
    assert!(straight != text);
    for text in [text.replace(pose, side), left, straight] {
        found.push(play::parse(&text).unwrap());
    }
    found.push(step_shot().1);
    found
}

#[test]
fn the_ball_leaves_in_the_written_pose() {
    let mut heights = Vec::new();
    for play in shots() {
        let shot = play
            .actions
            .iter()
            .find_map(|a| match &a.kind {
                Kind::Throw(s) => Some(s),
                _ => None,
            })
            .unwrap();
        let hand = (play.people[&shot.by].throwing_hand == Side::Right) as usize;
        let frame = Motion::new(&play).at(shot.release);
        let j = &frame.people[&shot.by];
        assert!(distance(frame.ball.unwrap(), j.hand[hand]) < 1e-6);
        let along = |a: Point3, b: Point3, c: Point3, d: Point3| {
            let dot: f64 = (0..3).map(|i| (b[i] - a[i]) * (d[i] - c[i])).sum();
            (dot / distance(a, b) / distance(c, d)).acos().to_degrees()
        };
        let (shoulder, elbow) = (j.shoulder[hand], j.elbow[hand]);
        let pose = &shot.release_pose;
        let up = 90.0 - along(shoulder, elbow, j.hips, j.neck);
        let bend = along(shoulder, elbow, elbow, j.hand[hand]);
        assert!((up - pose.arm_up).abs() < 1.0, "上腕が {up:.1} 度");
        assert!((bend - pose.elbow_bend).abs() < 1.0, "肘が {bend:.1} 度");
        heights.push(j.hand[hand][2]);
    }
    assert!((2.5..2.8).contains(&heights[0]), "{heights:?}");
    assert!(heights[1] < heights[0] - 0.3, "{heights:?}");
    // 床から打つ 5 人の、選手ごとの平均の幅。
    let step = heights[heights.len() - 1];
    assert!((1.82..2.09).contains(&step), "{heights:?}");
}

/// 実測の順（腰 → 胸 → 肘）に、一番速く回る。逆の手は胸より先に引く。
#[test]
fn the_body_turns_before_the_arm() {
    check_order(&jump_shot().1, 2.51, [-0.122, -0.087, -0.018]);
    check_order(&step_shot().1, 2.00, [-0.108, -0.084, -0.011]);
}

/// 腰・胸・肘が一番速く回る時刻を、実測（放す時刻が 0）と比べる。
fn check_order(play: &Play, release: f64, measured: [f64; 3]) {
    let motion = Motion::new(play);
    let frames: Vec<_> = (-40..=5)
        .map(|n| {
            let at = release + f64::from(n) / 100.0;
            motion.at(at).people[&"white:9".parse().unwrap()].clone()
        })
        .collect();
    let line = |a: Point3, b: Point3| (b[0] - a[0]).atan2(a[1] - b[1]).to_degrees();
    let fastest = |value: &dyn Fn(&handball4agents::pose::Joints) -> f64| {
        let speed = |i: usize| (value(&frames[i + 1]) - value(&frames[i - 1])).abs();
        (1..frames.len() - 1)
            .max_by(|a, b| speed(*a).total_cmp(&speed(*b)))
            .unwrap() as f64
            / 100.0
            - 0.40
    };
    let pelvis = fastest(&|j| line(j.hip[0], j.hip[1]));
    let chest = fastest(&|j| line(j.shoulder[0], j.shoulder[1]));
    let elbow = fastest(&|j| distance(j.shoulder[1], j.hand[1]));
    let pull = fastest(&|j| distance(j.shoulder[0], j.hand[0]));
    for (name, at, measured) in [
        ("腰", pelvis, measured[0]),
        ("胸", chest, measured[1]),
        ("肘", elbow, measured[2]),
    ] {
        assert!((at - measured).abs() < 0.03, "{name}が {at:.2} 秒");
    }
    assert!(pelvis < chest && chest < elbow);
    assert!(pull < chest, "逆の手が {pull:.2} 秒");
}

/// 前後の 2 本の骨がなす角（度）。まっすぐが 0。
fn bend(a: Point3, b: Point3, c: Point3) -> f64 {
    let dot: f64 = (0..3).map(|i| (b[i] - a[i]) * (c[i] - b[i])).sum();
    (dot / distance(a, b) / distance(b, c)).acos().to_degrees()
}

/// 放すとき、踏み切った脚は下へ垂れ、反対の脚は膝を曲げて後ろの外に残る。値は、試合の映像から推定した 22 本の 25〜75%。
#[test]
fn the_legs_hang_when_the_jumper_releases() {
    let (_, play) = jump_shot();
    let frame = Motion::new(&play).at(2.51);
    let j = &frame.people[&"white:9".parse().unwrap()];
    let right = [j.hip[1][0] - j.hip[0][0], j.hip[1][1] - j.hip[0][1]];
    let wide = right[0].hypot(right[1]);
    let foot = |i: usize| {
        let d = [0, 1].map(|k| j.ankle[i][k] - j.hip[i][k]);
        let ahead = (d[1] * right[0] - d[0] * right[1]) / wide;
        let aside = (d[0] * right[0] + d[1] * right[1]) / wide;
        (ahead, aside, bend(j.hip[i], j.knee[i], j.ankle[i]))
    };
    let (ahead, _, knee) = foot(0);
    assert!((-0.02..0.15).contains(&ahead), "{ahead:.2} m");
    assert!((29.0..42.0).contains(&knee), "{knee:.0} 度");
    let (ahead, aside, knee) = foot(1);
    assert!((-0.43..-0.11).contains(&ahead), "{ahead:.2} m");
    assert!((0.09..0.31).contains(&aside), "{aside:.2} m");
    assert!((33.0..62.0).contains(&knee), "{knee:.0} 度");
}

/// 前の足を残したまま、実測の膝の曲がりで受け止めて打つ。
#[test]
fn the_step_shot_brakes_on_the_front_foot() {
    let (_, play) = step_shot();
    let motion = Motion::new(&play);
    let at = |t: f64| motion.at(2.0 + t).people[&"white:9".parse().unwrap()].clone();
    for (t, front, back) in [(-0.20, 29.0, 46.0), (-0.10, 47.0, 31.0), (0.0, 28.0, 44.0)] {
        let j = at(t);
        for (i, name, measured) in [(0, "前", front), (1, "後ろ", back)] {
            let knee = bend(j.hip[i], j.knee[i], j.ankle[i]);
            assert!(
                (knee - measured).abs() < 5.0,
                "{t} 秒の{name}の膝が {knee:.0} 度"
            );
        }
    }
    // 腰は、前の足に近づきながら遅くなる。
    let speed = |t: f64| {
        let (a, b) = (at(t - 0.02).hips, at(t + 0.02).hips);
        (b[0] - a[0]).hypot(b[1] - a[1]) / 0.04
    };
    assert!(speed(-0.30) > 2.0, "{:.1} m/秒", speed(-0.30));
    assert!((speed(0.0) - 1.2).abs() < 0.4, "{:.1} m/秒", speed(0.0));
}

fn mark(play: &Play, name: &str) -> f64 {
    play.marks.iter().find(|m| m.0 == name).unwrap().1
}

/// 踏み出した足を着き、膝を曲げて沈み、伸ばして逆へ押し出す。膝の角度は、女子選手の切り返しの実測。
#[test]
fn the_feint_pushes_off_the_shown_foot() {
    for (play, shown) in feints() {
        let who = "white:9".parse().unwrap();
        let motion = Motion::new(&play);
        let at = |t: f64| motion.at(t).people[&who].clone();
        let (show, cut) = (mark(&play, "feint.show"), mark(&play, "feint.cut"));
        let foot = play.people[&who].feet.iter().find(|c| c.down == cut);
        let foot = foot.unwrap();
        let side = usize::from(foot.foot == Side::Right);
        let knee = |t: f64| {
            let j = at(t);
            bend(j.hip[side], j.knee[side], j.ankle[side])
        };
        let (landed, left) = (knee(cut + 0.001), knee(foot.up - 0.001));
        let on_floor = (1..20).map(|n| cut + (foot.up - cut) * f64::from(n) / 20.0);
        let deepest = on_floor.map(knee).fold(0.0, f64::max);
        assert!((landed - 24.0).abs() < 8.0, "着いた膝が {landed:.0} 度");
        assert!((deepest - 63.0).abs() < 8.0, "沈んだ膝が {deepest:.0} 度");
        assert!(left < 20.0, "離れる膝が {left:.0} 度");
        let hips = |t: f64| at(t).hips;
        assert!(hips(cut)[2] - hips((cut + foot.up) / 2.0)[2] > 0.08);

        // 腰は、見せた側へ動いてから、逆へ抜ける。
        let aside = |from: f64, to: f64| shown * (hips(to)[1] - hips(from)[1]);
        assert!(aside(show, cut) > 0.4, "{:.2}", aside(show, cut));
        assert!(aside(foot.up, mark(&play, "shot.plant")) < -0.2);
        // 床は、体重の 1.5 倍より強くは、横へ押し返さない（仮の値）。
        for who in ["white:9", "black:5"] {
            let who = who.parse().unwrap();
            let hips = |t: f64| motion.at(t).people[&who].hips;
            for n in 0..=(20.0 * (mark(&play, "shot.takeoff") - show)) as u32 {
                let t = show + f64::from(n) / 20.0;
                let (a, b, c) = (hips(t - 0.05), hips(t), hips(t + 0.05));
                let push = |k: usize| (a[k] - 2.0 * b[k] + c[k]) / 0.05_f64.powi(2);
                let push = push(0).hypot(push(1));
                assert!(push < 15.0, "{who} が {t:.2} 秒に {push:.0} m/秒²");
            }
        }
    }
}

/// 沈んで切り返す間も、逆の足は、次に着くまで床に触れない。
#[test]
fn the_other_foot_clears_the_floor_while_cutting() {
    for (play, _) in feints() {
        let who = "white:9".parse().unwrap();
        let motion = Motion::new(&play);
        let feet = &play.people[&who].feet;
        let cut = mark(&play, "feint.cut");
        let next = feet.iter().find(|c| c.down > cut).unwrap();
        let before = feet.iter().rfind(|c| c.foot == next.foot && c.down < cut);
        let (from, to) = (before.unwrap().up, next.down);
        let side = usize::from(next.foot == Side::Right);
        for n in 2..=8 {
            let t = from + (to - from) * f64::from(n) / 10.0;
            let ankle = motion.at(t).people[&who].ankle[side][2];
            assert!(ankle > 0.09, "{t:.2} 秒に足首が {ankle:.2} m");
        }
    }
}

/// 守りは、見た後にだけ動き、見せた側へ寄せられて、抜かれる。
#[test]
fn the_defender_follows_what_was_shown() {
    for (play, shown) in feints() {
        let motion = Motion::new(&play);
        let hips = |who: &str, t: f64| motion.at(t).people[&who.parse().unwrap()].hips;
        let (bite, back) = (mark(&play, "bite.start"), mark(&play, "back.start"));
        assert!((bite - mark(&play, "feint.show") - 0.20).abs() < 1e-9);
        assert!((back - mark(&play, "feint.cut") - 0.20).abs() < 1e-9);
        let still = distance(hips("black:5", 0.5), hips("black:5", bite));
        assert!(still < 0.02, "見る前に {still:.2} m 動いた");
        let bitten = shown * (hips("black:5", back)[1] - hips("black:5", bite)[1]);
        assert!(bitten > 0.25, "つられたのが {bitten:.2} m");
        // 横に並んだとき、2 人の間は体 1 つ分より空いている。
        let passed = (0..200)
            .map(|n| back + f64::from(n) / 100.0)
            .find(|t| hips("white:9", *t)[0] > hips("black:5", *t)[0])
            .unwrap();
        assert!(passed < mark(&play, "shot.takeoff"));
        let gap = shown * (hips("black:5", passed)[1] - hips("white:9", passed)[1]);
        assert!(gap > 0.4, "並んだときの間が {gap:.2} m");
    }
}

/// 足の運びが変わっても、ほかの動きとつながっても、腰は飛んだり、床まで落ちたりしない。
#[test]
fn the_pushed_hips_join_what_comes_next() {
    let react = r#"{"id": "gk", "type": "react", "by": "black:1", "start": {"sees": "feint.show", "after": 0.20}}"#;
    let feint = r#"{"id": "feint", "type": "feint", "by": "white:9", "show": 0.94, "cut": 1.24}"#;
    let add = |action: &str| format!("\"actions\": [\n    {action},");
    let actions = "\"actions\": [";
    for (why, name, who, changes, fastest) in [
        (
            "止まり切る前に、次を見て動き出す",
            "in-feint",
            "black:5",
            vec![
                ("back.start+0.38", "back.start+0.45".to_owned()),
                ("back.start+0.36", "back.start+0.43".to_owned()),
            ],
            2.5,
        ),
        (
            "見せてから、床から打つ",
            "step-shot",
            "white:9",
            vec![(actions, add(feint))],
            6.5,
        ),
        (
            "キーパーが見て動き、止めに出る",
            "in-feint",
            "black:1",
            vec![(actions, add(react))],
            2.5,
        ),
        (
            "切り返す足が遠い",
            "in-feint",
            "white:9",
            vec![("[29.29, 14.43]", "[29.29, 14.73]".to_owned())],
            5.0,
        ),
        (
            "切り返す足が着いてから、前の足が離れる",
            "in-feint",
            "white:9",
            vec![("feint.show+0.20", "feint.cut+0.08".to_owned())],
            5.0,
        ),
    ] {
        let (mut text, _) = written(name);
        for (from, to) in changes {
            assert!(text.contains(from), "{why}");
            text = text.replace(from, &to);
        }
        let play = play::parse(&text).unwrap();
        let motion = Motion::new(&play);
        let hips = |n: u32| motion.at(f64::from(n) / 50.0).people[&who.parse().unwrap()].hips;
        for n in 0..(50.0 * play.duration) as u32 {
            let (a, b) = (hips(n), hips(n + 1));
            let speed = (b[0] - a[0]).hypot(b[1] - a[1]) * 50.0;
            let t = f64::from(n) / 50.0;
            assert!(speed < fastest, "{why}: {t:.2} 秒に {speed:.1} m/秒");
            assert!(a[2] > 0.55, "{why}: {t:.2} 秒に腰が {:.2} m", a[2]);
        }
    }
}

/// 止まって待っていた人は、見て足を上げるまで、その場にいる。
#[test]
fn a_waiting_defender_stays_until_the_cue() {
    let (text, _) = written("in-feint");
    let (from, to) = (r#""black:5": {"#, r#""black:1": {"#);
    let (head, rest) = text.split_once(from).unwrap();
    let (_, tail) = rest.split_once(to).unwrap();
    let waits = r#""height": 1.92, "feet": [
        {"foot": "left", "toe": [30.65, 13.30], "down": 0.00, "up": 1.95},
        {"foot": "right", "toe": [30.65, 13.90], "down": 0.00, "up": 0.20},
        {"foot": "right", "toe": [30.55, 14.30], "down": 0.40, "up": "back.start"},
        {"foot": "right", "toe": [30.90, 13.90], "down": 1.85, "up": 2.20},
        {"foot": "left", "toe": [31.15, 13.15], "down": 2.15, "up": 3.70},
        {"foot": "right", "toe": [31.30, 13.70], "down": 2.45, "up": 3.70}
      ], "facing": [{"at": 0.00, "deg": 180}]},"#;
    let text = format!("{head}{from}{waits}{to}{tail}");
    let bite = r#"{"id": "bite", "type": "react", "by": "black:5", "start": {"sees": "feint.show", "after": 0.20}},"#;
    assert!(text.contains(bite));
    let play = play::parse(&text.replace(bite, "")).unwrap();
    let motion = Motion::new(&play);
    let hips = |t: f64| motion.at(t).people[&"black:5".parse().unwrap()].hips;
    let cue = mark(&play, "back.start");
    let early = distance(hips(0.6), hips(cue));
    assert!(early < 0.03, "見る前に {early:.2} m 動いた");
    assert!(hips(2.6)[1] < hips(cue)[1] - 0.2);
}

/// 見せた後の傾きが、投げる動きに割り込まない。
#[test]
fn a_feint_leaves_the_throw_alone() {
    let (text, plain) = written("step-shot");
    let feint = r#"{"id": "feint", "type": "feint", "by": "white:9", "show": 0.94, "cut": 1.24}"#;
    let actions = "\"actions\": [";
    let text = text.replace(actions, &format!("{actions}{feint},"));
    let shown = play::parse(&text).unwrap();
    let trunk = |play: &Play, t: f64| {
        let j = Motion::new(play).at(t).people[&"white:9".parse().unwrap()].clone();
        std::array::from_fn(|i| j.neck[i] - j.hips[i])
    };
    for t in [1.3, 1.4, 1.6, 2.0] {
        let apart = distance(trunk(&plain, t), trunk(&shown, t));
        assert!(apart < 0.03, "{t:.1} 秒に {apart:.2} m");
    }
}

#[test]
fn a_feint_turns_on_a_landing_foot() {
    let (text, _) = written("in-feint");
    let cut = r#""cut": "feint.show+0.42""#;
    assert!(text.contains(cut));
    // 足の時刻は cut から書いてあるので、足のほうを先に止めておく。
    let fixed = text.replace(
        r#""down": "feint.cut", "up": "feint.cut+0.26""#,
        r#""down": 1.37, "up": 1.63"#,
    );
    for (to, why) in [
        (r#""cut": "feint.show+0.40""#, "足が着く時刻"),
        (r#""cut": "feint.show-0.10""#, "show の後"),
    ] {
        let e = play::parse(&fixed.replace(cut, to)).unwrap_err();
        assert!(e.contains(why), "{to}: {e}");
    }
}

/// 沈む → 腕を上げながら押し出す → 離れる → 伸び切る → 膝を曲げて着地。角度はバレーボールの実測。
#[test]
fn the_block_goes_up_like_the_measured_one() {
    let (_, play) = jump_shot();
    let motion = Motion::new(&play);
    // 腕を上げ始める時刻を 0 とする。
    let raise = play.marks.iter().find(|m| m.0 == "block.raise").unwrap().1;
    let at = |t: f64| motion.at(raise + t).people[&"black:5".parse().unwrap()].clone();
    let knees = |t: f64| {
        let j = at(t);
        (0..2)
            .map(|i| bend(j.hip[i], j.knee[i], j.ankle[i]))
            .sum::<f64>()
            / 2.0
    };
    let deepest = |from: i32, to: i32| {
        (from..=to)
            .map(|n| f64::from(n) / 100.0)
            .max_by(|a, b| knees(*a).total_cmp(&knees(*b)))
            .unwrap()
    };
    let (crouch, landed) = (deepest(-30, 20), deepest(60, 100));
    assert!((crouch + 0.01).abs() < 0.03, "一番沈むのが {crouch:.2} 秒");
    assert!(
        (knees(crouch) - 81.0).abs() < 8.0,
        "沈んだ膝が {:.0} 度",
        knees(crouch)
    );
    assert!(
        (knees(landed) - 62.0).abs() < 6.0,
        "着地の膝が {:.0} 度",
        knees(landed)
    );

    let hand = |t: f64| at(t).hand[0][2] - at(t).hips[2];
    let top = (-20..=40)
        .map(|n| f64::from(n) / 100.0)
        .find(|t| hand(*t) > 0.98 * hand(0.41))
        .unwrap();
    assert!(
        (0.17..=0.28).contains(&top),
        "手が上がり切るのが {top:.2} 秒"
    );
    let j = at(0.41);
    let up = 180.0 - bend(j.hips, j.neck, add(j.neck, j.shoulder[1], j.elbow[1]));
    assert!((up - 151.0).abs() < 6.0, "上腕が {up:.0} 度");
}

/// b から c への向きを、a から出した点。
fn add(a: Point3, b: Point3, c: Point3) -> Point3 {
    std::array::from_fn(|i| a[i] + c[i] - b[i])
}

/// キーパーは、投げ始めを見て動く。投げ始める前に待たれたら待ち、投げ始めてから放すのを遅らされたら、先に動く。
#[test]
fn the_goalkeeper_moves_on_what_was_seen() {
    let (text, play) = jump_shot();
    let early = |play: &Play| mark(play, "shot.release") - mark(play, "save.start");
    assert!((early(&play) - 0.19).abs() < 1e-9);

    let throws = |to: &str| {
        let from = "\"swing\": 2.37, \"release\": 2.51";
        assert!(text.contains(from));
        play::parse(&text.replace(from, to)).unwrap()
    };
    let waits = throws("\"swing\": 2.47, \"release\": 2.61");
    assert!((early(&waits) - 0.19).abs() < 1e-9);

    let holds = throws("\"open\": 2.11, \"swing\": 2.47, \"release\": 2.61");
    assert!((mark(&holds, "save.start") - mark(&play, "save.start")).abs() < 1e-9);
    assert!((early(&holds) - 0.29).abs() < 1e-9);
    for play in [&waits, &holds] {
        check_places(play);
        check_bones(play);
        check_speed(play);
    }
}

/// 放すまで腰はほとんど動かず、手が足より先に出て、手が届くときに腕が伸び、足が着くまでに腰がその方へ移る。
#[test]
fn the_goalkeeper_reaches_before_stepping() {
    let (_, play) = jump_shot();
    let motion = Motion::new(&play);
    let at = |t: f64| motion.at(2.51 + t).people[&"black:1".parse().unwrap()].clone();
    let ready = at(-0.5);
    let moved = |t: f64| {
        let j = at(t);
        (j.hips[0] - ready.hips[0]).hypot(j.hips[1] - ready.hips[1])
    };
    assert!(moved(-0.19) < 0.002);
    assert!(
        (moved(0.0) - 0.02).abs() < 0.02,
        "放すときに {:.3} m",
        moved(0.0)
    );
    assert!(moved(0.40) > 0.2, "足が着くときに {:.3} m", moved(0.40));
    let up = ready.hand[1][2] - ready.hips[2];
    assert!((0.2..0.45).contains(&up), "手が腰から {up:.2} m");

    let first = |go: &dyn Fn(f64) -> f64| {
        (-30..=30)
            .map(|n| f64::from(n) / 100.0)
            .find(|t| go(*t) > 0.05)
            .unwrap()
    };
    let foot = first(&|t| distance(at(t).ankle[1], ready.ankle[1]));
    let hand = first(&|t| {
        let j = at(t);
        distance(
            add(j.hand[1], j.shoulder[1], ready.shoulder[1]),
            ready.hand[1],
        )
    });
    assert!(hand < foot, "足が {foot:.2} 秒、手が {hand:.2} 秒");
    let j = at(0.30);
    let elbow = bend(j.shoulder[1], j.elbow[1], j.hand[1]);
    assert!(elbow < 35.0, "伸び切った肘が {elbow:.0} 度");
}

/// パスは、出した人の手から、受ける人の手まで切れずに飛ぶ。
#[test]
fn a_pass_goes_from_hand_to_hand() {
    let (_, play) = pass_and_shot();
    let motion = Motion::new(&play);
    let mark = |name: &str| play.marks.iter().find(|m| m.0 == name).unwrap().1;
    let (release, caught) = (mark("pass.release"), mark("shot_catch.at"));
    let hand = |t: f64, who: &str| {
        let f = motion.at(t);
        let hands = f.people[&who.parse().unwrap()].hand;
        hands
            .iter()
            .map(|h| distance(*h, f.ball.unwrap()))
            .fold(f64::MAX, f64::min)
    };
    assert!(hand(release - 0.01, "white:5") < 1e-6);
    assert!(hand(release, "white:5") < 0.01);
    assert!(hand(caught - 1e-4, "white:9") < 0.03);
    assert!(hand(caught + 0.3, "white:9") < 1e-6);
    let ball = |t: f64| motion.at(t).ball.unwrap();
    let speed = distance(ball(release), ball(caught)) / (caught - release);
    assert!((9.0..15.0).contains(&speed), "{speed:.1} m/秒");
}

/// 体の動きは投げ方だけで決まり、パスかシュートかでは変わらない。
#[test]
fn the_aim_does_not_change_the_body() {
    let (text, pass) = pass_and_shot();
    let aim = r#""by": "white:5", "to": "white:9""#;
    let turn = r#""turn": 0.6"#;
    assert!(text.contains(aim) && text.contains(turn));
    let caught = r#""at": "pass.release+0.50"},"#;
    let written = r#""at": "pass.release+0.50", "point": [28.62, 11.65, 1.60]},"#;
    assert!(text.contains(caught));
    let shot = text
        .replace(aim, r#""by": "white:5", "to": "goal""#)
        .replace(caught, written);
    let shot = play::parse(&shot).unwrap();
    let wide = play::parse(&text.replace(turn, r#""turn": 1.0"#)).unwrap();
    let hips = |play: &Play| Motion::new(play).at(1.70).people[&"white:5".parse().unwrap()].hip;
    assert_eq!(hips(&pass), hips(&shot));
    assert!(distance(hips(&pass)[0], hips(&wide)[0]) > 0.01);
}

#[test]
fn a_throw_says_what_it_is_for() {
    let (text, _) = pass_and_shot();
    let pass = r#""by": "white:5", "to": "white:9""#;
    for (from, to, why) in [
        (pass, r#""by": "white:5""#, "to"),
        (pass, r#""by": "white:5", "to": "gaol""#, "goal"),
        (pass, r#""by": "white:5", "to": "white:5""#, "ほかの味方"),
        (pass, r#""by": "white:5", "to": "black:1""#, "ほかの味方"),
        (
            pass,
            r#""by": "white:5", "to": "white:3""#,
            "people にありません",
        ),
    ] {
        assert!(text.contains(from), "{from}");
        let e = play::parse(&text.replace(from, to)).unwrap_err();
        assert!(e.contains(why), "{to}: {e}");
    }
}

/// 同じ人が何度でも投げられる。ただし、次の腕を引き始めるのは、前のボールを放した後。
#[test]
fn one_person_can_throw_twice() {
    let (text, _) = pass_and_shot();
    let shot = r#""by": "white:9", "to": "goal""#;
    assert!(text.contains(shot));
    let again = |draw: f64| {
        let next = format!(
            r#""by": "white:5", "to": "white:9", "aim": [28.62, 11.65, 1.60],
            "draw": {draw}, "swing": 2.90, "release": 3.10, "draw_path": "straight",
            "release_pose": {{"arm_up": 25, "trunk_forward": 18, "trunk_side": 8}}}},
            {{"id": "last", "type": "throw", {shot}"#
        );
        let text = text.replace("shot.", "last.");
        play::parse(&text.replace(shot, &next))
    };
    let play = again(2.60).unwrap();
    let motion = Motion::new(&play);
    let by_five =
        |a: &&play::Action| matches!(&a.kind, Kind::Throw(s) if s.by == "white:5".parse().unwrap());
    let releases: Vec<f64> = play
        .actions
        .iter()
        .filter(by_five)
        .map(|a| match &a.kind {
            Kind::Throw(s) => s.release,
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(releases, [1.90, 3.10]);
    for t in releases {
        let j = &motion.at(t).people[&"white:5".parse().unwrap()];
        assert!(j.hand[1][2] > j.neck[2], "{t} 秒に腕が上がっていない");
    }
    let e = again(1.80).unwrap_err();
    assert!(e.contains("放した後"), "{e}");
}

/// 投げる人の、時刻 `t` の胸の向き（度）。
fn chest(play: &Play, who: &str, t: f64) -> f64 {
    let s = Motion::new(play).at(t).people[&who.parse().unwrap()].shoulder;
    (s[0][1] - s[1][1]).atan2(s[0][0] - s[1][0]).to_degrees() - 90.0
}

/// 角度の差（−180〜180 度）。
fn turned(from: f64, to: f64) -> f64 {
    (to - from + 540.0).rem_euclid(360.0) - 180.0
}

/// 胸は狙いに付いて回り、`turn` の分だけ開いて行き過ぎる。
#[test]
fn the_chest_follows_the_aim_and_the_turn() {
    let (text, play) = pass_and_shot();
    let aim = r#""aim": [28.62, 11.65, 1.60]"#;
    let turn = r#""turn": 0.6"#;
    assert!(text.contains(aim) && text.contains(turn));
    let who = "white:5";
    // 前の足のつま先 [29.70, 5.95] から見て、真左（90 度）を狙う。
    let left = text.replace(aim, r#""aim": [29.70, 11.65, 1.60]"#);
    let still = left.replace(turn, r#""turn": 0"#);
    let (left, still) = (play::parse(&left).unwrap(), play::parse(&still).unwrap());
    let release = 1.90;
    assert!(turned(90.0, chest(&still, who, release)).abs() < 0.5);
    let past = turned(90.0, chest(&left, who, release));
    assert!((past - 27.0 * 0.6).abs() < 0.5, "{past:.1} 度行き過ぎ");
    // 振り出しの前は、投げる手の側へ開いている。
    let open = turned(90.0, chest(&left, who, 1.62));
    assert!((open + 84.0 * 0.6).abs() < 2.0, "{open:.1} 度");
    let moved = turned(chest(&play, who, release), chest(&left, who, release));
    assert!((moved + 10.7).abs() < 0.5, "{moved:.1} 度");
}

/// 左手で投げる人は、逆へ開く。
#[test]
fn a_left_hander_opens_the_other_way() {
    let (text, right) = jump_shot();
    let hand = r#""throwing_hand": "right""#;
    assert!(text.contains(hand));
    let left = play::parse(&text.replace(hand, r#""throwing_hand": "left""#)).unwrap();
    let aim = right
        .actions
        .iter()
        .find_map(|a| match &a.kind {
            Kind::Throw(s) => Some(s.aim_deg),
            _ => None,
        })
        .unwrap();
    for t in [2.51 - 0.20, 2.51] {
        let (r, l) = (chest(&right, "white:9", t), chest(&left, "white:9", t));
        let (r, l) = (turned(aim, r), turned(aim, l));
        assert!(
            r.abs() > 25.0 && (r + l).abs() < 0.5,
            "{r:.1} 度と {l:.1} 度"
        );
    }
}

/// 結果の所は、狙いどおりなら省ける。それたときは書け、体は狙った方を向いたまま。
#[test]
fn the_ball_goes_where_it_was_aimed_unless_written() {
    let (text, play) = jump_shot();
    let goal = r#""at": 2.85"#;
    assert!(text.contains(goal));
    let off = r#""at": 2.85, "point": [40.00, 11.00, 1.50]"#;
    let off = play::parse(&text.replace(goal, off)).unwrap();
    let ball = |p: &Play| Motion::new(p).at(2.85).ball.unwrap();
    assert!(distance(ball(&play), [40.0, 9.0, 0.5]) < 1e-6);
    assert!(distance(ball(&off), [40.0, 11.0, 1.5]) < 1e-6);
    let who = "white:9";
    assert_eq!(chest(&play, who, 2.51), chest(&off, who, 2.51));

    let (pass, _) = pass_and_shot();
    for (text, from, to, why) in [
        // 投げた人がプレーにいない。
        (
            &text,
            r#", "point": [27.75, 14.35, 1.25]"#,
            "",
            "catch: point",
        ),
        // 狙った相手ではない人が受けた。
        (
            &pass,
            r#""by": "white:9", "at": "pass.release+0.50""#,
            r#""by": "black:1", "at": "pass.release+0.50""#,
            "shot_catch: point",
        ),
        (&text, r#", "aim": [40.00, 9.00, 0.50]"#, "", "aim"),
        (
            &text,
            r#"{"at": "shot.landing", "deg": -12}"#,
            r#"{"at": "shot.release", "deg": -12}"#,
            "facing に書けません",
        ),
    ] {
        assert!(text.contains(from), "{from}");
        let e = play::parse(&text.replace(from, to)).unwrap_err();
        assert!(e.contains(why), "{to}: {e}");
    }
}

#[test]
fn bones_keep_their_length() {
    shots().iter().for_each(check_bones);
    feints().iter().for_each(|(play, _)| check_bones(play));
    check_bones(&pass_and_shot().1);
}

fn check_bones(play: &Play) {
    let motion = Motion::new(play);
    for n in 0..=(play.duration * 100.0) as u32 {
        let frame = motion.at(f64::from(n) / 100.0);
        for (who, j) in &frame.people {
            let h = play.people[who].height;
            for i in 0..2 {
                for (name, long, bone) in [
                    ("すね", distance(j.knee[i], j.ankle[i]), 0.246 * h),
                    ("前腕", distance(j.elbow[i], j.hand[i]), 0.216 * h),
                ] {
                    let off = (long - bone).abs();
                    assert!(
                        off < 0.03,
                        "{who} の{name}が {:.2} 秒に {off:.3} m ずれる",
                        frame.at
                    );
                }
            }
        }
    }
}

#[test]
fn nothing_jumps_or_sinks() {
    shots().iter().for_each(check_speed);
    feints().iter().for_each(|(play, _)| check_speed(play));
    check_speed(&pass_and_shot().1);
}

fn check_speed(play: &Play) {
    let motion = Motion::new(play);
    let frames: Vec<_> = (0..=(play.duration * 200.0) as u32)
        .map(|n| motion.at(f64::from(n) / 200.0))
        .collect();
    for w in frames.windows(2) {
        for (who, j) in &w[1].people {
            let before = &w[0].people[who];
            for (name, a, b, fastest) in [
                ("head", &[before.head][..], &[j.head][..], 10.0),
                ("hand", &before.hand, &j.hand, 30.0),
                ("ankle", &before.ankle, &j.ankle, 16.0),
            ] {
                for (a, b) in a.iter().zip(b) {
                    let speed = distance(*a, *b) * 200.0;
                    assert!(
                        speed < fastest,
                        "{who} の {name} が {:.2} 秒に {speed:.1} m/秒",
                        w[1].at
                    );
                    assert!(b[2] > 0.0, "{who} の {name} が {:.2} 秒に床の下", w[1].at);
                }
            }
            for toe in j.toe {
                assert!(toe[2] > -0.01, "{who} のつま先が {:.2} 秒に床の下", w[1].at);
            }
        }
    }
}

/// 図のキーパーと、手書きの 3 本のキーパーが、同じ時刻で動く。
#[test]
fn written_saves_move_like_the_ones_on_the_floor() {
    for (text, play) in [jump_shot(), step_shot(), pass_and_shot()] {
        let mark = |name: &str| play.marks.iter().find(|m| m.0 == name).unwrap().1;
        let start = mark("save.start");
        assert!((start - Cue::Open.start(mark("shot.release"), 0.0)).abs() < 1e-9);
        assert!((mark("save.reach") - start - saving::REACH).abs() < 1e-9);
        let save = play.actions.iter().find_map(|a| match a.kind {
            Kind::Save {
                by, reach_point, ..
            } => Some((by, reach_point)),
            _ => None,
        });
        let (by, reach) = save.unwrap();
        let form = Form::of(reach);
        for after in form.feet.iter().flat_map(|f| [f.up, f.down]) {
            assert!(text.contains(&format!("save.start+{after}\"")), "{after}");
        }
        let motion = Motion::new(&play);
        let hips = |after: f64| motion.at(start + after).people[&by].hips;
        let gone = |after: f64| {
            distance(
                [hips(after)[0], hips(after)[1], 0.0],
                [hips(0.0)[0], hips(0.0)[1], 0.0],
            )
        };
        let long = gone(form.feet[0].down);
        assert!((long - form.shift[1]).abs() < 0.03, "腰が {long:.2} m");
    }
}

/// 図の跳ぶ守りと、手書きの跳ぶ守りが、同じ時刻で動く。床を離れるのは、打つ人の 0.18 秒後（実測の真ん中）。
#[test]
fn a_written_block_moves_like_the_one_on_the_floor() {
    let (text, play) = jump_shot();
    let mark = |name: &str| play.marks.iter().find(|m| m.0 == name).unwrap().1;
    let raise = mark("block.raise");
    assert!((raise - mark("shot.plant") - blocking::AFTER).abs() < 1e-9);
    let late = raise + blocking::TAKEOFF - mark("shot.takeoff");
    assert!((late - 0.18).abs() < 0.01, "{late:.2} 秒");
    for after in [blocking::TAKEOFF, blocking::landing(), blocking::LOWER] {
        assert!(text.contains(&format!("block.raise+{after:.2}")), "{after}");
    }
}

/// 踏み出した足が手より先に着いても、手が伸び切るのは `reach`。
#[test]
fn an_early_step_does_not_hurry_the_hand() {
    let (text, _) = jump_shot();
    let early = text
        .replace(r#""up": "save.start+0.34""#, r#""up": "save.start+0.1""#)
        .replace(
            r#""down": "save.start+0.59""#,
            r#""down": "save.start+0.25""#,
        );
    let gap = |text: &str| {
        let play = play::parse(text).unwrap();
        let save = play.actions.iter().find_map(|a| match a.kind {
            Kind::Save {
                by,
                reach,
                reach_point,
                ..
            } => Some((by, reach, reach_point)),
            _ => None,
        });
        let (by, reach, point) = save.unwrap();
        let hands = Motion::new(&play).at(reach - 0.15).people[&by].hand;
        hands
            .map(|h| distance(h, point))
            .into_iter()
            .fold(f64::MAX, f64::min)
    };
    assert!(early != text);
    assert!(
        gap(&early) > 0.5 * gap(&text),
        "{:.2} と {:.2} m",
        gap(&early),
        gap(&text)
    );
}

/// 前へ動きながら止めに行く勢いは、踏み出した足が着くまで落ちず、次の足が着くまでに無くなる。
#[test]
fn the_run_goes_on_until_the_foot_lands() {
    for form in [&saving::STEPS, &saving::SLIDES] {
        let glide = form.glide(1.5);
        let speed = |t: f64| glide * form.gliding(t);
        let [lands, stops] = [0, 1].map(|i| form.feet[i].down);
        assert!((speed(0.0) - 1.5).abs() < 1e-9 && (speed(lands) - 1.5).abs() < 1e-9);
        assert!(speed(stops).abs() < 1e-9 && (form.glided(stops) - 1.0).abs() < 1e-9);
        assert!(form.glided(0.0).abs() < 1e-9);
        for t in (1..100).map(|n| f64::from(n) / 100.0) {
            let moved = glide * (form.glided(t + 1e-4) - form.glided(t - 1e-4)) / 2e-4;
            assert!((moved - speed(t)).abs() < 1e-2, "{t}: {moved:.3} m/秒");
        }
    }
}

/// 滑り込むキーパーは、腰から離れすぎた足だけを引き寄せる。近い球では腰が動かないので、足も動かない。
#[test]
fn only_a_foot_left_behind_is_drawn_in() {
    let drawn = |aside: f64, glide: f64| {
        let dive = Dive {
            glide,
            from: [0.0, 0.0],
            deg: 0.0,
            reach: [0.0, aside, 0.4],
        };
        let stood = [play::FOOT_LENGTH / 2.0, -saving::STANCE];
        let far = dive.feet().filter(|(side, _)| *side != dive.side());
        let ([x, y], _) = far.fold((stood, 0.0), |was, (_, fall)| {
            dive.lands(fall.to, was).unwrap()
        });
        [x - stood[0], y - stood[1]]
    };
    for drifting in [0.0, 0.01] {
        assert_eq!(drawn(0.5, drifting), [0.0; 2]);
    }
    assert!((drawn(0.5, 0.4)[0] - 0.4).abs() < 1e-9);
    let [_, y] = drawn(1.5, 0.0);
    assert!((y - 0.22).abs() < 0.01, "{y:.3} m");
}

/// 同じ所へ手を出しても、近くから上の隅へ打たれると、手が着く前に入る。
#[test]
fn a_close_shot_beats_the_same_hand() {
    let stopped = |far: f64, aim: Point3| {
        let hand = [far, 10.0, 2.5];
        let time = distance(hand, aim) / 23.0;
        let start = Cue::Open.start(0.0, 0.0);
        let ball = |t: f64| -> Point3 {
            let s = (t + start) / time;
            std::array::from_fn(|i| hand[i] + s * (aim[i] - hand[i]))
        };
        // キーパーの真横を通る所。
        let reach = ball((far - 0.7) / far * time - start);
        let dive = Dive {
            glide: 0.0,
            from: [0.7, 10.0],
            deg: 0.0,
            reach,
        };
        dive.touch(ball, -start, time - start).is_some()
    };
    let (high, low) = ([0.0, 11.0, 1.6], [0.0, 11.0, 0.5]);
    assert_eq!([4.5, 8.0].map(|far| stopped(far, high)), [false, true]);
    assert_eq!([4.5, 8.0].map(|far| stopped(far, low)), [true, true]);
    // 柱とバーのすぐ内側には、遠くからでも届かない。
    assert!(!stopped(8.0, [0.0, 11.4, 1.85]));
}
