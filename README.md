# handball4agents

ハンドボールの場面を渡すと、競技規則での判定が返る道具です。Claude Code や Codex などの AI エージェントに頼んで使います。

基準は IHF の競技規則（英語版 2025-07-01）です。

## できること

- **場面を判定する**: 「速攻で走っている選手を、後ろから引き倒した」のように文章で聞くと、罰則と再開のしかたを、条番号を付けて答えます。勢いや倒れ方のように見た人にしか分からないことは、エージェントが聞き返します
- **プレーを再生する**: ジャンプシュートなどのプレーを、棒人形で動かして見られます。同じプレーをそのまま判定できます
- **並びと攻めの動きを見る**: 守りの 6-0・5-1、攻めの 3-3・2-4 などの並びを切り替え、パス回しからシュート、得点の後のスローオフ、返しの攻めまでを続けて再生します

## 始め方

[Rust](https://www.rust-lang.org/ja/tools/install) と git を入れてから:

```sh
git clone https://github.com/kinjo-ryura/handball4agents.git
cd handball4agents
```

このフォルダで Claude Code か Codex を起動して、話しかけてください。あとはエージェントが案内します。

## 注意

- 公式の判定ではありません。競技規則のうち、どの条文を扱えるかは [docs/coverage.md](docs/coverage.md) にあります
- 競技規則の条文は、このリポに含みません。条番号と、自分の言葉での要約だけを書いています。条文は公式の規則書で確かめてください
- 動きの数字には、仮に置いた値が混じっています。どれが測った値でどれが仮の値かは [docs/play.md](docs/play.md) と [docs/formation.md](docs/formation.md) に書いています

## もとにした資料

- 競技規則: IHF [Rules of the Game（Indoor Handball・2025-07-01）](https://www.ihf.info/sites/default/files/2025-07/09A%20-%20Rules%20of%20the%20Game_Indoor%20Handball_E.pdf)
- 判定の確かめ: 日本ハンドボール協会の競技規則問題集 2026 の答えと照合しています。照合のデータは、このリポに含みません
- 動きの数字の一部は、EIGD-H（Biermann ら 2021・CC BY-NC-SA 4.0）から測った値です。データそのものは、このリポに含みません

## ライセンス

[MIT](LICENSE)
