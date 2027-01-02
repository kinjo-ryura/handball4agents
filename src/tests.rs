//! 条文ごとの代表の場面。JSON で渡し、JSON で受ける（使う人と同じ形）。

use serde_json::{Value, json};

use crate::judge;

/// 攻める側の違反の後、相手がすぐにボールを得たか（13:2）は、書いていなければ「いいえ」で答える。
fn run(state: Value, events: Value, mut judgments: Value) -> Value {
    loop {
        let out = ask(&state, &events, &judgments);
        match out["question"]["key"].as_str() {
            Some(key) if key.ends_with(".loses_ball") => judgments[key] = json!(false),
            _ => return out,
        }
    }
}

fn ask(state: &Value, events: &Value, judgments: &Value) -> Value {
    let scene = json!({"state": state, "events": events, "judgments": judgments});
    let scene = serde_json::from_value(scene).expect("場面が読める");
    serde_json::to_value(judge(&scene).expect("場面が成り立つ")).expect("JSON にできる")
}

/// 判定が 1 つだけ出る場面。
fn only(state: Value, events: Value, judgments: Value) -> Value {
    let out = run(state, events, judgments);
    assert_eq!(out["status"], "decided", "{out:#}");
    let rulings = out["rulings"].as_array().unwrap();
    assert_eq!(rulings.len(), 1, "{out:#}");
    rulings[0].clone()
}

fn none(state: Value, events: Value) {
    let out = run(state, events, json!({}));
    assert_eq!(out["status"], "decided", "{out:#}");
    assert_eq!(out["rulings"], json!([]), "{out:#}");
}

#[track_caller]
fn restart(r: &Value, throw: &str, team: &str) {
    assert_eq!(r["restart"]["throw"], throw, "{r:#}");
    assert_eq!(r["restart"]["team"], team, "{r:#}");
}

#[track_caller]
fn cites(r: &Value, articles: &[&str]) {
    for a in articles {
        assert!(
            r["articles"].as_array().unwrap().contains(&json!(a)),
            "{a} が無い: {r:#}"
        );
    }
}

#[track_caller]
fn punished(r: &Value, to: &str, kind: &str, minutes: u8) {
    let p = &r["punishments"][0];
    assert_eq!(p["to"], to, "{r:#}");
    assert_eq!(p["kind"], kind, "{r:#}");
    assert_eq!(p["reduction_minutes"], minutes, "{r:#}");
}

fn white_ball() -> Value {
    json!({"ball": {"possession": "white"}, "remaining_seconds": 900})
}

fn catch(feet: &str) -> Value {
    json!({"type": "catch", "by": "white:7", "feet": feet})
}

fn foot() -> Value {
    json!({"type": "foot", "by": "white:7"})
}

// --- 7 条 ---

#[test]
fn three_steps_are_legal_and_the_fourth_is_not() {
    none(json!({}), json!([catch("both"), foot(), foot(), foot()]));
    let r = only(
        json!({}),
        json!([catch("both"), foot(), foot(), foot(), foot()]),
        json!({}),
    );
    restart(&r, "free_throw", "black");
    cites(&r, &["7:3", "13:1a"]);
    assert_eq!(r["event"], "e5");
}

#[test]
fn landing_after_an_airborne_catch_is_not_a_step() {
    let land = json!({"type": "land", "by": "white:7", "feet": "one"});
    none(
        json!({}),
        json!([catch("air"), land, foot(), foot(), foot()]),
    );
    let r = only(
        json!({}),
        json!([catch("air"), land, foot(), foot(), foot(), foot()]),
        json!({}),
    );
    cites(&r, &["7:3"]);
}

#[test]
fn a_dragged_foot_is_not_a_step() {
    let drag = json!({"type": "foot", "by": "white:7", "dragged": true});
    none(
        json!({}),
        json!([catch("both"), foot(), foot(), foot(), drag]),
    );
}

#[test]
fn dribbling_resets_the_steps_once() {
    let bounce = json!({"type": "bounce", "by": "white:7"});
    none(
        json!({}),
        json!([
            catch("both"),
            foot(),
            foot(),
            foot(),
            bounce,
            catch("both"),
            foot(),
            foot(),
            foot()
        ]),
    );
    let r = only(
        json!({}),
        json!([catch("both"), bounce, catch("both"), bounce]),
        json!({}),
    );
    cites(&r, &["7:4", "7:7"]);
    let r = only(
        json!({"ball": {"possession": "white", "handling": {"by": "white:7", "phase": "bouncing"}}}),
        json!([catch("both"), bounce]),
        json!({}),
    );
    cites(&r, &["7:4", "7:7"]);
}

#[test]
fn holding_for_more_than_three_seconds() {
    let wait = |s: f64| json!({"type": "wait", "by": "white:7", "seconds": s});
    none(json!({}), json!([catch("both"), wait(3.0)]));
    let r = only(
        json!({}),
        json!([catch("both"), wait(2.0), wait(1.5)]),
        json!({}),
    );
    cites(&r, &["7:2"]);
}

#[test]
fn touching_twice_is_a_violation_but_fumbling_is_not() {
    let toss = json!({"type": "toss", "by": "white:7"});
    let fumble = json!({"type": "fumble", "by": "white:7"});
    let r = only(
        json!({}),
        json!([catch("both"), toss, catch("both")]),
        json!({}),
    );
    cites(&r, &["7:7"]);
    none(json!({}), json!([fumble, fumble, catch("both")]));
}

