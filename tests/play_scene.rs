//! プレーから場面を取り出して、そのまま裁けることを確かめる。

use handball4agents::play::{self, Play, Side};
use handball4agents::play_scene::{self, Judged};
use handball4agents::pose::{Motion, heels};
use handball4agents::ruling::{Outcome, Ruling, Throw};
use handball4agents::saving;
use handball4agents::scene::{Event, Feet, Scene, Team};
use serde_json::{Value, json};
use std::path::Path;

/// ジャンプシュートの、書いてある所を順に置き換えたもの。
fn shot(changes: &[(&str, &str)]) -> Play {
    changed("jump-shot", changes)
}

/// ステップシュートの、書いてある所を順に置き換えたもの。
fn step_shot(changes: &[(&str, &str)]) -> Play {
    changed("step-shot", changes)
}

fn changed(name: &str, changes: &[(&str, &str)]) -> Play {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("plays/{name}.json"));
    let mut text = std::fs::read_to_string(path).unwrap();
    for (from, to) in changes {
        assert_eq!(text.matches(from).count(), 1, "{from}");
        text = text.replace(from, to);
    }
    play::parse(&text).unwrap()
}

fn rulings(judged: &Judged) -> &[Ruling] {
    match &judged.outcome {
        Outcome::Decided { rulings, .. } => rulings,
        Outcome::NeedsJudgment { question, .. } => panic!("問いが出た: {question:?}"),
    }
}

/// 判定が 1 つだけ出て、それが最後に渡した出来事のもの。
fn only_ruling(judged: &Judged) -> &Ruling {
    let [ruling] = rulings(judged) else {
        panic!("{:?}", rulings(judged))
    };
    assert_eq!(ruling.event, judged.events.last().unwrap().key);
    ruling
}

