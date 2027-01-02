# 開発の手引き

komagumiは、AIと人が同じ原稿（TOML）を扱うマンガ組版ツール。Rust製。

最初に読むもの：

1. `docs/roadmap.md`：現状、次の作業、決めたことと理由
2. `docs/design.md`：設計の全体
3. `crates/komagumi-core/src/format.md`：原稿形式（英語版は `format.en.md`）

## コードの流れ

`manuscript.rs`（読み込みと検証）→ `layout.rs`（コマの形）→ `text.rs` と `balloon.rs`（組版。英語の引用符と行の分け方は `latin.rs`）→ `compose.rs`（`arrange` で配置を決め、`Scene` を作る）→ `komagumi-render`（PNG、PDF、PSD、EPUB。作品をまとめて書き出すのは `export.rs`、電子書籍の組み立ては `epub.rs`、グレースケールと白黒2値は `tone.rs`）

背景が透明な絵の、人物のある所を調べるのは `figure.rs`。見開きの相手と、2ページに続く絵は `spread.rs`。配置を使うもの：`check.rs`（検査）、`show.rs`（計算後の位置）。原稿の書き換えは `edit.rs`、つかんで動かした結果と、コマやフキダシの足し引き、線でコマを切った結果を編集命令に変えるのは `adjust.rs`（何個かをまとめて動かす、そろえる、吸い付けるのは `adjust/group.rs`、コピーと貼り付けは `adjust/copy.rs`）、`komagumi.toml` の書き換えは `edit_book.rs`。保存は必ず `history.rs` の `save` を通し、元に戻せるようにする。ページの並びは `pages.rs` で変える。新しい作品とページのひな形は `starter.rs`、コマ割りのひな形は `templates.rs`、全ページのセリフの検索と置換は `lines.rs`、台本を読んでフキダシに割り当てるのは `script.rs`（英語の台本は `script/english.rs`）、AIが操作中であることを編集画面に伝えるのは `activity.rs`。JSON Schemaは `schema.rs` が `manuscript.rs` の型から作る。IDや安全な範囲、絵がまだないコマに描く内容を重ねた表示は `overlay.rs`、必要な絵の一覧は `art.rs`（大きさは `fit.rs` で計算する）、印刷用のトンボと隠しノンブルは `press.rs`、仕上がったページの編集ロックは `protect.rs`、日本語の作品を英語版としても読み、英語版を見ながらの編集を `en` に書くのは `edition.rs`（作品は `Project::open_as` で開き、フキダシの設定は `Book::of`、その版のセリフは `Balloon::words` から取る）

入口は `komagumi-cli` の `main.rs`（コマンド）と `mcp.rs`（MCP）。共通の仕事は `work.rs` に置く。AIに見せるコマ割りの候補は `layouts.rs`、必要な絵の一覧をMarkdownにするのは `arts.rs`。画面は `komagumi-editor`（`loader.rs` が読み込みと描画、`worker.rs` が別スレッド、`editing.rs` がセリフの保存、`fixing.rs` が検査結果の直し方、`moving.rs` が編集の保存（AIの変更を消さない確認つき）、`setting.rs` が作品全体の設定の保存、`making.rs` が新しい作品と絵とフォントの追加、`app/output.rs` が書き出しの窓、`app/setup.rs` が作品の設定の欄、`app/tools.rs` が上の帯と道具と右クリックのメニュー、`app/sheet.rs` がページだけの設定、`app/art.rs` がコマに描く内容の欄、`app/balloons.rs` が読む順と入れるコマ、`app/shapes.rs` がコマの自由な形、`app/nudge.rs` が矢印キーでの移動、`app/group.rs` が何個も選ぶ操作とコピーと貼り付け、`app/cutting.rs` がコマを切る操作とひな形の窓、`app/past.rs` が履歴の窓、`app/spread.rs` が全ページを並べる窓、`app/facing.rs` が見開きの表示と2ページに続く絵、`app/lines.rs` がセリフの一覧の窓、`app/pour.rs` が台本を流し込む窓、`app/source.rs` が原稿を直接書く窓、`app/protect.rs` が編集ロック、`app/edition.rs` が英語版への切り替え、`app/tongue.rs` が画面の言葉の切り替え、`app/about.rs` が版の表示、`look.rs` が書体と色とアイコン、`ime.rs` が日本語入力の補い、`play.rs` が台本での操作、`app.rs` と `app/` が表示。AIのいるページを追うのは `app/chase.rs`）。MCPは標準出力を通信に使うので、`work.rs` と `mcp.rs` では何も表示しない