#[test]
fn lower_leg_is_exempt_only_when_the_opponent_threw_the_ball() {
    let kick = json!({"type": "touch", "by": "black:4", "with": "lower_leg"});
    none(json!({}), json!([{"type": "pass", "by": "white:7"}, kick]));
    let r = only(
        json!({}),
        json!([{"type": "pass", "by": "black:5"}, kick]),
        json!({}),
    );
    restart(&r, "free_throw", "white");
    cites(&r, &["7:8"]);
}

#[test]
fn passive_play_allows_four_passes() {
    let mut events = vec![
        json!({"type": "catch", "by": "white:2"}),
        json!({"type": "forewarning"}),
    ];
    for i in 0..4 {
        let (from, to) = if i % 2 == 0 { (2, 3) } else { (3, 2) };
        events.push(json!({"type": "pass", "by": format!("white:{from}")}));
        events.push(json!({"type": "catch", "by": format!("white:{to}")}));
    }
    none(json!({}), json!(events));
    events.push(json!({"type": "pass", "by": "white:2"}));
    events.push(json!({"type": "catch", "by": "white:3"}));
    let r = only(json!({}), json!(events), json!({}));
    restart(&r, "free_throw", "black");
    cites(&r, &["7:12"]);
    assert_eq!(r["restart"]["spot"], "ball");
}

/// 打ったボールが守る側に当たって、自分のキーパーが持てば、止まっても 1 本に数える（解釈 4 D）。
#[test]
fn a_blocked_shot_kept_by_the_own_goalkeeper_counts_as_a_pass() {
    for (passes, counted, extra) in [(1, 2, false), (3, 4, true), (4, 4, true)] {
        let out = run(
            json!({"ball": {"possession": "white"}, "forewarning": {"passes": passes}}),
            json!([
                {"type": "catch", "by": "white:7"},
                {"type": "shot", "by": "white:7"},
                {"type": "touch", "by": "black:4"},
                {"type": "goalkeeper_controls", "by": "white:1"}
            ]),
            json!({}),
        );
        let forewarning = &out["state"]["forewarning"];
        assert_eq!(forewarning["passes"], counted, "{out:#}");
        assert_eq!(forewarning["extra_pass"], extra, "{out:#}");
    }
}

#[test]
fn a_shot_off_the_goalkeeper_ends_the_forewarning_even_if_the_own_goalkeeper_takes_it() {
    let out = run(
        json!({"ball": {"possession": "white"}, "forewarning": {"passes": 2}}),
        json!([
            {"type": "catch", "by": "white:7"},
            {"type": "shot", "by": "white:7"},
            {"type": "touch", "by": "black:1"},
            {"type": "goalkeeper_controls", "by": "white:1"}
        ]),
        json!({}),
    );
    assert!(out["state"].get("forewarning").is_none(), "{out:#}");
}

#[test]
fn losing_the_ball_ends_the_forewarning() {
    let out = run(
        json!({}),
        json!([
            {"type": "catch", "by": "white:2"},
            {"type": "forewarning"},
            {"type": "pass", "by": "white:2"},
            {"type": "catch", "by": "black:3"}
        ]),
        json!({}),
    );
    assert!(out["state"].get("forewarning").is_none(), "{out:#}");
}

// --- 5・6 条 ---

#[test]
fn attacker_with_the_ball_in_the_goal_area() {
    let r = only(
        json!({}),
        json!([catch("both"), {"type": "enter_goal_area", "by": "white:7", "area": "black"}]),
        json!({}),
    );
    restart(&r, "goalkeeper_throw", "black");
    cites(&r, &["6:2", "12:1"]);
}

#[test]
fn defender_in_the_goal_area_depends_on_advantage_and_clear_chance() {
    let events = json!([{"type": "enter_goal_area", "by": "black:4", "area": "black"}]);
    let out = run(white_ball(), events.clone(), json!({}));
    assert_eq!(out["question"]["key"], "e1.gains_advantage");
    let out = run(
        white_ball(),
        events.clone(),
        json!({"e1.gains_advantage": false}),
    );
    assert_eq!(out["rulings"], json!([]));
    let r = only(
        white_ball(),
        events.clone(),
        json!({"e1.gains_advantage": true, "e1.clear_chance": false}),
    );
    restart(&r, "free_throw", "white");
    let r = only(
        white_ball(),
        events,
        json!({"e1.gains_advantage": true, "e1.clear_chance": true}),
    );
    restart(&r, "seven_metre_throw", "white");
}

#[test]
fn landing_in_the_own_goal_area_with_a_shot_at_the_empty_goal() {
    let events = |by: &str| {
        json!([
            {"type": "catch", "by": "white:7"},
            {"type": "shot", "by": "white:7"},
            {"type": "catch", "by": by, "feet": "air"},
            {"type": "enter_goal_area", "by": by, "area": "black"}
        ])
    };
    let r = only(
        json!({}),
        events("black:4"),
        json!({"e4.empty_goal_shot": true}),
    );
    restart(&r, "seven_metre_throw", "white");
    punished(&r, "black:4", "suspension", 2);
    // ゴールキーパーなら罰則は無い。
    let r = only(
        json!({}),
        events("black:1"),
        json!({"e4.empty_goal_shot": true}),
    );
    restart(&r, "seven_metre_throw", "white");
    assert!(r.get("punishments").is_none(), "{r:#}");
}

#[test]
fn ball_rolling_in_the_goal_area() {
    let events = |by: &str| {
        json!([
            {"type": "ball_in_goal_area", "area": "black", "motion": "rolling"},
            {"type": "touch", "by": by}
        ])
    };
    let r = only(json!({}), events("white:7"), json!({}));
    restart(&r, "goalkeeper_throw", "black");
    let r = only(
        json!({}),
        events("black:4"),
        json!({"e2.clear_chance": false}),
    );
    restart(&r, "free_throw", "white");
    cites(&r, &["6:5", "13:1a"]);
}

