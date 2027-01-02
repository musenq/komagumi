# 画面とメッセージの英語化

エディタ・CLI・MCPの文言と文書を英語でも読めるようにするための決まりと用語集です。進み具合は[roadmap.md](roadmap.md)に記録します。

## 仕組み

画面の言語は、作品の言語（`komagumi.toml` の `language`）とは別に決めます。日本語の画面で英語作品を作ることも、その逆もできます。

文言は、使う場所に日本語と英語を並べて書きます（`komagumi-core` の `locale.rs`）。

```rust
tr!("フキダシ", "Balloon")                                  // 固定の文
trf!("{name}（{}ページ）", "{name} (page {})", self.selected) // 値を埋め込む文
```

- 翻訳ファイルを別に持たないのは、文言を変えたときに英語の直し忘れに気付きやすく、埋め込む値の間違いをコンパイル時に見つけられるためです
- 定数（`const`）には書けないため、文を返す関数にします
- `crates/komagumi-cli/tests/english.rs` がすべてのソースを調べ、日本語だけの文や、埋め込む値の違う文があるとテストが失敗します
- CLIのヘルプとMCPの説明は、説明のコメント（`///`）ではなく、`#[arg(help = tr!("…", "…"))]`、`#[command(about = …)]`、`#[schemars(description = …)]` のように属性に書きます。コメントで書いても、英語のヘルプとツール一覧を実際に出して調べるテストで見つかります。ツールの名前は、`#[tool]` に式を書けないため `mcp.rs` の `title` にまとめます
- `thiserror` のエラーは `#[error("{}", trf!("…{}", "…{}", .path))]` のように書きます。`serde` の `expecting` はコンパイル時に決まるため、`manuscript.rs` の `EXPECTED` に英語を並べ、表示するときに入れ替えます
- 表示する文がなく、日本語の文字そのものを扱うファイル（禁則や台本の読み取り）は、`english.rs` の `SKIPPED` に書いて対象から外します
- 作品の見本やファイル名など、訳さない文には、直前の行に `// 訳さない：理由` と書きます。その文の終わりまでが対象です
- 表示する言語は起動時に決めます（`locale.rs` の `start`）。順番は、環境変数 `KOMAGUMI_LANG`、エディタで選んだ言語、OSの言語です。OSの言語は日本語なら日本語、それ以外は英語にします。コンテナのように言語が決まっていない（`C`）ときは英語ですが、WSLではWindowsの言語を見ます
- エディタで選んだ言語は、使う人ごとの設定ファイルに保存し、CLIとMCPも同じものを読みます（Windowsは `%APPDATA%`、macOSは `~/Library/Application Support`、Linuxは `~/.config` の中の `komagumi/settings.toml`）。`--play` と `--shot` では保存しません
- コマンドを動かすテストは、OSの言語に左右されないよう `KOMAGUMI_LANG` を指定します

### 文書

- 文書は、日本語版と英語版を別のファイルにします（`manual.md` と `manual.en.md`）。片方を変えたら、もう片方も一緒に直します。`format.md` と `manual.md` は、見出し・表・箇条書きの並びが同じかをテストで確かめます
- `komagumi format` とMCPの `get_format`、エディタの原稿編集ウィンドウは、表示言語に合わせたほうの解説を出します
- マニュアルの3章は、日本語版は日本語作品、英語版は英語作品を作る手順です。どちらも、書いてあるとおりに進めて同じ警告が出ることをテストで確かめます
- 設計（`design.md`）・ロードマップ・この文書は、開発者向けのため日本語だけにします

### 画面と作品のどちらの言語に合わせるか

| 文 | 合わせる先 |
| --- | --- |
| 新しい作品の言語を省いたときの初期値 | 画面の言語 |
| 新しい作品の題名・セリフの見本、EPUBの目次と説明 | 作品の言語 |
| 新しい作品の `komagumi.toml` の説明と `AGENTS.md`、`fonts.lock` の説明、PSDのレイヤー名、保護領域の仮の名前（顔 / face） | 画面の言語 |
| 編集履歴の名前 | 編集したときの画面の言語（作品フォルダに保存されるため、後から変わらない） |

## 書き方

