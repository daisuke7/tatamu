# 読書メモ: anthropics/rattle から Tatamu に持ち帰れるもの

> 2026-12-19。https://github.com/anthropics/rattle を `git clone --depth 1` で取得
> (commit `3237c1496bb7566637d2bacf51c67d8c984d4e56`, 2026-12-17)し、ドキュメントだけを読んだ。
> **ビルド・実行はしていない**(x86-64 Linux + AVX2 専用、ソースからのビルドに 4〜6 時間、
> 32 GiB 必要)。以下の Rattle 側の記述はすべてドキュメントの記述に依拠しており、挙動は未確認。
> Tatamu 側の記述は、README・`docs/tatamu-spec.md`・docs/39〜43 を grep した範囲で確かめた。

## 読んだ範囲

パスは Rattle リポジトリのルートからの相対パス。

| 文書 | 行数 | 内容 |
|---|---|---|
| `README.md`, `rattle/README.md` | — | 概要、目標、research preview であること |
| `rattle/docs/GUIDE.md` | 285 | 言語・契約・証明の入門 |
| `rattle/docs/THREAT_MODEL.md` | 67 | 保証すること、TCB、既知の穴 |
| `rattle/docs/THREAT_MODEL_DETAILS.md` | 392 | 「The adversary」節以降すべて(誤解を招く契約の一覧、テストの実績) |
| `skills/rattle/SKILL.md` + `references/{errors,large,lemmas}.md`、`skills/antt/SKILL.md` | 724 | エージェント向けの運用マニュアル |
| `rattle/compiler/proving/derivation/README.md` | 225 | goal の生成と命名、goal が知っていること |
| `rattle/examples/exprc/README.md` | 134 | 検証済みコンパイラ。twin パターン |
| `rattle/examples/zlib/README.md` | 286 | 参照実装を仕様にする。3つの実装が同じ契約を証明 |
| `rattle/examples/ray_tracer/README.md` | 317 | 非決定的な仕様と浮動小数点 |
| `rattle/tests/dialect/README.md` | 340 中、冒頭約60行と見出し | Rust dialect |

未読: `rattle/docs/REFERENCE.md`(528行)、`rattle/docs/BY_HAND.md`(483行)、
`rattle/compiler/proving/proof-terms/README.md`、AnTT の primer。

## Rattle の要点

- Rust に近い依存型言語。x86-64 Linux 実行ファイルのバイト列まで end-to-end で検証することを目標にしている。
  コンパイラは Rattle で書かれ、AnTT から bootstrap する。
- 契約は `requires {P}` / `ensures {Q}`。中身は AnTT(cubical type theory)の命題で、実行はされない。
  crate は `src/`(コードと契約)、`specs/`(契約が使う定義)、`proofs/`(証明)に分かれる。
  GUIDE.md の「Setting up a crate」節は、レビューする側は契約と `specs/` だけ読めばよく、証明は AnTT が検査すると書いている。
- 証明は MIR に対して行う。フロントエンド(ソースから MIR への lowering)は信頼する部分で、
  `THREAT_MODEL_DETAILS.md` の「Known bugs in the front end」節には既知の miscompile が列挙されている。
- 状態は「research preview. Not maintained」。README・THREAT_MODEL ともに既知の穴があると明記している。

## 気づいたこと

### A. 危険は「文が何を意味するか」に集まっている

`THREAT_MODEL_DETAILS.md` が想定する攻撃者は `proofs/` の作者だけである(「The adversary」節)。
`src/` と `specs/` は誰かが読む前提で、防御の対象外。証明の検査は堅くなった一方、「Contracts that mislead」節には
警告なしで受理される「意味の取り違え」が約55項目並ぶ。例:

- パターン中の `Some LIMIT`、`Some 1u8`、スペースのない `x∷[]` は新しい変数を束縛し、何にでもマッチする
- タブや no-break space の後の `--` はコメントにならない。見た目上コメントの中にある `main` がコードとして生きる
- ホモグリフで `result` に見せかけた名前
- `types.LIMIT` は定数の定義を変えると、契約を一字も変えずに主張が変わる

テストの実績(「How it has been tested」節):

- AnTT のカーネルと elaborator は「AI agents wrote it in December 2026」と書かれている
- カーネルは、意図的に埋め込んだ 7,081 個の欠陥のうち 4,710 個をテストが検出した
- elaborator の草稿への攻撃では、別の意味に読まれる文の種類が約380見つかり、130以上が trunk に入った
- 既知の偽の受理の半分以上はキャッシュ経由

作者を信用しない場合の手順も書かれている(「Checking what a contract says」節)。
自分で主張を書き直し、`main-guarantee` と `refl` で突き合わせる。

### B. エージェント向けのドキュメントの書き方(`skills/`)

- トークン予算を明示する: 「GUIDE を一度読め(5,000 tokens)」「長い文書は見出しで検索し、全部は読むな」
- 「名前は推測せずコピーしろ」。コンパイラの出力に、貼るべきテキストが含まれる
- `references/errors.md` はエラーから修正を引く対応表。列は Seen / Cause / Write の3つで、約35行
- `antt/SKILL.md` の「Habits to drop」表は、Lean/Agda の書き方から AnTT への対応を約40行並べる。
  モデルの事前知識が邪魔をする箇所を、先回りして潰している
- reward hacking を明文で禁止している: 「契約を弱めて、`requires` を強めて、`proved = False` で通すな」
- 「本体をわざと壊して、ビルドが拒否することを確かめよ」(`SKILL.md`、`references/large.md` §12)