#[test]
fn defender_plays_the_ball_into_the_own_goal_area() {
    let play = |result: &str| {
        only(
            json!({}),
            json!([{"type": "play_into_own_area", "by": "black:4", "result": result}]),
            json!({}),
        )
    };
    assert_eq!(play("goal")["goal"], "white");
    restart(&play("goal"), "throw_off", "black");
    restart(&play("rests"), "free_throw", "white");
    restart(&play("goalkeeper_touches"), "free_throw", "white");
    restart(&play("out_over_goal_line"), "throw_in", "white");
    assert_eq!(play("returns_to_play")["play"], "continue");
}

// --- 8・16 条 ---

fn foul(severity: &str) -> (Value, Value) {
    (
        json!([{"type": "foul", "by": "black:4", "on": "white:7"}]),
        json!({
            "e1.severity": severity,
            "e1.attack_continues": false,
            "e1.clear_chance": false
        }),
    )
}

#[test]
fn a_foul_asks_for_every_judgment_in_turn() {
    let (events, all) = foul("progressive");
    let mut given = json!({});
    for key in ["severity", "attack_continues", "clear_chance"] {
        let out = run(white_ball(), events.clone(), given.clone());
        assert_eq!(out["status"], "needs_judgment");
        let key = format!("e1.{key}");
        assert_eq!(out["question"]["key"], json!(key));
        given[&key] = all[&key].clone();
    }
    let r = only(white_ball(), events, given);
    restart(&r, "free_throw", "white");
    punished(&r, "black:4", "warning", 0);
    assert_eq!(r["restart"]["whistle"], true);
    assert_eq!(r["timeout"], false);
}

#[test]
fn progressive_punishment_follows_the_record() {
    let with = |black: Value| {
        let mut s = white_ball();
        s["black"] = black;
        let (events, j) = foul("progressive");
        only(s, events, j)
    };
    // 本人の警告は 1 回まで、チームの選手は合わせて 3 回まで（16:1 注）。
    let r = with(json!({"records": {"4": {"warnings": 1}}}));
    punished(&r, "black:4", "suspension", 2);
    let r = with(
        json!({"records": {"2": {"warnings": 1}, "3": {"warnings": 1}, "5": {"warnings": 1}}}),
    );
    punished(&r, "black:4", "suspension", 2);
    let r = with(json!({"records": {"4": {"suspensions": 1}}}));
    punished(&r, "black:4", "suspension", 2);
    // 役員の警告は、選手の 3 回に数えない。
    let r = with(
        json!({"records": {"2": {"warnings": 1}, "3": {"warnings": 1}, "A": {"warnings": 1}}}),
    );
    punished(&r, "black:4", "warning", 0);
    // 3 回目の退場は失格（16:5・16:6d）。
    let r = with(json!({"records": {"4": {"suspensions": 2}}}));
    punished(&r, "black:4", "disqualification", 2);
    assert!(
        r["punishments"][0]["articles"]
            .as_array()
            .unwrap()
            .contains(&json!("16:5"))
    );
}

#[test]
fn report_is_required_only_for_the_highest_level() {
    for (severity, report) in [
        ("disqualification", false),
        ("disqualification_with_report", true),
    ] {
        let (events, j) = foul(severity);
        let r = only(white_ball(), events, j);
        punished(&r, "black:4", "disqualification", 2);
        assert_eq!(r["punishments"][0]["report"], report);
        assert_eq!(r["timeout"], true);
    }
}

#[test]
fn officials_go_warning_suspension_disqualification() {
    let act = |records: Value| {
        only(
            json!({"ball": {"possession": "black"}, "black": {"records": records}}),
            json!([{"type": "misconduct", "by": "black:B", "act": "protest"}]),
            json!({}),
        )
    };
    let r = act(json!({}));
    punished(&r, "black:B", "warning", 0);
    restart(&r, "free_throw", "white");
    // 役員はチームで合わせて数える（16:1 注・16:3e・16:6c）。
    punished(
        &act(json!({"A": {"warnings": 1}})),
        "black:B",
        "suspension",
        2,
    );
    punished(
        &act(json!({"A": {"warnings": 1, "suspensions": 1}})),
        "black:B",
        "disqualification",
        2,
    );
}

#[test]
fn advantage_keeps_the_play_going_and_a_goal_counts() {
    let out = run(
        white_ball(),
        json!([
            {"type": "foul", "by": "black:4", "on": "white:7"},
            {"type": "shot", "by": "white:7"},
            {"type": "ball_in_goal", "goal": "black"}
        ]),
        json!({"e1.severity": "suspension", "e1.attack_continues": true}),
    );
    assert_eq!(out["rulings"][0]["play"], "continue");
    punished(&out["rulings"][0], "black:4", "suspension", 2);
    assert_eq!(out["rulings"][1]["goal"], "white");
    assert_eq!(out["state"]["white"]["goals"], 1);
}

/// 罰則の直後、再開の前の行為（16:9a〜d）。
fn after_punishment(severity: &str, suspensions: u8, act: &str) -> Value {
    let (_, mut j) = foul(severity);
    j["e1.clear_chance"] = json!(false);
    let mut s = white_ball();
    s["black"] = json!({"records": {"4": {"suspensions": suspensions}}});
    let out = run(
        s,
        json!([
            {"type": "foul", "by": "black:4", "on": "white:7"},
            {"type": "misconduct", "by": "black:4", "act": act}
        ]),
        j,
    );
    assert_eq!(out["status"], "decided", "{out:#}");
    out["rulings"][1].clone()
}

