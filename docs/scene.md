# 場面の書き方

場面の JSON の形と、書ける出来事・状態、返ってくる問いの一覧。
名前の抜けと、もう無い名前は `tests/scene_doc.rs` が見つける。

## 形と終了コード

`cargo run -q -- judge 場面.json`（ファイルを省くと標準入力から読む）。

```json
{
  "state": {"ball": {"possession": "white"}, "remaining_seconds": 900},
  "events": [{"type": "foul", "by": "black:4", "on": "white:7"}],
  "judgments": {"e1.severity": "progressive"}
}
```

判断が足りなければ、`status` が `needs_judgment` になり、`question` に鍵と選べる答えが入る。
答えを `judgments` に足して、同じ場面を渡し直す。足りていれば `decided` になり、`rulings` と次の `state` が返る。

| 終了コード | 意味 |
|---|---|
| 0 | 判定できた（`rulings` が空なら、違反も中断も無い） |
| 3 | 判断が足りない |
| 1 | 場面が読めないか、成り立たない。効かなかった判断があるときも含む |

- 人は `"white:7"`（選手）か `"black:A"`（役員。A を責任者とする）
- 判断の鍵は `e<出来事の番号>.<問いの名前>`。番号は 1 から
- `state` は書いた所だけでよい。ゴールキーパーは、書かなければ両チームとも 1 番。いないときは `"goalkeeper": null`
- `remaining_seconds` は、その前後半の残り秒数。書かなければ、最後の 30 秒かどうかを問いで返す
- 位置は書いた選手だけ、ラインと距離を計算する（下の「座標の決め方」）
- 判定の項目は [src/ruling.rs](../src/ruling.rs)

## 出来事（`events`）

起きた順に並べ、`{"type": "名前", ...}` で書く。`by` はした人、`on` はされた人。`?` の付いた項目は省ける。

### ボールの扱い（7 条）

| `type` | 項目 | 使うとき |
|---|---|---|
| `catch` | `by` `feet`? | ボールを受けて収めた。ドリブルの後に持ったのも含む。`feet` は受けたときの足（`both` 両足 / `one` 片足 / `air` 宙。既定 `both`） |
| `foot` | `by` `dragged`? | 足を 1 回動かした。歩数は hb4 が数えるので「3 歩」なら 3 つ並べる。`dragged` は、引きずられただけの足 |
| `land` | `by` `feet` | 跳んだ後の着地。`both` か `one` |
| `wait` | `by` `seconds` | 持ったまま時間が過ぎた |
| `bounce` | `by` | ボールをつく・転がす。続けて何回ついても 1 つ |
| `toss` | `by` | 自分で宙に投げた |
| `fumble` | `by` | 受けそこねて触れた |
| `pass` / `shot` | `by` | パス / シュート。通ったパスは、受けた人の `catch` を続けて書く |
| `touch` | `by` `with`? `outside`? | 収めずに触れた（ブロック・セーブ・当たった）。`with` は `allowed`（既定）か `lower_leg`（膝より下）。`outside` は、体がコートの外の床に触れている |
| `ball_hits` | `object` | `goal_frame` / `referee` / `floor` / `ceiling` に当たった |
| `stand_outside` | `by` | ボールを持たずにコートの外に位置を取った |
| `forewarning` | | パッシブプレーの予告合図が出た |
| `obvious_passive_play` | | 予告合図無しで、パッシブプレーを取った |

### ゴールエリア（5・6 条）

`area` は、そのゴールエリアを守るチーム。