## 守ること

- 組版の結果は `Scene` に入れ、描画側では文字やフキダシの位置を計算しない。PNG、PDF、編集画面の結果をそろえるため。
- 原稿形式を変えたら `format.md` と `format.en.md` を一緒に直す。型の項目の説明はJSON Schemaの説明になるので、`#[schemars(description = tr!("…", "…"))]` に利用者向けに書く。`komagumi format` で利用者とAIが読む。
- コマンド、エラーの文、はじめの設定を変えたら、`docs/manual.md`（初めての人向けの説明書）も合っているか確かめる。原稿の項目の説明は `format.md` に集め、説明書には増やさない。英語版の `docs/manual.en.md` も一緒に直す（READMEは `README.en.md`、npmのページは `dist/npm/README.md` の中の英語の部分）。
- 画面とメッセージの文は、`tr!("日本語", "English")` か `trf!`（値を埋め込む文）で、日本語と英語を並べて書く。CLIのヘルプとMCPの説明も、コメントではなく属性に同じように書く。用語と書き方は `docs/english.md`。英語の抜けは `crates/komagumi-cli/tests/english.rs` が見張る。
- エラーと注意には、IDと直し方を入れる。AIが読んで自分で直す。検査のルールを足したら、`crates/komagumi-core/tests/check.rs` で、示した直し方で直ることも確かめる。
- ペン入れ、トーン、画像生成は作らない。
- 作業を終えたら `docs/roadmap.md` を更新する。

## 配布

`Cargo.toml` と `docs/manual.md`・`docs/manual.en.md` の版を上げてコミットし、`v0.1.0` のように同じ版のタグをプッシュすると、`.github/workflows/release.yml` がReleasesに下書きを作る。公開は人が行う。タグなしで手動で動かすと、ファイルを作って試すだけ。中身と確かめ方は `dist/package.sh`。

ライブラリを足して `dist/about.toml` にないライセンスで止まったら、同梱してよいか確かめてから足す。

Releasesで公開すると、`.github/workflows/npm.yml` が、配布したファイルをそのままnpmのパッケージに包み（`dist/npm/pack.mjs`）、3つのOSで `npx` から動かして確かめ（`dist/npm/test.mjs`）、npmへ承認待ちとして送る。公開は、人がnpmの画面で承認する。4つのパッケージは、`komagumi`（OSに合う本体を選んで動かす `dist/npm/komagumi.js`）と、OS別の本体3つ（`@musenq/komagumi-…`）。同じ版は出し直せないので、手動で動かして先に試せる。

## 確認

```sh
cargo fmt
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run --release -- -p examples/sample render   # examples/sample/out/ の画像を目で見る
```

編集画面の操作は、`komagumi-editor 作品フォルダ --play 台本.txt` で、人の代わりに押したりドラッグしたりして、途中の画面を画像に撮れる（書き方は `komagumi-editor` の `play.rs`）。原稿も保存されるので、作品の写しで行う。

プッシュするたびに、CIが3つのOSで確かめる。時間がかかるので、先に手元で確認を済ませる。配布のタグは、CIが通ったコミットに付ける。

見た目を意図して変えたときは、テスト用の作品（`crates/komagumi-render/tests/sample`。公開する見本 `examples/sample` とは別）のページを目で確かめてから、環境変数 `UPDATE_GOLDEN=1` を付けて `cargo test` を実行し、基準画像を更新する。PowerShellでは `$env:UPDATE_GOLDEN=1; cargo test; Remove-Item Env:UPDATE_GOLDEN`。