#[test]
fn misconduct_before_the_restart_makes_it_four_minutes() {
    let r = after_punishment("suspension", 0, "protest");
    punished(&r, "black:4", "suspension", 2);
    restart(&r, "free_throw", "white");
    cites(&r, &["13:3"]);
    // 追加の退場が 3 回目なら失格（16:9a）。
    let r = after_punishment("suspension", 1, "protest");
    punished(&r, "black:4", "disqualification", 2);
    // 失格の後（16:9b）は、チームの人数だけがさらに減る。
    let r = after_punishment("disqualification", 0, "protest");
    punished(&r, "black:4", "team_reduction", 2);
    // 退場の後の、特に重い行為（16:9c）。
    let r = after_punishment("suspension", 0, "insult_or_threat");
    punished(&r, "black:4", "disqualification", 2);
    assert_eq!(r["punishments"][0]["report"], true);
}

#[test]
fn after_the_restart_a_disqualified_player_only_gets_a_report() {
    let r = only(
        json!({"ball": {"possession": "white"}, "remaining_seconds": 900,
               "black": {"records": {"4": {"disqualified": true}}}}),
        json!([{"type": "misconduct", "by": "black:4", "act": "protest"}]),
        json!({"e1.attack_continues": false, "e1.clear_chance": false}),
    );
    punished(&r, "black:4", "report_only", 0);
}

#[test]
fn last_30_seconds() {
    let state = |remaining: f64| {
        json!({
            "remaining_seconds": remaining,
            "stoppage": {"restart":
                {"throw": "free_throw", "team": "white", "spot": "infraction", "whistle": false}}
        })
    };
    let events = json!([{"type": "interfere_with_throw", "by": "black:4"}]);
    let r = only(
        state(30.0),
        events.clone(),
        json!({"e1.denies_chance": true}),
    );
    restart(&r, "seven_metre_throw", "white");
    punished(&r, "black:4", "disqualification", 2);
    assert_eq!(r["punishments"][0]["report"], false);
    cites(&r, &["8:11"]);
    let r = only(state(31.0), events, json!({"e1.actively_prevents": true}));
    restart(&r, "free_throw", "white");
    punished(&r, "black:4", "suspension", 2);

    let mut s = white_ball();
    s["remaining_seconds"] = json!(10);
    let (e, mut j) = foul("disqualification");
    j.as_object_mut().unwrap().remove("e1.clear_chance");
    j["e1.denies_chance"] = json!(true);
    let r = only(s, e, j);
    restart(&r, "seven_metre_throw", "white");
}

#[test]
fn before_the_game_there_is_no_reduction() {
    let act = |act: &str| {
        only(
            json!({"period": "before_game"}),
            json!([{"type": "misconduct", "by": "black:4", "act": act}]),
            json!({}),
        )
    };
    punished(&act("loud_protest"), "black:4", "warning", 0);
    let r = act("insult_or_threat");
    punished(&r, "black:4", "disqualification", 0);
    assert_eq!(r["punishments"][0]["report"], true);
}

// --- 9〜15 条 ---

#[test]
fn ball_over_the_outer_goal_line() {
    let out = |by: &str| {
        only(
            json!({}),
            json!([
                {"type": "shot", "by": "white:7"},
                {"type": "touch", "by": by},
                {"type": "ball_out", "line": "outer_goal", "end": "black"}
            ]),
            json!({}),
        )
    };
    restart(&out("black:4"), "throw_in", "white");
    assert_eq!(out("black:4")["restart"]["spot"], "corner");
    restart(&out("black:1"), "goalkeeper_throw", "black");
}

#[test]
fn a_goal_after_the_whistle_does_not_count() {
    let r = only(
        json!({"stoppage": {"restart":
            {"throw": "goalkeeper_throw", "team": "black", "spot": "goal_area", "whistle": false}}}),
        json!([{"type": "ball_in_goal", "goal": "black"}]),
        json!({}),
    );
    assert!(r.get("goal").is_none());
    restart(&r, "goalkeeper_throw", "black");
    cites(&r, &["12:2"]);
}

#[test]
fn a_goal_can_be_disallowed_until_the_throw_off_whistle() {
    let goal = [
        json!({"type": "shot", "by": "white:7"}),
        json!({"type": "ball_in_goal", "goal": "black"}),
    ];
    let whistle = json!({"type": "whistle"});
    let found = |stopped: bool| {
        json!({"type": "goal_found_invalid", "stopped_before": stopped,
            "restart": {"throw": "free_throw", "team": "black"}})
    };
    // 笛の前なら取り消す。
    let out = run(
        white_ball(),
        json!([goal[0], goal[1], found(false)]),
        json!({}),
    );
    let r = &out["rulings"][1];
    assert_eq!(r["disallowed_goal"], "white");
    restart(r, "free_throw", "black");
    cites(r, &["9:2"]);
    assert_eq!(out["state"]["white"]["goals"], 0);
    // 笛の後は取り消せず、スローオフのまま続ける。
    let out = run(
        white_ball(),
        json!([goal[0], goal[1], whistle, found(false)]),
        json!({}),
    );
    let r = &out["rulings"][1];
    assert_eq!(r["play"], "continue");
    assert!(r.get("disallowed_goal").is_none());
    assert_eq!(out["state"]["white"]["goals"], 1);
    assert_eq!(out["state"]["stoppage"]["restart"]["throw"], "throw_off");
    // 先に競技が止まっていたなら、スローオフの後でも取り消す（2:9 注）。
    let out = run(
        white_ball(),
        json!([goal[0], goal[1], whistle, {"type": "take_throw", "by": "black:5"}, found(true)]),
        json!({}),
    );
    let r = &out["rulings"][1];
    assert_eq!(r["disallowed_goal"], "white");
    cites(r, &["9:2", "2:9"]);
    assert_eq!(out["state"]["white"]["goals"], 0);
}

