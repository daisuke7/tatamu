# roundtrip ゲートの欠陥検出率 — 17件の欠陥を埋め込んで測る

> 2026-12-19 実施。対象は commit `991e82c` の `tool/`。docs/48 の持ち帰り 3・4 を実施したもの。
> 「231/231 でバイト一致」はゲートを通ることの証拠であって、壊れたときに落ちることの証拠ではない。
> そこで tool のソースに欠陥を1件ずつ埋め込み、どの検査が捕まえるかを数えた。
> ハーネス・プローブ・生データは `experiments/fault-injection/` にある。**ゲート本体には手を入れていない。**

## 1. ゲートの構成

| 記号 | 検査 | 実装 | 何が起きると失敗するか |
|---|---|---|---|
| G1 | strip の前後で AST が一致する(doc 属性は除いて比較) | `tool/src/strip.rs:1211` `ast_equal_mod_docs`、判定は `:1269-1276` | `AST-MISMATCH` で `strip` が非0終了 |
| G2 | fixpoint: strip1 と strip2 で `.rs` と `.doc.md` が一致する | `strip.rs:1316` | `roundtrip` が非0終了 |
| G3 | 元ファイルと restore 結果がバイト一致する | CLI は `strip.rs:1322-1328` で**表示するだけ**。`tool/tests/roundtrip.rs` の `assert_eq` だけが落とす | テストの失敗 |
| G4 | lens: `notes hard` と `notes twin` の2回の問い合わせ | `tool/tests/roundtrip.rs` | テストの失敗 |

CI(`.github/workflows/ci.yml`)が実行するのは `cargo test` で、G1〜G4 すべてを fixtures と tool/src(自分自身のソース)に対して回す。
一方、README は CLI について "the gate: strip∘restore∘strip fixpoint + byte equality" と説明しているが、
CLI 単体の終了コードに反映されるのは G1 と G2 だけである。

## 2. 方法

- `tool/` を作業用ディレクトリにコピーし、`experiments/fault-injection/harness.py` で次を欠陥1件ずつ繰り返した。
  1. ソースを置換して欠陥を埋め込む(置換前の文字列が1回だけ現れることを確認する)
  2. `cargo build --offline --release`
  3. `tatamu roundtrip` を fixtures と self に対して実行し、終了コード・`AST-*` の状態・fixpoint の失敗数・バイト一致数を記録する
  4. `cargo test --release --test roundtrip` を実行し、テストごとの合否を記録する
  5. ソースを元に戻す
- コーパスは CI と同じ範囲(`tool/tests/fixtures` の2ファイルと `tool/src` の7ファイル)。外部 crate は使っていない。
- 欠陥を埋め込まない baseline では、すべての検査が通った(exit 0、2/2・7/7 でバイト一致、テスト3件とも ok)。
- どの検査にも捕まらなかった欠陥は、さらに次の2段階で切り分けた。
  - `classify.py`: strip の出力が baseline から変わったか。変わっていなければ、コーパスにその欠陥が効く箇所がない
  - `probe.py`: 該当する箇所を含む合成ファイル `probe/p.rs` で害が出るか

欠陥は `harness.py` の表 `F` に置換前・置換後の文字列ごと記録してある。

## 3. 結果

○ = 検出、— = 検出せず。CLI の列は、fixtures と self のどちらかで終了コードが非0になったかを表す。

| ID | 埋め込んだ欠陥 | CLI | G1 | G2 | G3(テスト) | G4 | 判定 |
|---|---|---|---|---|---|---|---|
| A1 | テールコメントがある行で、コード末尾の1文字を落とす | ○ | —(`AST-SKIP`) | ○ | ○ fixtures | — | 検出 |
| A2 | 文字列リテラル中の `//` をコメントと誤認する | — | — | — | ○ self | — | テストだけが検出 |
| B1 | `esc` が行頭の `#` をエスケープしない | — | — | — | — | — | **すり抜け(コーパスに該当箇所なし)** |
| B2 | `unesc` が先頭の `\` を外さない | ○ | — | ○ | ○ | — | 検出 |
| B3 | インデントのデルタの符号を無視する | — | — | — | — | — | **すり抜け(コーパスに該当箇所なし)** |
| B4 | テールコメントの桁揃えのデルタが1ずれる | ○ | — | ○ | ○ fixtures | — | 検出 |
| B5 | アンカーの終端を右から探す(docs/38 §2-8 の回帰) | ○ self | — | ○ self | ○ self | — | 検出(self だけ) |
| B6 | `#n` の序数が0始まり(strip と restore で共有) | ○ | — | ○ | ○ | — | 検出 |
| C1 | SAFETY コメントを ledger に送る | — | — | — | — | — | **すり抜け(出力は変わる)** |
| C2 | 単独行の plain な `/* */` を keep_whole にしない | — | — | — | — | — | 等価変異(出力が変わらない) |
| C3 | item の doc を ledger に書かずに捨てる | — | — | — | ○ | ○ | テストだけが検出 |
| D1 | owner に親スコープを付けない | — | — | — | — | — | **すり抜け(出力は変わる)** |
| D2 | cfg twin の節の suffix が1ずれる(2つ目が `#3`) | ○ | — | ○ | ○ fixtures | — | 検出 |
| D3 | `split_owner_shadow` が `#n` を解釈しない | ○ | — | ○ | ○ fixtures | ○ | 検出 |
| E1 | docs/38 §2-1 の修正を戻す(`//` より後の `/*`) | ○ | ○ fixtures | ○ self | ○ | ○ | 検出 |
| E2 | docs/38 §2-2 の修正を戻す(cfg twin のシャドウ節) | ○ | — | ○ | ○ fixtures | — | 検出 |
| E3 | docs/38 §2-3 の修正を戻す(restore 側での複数行属性の遡り) | — | — | — | ○ fixtures | — | テストだけが検出 |

**集計**(等価変異の C2 を除いた16件):

| 範囲 | 検出数 | 率 |
|---|---|---|
| CI 全体(G1〜G4) | 12 / 16 | 75% |
| CLI 単体の終了コード(README が「ゲート」と呼ぶもの) | 9 / 16 | 56% |
| G1 単独 | 1 / 16 | 6% |

## 4. 見つかったこと

### 4.1 CLI の終了コードにバイト一致が入っていない(A2・C3・E3)