| `type` | 項目 | 使うとき |
|---|---|---|
| `enter_goal_area` | `by` `area` | コートプレーヤーがゴールエリアに入った（ラインを踏んだのも含む） |
| `ball_in_goal_area` | `area` `motion` | ボールがゴールエリアの床にある。`rolling` / `stationary` |
| `goalkeeper_controls` | `by` | ゴールキーパーがエリアの中で、ボールと体を収めた |
| `goalkeeper_leaves_with_ball` | `by` | ゴールキーパーがボールを持ってエリアを出た |
| `goalkeeper_reaches_outside` | `by` | エリアの中から、外の床にあるボールに触れた |
| `goalkeeper_takes_ball_in` | `by` | 外の床にあるボールをエリアへ入れた |
| `goalkeeper_kicks_outgoing_ball` | `by` | 出ていくボールに、足か膝下で触れた |
| `play_into_own_area` | `by` `result` | 守る側が自分のゴールエリアへボールを入れた。`result` は `goal` / `rests`（中で止まった）/ `goalkeeper_touches` / `out_over_goal_line` / `returns_to_play` |

### 反則と行為（8 条）

| `type` | 項目 | 使うとき |
|---|---|---|
| `foul` | `by` `on` | 体への反則（引く・押す・抱える・突き当たる）。重さは書かずに問いで受ける |
| `goalkeeper_collision` | `by` `on` | エリアを出たゴールキーパーが、速攻のパスを取りに行って相手とぶつかった |
| `misconduct` | `by` `act` | スポーツマンシップに反する行為。`act` は下の表 |
| `interfere_with_throw` | `by` | 相手のスローを妨げた（3m を守らないなど）。投げる前に妨げたなら `take_throw` を書かずにこれだけ、投げたボールを妨げたなら `take_throw` の直後に書く（手や体に当たったことを `touch` で足さない）。書くと、妨げたことは決まりになるので、投げる側の不利になったかを先に聞く。ならなかったなら書かない |

`act` は段階（重さ）まで決める。文章からどれか 1 つに決まらなければ、選ばずに聞く。

| 段階 | `act` |
|---|---|
| 段階的 | `protest` 激しくない抗議 / `harass` 言葉や身ぶりで絡む / `exaggerate` 接触はあったが、反応が大げさ / `leg_block` 足で積極的に止める / `repeated_area_entry` 戦術で繰り返しエリアに入る / `ignore_bleeding_instruction` 出血の手当ての指示に従わない / `late_goalkeeper_change` 7m スローの用意ができた後のゴールキーパー交代 |
| 2 分間退場 | `loud_protest` 大声・激しい身ぶりの抗議、挑発 / `keep_ball` 相手のボールになったのに放さない / `block_ball_in_bench` 交代地域に入ったボールを取らせない / `shot_at_goalkeeper_head` 妨害の無いシュートか 7m スローをゴールキーパーの頭に当てた（ゴールキーパーが頭をボールの方へ動かしたなら当たらない） / `throw_at_defender_head` 終了の合図の後のフリースローを守る側の頭に当てた / `clear_leg_block` 足で止め、プレーにはっきり影響した / `simulation` 接触が無いかわずかなのに、倒れるなどして審判をだます / `official_accidental_touch` 役員がコートの外で、誤ってボールか選手に触れた |
| 失格 | `throw_ball_away` 判定の後、見せつけるようにボールを投げる / `refuse_to_save` ゴールキーパーが 7m スローを止めようとしない / `throw_ball_at_opponent` 中断中にわざと相手へ投げつける（プレー中なら `other`） / `revenge` 反則の仕返し |
| 失格と報告書 | `insult_or_threat` 侮辱・脅し・つばを吐きかける |
| 問いで受ける | `other` 上に無い行為 |

### 得点とスロー（9〜15 条）

| `type` | 項目 | 使うとき |
|---|---|---|
| `ball_in_goal` | `goal` | ボールがゴールに入った。`goal` は、そのゴールを**守る**チーム |
| `goal_found_invalid` | `stopped_before`? `restart`? | 認めた得点が誤りだったと分かった。`stopped_before` は、入る前に笛が鳴っていた。取り消すなら `restart` に正しい `throw` と `team` |
| `ball_out` | `line` `end`? | ボールがラインを越えて出た。`side` か `outer_goal`。`outer_goal` なら `end` に、その側を守るチーム |
| `whistle` | | 再開の笛 |
| `take_throw` | `by` `fault`? | スローをした。違反があれば `fault`（下） |
| `fault_before_throw` | `by` | 再開のスローの前の、投げる側の違反 |
| `delay_own_throw` | `by` | 自分のチームのスローを遅らせた |