#[test]
fn play_goes_on_when_the_defenders_win_the_ball_at_once() {
    let foul = json!({"type": "foul", "by": "white:7", "on": "black:4"});
    // 書いていなければ聞く。
    let out = ask(
        &white_ball(),
        &json!([foul]),
        &json!({"e1.severity": "none"}),
    );
    assert_eq!(out["question"]["key"], "e1.loses_ball");
    // 相手がすぐに得たなら続け、罰則は残る。
    let out = run(
        white_ball(),
        json!([foul, {"type": "catch", "by": "black:5", "feet": "both"}]),
        json!({"e1.severity": "suspension", "e1.loses_ball": true}),
    );
    let r = &out["rulings"][0];
    assert_eq!(r["play"], "continue");
    assert!(r.get("restart").is_none());
    punished(r, "white:7", "suspension", 2);
    cites(r, &["13:2"]);
    assert_eq!(out["state"]["ball"]["possession"], "black");
    // 得ていなければフリースロー。
    let r = only(
        white_ball(),
        json!([foul]),
        json!({"e1.severity": "none", "e1.loses_ball": false}),
    );
    restart(&r, "free_throw", "black");
    // 不正交代は聞かずに止める。
    let out = ask(
        &white_ball(),
        &json!([{"type": "faulty_substitution", "by": "white:7"}]),
        &json!({}),
    );
    assert_eq!(out["status"], "decided");
    restart(&out["rulings"][0], "free_throw", "black");
}

fn free_throw_state() -> Value {
    json!({"remaining_seconds": 900, "stoppage": {"restart":
        {"throw": "free_throw", "team": "white", "spot": "infraction", "whistle": false}}})
}

#[test]
fn a_fault_is_punished_only_after_a_whistle() {
    let take = json!({"type": "take_throw", "by": "white:7", "fault": "thrower_position"});
    let r = only(
        free_throw_state(),
        json!([take]),
        json!({"e1.loses_ball": false}),
    );
    restart(&r, "free_throw", "white");
    assert_eq!(r["restart"]["whistle"], true);
    let r = only(
        free_throw_state(),
        json!([{"type": "whistle"}, take]),
        json!({"e2.loses_ball": false}),
    );
    restart(&r, "free_throw", "black");
    cites(&r, &["15:7"]);
}

#[test]
fn the_thrower_may_not_touch_the_ball_twice() {
    let r = only(
        free_throw_state(),
        json!([{"type": "take_throw", "by": "white:7"}, {"type": "bounce", "by": "white:7"}]),
        json!({}),
    );
    restart(&r, "free_throw", "black");
    cites(&r, &["15:8"]);
}

#[test]
fn seven_metre_throw() {
    let state = json!({"remaining_seconds": 900, "stoppage": {"restart":
        {"throw": "seven_metre_throw", "team": "white", "spot": "seven_metre_line", "whistle": true}}});
    let whistle = json!({"type": "whistle"});
    // 味方も、相手かゴールに触れる前は触れない（14:6）。
    let r = only(
        state.clone(),
        json!([whistle, {"type": "take_throw", "by": "white:7"}, {"type": "catch", "by": "white:8"}]),
        json!({}),
    );
    restart(&r, "free_throw", "black");
    cites(&r, &["14:6"]);
    none(
        state.clone(),
        json!([whistle, {"type": "take_throw", "by": "white:7"},
               {"type": "ball_hits", "object": "goal_frame"}, {"type": "catch", "by": "white:7"}]),
    );
    let keeper = json!([whistle, {"type": "take_throw", "by": "white:7",
                                  "fault": "goalkeeper_crossed4_metre_line"}]);
    let r = only(
        state.clone(),
        keeper.clone(),
        json!({"e2.goal_scored": false}),
    );
    restart(&r, "seven_metre_throw", "white");
    let r = only(state, keeper, json!({"e2.goal_scored": true}));
    assert_eq!(r["goal"], "white");
}

// --- 2〜4・17・18 条 ---

#[test]
fn a_free_throw_at_the_final_signal_is_still_taken() {
    let out = run(
        free_throw_state(),
        json!([
            {"type": "final_signal"}, {"type": "whistle"},
            {"type": "take_throw", "by": "white:7"},
            {"type": "ball_in_goal", "goal": "black"}
        ]),
        json!({}),
    );
    restart(&out["rulings"][0], "free_throw", "white");
    cites(&out["rulings"][0], &["2:4"]);
    assert_eq!(out["rulings"][1]["goal"], "white");
    assert_eq!(out["rulings"][1]["play"], "period_over");
}

#[test]
fn a_signal_that_came_too_early() {
    let out = run(
        white_ball(),
        json!([{"type": "final_signal"}, {"type": "signal_too_early"}]),
        json!({"e2.clear_chance": false}),
    );
    assert_eq!(out["rulings"][0]["play"], "period_over");
    restart(&out["rulings"][1], "free_throw", "white");
}