この3件はバイト一致を崩すが fixpoint は保つので、`tatamu roundtrip` は exit 0 で終わる。
特に C3 は、**doc が丸ごと消えても CLI が成功を返す**ことを示す。
- G1 は doc を比較から外しているので見えない。
- G2 は、strip1 と strip2 の両方で doc が消えているので一致してしまう。

CI では `tests/roundtrip.rs` の `assert_eq` が捕まえるが、利用者が自分の crate で CLI を回す使い方では素通りする。
README の "the gate: … + byte equality" という記述と、実装が合っていない。

### 4.2 G1 が「strip 後に構文解析できない」をスキップとして扱う(A1)

A1 では、`pub a: u32,  // aligned tail` の `,` が落ち、strip の出力が syn で構文解析できなくなった。
ところが `ast_equal_mod_docs` は構文解析エラーを `Err` で返し、`strip_dir` はこれを
`AST-SKIP` として扱って失敗に数えない(`strip.rs:1275`。`bad` を増やすのは `Ok(false)` の場合だけ)。

元ファイル自体が構文解析できない場合(マクロの多い crate)にスキップするのは妥当である。
しかし「元は構文解析できるのに、strip 後はできない」は、コードを壊した確実な証拠である。
A1 は G2 がたまたま捕まえたが、G1 自体は機能していなかった。

### 4.3 対称な欠陥は G4 以外では捕まらない(D1)

D1 では、ledger の節名が `inner::f` から `f` に変わる。strip と restore の両方が同じ名前を使うので、G2 と G3 は一致する。
害は lens で出る。`tatamu notes <dir> inner::f` は baseline では節を返すが、
D1 では `no sidecar notes for inner::f` で失敗する(`d1probe` で確認)。

G4 は `notes hard` と `notes twin` の2回しか問い合わせない。しかも接尾一致なので、修飾が消えても当たってしまう。
エージェントが `owners` の出力や前のターンの名前をコピーして `notes` を引く運用(docs/48 の持ち帰り 7)では、
これがそのまま取得の失敗になる。

### 4.4 Guarantees に書いた性質を検査していない(C1)

C1 では、fixtures の `// SAFETY: kept inline` とその継続行が ledger(`~ above` エントリ)に移る。
restore では元の位置に戻るので G1〜G3 は通る。
しかし README の Guarantees 節「SAFETY comments … stay inline」に違反している。
**strip 後のコードを読むエージェントから SAFETY の根拠が見えなくなる**。
(docs/41 は危険な知識が外部化された側にある課題を扱っており、SAFETY が inline に残ることは前提にしていない。
したがって C1 の影響を docs/41 の結果は測っていない。)

### 4.5 fixtures に該当箇所がない(B1・B3、B5 も危うい)

`probe/p.rs` で害を確かめた。

- **B1:** doc 本文の行頭が `## ` の場合(rustdoc の小見出し)、ledger 上で節見出しとして読まれる。
  その結果、後続の doc 行が消え、G2 と G3 で失敗する。行頭が `# ` の場合は節見出しと衝突せず、害は出なかった。
  fixtures と tool/src にはどちらの行もない。
- **B3:** アンカーより左にあるコメント(`above-2`)が、右に4桁ずれて復元される。G2 と G3 で失敗する。
  fixtures には正のデルタ(`above+4`)しかない。
- **B5:** 検出したのは self のコーパスだけである。fixtures にはコメント中に `` `: `` を含む行がなく、
  tool/src 自身のコメントに頼って検出している。ソースのコメントを書き換えると、この検出は消える。

C2 は `probe/p.rs` の単独行 `/* … */` でも出力が変わらなかったので、等価変異と判定した(1つのプローブによる判定)。

### 4.6 その他(欠陥の埋め込みとは別に気づいた点)

`collect_strip` は、owner のない doc 行を `eprintln!("strip: dropping doc lines …")` で捨てて処理を続ける
(`strip.rs:696-701`)。これは既存の、doc が消える経路である。CLI の終了コードには反映されない。
baseline ではこの経路を通った件数は0件だった。E1 を埋め込んだ状態の self 実行では、この経路で3件が捨てられた。

## 5. 修正案(未実施)

| # | 内容 | 対象の見つかったこと | 想定する規模 |
|---|---|---|---|
| 1 | `roundtrip` を、バイト一致の失敗でも非0で終了させる(または `--require-exact` を既定にする) | 4.1 | `strip.rs:1332` 付近に1条件 |
| 2 | G1: 元ファイルが構文解析でき、strip 後ができない場合は失敗に数える | 4.2 | `strip.rs:1269-1276` |
| 3 | lens のゲートを全節に広げる: ledger の各節名で `notes` が当たり、`owners` の項目と整合することを確かめる | 4.3 | `tests/roundtrip.rs` にテスト1件 |
| 4 | Guarantees の検査: strip 前後で、SAFETY・plain な `/* */`・ファイル冒頭のコメントの行数が inline で保たれることを assert する | 4.4 | 同上 |
| 5 | fixtures に `/// ## 見出し`、左にずれたコメント、`` `: `` を含むコメントを追加する | 4.5 | `tests/fixtures/hard.rs` |
| 6 | owner のない doc の破棄を、警告ではなく失敗にする(または ledger の孤児節として保存する) | 4.6 | `strip.rs:696-701` |

1〜5 を入れた後に同じハーネスを回せば、検出率の変化を測れる(1 で A2・C3・E3 が CLI でも検出、
3 で D1、4 で C1、5 で B1・B3 が検出、になるはず。いずれも未確認)。

> **訂正(§8 で実装したときに判明):** 3 の「`owners` との整合」では D1 を検出できない。
> `owners` は `item_spans` → `owner_walk` → `qualify_owner` を経由しており、ledger と同じ命名コードを共有しているからである。
> 実装では、syn で item のパスを独立に数え上げる oracle と突き合わせる方式に変えた。

## 6. 限界

- **欠陥はコードを読んだうえで手で選んだ。** 捕まりにくそうな箇所を意図して選んでいるので、検出率は無作為な変異の場合より低めに出ている可能性がある。
  逆に、機械的な変異(cargo-mutants など)は試していない。
- コーパスは CI と同じ fixtures と tool/src だけである。README の 10 コーパス・231 ファイルでは回していない。
  B1 のような `## ` の doc 行は、実際の crate には現れる可能性が高い(未確認)。
- 等価変異の判定(C2)と、B1・B3 の実害の確認は、それぞれ1つの合成ファイルによる。
- `results.json` は1回の実行結果である。ビルドと実行は決定的なので、再実行で同じ結果になると見込んでいる(再実行による確認はしていない)。

