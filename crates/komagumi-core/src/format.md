# komagumi の原稿形式（schema = 1）

作品は1つのフォルダ。長さはmm、文字の大きさは級（1級 = 0.25mm）。

```text
my-manga/
├── komagumi.toml     作品全体の設定
├── pages/001.toml    1ページ1ファイル
├── assets/           イラスト（PNG、JPEG、WebP）
└── out/              書き出し先
```

## komagumi.toml

```toml
schema = 1
title = "作品名"

[page]
size = [182, 257]        # 仕上がり寸法 [幅, 高さ]。B5
bleed = 3                # 塗り足し
direction = "rtl"        # rtl = 右から左へ読む / ltr
border = 0.8             # 枠線の太さ
margin = { top = 14, bottom = 14, left = 13, right = 13 }
gutter = { rows = 6, panels = 3 }

[styles.normal]          # フキダシの style で名前を指定する
font = "antique"         # antique / gothic / 作品フォルダからのフォントファイルのパス
size = 20                # 級
line_height = 1.4
outline = 0              # 文字の白フチの太さ（mm）
```

省略した項目には上の値が使われる。

絵の上に直接置く文字（`shape = "none"`）には、白フチのあるスタイルを作って使う。

```toml
[styles.sfx]
font = "gothic"
size = 44
outline = 0.8
```

## pages/001.toml

```toml
schema = 1

[layout]
rows = [                 # 上の段から順に書く
  { height = 3, panels = ["p1"], slant = 8 },
  { height = 2, panels = ["p2", "p3"], widths = [3, 2], lean = [6] },
]

[[panel]]
id = "p1"
image = "assets/cut01.png"
focus = [0.42, 0.35]
zoom = 1.1

[[balloon]]
id = "b1"
panel = "p1"
at = [0.78, 0.40]
tail_to = [0.50, 0.75]
text = """
まさか、
10分でできた!?"""
```

### layout.rows

| 項目 | 意味 |
| --- | --- |
| `height` | 段の高さの比 |
| `panels` | コマのID。**読む順**に書く（rtlでは最初のコマが右端） |
| `widths` | コマの幅の比。`panels` と同じ順。省略すると等分 |
| `slant` | 下の境界の傾き（mm）。正の値で左が下がり、右が上がる。最後の段では無視 |
| `lean` | コマの境界の傾き（mm）。正の値で「／」の向き。境界の数だけ書く |

### [[panel]]

| 項目 | 意味 | 省略時 |
| --- | --- | --- |
| `id` | ページ内で重複しない名前 | 必須 |
| `image` | 作品フォルダからの画像のパス | 画像なし |
| `focus` | 画像のうちコマの中心に置きたい点。画像の左上が0,0、右下が1,1 | `[0.5, 0.5]` |
| `zoom` | 拡大率。1でコマをちょうど覆う | `1` |
| `bleed` | 断ち切りにする辺。`["top", "left"]` など。ページの外側に面した辺だけ | なし |
| `border` | 枠線を引くか | `true` |
| `polygon` | 頂点 `[[x, y], …]`（ページ左上からのmm）で形を直接決める。`layout` には書かない | なし |
| `keepout` | 見せたい範囲 `[{ label = "顔", rect = [左, 上, 幅, 高さ] }]`。画像に対する0〜1の割合。コマやページの端で切れると注意が出る。フキダシとの重なりはまだ調べない | なし |

### [[balloon]]

書いた順に描く（後のものが上）。コマの枠からはみ出してもよい。

| 項目 | 意味 | 省略時 |
| --- | --- | --- |
| `id` | ページ内で重複しない名前 | 必須 |
| `panel` | 基準にするコマ | 必須 |
| `at` | 中心の位置。コマの左上が0,0、右下が1,1。`bleed` で広げた部分は含めないので、そこに置くときは0未満や1より大きい値を書く | 必須 |
| `text` | セリフ。改行した所で行が変わる。1行6〜8字くらいが読みやすい | 必須 |
| `shape` | `ellipse`（楕円）/ `box`（ナレーションの四角）/ `none`（文字だけ） | `ellipse` |
| `style` | `komagumi.toml` の書体スタイル | `normal` |
| `size` | 大きさ `[幅, 高さ]`（mm） | 文字量から自動 |
| `tail_to` | しっぽの先。`at` と同じ基準。話す人の口のあたりを指す | しっぽなし |
| `font_scale` | 文字の倍率 | `1` |

### 文字の向き

- 半角の数字3桁までと、半角の `!` `?` 3つまで：横に並べる（縦中横）
- 半角の大文字と数字の2〜3字の略語（`AI`、`3D`）と、全角文字：1文字ずつ立てる
- それ以外の半角文字：右に90度寝かせる

## 直し方の目安

1. `komagumi render 1` で描き、画像を見る
2. 標準エラー出力の「注意」を直す
3. 顔や手が隠れていたら `at` を動かす。人物が切れていたら `focus` と `zoom` を変える
4. 切れては困る顔や手は `keepout` に書いておくと、切れたときに注意が出る