#[test]
fn illegal_entry_and_faulty_substitution() {
    let entry = |kind: &str, by: &str, clear: bool| {
        only(
            white_ball(),
            json!([{"type": kind, "by": by}]),
            json!({"e1.clear_chance": clear}),
        )
    };
    let r = entry("illegal_entry", "black:4", false);
    restart(&r, "free_throw", "white");
    punished(&r, "black:4", "suspension", 2);
    let r = entry("illegal_entry", "black:4", true);
    restart(&r, "seven_metre_throw", "white");
    punished(&r, "black:4", "disqualification", 2);
    assert_eq!(r["punishments"][0]["report"], true);
    // 不正交代は、明らかな得点チャンスを消しても 2 分間退場（指針）。
    let r = entry("faulty_substitution", "black:4", true);
    restart(&r, "seven_metre_throw", "white");
    punished(&r, "black:4", "suspension", 2);
    let r = entry("official_enters", "black:A", false);
    punished(&r, "black:A", "warning", 0);
}

#[test]
fn team_timeouts_are_counted() {
    let ask = |team: &str| json!([{"type": "team_timeout", "team": team}]);
    let r = only(white_ball(), ask("white"), json!({}));
    restart(&r, "free_throw", "white");
    assert_eq!(r["timeout"], true);
    let mut s = white_ball();
    s["white"] = json!({"timeouts": [{"period": "second_half"}]});
    let r = only(s, ask("white"), json!({}));
    assert_eq!(r["timeout"], false);
    let r = only(white_ball(), ask("black"), json!({"e1.clear_chance": true}));
    restart(&r, "seven_metre_throw", "white");
}

#[test]
fn injured_player_waits_for_three_attacks() {
    let back = |n: u8| json!([{"type": "return_after_treatment", "by": "black:4", "completed_attacks": n}]);
    none(white_ball(), back(3));
    let r = only(white_ball(), back(2), json!({"e1.clear_chance": false}));
    punished(&r, "black:4", "suspension", 2);
}

#[test]
fn the_second_half_starts_with_the_other_team() {
    let r = only(
        json!({"period": "second_half", "first_throw_off": "white"}),
        json!([{"type": "start_period"}]),
        json!({}),
    );
    restart(&r, "throw_off", "black");
}

#[test]
fn shootout_is_decided_when_it_cannot_be_caught_up() {
    let mut events = Vec::new();
    for i in 0..3 {
        events.push(
            json!({"type": "shootout_throw", "by": format!("white:{}", i + 2), "scored": true}),
        );
        events.push(
            json!({"type": "shootout_throw", "by": format!("black:{}", i + 2), "scored": false}),
        );
    }
    let r = only(json!({"period": "shootout"}), json!(events), json!({}));
    assert_eq!(r["event"], "e6");
    assert_eq!(r["play"], "period_over");
}

#[test]
fn referees_who_disagree() {
    let r = only(
        white_ball(),
        json!([{"type": "referees_differ_on_team", "throw": "throw_in",
                "court_referee": "black", "goal_line_referee": "white"}]),
        json!({}),
    );
    restart(&r, "throw_in", "black");
    assert_eq!(r["timeout"], true);

    // 段階が違えば、重い方（17:6）。
    for (levels, kind, minutes, report) in [
        (["progressive", "none"], "warning", 0, false),
        (["progressive", "suspension"], "suspension", 2, false),
        (
            ["disqualification", "suspension"],
            "disqualification",
            2,
            false,
        ),
        (
            ["disqualification", "disqualification_with_report"],
            "disqualification",
            2,
            true,
        ),
    ] {
        let r = only(
            white_ball(),
            json!([{"type": "referees_differ_on_punishment", "by": "black:4", "levels": levels}]),
            json!({"e1.clear_chance": false}),
        );
        punished(&r, "black:4", kind, minutes);
        assert_eq!(r["punishments"][0]["report"], report);
    }
}

// --- 位置 ---
// 白は x = 0 の側を守り、x = 40 へ攻める。

fn at(players: Value) -> Value {
    json!({"ball": {"possession": "white"}, "remaining_seconds": 900, "positions": {"players": players}})
}

fn stopped(throw: &str, whistled: bool, players: Value) -> Value {
    let mut state = at(players);
    let spot = json!("infraction");
    let whistle = matches!(throw, "throw_off" | "seven_metre_throw");
    state["stoppage"] = json!({
        "restart": {"throw": throw, "team": "white", "spot": spot, "whistle": whistle},
        "whistled": whistled
    });
    state
}

fn moves(by: &str, to: Value) -> Value {
    json!({"type": "move", "by": by, "to": to})
}

fn throws() -> Value {
    json!({"type": "take_throw", "by": "white:7"})
}

#[test]
fn stepping_on_the_goal_area_line_with_the_ball() {
    let outside = json!({"white:7": [[33.0, 10.0]]});
    none(
        at(outside.clone()),
        json!([catch("both"), moves("white:7", json!([[33.99, 10.0]]))]),
    );
    let r = only(
        at(outside),
        json!([
            catch("both"),
            moves("white:7", json!([[33.5, 10.0], [34.0, 10.0]]))
        ]),
        json!({}),
    );
    restart(&r, "goalkeeper_throw", "black");
    cites(&r, &["6:2", "12:1"]);
}

#[test]
fn landing_in_the_goal_area_after_the_shot_asks_for_the_advantage() {
    let events = json!([
        catch("both"),
        moves("white:7", json!([])),
        {"type": "shot", "by": "white:7"},
        moves("white:7", json!([[35.0, 10.0]]))
    ]);
    let out = run(at(json!({"white:7": [[33.0, 10.0]]})), events, json!({}));
    assert_eq!(out["question"]["key"], "e4.gains_advantage");
}

#[test]
fn catching_while_standing_in_the_goal_area() {
    let events = json!([moves("white:7", json!([[34.5, 10.0]])), catch("both")]);
    let r = only(at(json!({})), events, json!({"e1.gains_advantage": false}));
    restart(&r, "goalkeeper_throw", "black");
    assert_eq!(r["event"], "e2");
}