## 7. 再現手順

```sh
W=$(mktemp -d)
rsync -a --exclude target tool/ $W/tool/
cp experiments/fault-injection/*.py $W/ && cp -R experiments/fault-injection/probe $W/
cd $W/tool && cargo build --offline --release && cd $W
python3 harness.py "$W/tool" "$W/results.json"            # 全17件 + baseline
python3 harness.py "$W/tool" "$W/r.json" C1 D1            # 特定の欠陥だけ
python3 classify.py B1 B3 C1 C2 D1                         # strip 出力が baseline から変わったか
python3 probe.py BASE B1 B3 C2                             # probe/p.rs での実害の確認
CORPUS=$W/tool/tests/fixtures python3 probe.py A1          # 任意のコーパスで1件
```

`harness.py` は `$W/src.pristine` に元のソースを退避し、終了時に `tool/src` を元に戻す。
python3 は 3.9 で確認した。

**注意(途中で直した不具合):** 当初のスクリプトは、`shutil.copytree` でソースを戻していた。
copytree は元ファイルの mtime を保つため、ファイルを1つも書き換えない実行では cargo が再ビルドせず、
直前の欠陥入りバイナリがそのまま使われていた。現在のスクリプトは、戻した直後に全ファイルの mtime を更新する(`restore_src`)。

影響の範囲は次のとおり。
- `harness.py`: 各欠陥の実行(baseline を含む)は必ずファイルを書き換えるので、影響を受けない。
  修正版のスクリプトで、HEAD の clean なコピーから全件を再実行し、`results.json` と全件一致することを確認した。
- `classify.py` と `probe.py`: 修正版で再実行し、§4.3〜4.5 の結論が変わらないことを確認した。

## 8. 修正の実装(2026-12-19、同日)

§5 の 1〜5 を `tool/` に入れた。6(owner のない doc の破棄)は今回は入れていない。

| # | 実装 | 場所 |
|---|---|---|
| 1 | `roundtrip` は、fixpoint の失敗・**バイト一致の失敗**・inline 保証の失敗のどれでも非0で終了する | `strip.rs` `roundtrip_dir` の末尾 |
| 2 | 元ファイルが構文解析でき、strip 後が構文解析できなければ `AST-MISMATCH` として失敗に数える | `strip.rs` `strip_dir` |
| 3 | 新規 `tool/src/oracle.rs` の `item_paths`: syn で item のパスを独立に数え上げる(mod・impl の self 型の末尾・trait・enum の variant とフィールド・struct のフィールド・fn 内の item・`macro_rules!`)。ledger の各節名(`#n` を除き、`use` の節と `(mod)` は対象外)がこの集合にない場合は `unknown owners` として報告する。**CLI では報告だけにする**(syn からマクロ本体の中の item は見えず、誤検知が出るため。§9.2)。テストは、fixtures と self で0件であることを assert する | `oracle.rs`、`roundtrip_dir`、`tests/roundtrip.rs` |
| 4 | `oracle::inline_counts`: SAFETY 行(継続行を含む)と非 doc の `/*` 開始の数を、元ファイルと strip 後で比べる。一致しなければ失敗 | 同上 |
| 5 | 新規 fixture `tool/tests/fixtures/edge.rs`: `/// ## Details`、左にずれたコメント(`above-2`)、`` `x`: `` を含むコメント | `tests/fixtures/edge.rs` |

ファイル冒頭のコメント(Guarantees の3つ目)は、数え方を定義しにくいので 4 の対象から外した。

**回帰の確認**(同じ17件を修正後の `tool/` に流した。`results-after-fix.json`):

| 範囲 | 修正前 | 修正後 |
|---|---|---|
| CI 全体 | 12/16 | **16/16** |
| CLI 単体の終了コード | 9/16 | **15/16**(D1 だけは報告のみなので exit 0) |
| baseline | すべて通過 | すべて通過(fixtures 3/3、self 8/8、unknown owners 0) |

§3 の予測どおりの結果である。答えを見てから作った修正で同じ問題を解き直したことになるので、
これはゲートが強くなったことの証拠ではなく、回帰テストとして扱う。

## 9. 実コーパスでの結果(修正後のゲート)

手元にある crate のソース(cargo registry の版)と、corvid・tool 自身で回した。
docs/43 の 10 コーパスのうち、once_cell は手元に checkout がないので含めていない。
docs/43 で使った版と同じかどうかは記録がなく、確認できない。

| コーパス | ファイル数 | fixpoint | バイト一致 | inline 保証 | unknown owners |
|---|---|---|---|---|---|
| serde_core 1.0.229 | 19 | 0 | 19/19 | 0 | 13 |
| serde 1.0.229 | 24 | 0 | 24/24 | 0 | 14 |
| serde_derive 1.0.229 | 28 | 0 | 28/28 | 0 | 5 |
| regex 1.13.1 | 12 | 0 | 12/12 | 0 | 0 |
| regex-syntax 0.8.11 | 33 | 0 | **32/33** | 0 | 5 |
| regex-automata 0.4.18 | 72 | 0 | 72/72 | 0 | 41 |
| memchr 2.8.3 | 45 | 0 | 45/45 | 0 | 4 |
| corvid | 5 | 0 | 5/5 | 0 | 0 |
| tool/src(self) | 8 | 0 | 8/8 | 0 | 0 |

生データは `experiments/fault-injection/corpus/`(`summary.txt`、`unknown-owners.txt`)にある。

### 9.1 バイト一致の失敗が実際の crate で1件見つかった(regex-syntax `hir/mod.rs`)

```
<     ///		hir1.properties(),
>     /// 		hir2.properties(),
```

`///` の直後がタブの doc 行(4行×2箇所)が、restore で `/// `(スペース付き)に戻される。
原因は次のとおり(コードを読んでの判断で、修正による確認はしていない)。
- strip: `t[3..].strip_prefix(" ").unwrap_or(&t[3..])` はスペースがない行をそのまま保存する。
- restore: `format!("{ind}/// {d}")` が空でない行に必ずスペースを付ける。

fixpoint は保たれるので、**修正前の CLI はこのファイルで exit 0 を返していた**。
clean な HEAD のバイナリで、`byte-exact restores 32/33` かつ exit 0 であることを確認した。
§4.1 の穴が実際の crate で起きていた例である。

README の "zero known inexactness classes" と "231/231" は、少なくともこの版の regex-syntax には当てはまらない。

### 9.2 unknown owners 82件の分類