- 見出しとボタンは短い語句にし、先頭だけを大文字にします（`Layout templates...`）。別のウィンドウが開くものには `...` を付けます
- ボタンの説明は「何が起きるか」を動詞から書きます。1文ならピリオドを付けません
- エラーと警告には、日本語と同じくIDと直し方を入れます（`Move it with at, or shorten the text`）。項目名を文の目的語だけで置くと読みにくいので、`Move at` ではなく `Move it with at` と書きます
- 原稿の項目名・コマンド・MCPツール名は、そのまま書きます（`keepout`、`komagumi undo`）
- 省略は `...`、引用は `"` で書きます。画面のフォントは日本語用で、`…` や `“ ”` は全角の幅になるためです
- 数が変わる文は、単数と複数の両方で正しく読める形にします（`Pages: 3`、`3/16 translated`）
- 日本語だけの言い回しは直訳せず、英語圏のマンガ制作で使う語に置き換えます

## 用語集

| 日本語 | 英語 | 補足 |
| --- | --- | --- |
| 作品 / 作品設定 | project / Settings | |
| 原稿 | manuscript | TOMLのファイル |
| ページ / 見開き | page / spread | |
| コマ / コマ割り | panel / layout | |
| 段 | row | 原稿の `rows` と同じ |
| コマ間隔 | gutter | 原稿の `gutter` と同じ。「のど」には使わない |
| 重ねコマ | inset panel | |
| 飛び出し画像 | breakout image | 原稿では `cutout` |
| 断ち切り | bleed | コマの絵を紙の端まで出すこと |
| 塗り足し | bleed area | 仕上がり線の外側の余分 |
| 仕上がり / トンボ | trim / crop marks | |
| 判型 / 余白 | page size / margins | |
| のど | spine side | |
| 綴じ方向（右開き / 左開き） | reading direction (right to left / left to right) | |
| ノンブル / 隠しノンブル | page number / hidden page number | |
| フキダシ / しっぽ | balloon / tail | |
| 楕円・四角・トゲ・雲・ゆれ・フラッシュ・文字のみ | Ellipse, Box, Burst, Cloud, Wavy, Flash, Text only | 原稿の `shape` に合わせる |
| 連結（フキダシ） | connect | 原稿の `connect_to` と同じ |
| 見開き連結 | continue across the spread | 原稿の `continues` と同じ |
| セリフ / セリフ一覧 | text, dialogue / Dialogue | 1つのフキダシの中身は text |
| 台本 / 流し込み | script / import | |
| 描き文字 | sound effect | |
| スタイル / 書体 | style / font | |
| 級 | Q | 1級は0.25mm。初出では `Q (0.25 mm)` |
| 行送り | line height | 原稿の `line_height` と同じ |
| ルビ | ruby (furigana) | |
| 混植 | mixed fonts | |
| 縦書き / 横書き | vertical text / horizontal text | |
| ネーム | storyboard | コマ割りとセリフだけの下書き。`name` とは訳さない |
| 描く内容 | what to draw, art description | 原稿の `art` と同じ |
| 絵待ち | awaiting art | `art` はあるが画像がまだないこと |
| 必要な絵の一覧 | artwork list | `komagumi art` と `get_art_list` |
| 保護領域 | protected area | 原稿の `keepout` を初出で添える |
| 安全領域 / 読む順 / ガイド | safe area / reading order / Guides | |
| 検査 / エラー / 警告 | check / error / warning | |
| 修正案 | suggested fix | |
| 書き出し | export | |
| 元に戻す / やり直す / 編集履歴 | undo / redo / history | |
| 版（履歴） | version | |
| 版（日本語版・英語版） | edition | |
| 編集ロック | lock | |
| AIに追従 | Follow AI | |
| 網点化 / モノクロ2値 | halftone / black and white (1-bit) | |

英語のネイティブによる確認はまだです。公開後に指摘があれば、この表と文言を一緒に直します。

## 進める順番

1. エディタ（完了）
2. 検査とエラーの文、編集履歴、書き出し（`komagumi-core`、`komagumi-render`。完了）
3. CLIの表示とヘルプ、MCPの説明（完了）
4. 言語の自動選択と、エディタでの切り替え（完了）
5. 原稿フォーマットの解説（`format.en.md`）・マニュアル（`manual.en.md`）・README（`README.en.md` と、npm用の `dist/npm/README.md` の中の英語の部分）、JSON Schemaの項目の説明（完了）