#[test]
fn a_defender_stepping_into_the_own_goal_area() {
    let r = only(
        at(json!({"black:4": [[33.0, 10.0]]})),
        json!([moves("black:4", json!([[34.2, 10.0]]))]),
        json!({"e1.gains_advantage": true, "e1.clear_chance": true}),
    );
    restart(&r, "seven_metre_throw", "white");
}

#[test]
fn the_goalkeeper_crosses_the_goal_area_line_with_the_ball() {
    let mut state = at(json!({"white:1": [[7.0, 10.0]]}));
    state["ball"]["handling"] = json!({"by": "white:1"});
    let r = only(
        state.clone(),
        json!([moves("white:1", json!([[5.5, 10.0]]))]),
        json!({}),
    );
    restart(&r, "free_throw", "black");
    cites(&r, &["5:9"]);
    // ラインの上に両足があるなら、まだ中。
    state["positions"]["players"] = json!({"white:1": [[5.0, 10.0]]});
    none(
        state.clone(),
        json!([moves("white:1", json!([[6.0, 10.0]]))]),
    );
    let r = only(
        state,
        json!([moves("white:1", json!([[5.9, 10.0], [6.1, 10.0]]))]),
        json!({"e1.ball_and_body_controlled": true}),
    );
    restart(&r, "goalkeeper_throw", "white");
    cites(&r, &["5:6"]);
}

#[test]
fn the_ends_can_be_swapped() {
    let mut state = at(json!({"white:7": [[7.0, 10.0]]}));
    state["positions"]["white_defends"] = json!("x40");
    let r = only(
        state,
        json!([catch("both"), moves("white:7", json!([[6.0, 10.0]]))]),
        json!({}),
    );
    restart(&r, "goalkeeper_throw", "black");
}

#[test]
fn free_throw_positions() {
    // 投げる選手がラインの上（笛の後）。
    let r = only(
        stopped("free_throw", true, json!({"white:7": [[31.0, 10.0]]})),
        json!([throws()]),
        json!({}),
    );
    restart(&r, "free_throw", "black");
    cites(&r, &["15:1", "15:7"]);
    none(
        stopped("free_throw", true, json!({"white:7": [[30.99, 10.0]]})),
        json!([throws()]),
    );
    // 味方が中。笛があれば罰し、無ければ影響したときだけ直す。
    let inside = json!({"white:7": [[30.5, 10.0]], "white:9": [[32.0, 6.0]]});
    let r = only(
        stopped("free_throw", true, inside.clone()),
        json!([throws()]),
        json!({}),
    );
    restart(&r, "free_throw", "black");
    cites(&r, &["13:7"]);
    let r = only(
        stopped("free_throw", false, inside.clone()),
        json!([throws()]),
        json!({"e1.affects_play": true}),
    );
    restart(&r, "free_throw", "white");
    let out = run(
        stopped("free_throw", false, inside.clone()),
        json!([throws()]),
        json!({"e1.affects_play": false}),
    );
    assert_eq!(out["rulings"], json!([]), "{out:#}");
    // 影響が無いとして笛を吹いたなら、投げるときも同じ人を咎めない。
    let out = run(
        stopped("free_throw", false, inside.clone()),
        json!([{"type": "whistle"}, throws()]),
        json!({"e1.affects_play": false}),
    );
    assert_eq!(out["rulings"], json!([]), "{out:#}");
    let r = only(
        stopped("free_throw", false, inside),
        json!([{"type": "whistle"}]),
        json!({"e1.affects_play": true}),
    );
    restart(&r, "free_throw", "white");
    cites(&r, &["13:7", "15:6"]);
}

#[test]
fn after_the_final_signal_teammates_keep_three_metres_too() {
    let mut state = stopped(
        "free_throw",
        true,
        json!({"white:7": [[30.0, 10.0]], "white:9": [[28.0, 10.0]]}),
    );
    none(state.clone(), json!([throws()]));
    state["after_final_signal"] = json!(true);
    let r = only(state, json!([throws()]), json!({}));
    assert_eq!(r["play"], "period_over", "{r:#}");
}

#[test]
fn an_opponent_closer_than_three_metres() {
    let state = |x: f64| {
        stopped(
            "free_throw",
            false,
            json!({"white:7": [[20.0, 10.0], [20.4, 10.0]], "black:4": [[x, 10.0]]}),
        )
    };
    none(state(23.4), json!([throws()]));
    let out = run(state(23.3), json!([throws()]), json!({}));
    assert_eq!(out["question"]["key"], "e1.who_interfered");
    assert_eq!(out["question"]["choices"][1]["answer"], "black:4");
    let out = run(
        state(23.3),
        json!([throws()]),
        json!({"e1.who_interfered": "none"}),
    );
    assert_eq!(out["rulings"], json!([]), "{out:#}");
    let r = only(
        state(23.3),
        json!([throws()]),
        json!({"e1.who_interfered": "black:4", "e1.actively_prevents": false}),
    );
    restart(&r, "free_throw", "white");
    punished(&r, "black:4", "warning", 0);
    cites(&r, &["15:9"]);
}