| 分類 | 件数 | 判定 | 例 |
|---|---|---|---|
| フィールド名の先頭の `r` が落ちる | 10 | **tatamu のバグ**: `field_name` の正規表現 `r?#?(\w+)` の `r?` が、raw identifier の `r#` ではなく先頭の `r` を食う | `reverse: DFA` → `Regex::everse`、`rev_eoi` → `ev_eoi`、`range` → `ange`、`rhs` → `hs` |
| impl のジェネリクスにある `->` で型名を誤る | 23 | **tatamu のバグ**: `impl_target` の `<[^{]*?>` が、`F: Fn() -> T` の `->` の `>` で止まり、self 型を `T` と読む | `impl<T: Send, F: Fn() -> T> Pool<T, F>` の中の `get` → `T::get`、`inner::T::put` など(regex-automata の `util/pool.rs`・`util/lazy.rs`) |
| `use` の節に親スコープが付く | 10 | oracle の誤検知。`use` の節を除外する条件が `use ` で始まる名前だけで、`tests::use super` を拾った | `tests::use super`、`content::use lib` |
| fn 内の item が前の item の下に連なる、マクロ本体の中の item、oracle が入れ子ブロックを見ない | 39 | 混在。下の注を参照 | — |

39件の内訳は個別に確定していない。確認できたものは次のとおり。
- **fn 内の item の連鎖(tatamu のバグ):** `do_packed_search` 内の兄弟の const `MIN_LEN` と `MAX_LEN` のうち、後の方が
  `do_packed_search::MIN_LEN::MAX_LEN` と命名される(memchr `memmem/searcher.rs:998` 以降)。
  原因は `owner_walk` の sticky owner(`owner = format!("{owner}::{name}")`)が、直前の fn 内 item の名前に積み重ねること。
  serde_derive `bound.rs` の `with_bound::FindTyParams::visit_field::visit_path`(本来は `…::FindTyParams::visit_path`)も同じ型。
- **oracle の限界(誤検知):** `Ipv4Addr::serialize::MAX_LEN` は `if` ブロックの中にある const で、
  `walk_block` が fn 本体の直下の文しか見ないため拾えない(serde_core `ser/impls.rs:812`)。
- **マクロ本体:** `impl_copy_clone::clone`、`declare_error_trait::Error::custom` などは `macro_rules!` の本体の中にあり、syn からは見えない。

serde の14件のうち13件は、`serde/src/core/` 配下にある serde_core と同じファイルの重複である。

**実害:** 上の2つのバグ(33件)と fn 内の連鎖では、`notes` を正しい完全修飾名で引くと外れる。
たとえば `notes Regex::reverse` は当たらない。接尾一致で `notes reverse` と引くと、他の同名 item と混ざる。
docs/48 の持ち帰り 7(アンカー名の安定性)が、実際の crate で問題になっていたことになる。

### 9.3 inline 保証は実コーパスで保たれていた

SAFETY のコメント行(`grep '//\s*SAFETY'` で数えた概数で、regex-automata 37行、memchr 191行)と、
非 doc の `/*`(合計約30箇所)は、すべてのコーパスで strip の前後で数が一致した。
README の Guarantees が初めて実測で裏づけられた(ファイル冒頭のコメントは対象外)。

### 9.4 わかったことのまとめ

- 欠陥を埋め込む実験で設計した検査が、**実際の crate で既存のバグを3種見つけた**。
  - タブの doc 行のバイト不一致
  - フィールド名の `r` の脱落
  - impl のジェネリクスの `->` による型名の誤読
  
  加えて、fn 内の item の連鎖も、少なくとも2箇所で確認した。
- 一方、syn の oracle は誤検知を含む(`use` の除外漏れ、入れ子ブロック、マクロ本体)。
  そのため、CLI で失敗に数えるには精度が足りない。今の「報告のみ」は妥当と考える。
- これらのバグの修正は、この時点では行っていない(§10 で修正した)。

## 10. 見つかったバグの修正と再測定(2026-12-19、同日)

§9 で見つかった tatamu のバグ4種を直した。あわせて oracle の誤検知を2種直した。

| バグ | 修正 | 場所 |
|---|---|---|
| `///` の直後がスペースでない doc 行(タブ、`///x`)が、スペース付きで復元される | 中身を損なわない符号化にした。スペースがない行は、メモリ上では先頭に `NOSP`(U+0001)を付け、ledger では `\^` と書く。restore はそれを見て区切りのスペースを入れない。`//!` も同じ扱い。`notes` の表示ではマーカーを外す。従来の `esc` は `\^` を生成しないので、古い ledger の読み取りとは衝突しない | `strip.rs` `doc_text`・`doc_line`・`esc`・`unesc`、`lens.rs` `print_section` |
| フィールド名の先頭の `r` が落ちる | `field_name` の正規表現 `r?#?(\w+)` を `(?:r#)?(\w+)` に直した | `strip.rs` `field_name` |
| impl のジェネリクスにある `->` で型名を誤読する | `impl` の直後の `<…>` を、`->` の `>` を除いて括弧の深さを数えながら読み飛ばし、残りに従来の正規表現を当てる。同じ行で括弧が閉じない場合は、従来の lazy な読み方に戻す | `comments.rs` `impl_target`・`impl_target_lazy` |
| fn 内の item が、前の item の下に連なる | `owner_walk` に `body_base`(本体を持つ item)と `body_stack`(本体の中の impl・struct・fn など、`{` を開いた item)を追加した。本体の中の item は、そのスタックの先頭か `body_base` の下に命名する。本体の中の `impl` も認識するようにした | `strip.rs` `owner_walk` |
| oracle: `tests::use super` を拾う | パスの最後のセグメントが `use ` で始まる節を除外する | `strip.rs` `roundtrip_dir` |
| oracle: `if` などの入れ子ブロックの中の item を見ない | `syn::visit` で本体の中の item をすべて集める(syn の feature に `visit` を追加) | `oracle.rs` `walk_block`、`Cargo.toml` |

fixture `edge.rs` に、各バグのクラスを追加した。
- `///	let tabbed`(タブ)と `///tight`
- `reverse` と `r#type` フィールド
- `impl<T, F: Fn() -> T> Lazy<T, F>`
- fn 内の兄弟の const と、fn 内の型の impl のメソッド2つ

**fixture が古いバグを捕まえることの確認:** 修正前のバイナリでこの fixtures を回すと、次のようになった。
- `byte-exact restores 2/3`(`edge.rs` の no-space 行)で exit 1
- unknown owners 5件: `Raw::everse`、`T::get`、`local_items::MIN_LEN::MAX_LEN`、`…::Finder::first`、`…::first::second`