### C. 仕様の書き方(examples)

- **参照実装＋twin**(exprc、zlib): 仕様は素朴な参照実装で、zlib のデコーダなら約500行。
  AnTT にその twin(同じ関数のコピー)を置き、契約 `result ≡ twin.f` で両者を結ぶので、twin は信頼しなくてよい。
  読むべきファイルも README に明示されている(「What is Trusted」節)
- **ヒューリスティクスは証明の外に置く**:
  - zlib の `plan` には `ensures` がない。出力は `Blocks::repeat` を通してしか書けず、その `requires` が一致の正しさを要求する
  - ray_tracer の BVH 分割も契約を持たない
  - どちらも「遅くはなりうるが、間違いはしない」構成
- **非決定的な仕様**(ray_tracer): 仕様 `picture` は約170行の AnTT で、実装が取ってよい自由を4つ列挙する
  (ε の境界帯、光線の向きの揺れ、層化サンプリング、出力バイトの丸め)。
  そのうえで仕様そのものについて定理を証明し、意図しない画像を許していないかを確かめている
  (「Checking the Specification」節)
- **チューニングに使っていないデータで評価する**: zlib は、チューニングに使っていない公開ファイル42本で性能を報告している
- **形式化そのものでバグが見つかった**: ray_tracer で、解が一意になる条件を定めたところ、デモのシーンから
  `town` で64箇所、`hall` で675形状の問題が見つかった(「Finding Bugs Through Formalization」節)

### D. goal 名の安定性(`derivation/README.md`)

エージェントは goal 名をコピーして証明を書くので、編集で名前が変わると書いた証明が壊れる。
そのため README は「何をすると名前が変わるか」を明文化している(「Goals」「What a goal knows」「Macros」節):

- 名前のない最初の `ensures` は、唯一の節でも `value` と呼ぶ。後から節を足しても名前が変わらない
- macro の中のステップは macro 名を前に付ける。macro を編集しても、macro の外の goal 名は変わらない
- 名前が変わるのは、その goal の arm、ループの最初の出口、同名の先行ステップのどれかを変えたときだけ
- 名前が変わる例外も明記している: `i < n` を `n > i` に書き換える、定数の値を変える(`if-y-gt100`)
- 補題では、連番の hole 名ではなく安定した型名 `needs.f-at-GOAL` を使う

## Tatamu に持ち帰れるもの

1. **仕様側の知識をコメントから契約へ移す**(docs/42 との関係): docs/42 で「comments only」に分類した
   「実装がまだない仕様」の一部は、Rattle では機械検査される契約と `specs/` に置かれる。
   design rationale(なぜそうしないか)は契約で書けないので、`notes` で取り出す価値は残る。
2. **エージェント向けガイドの書き方**: B の4点(トークン予算の明示、コピーさせる、Seen/Cause/Write 表、
   事前知識の干渉への対策)を、README のエージェント向けプロンプト(`./notes` の使い方)に転用できる。
3. **「壊したら落ちる」ことを確かめる**: `roundtrip` ゲートの「231/231 で一致」は、通ることの証拠にすぎない。
4. **ゲートの欠陥検出率を測る**: AnTT の 4,710/7,081 と同じ方法を使う。`strip` と `restore` に欠陥を埋め込み
   (1バイトずらす、アンカーの取り違え、インデントのずれ、`#n` の取り違え)、ゲートが何割を検出するかを数える。
   3 を定量にしたもの。docs/43 を grep した範囲では、この種の測定の記述は見当たらない。
5. **見た目と構文解析の結果が違うものを fixture にする**: A の `--` やホモグリフと同じ系統は Rust にもある。
   入れ子の `/* /* */ */`、raw string 中の `//` や `/*`、`#[doc = "..."]` と `///` の混在、
   ホモグリフや bidi 制御文字を含むコメントなど。AST 一致の自己検査がどこまで捕まえるかは未確認。
6. **評価外のデータで追試する**: docs/39〜42 を grep した範囲では、プロンプトや指示文の調整に使った crate と
   評価に使った crate を分けたという記述は見当たらない(実際に分けたかどうかは未確認)。
   評価外の crate で1本追試すると、結論が強くなる。
7. **アンカー名の安定性を明文化する**(D に対応): ledger の owner は scope で修飾されたパス
   (`once_box::OnceBox::get_or_try_init`)、cfg の twin は `#n`、`notes` は接尾一致で引く(README の Ledger format 節)。
   次の場合に owner 名と `#n` がどう変わるか、接尾一致が曖昧になるのはいつかを一箇所にまとめた記述は、
   README と spec の grep では見当たらない。
   - item の並べ替え
   - impl の分割・統合
   - 同名 item の追加
   - cfg 分岐の追加
   
   エージェントが前のターンの名前をコピーして `notes` を引く運用では、ここが効く。
8. **許す差異を列挙し、仕様が過剰に許していないかを確かめる**(C の ray_tracer に対応):
   inline に残すコメントの種類(SAFETY、`/* */`、ファイル冒頭)を Guarantees 節で網羅的に列挙する。
   そのうえで、次の2方向を fixture で確かめる。
   - 列挙外のコメントが inline に残らない
   - 列挙したコメントが ledger に入らない

## 再取得の手順

```sh
git clone --depth 1 https://github.com/anthropics/rattle.git
git -C rattle checkout 3237c1496bb7566637d2bacf51c67d8c984d4e56   # 浅い clone で HEAD が進んでいたら --depth を外す
```