/// 助走の前に 1 歩足し、そこで受ける。
const ONE_MORE_STEP: [(&str, &str); 2] = [
    (
        r#"{"foot": "right", "toe": [27.55, 14.50], "down": 0.78, "up": 1.02},"#,
        r#"{"foot": "left", "toe": [26.30, 14.70], "down": 0.42, "up": 0.66},
           {"foot": "right", "toe": [27.55, 14.50], "down": 0.78, "up": 1.02},"#,
    ),
    (r#""at": 0.85"#, r#""at": 0.50"#),
];

#[test]
fn the_written_shot_is_a_goal() {
    let judged = play_scene::judge(&shot(&[])).unwrap();
    let ruling = only_ruling(&judged);
    assert_eq!(ruling.goal, Some(Team::White));
    assert!(ruling.articles.contains(&"9:1"));
    assert_eq!(judged.events.last().unwrap().at, 2.85);
}

/// 審判は、選手より後まで立っていても、取り出す場面を変えない。
#[test]
fn referees_are_not_judged() {
    let referee = r#""referees": [{"height": 1.8, "facing": [{"at": 0.0, "deg": 0.0}],
        "feet": [{"foot": "left", "toe": [30.0, 5.0], "down": 0.0, "up": 9.0}]}], "actions": ["#;
    let with = shot(&[(r#""actions": ["#, referee)]);
    assert_eq!(with.referees.len(), 1);
    let [with, without] = [with, shot(&[])].map(|play| play_scene::judge(&play).unwrap());
    let events = |judged: &Judged| {
        let events = judged.events.iter();
        let events = events.map(|e| format!("{} {} {:?}", e.key, e.at, e.event));
        events.collect::<Vec<_>>()
    };
    assert_eq!(events(&with), events(&without));
}

/// 4 歩になったプレーと、「相手がすぐにボールを得たか」への答え。
fn four_steps() -> Play {
    keeps_ball(shot(&ONE_MORE_STEP))
}

/// 「相手がすぐにボールを得たか」に、いいえと答える。
fn keeps_ball(mut play: Play) -> Play {
    let judged = play_scene::judge(&play).unwrap();
    let Outcome::NeedsJudgment { question, .. } = judged.outcome else {
        panic!("{:?}", judged.outcome)
    };
    assert!(question.key.ends_with(".loses_ball"), "{question:?}");
    play.judgments.insert(question.key, false.into());
    play
}

#[test]
fn one_more_step_is_too_many() {
    let judged = play_scene::judge(&four_steps()).unwrap();
    let ruling = only_ruling(&judged);
    assert!(ruling.articles.contains(&"7:3"), "{ruling:?}");
    assert_eq!(ruling.restart.as_ref().unwrap().throw, Throw::FreeThrow);
    assert_eq!(judged.events.last().unwrap().at, 1.84);
}

#[test]
fn taking_off_on_the_line_is_entering() {
    // つま先だけがラインにかかる。
    let judged = play_scene::judge(&shot(&[("[31.70, 13.20]", "[34.30, 13.20]")])).unwrap();
    let ruling = only_ruling(&judged);
    assert!(ruling.articles.contains(&"6:2"), "{ruling:?}");
    assert_eq!(
        ruling.restart.as_ref().unwrap().throw,
        Throw::GoalkeeperThrow
    );
    assert_eq!(judged.events.last().unwrap().at, 1.84);
}

#[test]
fn the_written_step_shot_is_a_goal() {
    let judged = play_scene::judge(&step_shot(&[])).unwrap();
    let ruling = only_ruling(&judged);
    assert_eq!(ruling.goal, Some(Team::White));
    assert!(ruling.articles.contains(&"9:1"));
    assert_eq!(judged.events.last().unwrap().at, 2.41);
}

#[test]
fn a_step_shot_with_one_more_step_is_too_many() {
    let first = r#"{"foot": "right", "toe": [27.25, 12.12], "down": 0.88, "up": 1.12},"#;
    let more =
        format!(r#"{{"foot": "left", "toe": [26.10, 12.40], "down": 0.52, "up": 0.76}}, {first}"#);
    let play = step_shot(&[(first, &more), (r#""at": 0.95"#, r#""at": 0.60"#)]);
    let judged = play_scene::judge(&keeps_ball(play)).unwrap();
    let ruling = only_ruling(&judged);
    assert!(ruling.articles.contains(&"7:3"), "{ruling:?}");
    assert_eq!(ruling.restart.as_ref().unwrap().throw, Throw::FreeThrow);
    assert_eq!(judged.events.last().unwrap().at, 1.79);
}

/// 切り返しの足も 1 歩に数える。受けるのが 1 歩早いだけで、4 歩になる。
#[test]
fn a_feint_fits_in_three_steps() {
    for name in ["in-feint", "out-feint"] {
        let judged = play_scene::judge(&changed(name, &[])).unwrap();
        let ruling = only_ruling(&judged);
        assert_eq!(ruling.goal, Some(Team::White), "{name}");
        assert!(ruling.articles.contains(&"9:1"), "{name}");

        let early = changed(name, &[(r#""at": 0.88"#, r#""at": 0.50"#)]);
        let judged = play_scene::judge(&keeps_ball(early)).unwrap();
        let ruling = only_ruling(&judged);
        assert!(ruling.articles.contains(&"7:3"), "{name}: {ruling:?}");
    }
}

#[test]
fn a_step_shot_from_the_line_is_entering() {
    // 前の足のつま先だけがラインにかかる。
    let judged = play_scene::judge(&step_shot(&[("[30.60, 11.60]", "[34.10, 11.60]")])).unwrap();
    let ruling = only_ruling(&judged);
    assert!(ruling.articles.contains(&"6:2"), "{ruling:?}");
    assert_eq!(
        ruling.restart.as_ref().unwrap().throw,
        Throw::GoalkeeperThrow
    );
    assert_eq!(judged.events.last().unwrap().at, 1.79);
}

/// ユーゴの最後のパスからシュートまでの、書いてある所を順に置き換えたもの。
fn yugo(changes: &[(&str, &str)]) -> Play {
    changed("yugo-pass-shot", changes)
}

#[test]
fn the_written_pass_and_shot_is_a_goal() {
    let judged = play_scene::judge(&yugo(&[])).unwrap();
    assert_eq!(only_ruling(&judged).goal, Some(Team::White));
    let thrown: Vec<_> = judged
        .events
        .iter()
        .filter_map(|e| match e.event {
            Event::Pass { by } => Some(("pass", by.to_string(), e.at)),
            Event::Shot { by } => Some(("shot", by.to_string(), e.at)),
            _ => None,
        })
        .collect();
    let expected = [("pass", "white:5", 1.9), ("shot", "white:9", 3.83)];
    assert_eq!(thrown, expected.map(|(k, by, at)| (k, by.to_string(), at)));
}

/// 出す人は 3 歩ちょうどなので、床で受けると、宙で受けたときの着地が 1 歩になって 4 歩になる。
#[test]
fn the_passer_can_take_too_many_steps() {
    let play = yugo(&[(r#""at": 0.93"#, r#""at": 0.80"#)]);
    let judged = play_scene::judge(&keeps_ball(play)).unwrap();
    let ruling = only_ruling(&judged);
    assert!(ruling.articles.contains(&"7:3"), "{ruling:?}");
    assert_eq!(judged.events.last().unwrap().at, 1.69);
}

/// もらう人の歩数は、パスを受けてから数え直す。
#[test]
fn the_receiver_can_take_too_many_steps() {
    // 2 歩早く受ける。
    let play = yugo(&[(
        r#""by": "white:9", "at": "pass.release+0.50""#,
        r#""by": "white:9", "at": 2.00"#,
    )]);
    assert_eq!(
        only_ruling(&play_scene::judge(&play).unwrap()).goal,
        Some(Team::White),
        "宙で受けて 3 歩"
    );
    let play = yugo(&[(
        r#""by": "white:9", "at": "pass.release+0.50""#,
        r#""by": "white:9", "at": 1.95"#,
    )]);
    let judged = play_scene::judge(&keeps_ball(play)).unwrap();
    let ruling = only_ruling(&judged);
    assert!(ruling.articles.contains(&"7:3"), "{ruling:?}");
    assert_eq!(judged.events.last().unwrap().at, 3.16);
}

#[test]
fn landing_before_the_release_is_entering() {
    // キーパーは、放すのを見て動くので、着くのも遅くなる。
    let [first, second] = [0, 1].map(|i| {
        let lands = format!("\"down\": \"save.start+{}\"", saving::STEPS.feet[i].down);
        ["3.40", "4.00"].map(|up| format!("{lands}, \"up\": {up}"))
    });
    // ゴールエリアに下り、もう一度跳んでから放す。
    let judged = play_scene::judge(&shot(&[
        (
            r#""toe": [33.55, 12.50], "down": 2.75, "up": 3.02"#,
            r#""toe": [34.60, 12.00], "down": 2.65, "up": 2.75"#,
        ),
        (
            r#""swing": 2.37, "release": 2.51"#,
            r#""swing": 2.66, "release": 2.80"#,
        ),
        // 前の守りも、2 度目の踏み切りを見て跳ぶので、着地が遅くなる。
        (
            r#""toe": [33.65, 11.40], "down": "block.raise+0.61", "up": 3.40"#,
            r#""toe": [33.65, 11.40], "down": "block.raise+0.61", "up": 4.00"#,
        ),
        (
            r#""toe": [33.50, 12.00], "down": "block.raise+0.61", "up": 3.40"#,
            r#""toe": [33.50, 12.00], "down": "block.raise+0.61", "up": 4.00"#,
        ),
        (&first[0], &first[1]),
        (&second[0], &second[1]),
    ]))
    .unwrap();
    let ruling = only_ruling(&judged);
    assert!(ruling.articles.contains(&"6:2"), "{ruling:?}");
    assert_eq!(judged.events.last().unwrap().at, 2.65);
}

#[test]
fn a_later_release_is_still_a_goal() {
    let judged = play_scene::judge(&shot(&[(r#""release": 2.51"#, r#""release": 2.60"#)])).unwrap();
    assert_eq!(only_ruling(&judged).goal, Some(Team::White));
}

#[test]
fn nothing_after_the_stop_is_handed_over() {
    let play = four_steps();
    let all = play_scene::events(&play);
    let judged = play_scene::judge(&play).unwrap();
    assert!(judged.events.len() < all.len());
    let shoots = |events: &[play_scene::TimedEvent]| {
        events.iter().any(|e| matches!(e.event, Event::Shot { .. }))
    };
    assert!(shoots(&all) && !shoots(&judged.events));

    // 全部を渡すと、止まった後のシュートが成り立たない。
    let scene = Scene {
        state: play_scene::start(&play).unwrap(),
        events: all.into_iter().map(|e| e.event).collect(),
        judgments: play.judgments.clone(),
    };
    let e = handball4agents::judge(&scene).unwrap_err();
    assert!(e.contains("競技は止まっている"), "{e}");
}

/// 攻める味方がゴールエリアに入ると、得をしたかはデータから決まらない。
#[test]
fn a_question_is_answered_in_the_play() {
    let teammate = r#""people": {
    "white:4": {
      "height": 1.80,
      "feet": [
        {"foot": "left", "toe": [33.50, 9.00], "down": 0.00, "up": 1.00},
        {"foot": "right", "toe": [34.50, 9.00], "down": 1.00, "up": 3.40}
      ],
      "facing": [{"at": 0.00, "deg": 0}]
    },"#;
    let people = (r#""people": {"#, teammate);
    let judged = play_scene::judge(&shot(&[people])).unwrap();
    let Outcome::NeedsJudgment { question, .. } = &judged.outcome else {
        panic!("{:?}", judged.outcome)
    };
    let asked = judged.events.last().unwrap();
    assert_eq!(question.key, format!("{}.gains_advantage", asked.key));
    assert_eq!(asked.at, 1.0);

    let answer = format!(r#""format": 1, "judgments": {{"{}": false}}"#, question.key);
    let judged = play_scene::judge(&shot(&[people, (r#""format": 1"#, &answer)])).unwrap();
    assert_eq!(only_ruling(&judged).goal, Some(Team::White));
}

#[test]
fn feet_landing_together_are_one_step() {
    // 3 歩目を、両足をそろえて着く。
    let play = shot(&[(
        r#"{"foot": "left",  "toe": [31.70, 13.20], "down": 1.84, "up": 2.10},"#,
        r#"{"foot": "left",  "toe": [31.70, 13.20], "down": 1.84, "up": 2.10},
           {"foot": "right", "toe": [31.60, 12.80], "down": 1.84, "up": 2.10},"#,
    )]);
    let judged = play_scene::judge(&play).unwrap();
    let both = |e: &play_scene::TimedEvent| {
        matches!(
            e.event,
            Event::Land {
                by,
                feet: Feet::Both,
            } if by.team == Team::White
        )
    };
    assert_eq!(judged.events.iter().filter(|e| both(e)).count(), 1);
    assert_eq!(only_ruling(&judged).goal, Some(Team::White));
}

#[test]
fn a_foot_that_lands_at_the_catch_is_not_a_step() {
    let judged = play_scene::judge(&shot(&[(r#""at": 0.85"#, r#""at": 0.78"#)])).unwrap();
    assert_eq!(only_ruling(&judged).goal, Some(Team::White));
}

#[test]
fn positions_in_the_state_are_refused() {
    let play = shot(&[(
        r#""period": "second_half","#,
        r#""period": "second_half", "positions": {"players": {"white:9": [[1.0, 1.0]]}},"#,
    )]);
    assert!(play_scene::judge(&play).unwrap_err().contains("足から出す"));
}

/// 裁くときのかかとと、再生で床に下ろしたかかとが同じ所にある。
#[test]
fn heels_match_the_playback() {
    for play in [shot(&[]), step_shot(&[]), yugo(&[])] {
        check_heels(&play);
    }
}

fn check_heels(play: &Play) {
    let motion = Motion::new(play);
    for (who, body) in &play.people {
        for (c, [x, y]) in body.feet.iter().zip(heels(body)) {
            // かかとを上げている間はずれるので、一番近いときで比べる。
            let gap = (0..10)
                .map(|n| {
                    let t = c.down + (c.up - c.down) * f64::from(n) / 10.0;
                    let drawn = motion.at(t).people[who].heel[(c.foot == Side::Right) as usize];
                    (drawn[0] - x).hypot(drawn[1] - y)
                })
                .fold(f64::MAX, f64::min);
            assert!(gap < 0.001, "{who} {c:?}: {gap:.3} m");
        }
    }
}

const GOAL: &str = r#"{"id": "goal", "type": "ball_in_goal", "goal": "black", "at": 2.85}"#;

/// キーパーに当たって落ちたボールを、キーパーが拾えば、ゴールキーパースロー。外れても同じ。
#[test]
fn a_saved_or_missed_shot_is_a_goalkeeper_throw() {
    let saved = r#"{"id": "stop", "type": "touch", "by": "black:1", "at": 2.83, "point": [38.95, 11.58, 1.60]},
        {"id": "pick_up", "type": "catch", "by": "black:1", "at": 2.95, "point": [38.50, 11.50, 0.10]}"#;
    let missed = r#"{"id": "out", "type": "ball_out", "end": "black", "at": 2.85}"#;
    for end in [saved, missed] {
        let judged = play_scene::judge(&shot(&[(GOAL, end)])).unwrap();
        let ruling = only_ruling(&judged);
        assert_eq!(ruling.goal, None);
        assert!(ruling.articles.contains(&"12:1"), "{ruling:?}");
        let restart = ruling.restart.as_ref().unwrap();
        assert_eq!(
            (restart.throw, restart.team),
            (Throw::GoalkeeperThrow, Team::Black)
        );
    }
}

/// 守りのコートプレーヤーに当たって線を越えれば、打った側のスローイン。キーパーが自分のゴールエリアで収めれば、ゴールキーパースロー。
#[test]
fn a_blocked_shot_goes_on_by_the_rules() {
    let blocked = r#"{"id": "off", "type": "touch", "by": "black:5", "at": 2.60, "point": [33.3, 12.1, 2.6],
        "bounces": [{"at": 2.8, "point": [34.5, 15.5]}]}"#;
    let side = r#"{"id": "out", "type": "ball_out", "line": "side", "at": 3.0, "point": [35.5, 20.0, 0.5]}"#;
    let behind = r#"{"id": "out", "type": "ball_out", "end": "black", "at": 3.0, "point": [40.0, 17.0, 0.5]}"#;
    let kept =
        r#"{"id": "up", "type": "catch", "by": "black:1", "at": 2.95, "point": [38.5, 11.5, 0.1]}"#;
    for (then, article, throw, team) in [
        (side, "11:1", Throw::ThrowIn, Team::White),
        (behind, "11:1", Throw::ThrowIn, Team::White),
        (kept, "12:1", Throw::GoalkeeperThrow, Team::Black),
    ] {
        let play = shot(&[(GOAL, &format!("{blocked}, {then}"))]);
        let judged = play_scene::judge(&play).unwrap();
        let ruling = only_ruling(&judged);
        assert_eq!(ruling.goal, None);
        assert!(ruling.articles.contains(&article), "{ruling:?}");
        let restart = ruling.restart.as_ref().unwrap();
        assert_eq!((restart.throw, restart.team), (throw, team), "{then}");
    }
}

/// 当たっても、そのままゴールに入れば得点。
#[test]
fn a_touched_ball_can_still_go_in() {
    let touched = format!(
        r#"{{"id": "stop", "type": "touch", "by": "black:1", "at": 2.83, "point": [38.95, 11.58, 1.60]}},
        {}"#,
        GOAL.replace("2.85}", "2.90, \"point\": [40.0, 9.5, 0.5]}")
    );
    let judged = play_scene::judge(&shot(&[(GOAL, &touched)])).unwrap();
    assert_eq!(only_ruling(&judged).goal, Some(Team::White));
}

/// ジャンプシュートが入った後、中央に立っている `black:4` が受けて、笛の後に投げる。`at` は受ける・笛・投げるの時刻。
fn throw_off(at: [f64; 3], teammate: [f64; 2]) -> Play {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("plays/jump-shot.json");
    let mut play: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let standing = |[x, y]: [f64; 2]| {
        let foot = |foot: &str, y: f64| json!({"foot": foot, "toe": [x, y], "deg": 180, "down": 0, "up": 12});
        json!({
            "height": 1.85, "feet": [foot("left", y - 0.15), foot("right", y + 0.15)],
            "facing": [{"at": 0, "deg": 180}],
        })
    };
    play["people"]["black:4"] = standing([20.3, 10.0]);
    play["people"]["black:5"] = standing(teammate);
    let [caught, whistle, release] = at;
    play["actions"].as_array_mut().unwrap().extend([
        json!({"id": "back", "type": "catch", "by": "black:4", "at": caught, "point": [20.0, 10.0, 1.3]}),
        json!({"id": "whistle", "type": "whistle", "at": whistle}),
        json!({
            "id": "off", "type": "throw", "by": "black:4", "to": "black:5",
            "aim": [teammate[0], teammate[1], 1.3], "draw": release - 0.4, "swing": release - 0.16,
            "release": release, "draw_path": "straight", "turn": 0.4,
            "release_pose": {"arm_up": 25, "trunk_forward": 18, "trunk_side": 8},
        }),
        json!({"id": "taken", "type": "catch", "by": "black:5", "at": release + 0.4}),
    ]);
    play::parse(&play.to_string()).unwrap()
}

/// 得点の後に笛が書いてあれば、スローオフまで続けて裁く。
#[test]
fn the_throw_off_after_a_goal_is_judged() {
    let own_half = [21.0, 14.0];
    let judged = play_scene::judge(&throw_off([5.0, 5.5, 6.5], own_half)).unwrap();
    assert_eq!(rulings(&judged).len(), 1, "{:?}", rulings(&judged));
    let last = &judged.events.last().unwrap().event;
    assert!(matches!(last, Event::Catch { .. }), "{last:?}");
    let Outcome::Decided { state, .. } = &judged.outcome else {
        unreachable!("rulings が確かめた")
    };
    assert_eq!(state.ball.possession, Some(Team::Black));

    // 味方が、笛の前にセンターラインを越えている。
    let judged = play_scene::judge(&throw_off([5.0, 5.5, 6.5], [19.0, 14.0])).unwrap();
    let [_, ruling] = rulings(&judged) else {
        panic!("{:?}", rulings(&judged))
    };
    assert!(ruling.articles.contains(&"10:3"), "{ruling:?}");
    assert_eq!(judged.events.last().unwrap().at, 5.5);

    // 笛から 3 秒を超えて投げる。
    let play = keeps_ball(throw_off([5.0, 5.5, 8.6], own_half));
    let judged = play_scene::judge(&play).unwrap();
    let [_, ruling] = rulings(&judged) else {
        panic!("{:?}", rulings(&judged))
    };
    assert!(ruling.articles.contains(&"15:5"), "{ruling:?}");
    assert_eq!(ruling.restart.as_ref().unwrap().throw, Throw::FreeThrow);
}