修正後は 3/3、0件である。

### 10.1 再測定の結果

| コーパス | バイト一致 | inline 保証 | unknown owners(§9 → 今回) |
|---|---|---|---|
| serde_core 1.0.229 | 19/19 | 0 | 13 → 9 |
| serde 1.0.229 | 24/24 | 0 | 14 → 9 |
| serde_derive 1.0.229 | 28/28 | 0 | 5 → 1 |
| regex 1.13.1 | 12/12 | 0 | 0 → 0 |
| regex-syntax 0.8.11 | **33/33**(§9: 32/33) | 0 | 5 → 0 |
| regex-automata 0.4.18 | 72/72 | 0 | 41 → 0 |
| memchr 2.8.3 | 45/45 | 0 | 4 → 3 |
| corvid | 5/5 | 0 | 0 → 0 |
| tool/src(self) | 8/8 | 0 | 0 → 0 |
| **合計** | **246/246** | **0** | **82 → 22** |

fixpoint の失敗は全コーパスで0件、終了コードは全コーパスで0。生データは `experiments/fault-injection/corpus/2-bug-fix/` にある(§9 の時点のものは `1-gate-fix/` に移した)。

残った22件は、すべて次の2つに分類した(1件ずつ確認した)。

| 分類 | 件数 | 内容 |
|---|---|---|
| マクロの本体や呼び出しの中の item | 14 | `macro_rules!` の本体(`seq_impl`、`map_impl`、`impl_copy_clone`、`deref_impl`、`declare_error_trait`、`unsafe_ifunc`、`define_memchr_quickcheck`)、`quote!` の中(`prepare_enum_variant_enum::VARIANTS`)、`quickcheck::quickcheck!` の呼び出しの中。syn からは見えないので、oracle では判定できない。なお `quickcheck!` の中の fn は、直前の fn の下(`tests::suffix_reverse::qc_suffix_reverse_maximal`)に命名される。これは「マクロ呼び出しの本体は、直前の item の本体として扱われる」ことによる不正確さで、今回は直していない |
| 配列・ユニット型などに対する impl | 8 | `impl<T> Serialize for [T; 0]`、`impl IntoDeserializer for ()` のように self 型がパスでない impl は、tatamu では trait 名(`Serialize`、`IntoDeserializer`)で命名される。oracle はこれらの impl を数えない。`notes Serialize` が trait 本体の節と混ざるので、命名規約として改善の余地がある(未修正) |

### 10.2 回帰

17件の欠陥を、バグ修正後の `tool/` にもう一度流した(`results-after-bugfix.json`)。
CI 全体で 16/16、CLI 単体で 15/16 となり、§8 と同じ結果だった。

### 10.3 互換性:古い版の ledger は新しい版で restore できない

owner の命名を変えたので、古い版が書いた ledger の節名は、新しい版の `owner_walk` の名前と合わない。
regex-automata 0.4.18 で確かめた(clean な HEAD のバイナリで strip し、修正後のバイナリで restore した)。
- `unresolved anchor` と `no target for docs` が合わせて169件
- 72ファイル中10ファイルがバイト一致しない

影響を受けるのは、命名が変わった item(`r` で始まるフィールド、ジェネリクスに `->` を含む impl、fn 内の item)にかかる注釈だけである。
対策として次の3つを検討し、2つ目(ledger に形式の版を記録し、版が違えば restore を拒否する)を採った(§11)。
- 同じ版で strip と restore を行う(運用で対応する)
- ledger に形式の版を記録し、版が違えば restore を拒否する
- 旧い命名での照合にフォールバックする

### 10.4 README との関係

README の「Byte-exact restoration, verified on 10 corpora / 231 files: 231/231, zero known inexactness classes」には、次の3点がある。
- 修正前の版には、実際の crate で当たる非一致クラスが1つあった(§9.1)。
- 修正後は、この版のコーパス9本で 246/246 になった。
- once_cell は今回測っていない。

README は今回は書き換えていない。

## 11. ledger の形式版と、版違いの拒否(2026-12-19、同日)

§10.3 の互換性の問題への対策として、ledger に形式の版を記録し、版が違う ledger の restore を拒否するようにした。

**仕様:**
- ledger の2行目に `~ ledger: N` を書く。この時点の版は `LEDGER_VERSION = 2`(`strip.rs`。§14 で3に上げた)。
  この行がない ledger は版1(2026-12-19 より前の tatamu が書いたもの)とみなす。
- 版2で変わった点は、owner の命名(`r` で始まるフィールド、ジェネリクスに `->` を含む impl、fn 内の item)と、`\^` の no-space マーカーの追加。
- `restore`(と、それを内部で呼ぶ `roundtrip`)は、**何かを書き出す前に**全ての ledger の版を調べる。
  1つでも版が違えば、該当ファイルと版を列挙して非0で終了する。メッセージは「strip した tatamu で restore するか、元のソースから strip し直す」よう案内する。
- `notes` と `show` は拒否しない。版が違えば stderr に警告を出し、そのまま読む(読むだけなので、壊すものはない)。
- 版2の ledger を古い tatamu で読んだ場合、2行目の `~ ledger: 2` は intro の本文として扱われる。古い版に対して前方互換はない。

**確認したこと:**
- 統合テスト `restore_refuses_foreign_ledger_versions`: 版の行を消したもの(版1)と `~ ledger: 3` の両方で、restore が非0で終了し、出力ディレクトリを作らないこと。
- clean な HEAD のバイナリで strip した regex-automata 0.4.18 の ledger(69個)を、新しいバイナリで restore した。
  §10.3 では169件の解決失敗と10ファイルの不一致が黙って起きていたが、今回は `refusing to restore: 69 ledger(s) are not format version 2` で exit 1 となり、何も書き出さなかった。
- コーパス9本の再測定(`corpus/3-ledger-v2/`): §10.1 と同じ結果(246/246、inline 保証の違反0、unknown owners 22、全て exit 0)。
- 17件の欠陥による回帰(`results-after-ledger-v2.json`): CI 全体で 16/16、CLI 単体で 15/16。baseline ではテスト4件(新しいテストを含む)がすべて通る。

## 12. 総評:今回の作業が生み出したもの、その価値

### 12.1 経緯

同じ日(2026-12-19)のうちに、次の順で進んだ。