違反の無いスローの得点は、続けて `ball_in_goal` を書く。`fault` のあるスローは、得点したかも含めて問いで答え、`ball_in_goal` は書かない。

`fault`: `thrower_position` 投げる人の位置・足 / `over3_seconds` 笛の後 3 秒を超えた / `crossed_seven_metre_line` 7m ラインを踏んだか越えた /
`not_a_shot` 7m スローをシュートにしなかった / `bounced_in_throw_off_area` スローオフエリアでボールをついた / `teammate_position` 味方の位置 /
`teammate_touched` 味方が触れた / `goalkeeper_crossed4_metre_line` 7m スローで相手のゴールキーパーが 4m ラインを越えた / `defender_position` 7m スローで相手の位置が違う

### 時間・交代・外からの介入（2〜4・17・18 条）

| `type` | 項目 | 使うとき |
|---|---|---|
| `start_period` | `throw_off`? | 前後半か延長の始まり。前半は `throw_off` に、スローオフをするチーム |
| `final_signal` | | 前後半などの終了の合図 |
| `signal_too_early` / `signal_too_late` | | その合図が早すぎた / 遅すぎたと分かった |
| `team_timeout` | `team` | チームタイムアウトの請求 |
| `faulty_substitution` | `by` | 不正交代（交代のつもりで、前の選手が出る前に入ったなど） |
| `illegal_entry` | `by` | 交代ではなく、余分な選手が入った・交代地域から妨害した |
| `official_enters` | `by` | 役員が許可なくコートに入った |
| `ineligible_player` | `by` | 参加資格の無い選手が入った |
| `extra_person_in_bench` | `team` | 交代地域に余分な人がいる |
| `wrong_uniform` / `faulty_equipment` | `by` | 服装か番号の違反 / 危ない用具 |
| `treated_on_court` | `by` | 負傷した選手がコートの上で治療を受けた |
| `return_after_treatment` | `by` `completed_attacks` `excused`? | その選手が戻った。`completed_attacks` は、治療の後に終わった自チームの攻撃の数。`excused` は、ハーフタイムを挟んだか退場の時間が終わった。戻った時点の場面にこれだけを書けばよく、治療からの間のプレーは要らない。ここでは問いにならないので、コートに残れる場合（相手の反則によるけがで、その相手に罰則が出た・ゴールキーパーの頭にボールが当たった）かと、どちらのボールだったかを先に聞く。残れるなら書かない |
| `reported_by_table` | `by` `level` | タイムキーパーかスコアキーパーだけが見た違反 |
| `unwarranted_whistle` | | レフェリー以外の、理由の無い笛 |
| `outside_interference` | | 観客の介入・停電など |
| `neutral_stop` | | 違反が無いのに止めた |
| `referees_differ_on_punishment` | `by` `levels` `agreed`? | 2 人のレフェリーで段階が違う。`levels` は 2 つ並べる |
| `referees_differ_on_team` | `throw` `court_referee` `goal_line_referee` `agreed`? | 2 人のレフェリーで、どちらのボールかが違う |
| `shootout_throw` | `by` `scored` | 7m スローコンテストの 1 本 |

段階（`level`・`levels`・`agreed`）: `none` / `progressive` / `suspension` / `disqualification` / `disqualification_with_report`

段階は、その違反だけの重さ。それまでの罰則は hb4 が数えるので、3 回目の退場で失格になるときも、`disqualification` とは書かない。

### 位置

| `type` | 項目 | 使うとき |
|---|---|---|
| `move` | `by` `to` | 床に触れている点が変わった。歩数は数えない |
| `ball_at` | `at` | ボールの位置 |