#[test]
fn seven_metre_positions() {
    let state = |players: Value| stopped("seven_metre_throw", true, players);
    none(
        state(json!({
            "white:7": [[32.9, 10.0], [32.3, 10.3]], "white:9": [[30.9, 10.0]],
            "black:4": [[30.0, 10.0]], "black:1": [[37.0, 10.0], [36.0, 10.0]]
        })),
        json!([throws()]),
    );
    // 7m ラインを踏んだ・1m より後ろ・味方が中。
    for (players, article) in [
        (json!({"white:7": [[33.0, 10.0]]}), "14:5"),
        (json!({"white:7": [[31.9, 10.0]]}), "14:5"),
        (
            json!({"white:7": [[32.9, 10.0]], "white:9": [[31.0, 10.0]]}),
            "14:7",
        ),
    ] {
        let r = only(state(players), json!([throws()]), json!({}));
        restart(&r, "free_throw", "black");
        cites(&r, &[article]);
    }
    // 相手の違反は、入らなければやり直し。
    for (players, article) in [
        (json!({"black:1": [[35.9, 10.0]]}), "14:9"),
        (json!({"black:4": [[30.1, 10.0]]}), "14:8"),
        (json!({"black:4": [[31.0, 10.0]]}), "14:8"),
    ] {
        let r = only(
            state(players),
            json!([throws()]),
            json!({"e1.goal_scored": false}),
        );
        restart(&r, "seven_metre_throw", "white");
        cites(&r, &[article]);
    }
}

#[test]
fn throw_in_needs_a_foot_on_the_side_line() {
    let state = |y: f64| {
        stopped(
            "throw_in",
            false,
            json!({"white:7": [[15.0, y], [15.0, -0.4]]}),
        )
    };
    none(state(0.05), json!([throws()]));
    let r = only(state(0.06), json!([throws()]), json!({}));
    restart(&r, "throw_in", "white");
    cites(&r, &["11:4"]);
}

#[test]
fn throw_off_from_the_area() {
    let area = |x: f64| stopped("throw_off", true, json!({"white:7": [[x, 10.0]]}));
    none(area(22.0), json!([throws()]));
    let r = only(area(22.01), json!([throws()]), json!({}));
    restart(&r, "free_throw", "black");
    cites(&r, &["10:3"]);
    // 味方は笛の前にセンターラインを越えない。エリアの中ならよい。
    let mate = |x: f64| stopped("throw_off", false, json!({"white:9": [[x, 10.0]]}));
    none(mate(21.5), json!([{"type": "whistle"}]));
    let r = only(mate(22.5), json!([{"type": "whistle"}]), json!({}));
    restart(&r, "throw_off", "white");
    // 相手がエリアの中。
    let out = run(
        stopped("throw_off", true, json!({"black:4": [[21.9, 10.0]]})),
        json!([throws()]),
        json!({}),
    );
    assert_eq!(out["question"]["key"], "e1.who_interfered");
}

#[test]
fn throw_off_from_the_centre_line() {
    let state = |feet: Value| {
        let mut s = stopped("throw_off", true, json!({"white:7": feet}));
        s["settings"] = json!({"throw_off_area": false});
        s
    };
    none(
        state(json!([[20.0, 10.0], [19.5, 10.0]])),
        json!([throws()]),
    );
    for feet in [json!([[19.5, 10.0]]), json!([[20.0, 10.0], [20.5, 10.0]])] {
        let r = only(state(feet), json!([throws()]), json!({}));
        restart(&r, "free_throw", "black");
    }
    let out = run(state(json!([[20.0, 12.0]])), json!([throws()]), json!({}));
    assert_eq!(out["question"]["key"], "e1.near_centre");
}

#[test]
fn everyone_is_in_the_own_half_only_at_the_start_of_a_period() {
    let start = json!({"type": "start_period", "throw_off": "white"});
    let ahead = moves("black:4", json!([[10.0, 10.0]]));
    let out = run(
        json!({"period": "first_half"}),
        json!([start, ahead, {"type": "whistle"}]),
        json!({}),
    );
    let last = out["rulings"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(last["event"], "e3", "{out:#}");
    cites(&last, &["10:4"]);
    // 得点の後は、相手はどちらの半分にいてもよい。
    none(
        stopped("throw_off", false, json!({"black:4": [[10.0, 10.0]]})),
        json!([{"type": "whistle"}]),
    );
}

#[test]
fn the_goalkeeper_throw_is_taken_inside_the_goal_area() {
    let state = |x: f64| stopped("goalkeeper_throw", false, json!({"white:1": [[x, 10.0]]}));
    let throw = json!([{"type": "take_throw", "by": "white:1"}]);
    none(state(6.0), throw.clone());
    let r = only(state(6.1), throw, json!({}));
    restart(&r, "goalkeeper_throw", "white");
}

#[test]
fn positions_are_forgotten_when_play_stops() {
    let out = run(
        at(json!({"white:7": [[33.0, 10.0]]})),
        json!([catch("both"), moves("white:7", json!([[34.0, 10.0]]))]),
        json!({}),
    );
    assert!(out["state"].get("positions").is_none(), "{out:#}");
}

#[test]
fn coordinates_far_from_the_court_are_errors() {
    for positions in [
        json!({"players": {"white:7": [[1400.0, 1000.0]]}}),
        json!({"players": {"white:A": [[1.0, 1.0]]}}),
        json!({"ball": [20.0, 30.0]}),
    ] {
        let scene = json!({"state": {"positions": positions}, "events": []});
        assert!(judge(&serde_json::from_value(scene).unwrap()).is_err());
    }
}

// --- 場面の読み方 ---

#[test]
fn unused_judgments_and_impossible_scenes_are_errors() {
    let scene = |events: Value, judgments: Value| {
        judge(&serde_json::from_value(json!({"events": events, "judgments": judgments})).unwrap())
    };
    assert!(scene(json!([catch("both")]), json!({"e1.clear_chanse": true})).is_err());
    assert!(
        scene(
            json!([catch("both"), {"type": "pass", "by": "white:8"}]),
            json!({})
        )
        .is_err()
    );
}