1. anthropics/rattle のドキュメントを読み、持ち帰りを docs/48 にまとめた。
2. そのうち「壊したら落ちることを確かめる」「ゲートの欠陥検出率を測る」を、tatamu のゲートに対して実施した(§1〜7)。
3. 穴を塞ぐ検査を入れた(§8)。
4. その検査を実際の crate に当てると、既存のバグが見つかった(§9)。
5. バグを直した(§10)。
6. 直したことで生じた互換性の問題を、版の記録で防いだ(§11)。

各段階の結論は、次の段階の入力になっている。最初から計画していた流れではない。

### 12.2 生み出したもの

| 種類 | 内容 |
|---|---|
| ゲートの検査 | CLI の `roundtrip` がバイト一致を強制する。strip 後に構文解析できなければ失敗にする。inline 保証(SAFETY と plain な `/* */`)を検査する。syn による独立した owner oracle で突き合わせる(報告のみ) |
| バグの修正 | 実際の crate で起きていた4種: タブなど no-space の doc 行の不一致、フィールド名の `r` の脱落、impl のジェネリクスの `->` による型名の誤読、fn 内の item の連鎖 |
| 形式の版 | `~ ledger: 2` と、版違いの restore の拒否 |
| テスト資産 | fixture `edge.rs`(9クラス)、統合テスト1件の追加と1件の強化、欠陥を埋め込むハーネス(17件)と分類・プローブのスクリプト |
| 測定値 | ゲートの検出率(修正前と修正後)、実コーパス9本の検査結果(3段階分)。生データは `experiments/fault-injection/` |

### 12.3 価値:わかったことと、変わったこと

**1. 「通っている」の意味が変わった。**
修正前のゲートは、16件の欠陥のうち CLI では9件、CI 全体でも12件しか捕まえなかった。
doc が丸ごと消える欠陥(C3)でも、CLI は exit 0 を返した。
README の "231/231" は正しい測定だったが、「壊れたら落ちる」ことは測っていなかった。
修正後は CLI で 15/16、CI で 16/16 になった。ただしこれは答えを見てから作った修正による数字なので(§8)、
強くなった度合いの証拠ではなく、回帰テストとして扱うべきである。

**2. 実際の利用者に影響していたバグを、利用者より先に見つけた。** これが今回の最大の価値である。
- regex-syntax 0.8.11 の1ファイルは、修正前の CLI では exit 0 のまま元に戻らなかった。
- owner 名が実在しない名前になっていた。
  - 確定しているのは33件(フィールド名の `r` の脱落10件、impl の誤読23件。regex-automata と regex-syntax)。
  - これに加えて、fn 内の item の連鎖を memchr・serde_derive・regex-automata で確認した。
  - unknown owners の減少分60件には、oracle の誤検知の修正分(`use` 節10件、入れ子ブロック4件)も含まれるので、そのまま実害の件数ではない。
  `notes Regex::reverse` のような正しい完全修飾名で引くと外れる。docs/40〜42 の実験が示した「lens で why を取り戻す」効果が、
  この名前については成り立っていなかったことになる(実験に使った crate と箇所に該当があったかは未確認)。
- どれも roundtrip が一致するので、既存のゲートからは原理的に見えなかった。
  見つけられたのは、パイプラインと独立した事実(syn の item パス、Guarantees の数え上げ)と突き合わせたからである。

**3. README の Guarantees を、初めて実測で裏づけた。**
「SAFETY コメントは inline に残る」は、これまで設計上の主張でしかなかった。
今回、SAFETY のコメント行が約230行ある2つの crate を含め、全コーパスで違反0件であることを確かめた。

**4. 直したこと自体が生む害を、出荷前に止めた。**
命名の修正は、古い ledger を黙って壊す(169件の解決失敗、10ファイルの不一致)。
これを測ってから形式の版を導入したので、同じ状況は明示的な拒否に変わった。
「静かに壊れる」問題を直す過程で、同じ型の問題を作り込まずに済んだ。

**5. Rattle から持ち帰った方法が、小さな道具にも効いた。**
次の3つは、Rattle の THREAT_MODEL と skills から持ち帰ったもの(docs/48)で、いずれも数時間の規模で実施でき、具体的な成果があった。
- 欠陥を埋め込んで検出率を測る(AnTT の 4,710/7,081)
- 見た目の構文ではなく、独立に数え上げた事実と突き合わせる(`main-guarantee` を自分で書き直して `refl` で照合する)
- 書いた保証を機械的に検査する

docs/48 は読書メモとして書いたが、実際に作業の入力になった。

### 12.4 自分の誤りから得たこと

作業中に、自分の誤りを3つ見つけて訂正した。どれも「確かめずに言える」と思った箇所だった。
- docs/49 の初版で、「docs/41 は SAFETY が inline に残ることを前提にしている」と書いた。読み直すとそうではなかった(§4.4)。
- 修正案 3 について「`owners` と突き合わせれば D1 を捕まえられる」と予測した。`owners` は同じ命名コードを共有しており、捕まえられなかった(§5 の訂正)。
- ハーネスがソースを戻すとき mtime が古いままで、cargo が欠陥入りのバイナリを再利用する場合があった(§7)。
  結果は影響を受けていないことを、clean な HEAD から全件を再実行して確かめた。

3つ目は、今回のテーマそのものの縮図になっている。測る道具が静かに間違うと、測定結果は信用できない。
欠陥を埋め込む実験は、ゲートだけでなく、それを測るハーネスにも同じ注意が要る。

### 12.5 生み出さなかったもの(残っていること)

- **held-out の評価をしていない。** 自分で選んでいない欠陥(cargo-mutants など)に対する検出率は、まだ測っていない。
  今回の 16/16 は、修正の目標にした欠陥に対する数字である。
  → §13 で実施した。held-out の変異では、CI で 39/73(53%)だった。
- **once_cell を測っていない。** docs/43 の10コーパスのうち1本で、手元に checkout がなかった。
- **unknown owners 22件は、未解決のまま残っている。**
  - マクロの本体の中の item: syn からは判定できない。`quickcheck!` の中の fn が直前の fn の下に命名される不正確さもある。
  - パスでない self 型の impl(`impl Serialize for [T; 0]`)が trait 名で命名される: 規約として改善の余地がある。
- **owner のない doc の破棄(§4.6)は、警告のまま。**
- **ファイル冒頭のコメントの inline 保証は、検査していない。**

## 13. held-out の変異による検出率(2026-12-19、同日)