座標の決め方は、下の[「座標の決め方」](#座標の決め方)。

## 状態（`state`）

最初の出来事の直前までに決まっていること。書いた所だけでよいが、**書かないと既定の値で判定が進み、問いにならない所がある**。

| 項目 | 中身 | 書かないと |
|---|---|---|
| `period` | `before_game` `first_half` `half_time` `second_half` `overtime1_first` `overtime1_second` `overtime2_first` `overtime2_second` `shootout` `after_game` | **後半** |
| `remaining_seconds` | その前後半の残り秒数 | 要るときに問い |
| `after_final_signal` | 終了の合図の後のスローを行う間 | いいえ |
| `white` / `black` | チームごと（下） | |
| `ball` | ボール（下） | 持つチームは、要るときに問い |
| `stoppage` | 中断中（下） | **プレー中**。中断中だと、交代や行為への問いと再開が変わる |
| `forewarning` | 予告合図が出ている。`passes` は合図の後に通ったパスの数、`extra_pass` は、もう 1 本だけ通せる | **出ていない** |
| `first_throw_off` | 前半にスローオフをしたチーム | 要るときに問い |
| `last_goal` | 最後に認めた得点。`team` と、次のスローオフの笛が鳴ったか（`fixed`） | 無い |
| `positions` | `players`（人ごとの点）・`ball`・`white_defends`（`x0` / `x40`） | 計算しない |
| `settings` | 大会の設定（下） | **IHF の本則** |

**チーム**（`white` / `black`）:

- `goalkeeper`: 番号。いなければ `null`。書かないと **1 番がいる**
- `records`: `{"4": {"warnings": 1, "suspensions": 2, "disqualified": false}}`。鍵は背番号か役員の A〜E。書かないと **誰も罰則を受けていない**
- `goals`: 得点。書かないと **0 対 0**。終了の合図では、それでも勝ちか同点かの注記が返るので、得点を書かなかったなら答えに入れない
- `timeouts`（取ったチームタイムアウトの `period` と `remaining_seconds`）、`shootout`（`taken` と `goals`）

**ボール**（`ball`）:

- `possession`: 攻めているチーム。守る側・攻める側はこれで決まる
- `last_touch`: 最後に触れた人
- `handling`: 今持っている人と経過。`by` のほかに `phase`（`held` / `bouncing` / `tossed`）、`steps`、`held_seconds`、`airborne_catch`、`dribble_used`、`caught_shot`。書かなければ、持ったばかりで歩数もドリブルも無い
- `flight`: 飛んでいるボール。`by` と `kind`（`pass` / `shot`）、`blocked`、`rebounded`、`dribble_used`
- `in_goal_area`: ゴールエリアの床にあるボール。`area` と `motion`
- `thrower` / `thrown`: 今スローをした人と、そのスローの種類

受ける所から出来事で書けるなら、`handling` や `flight` は書かない（途中から始めると、使った歩数やドリブルを書き落としても気付けない）。

**中断中**（`stoppage`）: スローの場面はここから始める。

```json
{"stoppage": {"restart": {"throw": "seven_metre_throw", "team": "white", "spot": "seven_metre_line", "whistle": true}}}
```

- `restart` は 4 つとも書く。`whistle` は、再開に笛が要るか（スローオフと 7m スローはいつも `true`）
- `throw` と、いつもの `spot`: `throw_off` は `centre` / `throw_in` は `where_crossed_side_line`（角は `corner`、天井は `nearest_side_line`）/ `goalkeeper_throw` は `goal_area` /
  `free_throw` は `infraction`（ほかに `ball`・`better_of_infraction_and_ball`）/ `seven_metre_throw` は `seven_metre_line`
- `whistled`（笛がもう鳴った）と、`given`（この中断の間に出た罰則。`to`・`kind`・`reduction_minutes`）は、要るときだけ。
  `kind` は `warning` / `suspension` / `disqualification` / `team_reduction` / `report_only`
- `before_signal`・`period_start`・`accepted` は hb4 が次の状態へ渡すためのもの。手では書かない

**大会の設定**（`settings`）: `max_passes_after_forewarning`（既定 4）、`team_timeouts`（`one_per_half` / `three_per_game`）、`injured_player_sits_out`、`throw_off_area`

## 判断（`judgments`）

hb4 が聞いてきた鍵だけを書く（聞かれない鍵を書くとエラー）。鍵は `e<出来事の番号>.<名前>`。文と選べる答えは、返ってきた `question` のものを使う。

| 名前 | 何を決めるか |
|---|---|
| `severity` | どんな反則か行為に見えたか。段階（罰則の重さ）の名前ではなく、見えたことで選ぶ |
| `attack_continues` | 違反があっても、相手は攻撃を続けられたか |
| `clear_chance` | 相手の明らかな得点チャンスが失われたか |
| `denies_chance` | 最後の 30 秒に、相手のシュートかチャンスを妨げたか |
| `last_30_seconds` | 最後の 30 秒だったか |
| `possession` | どちらのボールだったか |
| `loses_ball` | 攻める側の違反の後、相手がすぐにボールを得たか。スローの違反なら、投げた側がすぐに失ったか（得点したなら `false`） |
| `last_touch` | 最後に触れたのはどちらか・誰か |
| `gains_advantage` | ゴールエリアに入って得をしたか |
| `empty_goal_shot` | 空のゴールへの、邪魔されないシュートだったか |
| `ball_and_body_controlled` | ゴールキーパーが、エリアの中でボールと体を収めていたか |
| `saving_in_goal_area` | ゴールキーパーがエリアの中で守る動きだったか |
| `would_have_reached_ball` | ゴールキーパーとぶつからなければ、ボールに届いたか |
| `actively_prevents` | スローを積極的に妨げたか |
| `throw_affected` | 妨害で、スローがうまくできなかったか |
| `who_interfered` | 近すぎた相手のうち、スローを妨げたのは誰か |
| `affects_play` | フリースローラインの中の味方が、プレーに影響したか |
| `near_centre` | スローオフの位置を、中央とみなせるか |
| `goal_scored` | そのスローで得点になったか |
| `already_told` | コートの外に立つことを、前にも注意されていたか |
| `significant_or_repeated` | 7m スローコンテスト中の行為が、重大か繰り返しか |
| `first_throw_off` | 前半にスローオフをしたのはどちらか |
| `opponent_had_ball_since` | 前のチームタイムアウトの後、相手がボールを持ったか |
| `exempt` | 治療を受けても、コートに残れる場合に当たるか |
| `would_have_scored` | 介入が無ければ、必ず入っていたか |

## 座標の決め方

```json
{
  "state": {
    "ball": {"possession": "white", "handling": {"by": "white:7"}},
    "positions": {"players": {"white:7": [[33.0, 10.0]]}}
  },
  "events": [{"type": "move", "by": "white:7", "to": [[33.5, 10.0], [34.0, 10.2]]}]
}
```

- 単位は m。原点はコートの角で、x が長さ 0〜40、y が幅 0〜20。y = 0 は交代ベンチのある側。ゴールは (0, 10) と (40, 10)
- 選手は、床に触れている点（足・手・膝など）を 1 つ以上並べる。宙にいる間は空の `[]`
- 足は点で書くので、ラインに一番近い所（つま先か、かかと）を書く。距離は、一番近い点どうしで測る
- 白が守るのは x = 0 の側。逆なら `positions` に `"white_defends": "x40"` を書く。後半になっても自動では入れ替えない
- 動いたら `move`、ボールの位置は `ball_at`。歩数は `move` では数えない（`foot` で書く）
- 止める判定が出ると、選手とボールの位置は消える。スローの前に、並び直した位置を書く
- `take_throw` に `fault` を書くと、位置からは計算せず、書いた違反で裁く