§8〜11 の検出率(CI で 16/16)は、修正の目標にした欠陥に対する数字だった。
ここでは、ゲートを書いた側が選んでいない変異で測り直す(§12.5 の課題)。

### 13.1 方法

- **変異器:** cargo-mutants は手元になかった(インストールにはネットワークが要る)。
  そこで、同じ型の演算子置換を機械的に生成する `experiments/fault-injection/mutate.py` を書いた。
- **演算子:** `==`↔`!=`、`<`↔`<=`、`>`↔`>=`、`&&`↔`||`、`+`↔`-`、`+=`→`-=`、`true`↔`false`、`!` の削除、整数リテラルの `0`↔`1`。
  文字列、コメント、`#[...]`、`const` の行は対象外にした。
- **対象:** `strip.rs`、`comments.rs`、`lens.rs`(commit `f2c53ad` の時点)。候補は593件あった。
- **標本:** 固定シード 20261219 で80件を抽出した。抽出は結果を見る前にスクリプトで行った。
- **判定:**
  - 変異体ごとに `cargo build --release` を行い、ビルドに失敗したものは unviable とした(1件)。
  - CLI: `tatamu roundtrip` を `tests/fixtures` と `src/` に当て、どちらかが非0なら検出とした。
  - CI: CLI に加えて、`cargo test --release` が失敗すれば検出とした。
- **事後の除外(6件):** `comments.rs` の `extract_ledger` と `join_and_anchor` は、旧 `convert` 経路(`main.rs` の `convert_file`)からしか呼ばれない。
  strip / restore のパイプラインの外なので、母数から外した。
  - この除外は結果を見た後に行ったが、基準は呼び出しグラフであり、生存したかどうかではない。
  - 除外した6件は、すべて生存していた。

### 13.2 結果

対象の viable な変異は73件。

| 分類 | 件数 | 内容 |
|---|---|---|
| **CI が fixtures で検出** | **39**(CLI 単体では36) | |
| ゲートは検出できるが、fixtures に入力がない | 6 | 実コーパスで検出: M04、M22、M28、M41。プローブで検出: M21(1文字の owner と `#n`)、M71(`x;// c` のような空白なしの末尾コメント) |
| 出力が変わるのに、ゲートが通る | 8 | owner 名の対称的な誤り1件(M33。oracle が unknown owners 9→14 と報告するが、report-only なので通る)。lens の出力(`owners`、`show`)の誤り7件(M05、M13、M37、M45、M50、M79、M80) |
| 検査器自体の変異 | 3 | M20(`inline_bad > 1`)、M35(fixpoint の判定 `&&`→`||`)。どちらも失敗する入力を与えるテストがないと検出できない。M18(版の行がない ledger を版0とみなす)は、拒否するという挙動は変わらず、メッセージだけが変わる |
| 正当な入力では到達しない(読んで判断) | 2 | M02(`impl_target_lazy` のフォールバック。後述のとおり、到達する入力ではそもそも一致しない)、M75(`variant_name`。属性と variant が同じ行のときだけ差が出るが、その入力は修正前の版でも壊れている。§13.3) |
| どの入力でも差を観測できなかった | 15 | 9コーパスと狙いを定めたプローブで、strip・restore・`owners`・`notes`・`show` の出力が変わらなかった。等価であることは証明していない |

**検出率の読み方:**
- held-out の変異全体に対しては、**CI で 39/73(53%)、CLI で 36/73(49%)**。§8 の 16/16 よりずっと低い。
- 出力が変わることを確認できた変異(53件 = 39 + 6 + 8)に限ると、次のとおり。
  - fixtures だけで 39/53(74%)
  - 実コーパスと狙いを定めた入力も与えれば 45/53(85%)
  - 残りの8件は、roundtrip の設計上見えないもの(lens の出力と、対称的な命名の誤り)
- §8 の数字との差は、主に次の3点で説明できる。
  1. 出力を変えない変異(17件)
  2. lens の出力をゲートが検査していないこと
  3. fixtures にない入力クラス

### 13.3 副産物:修正前の版でも roundtrip が通らない入力が5クラスあった

狙いを定めたプローブを作る途中で、**変異していない tatamu で roundtrip が失敗する入力**が見つかった。
ゲートは5件とも非0で失敗しており、検出はできている。
ただし、§10 の「9コーパスで 246/246」の外側では、バイト一致は成り立っていない。入力は `experiments/fault-injection/heldout/probe-fail/` にある。

| ファイル | 入力 | 症状 |
|---|---|---|
| `p0.rs` | `/*!` の後に ` * ` のガターが続き、` */` で閉じる | 閉じの ` */` の先頭のスペースが落ち、空行が1行増える |
| `p3.rs` | `/**` の後に ` * ` のガターが続き、` */` で閉じる | 閉じの ` */` の先頭のスペースが落ちる |
| `p4.rs` | `/** doc */ pub fn f() {}`(doc とコードが同じ行) | `///` の行とコードの行に分かれ、行頭に余分なスペースが付く |
| `p5.rs` | `/// doc` の次の行が `#[allow(..)] A,`(属性と variant が同じ行) | 行の順序が入れ替わる。fixpoint も失敗する |
| `p6.rs` | `#[cfg(..)]` の後に `/// doc`、その後に `fn`(属性が doc より前) | 属性と doc の順序が入れ替わる |

もう1件、通るプローブ(`probe-pass/edge3.rs`)で、oracle が命名の誤りを報告した。
- `impl<` のジェネリクスが行をまたぐ impl(`impl<\n    T: fmt::Debug,\n> fmt::Display for Wrap<T> {`)のメソッドが、`Wrap::fmt` ではなく、直前の fn の下の `tight::fmt` と命名された。
- `impl_target` は同じ行で括弧が閉じないとフォールバックに回るが、そのフォールバックの正規表現もこの入力には一致しない(M02 が到達しても差が出ない理由と同じ)。

これら6件は、この時点では未修正だった(§14 で修正した)。

### 13.4 わかったこと

1. **planted fault の検出率は、held-out では半分になった。**
   §8 の注記(「答えを見てから作った修正による数字なので、回帰テストとして扱う」)は、実測でも正しかった。
2. **fixtures の入力不足が、最も安く直せる穴である。**
   実コーパスとプローブで検出された6件と、§13.3 の失敗入力は、fixture に入力クラスを足せばゲートが捕まえる。
3. **lens はゲートの外にある。** roundtrip は strip と restore の整合しか見ないので、`owners`、`notes`、`show` の出力の誤りは原理的に見えない。
   CI の lens のテストは、`notes` を2問引くだけである。
4. **検査器は、それ自体が検査されていない。** M20 と M35 は、§1〜7 のハーネスを「検査器のテスト」として常設すれば検出できる。
5. **変異を観測しようとして書いた入力が、変異と無関係のバグを見つけた。**
   §9 で oracle を書いたときと同じ構図で、検出率の測定そのものより価値があった。

### 13.5 再現

```sh
# tool/ を作業用ディレクトリにコピーしてから(src.pristine/ がその隣に作られる)
mutate.py list   <tool>                          # 候補の数
mutate.py run    <tool> mutants.json 80 20261219 # 標本80件(約4分)
mutate.py corpus <tool> mutants.json survivors-on-corpora.json <corpus-src-dir>...  # 生存した変異を実コーパスに当てる(約8分)
probe_mut.py <mutate.py> <work> <probe-dir> M02,M06,...  # 観測できなかった変異をプローブに当てる
```

生データは `experiments/fault-injection/heldout/` にある。

## 14. §13.3 のバグの修正と、ledger の版3(2026-12-19、同日)

### 14.1 修正

| 入力 | 原因 | 修正 |
|---|---|---|
| ` * ` ガター付きの `/**` と `/*!`(p0、p3) | restore が、閉じの行を常に `{ind}*/` と書いていた | strip が開きと閉じの行をそのまま記録する。既定(`{ind}/**`・`{ind}*/`、モジュール doc では `/*!`・`*/`)と違う場合だけ、ledger に `~ open: <行>` / `~ close: <行>` を書く |
| モジュール doc だけのファイル(p0 の空行) | strip の出力が空でも `"\n"` を書いていた | 出力が空なら空のファイルにする |
| `/** doc */ pub fn f() {}`(p4) | doc ブロックの後にコードが続く場合も、doc を外に出していた | doc ブロックとコードが同じ行にある場合は、素の `/* */` と同じく行ごとコードに残す。外に出さないので、その doc は `notes` で引けない |
| `#[allow(..)] A,`(p5) | restore が属性の連なりをさかのぼるとき、`#[` で始まる行をすべて属性とみなしていた | `attr_only`: `#[...]` だけでできている行(または続きのある `#[cfg_attr(` の行)だけを属性とみなす。空行は属性ではない |
| `#[cfg(..)]` の後に `/// doc`(p6) | restore が、doc を常に属性の連なりの上に置いていた | doc より上にある属性の行数を `~ attrs-above: N` として記録する。0(既定)のときは書かない |
| ジェネリクスが行をまたぐ `impl<` | `join_raw` が `impl< T: Debug,` の `,` で論理行を区切っていた | `open_generics`: item の見出し(`impl`・`fn`・`struct`・`enum`・`trait`・`union`・`type`)で `<` が閉じていなければ、論理行を区切らない |
| **(新規)** preamble コメント、モジュール doc、空行、最初の item の上のコメント | restore の「空行を越えて上のコメント群まで上がる」処理が、preamble まで上がっていた。修正前の版でも fixpoint が失敗していた | モジュール doc があるときは、その挿入位置より上には上がらない |

最後の1件は、p0〜p6 を fixture にまとめたときに見つかった。
fixture の先頭に付けた説明のコメントが preamble になり、修正前の版でも失敗する並びだった。`//!` と `/*!` の両方で再現した。

**ledger の版3:** `~ open:`、`~ close:`、`~ attrs-above:` を追加した。見出しのジェネリクスの結合で owner 名が変わるので、版を3に上げた(§11 の仕組みで、版2の ledger は拒否される)。

**fixtures:**
- `forms.rs`: §13.3 の5入力すべてと、複数行の `impl<` を1ファイルにまとめた。先頭に preamble を置いている。
- `preamble.rs`: `//!` の場合。

修正前のバイナリ(commit `5964773`)でこの fixtures を回すと、fixpoint の失敗1件、バイト一致 3/4、unknown owner 1件(`tight::fmt`)で失敗する。

### 14.2 回帰

| 項目 | 結果 |
|---|---|
| `cargo test` | 4/4 |
| 9コーパス | 246/246、inline 保証の違反0、unknown owners 22(§10 と同じ)。生データは `corpus/4-ledger-v3/` |
| strip の出力の版2との比較 | 外部の8コーパス(464ファイル)で、版の行を除いて一致した。差は tool 自身のソース(今回書き換えた3ファイル)だけ。9コーパスに `~ open:`・`~ close:`・`~ attrs-above:` は1つも現れない |
| 17件の planted fault(`results-after-ledger-v3.json`) | CI で 16/16、CLI で 15/16(§8 と同じ)。C3 と E3 は、書き換えたコードに合わせて置換対象の文字列を更新した |

### 14.3 held-out の変異

**同じシードで新しいソースから引き直した標本(`heldout-v3/mutants.json`):**
- 候補は659件。
- 対象内の viable は73件で、**CI で 40/73(55%)、CLI で 34/73(47%)**。
- ソースが変わったので、§13 とは別の変異の集合である。数字は同程度で、改善を示すものではない。
- 新しく書いたコード(`open_generics`、`attr_run`、`collect_strip` の追加分など)に当たった変異は12件で、9件が検出された。

**§13 の標本の生存変異を、同じ変異のまま当て直した結果(`heldout-v3/replay-first-sample-survivors.json`):**
- 対象内の生存変異33件のうち、行が書き換わって当てられないものが1件(M76)あった。
- 残り32件のうち **5件が検出されるようになった**。M21(1文字の owner と `#n`)、M22、M33(対称的な owner 名の誤り)、M71(空白なしの末尾コメント)、M75(属性と variant が同じ行)。
- §13 で「実コーパスでは検出される」とした M04、M28、M41 は、まだ fixtures では生き残る。それらの入力は今回の fixture に入っていない。

**ハーネスの欠陥(修正済み):**
- 新しい標本の M45(`attr_run` の `kk -= 1` → `kk -= 0`)は無限ループになる。
- `mutate.py` の `sh` は、タイムアウトで `cargo test` を止めても、テストが起動した `tatamu` がパイプを開いたままになり、実行全体が止まっていた。
- 子プロセスを新しいプロセスグループで起動し、出力を一時ファイルに受け、タイムアウトしたらグループごと止めるように直した。タイムアウトは検出として数える(cargo-mutants と同じ扱い)。
- §13 の実行ではこの型の変異が標本に入っておらず、影響はなかった。
