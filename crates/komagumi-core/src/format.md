# komagumi の原稿形式（schema = 1）

作品は1つのフォルダ。長さはmm、文字の大きさは級（1級 = 0.25mm）。

```text
my-manga/
├── komagumi.toml     作品全体の設定
├── fonts.lock        使ったフォントの記録（書き出すと自動でできる）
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
border_color = "#000000" # 枠線の色。フキダシの線も同じ色になる
margin = { top = 14, bottom = 14, left = 13, right = 13 }
gutter = { rows = 6, panels = 3 } # コマの間の空白。rows = 段と段、panels = 同じ段のコマ
background_color = "#ffffff" # 紙の色
page_number = false      # ページ番号。true か { start = 1, position = "outer" }

[styles.normal]          # フキダシの style で名前を指定する
font = "antique"         # antique / gothic / 作品フォルダからのフォントファイルのパス
size = 20                # 級
line_height = 1.4
color = "#000000"        # 文字の色
outline = 0              # 文字のフチの太さ（mm）
outline_color = "#ffffff" # フチの色
```

省略した項目には上の値が使われる。

絵の上に直接置く文字（`shape = "none"`）には、フチのあるスタイルを作って使う。カラーの作品では、音や場面に合わせて色も変えられる。

```toml
[styles.sfx]
font = "gothic"
size = 44
outline = 0.8

[styles.sfx-cold]
font = "gothic"
size = 44
color = "#4fc3e8"        # 「キィィン!!」を水色に
outline = 0.8
outline_color = "#ffffff"
```

色は `"#384250"` のように、`#` と16進数6桁で書く。カラーの絵には、真っ黒より濃い灰色の枠線がなじむことがある。その場合は `[page]` に `border_color = "#384250"` と書く。フキダシの線だけを別の色にするなら `balloon_border_color` も書く。白黒で印刷する作品では、色を付けない。

`color` に2つの色を書くと、文字のかたまりの上の端から下の端へ、色が移る。扉ページの題名や決めゴマに使う。

```toml
[styles.sfx-hot]
font = "gothic"
size = 60
color = ["#ffd94a", "#e8352b"]   # 上が黄色、下が赤
outline = 0.8
```

明るい絵の上の淡い色の文字は、フチを二重にするか、影を付けると読みやすい。

```toml
[styles.sfx-bright]
font = "gothic"
size = 44
color = "#ffd94a"
outline = 0.6                    # 内側のフチ（白）
outer_outline = 0.4              # その外に重ねるフチの太さ（mm）
outer_outline_color = "#b8620a"
shadow = { offset = [0.8, 0.8], color = "#000000", opacity = 0.3 } # ずらす量 [右, 下]（mm）、色、濃さ。ぼかしはない
letter_spacing = 0.1             # 字間に足す長さ（文字の大きさに対する割合）。負の値で詰める
```

### フキダシの塗りと線

フキダシの中の色、線、角の丸みも、書体スタイルに書く。フキダシでは `style` でその名前を指定する（フキダシに直接は書けない）。

```toml
[styles.title]                   # 角の丸い、淡い緑の題名の帯
font = "gothic"
size = 30
fill_color = "#d8f2ea"
corner_radius = 20               # 高さの半分より大きければ、両端が丸い帯になる
padding = [9, 2.5]               # 文字の左右に9mm、上下に2.5mm空ける
border_color = "#5fae98"
balloon_shadow = { offset = [0.8, 0.8], opacity = 0.25 }

[styles.narration]               # 線のない、半透明のナレーション
font = "antique"
size = 16
fill_color = "#fff3c4"
fill_opacity = 0.8
border_width = 0
corner_radius = 2

[styles.monologue]               # 二重の線で強調する、大事なモノローグ
font = "antique"
size = 20
double_border = 1.0
```

| 項目 | 意味 | 省略時 |
| --- | --- | --- |
| `fill_color` | 中の色 | `"#ffffff"` |
| `fill_opacity` | 中の色の濃さ（0〜1）。小さいほど、下の絵が透ける。線と文字は透けない | `1` |
| `border_color` | 線の色 | `[page]` の `balloon_border_color` |
| `border_width` | 線の太さ（mm）。`0` で線なし | `0.5` |
| `corner_radius` | 角の丸みの半径（mm）。`shape = "box"` だけで使う。大きくすると、両端が丸い帯になる | `0` |
| `padding` | 文字と線の間の余白 `[横, 縦]`（mm）。`size` を書かない `shape = "box"` だけで使う。文字を変えても、同じ余白で大きさが決まり直す | 文字の大きさから自動 |
| `double_border` | 線の内側にもう1本の線を引く。値は線と線の間（mm）で、`1.0` くらいが目安。`flash` のほかの、どの形でも使える | `0`（引かない） |
| `balloon_shadow` | フキダシや帯の影。書き方は `shadow` と同じ。`shadow` は文字の影、こちらは形の影 | なし |

`shape = "none"`（文字だけ）では、どれも使わない。

### 紙の色とページ番号

`background_color` は、余白のほか、絵のないコマと、絵の透明な所にも出る。1ページだけ変えるときは、そのページの `[layout]` に書く。

`page_number = true` で、下の余白の外側にページ番号（ノンブル）が入る。細かく決めるときは、次のように書く。

```toml
[page]
page_number = { start = 1, position = "outer", style = "number" }
```

- `start`：`pages/001.toml` に入れる番号
- `position`：`outer`（見開きの外側）/ `center`（中央）/ `inner`（見開きの内側）
- `style`：書体スタイル。省略すると12級で、紙の色に合わせて黒か白になる

番号は一番上に描く。題名のページなどで消すときは、そのページの `[layout]` に `page_number = false` と書く。

外側がどちらかは、1ページ目を置く側で決まる。省略すると、1ページ目が1人で始まり、2と3が向かい合う冊子の形になる。1と2を向かい合わせるときは、右から読む作品なら `first_side = "right"`、左から読む作品なら `first_side = "left"` と `[page]` に書く。

### 漢字とかなの書体

漢字とかなで書体を分けられる。`font` は英数字と、指定のない文字に使う。句読点やかっこは `kana` に含む。

```toml
[styles.mixed]
font = "antique"
size = 20
kanji = { font = "gothic", scale = 0.95 }
kana = { scale = 1.05, shift = 0.02 }   # scale = 倍率（字送りは変わらない）、shift = 右へずらす割合（縦書きだけ）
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
| `gap_below` | 次の段との間の空白（mm）。省略すると `gutter` の `rows`。最後の段では無視 |
| `gap_between` | コマの間の空白（mm）。`lean` と同じ順に、境界の数だけ書く。省略した境界は `gutter` の `panels` |

傾きは、角度ではなく、線の端から端までのずれを書く。B5の幅（余白を除いて156mm）なら、`slant = 10` で約4度。

空白を0にすると、コマがくっついて線が1本になる。続けて起きる動きは `gap_between = [0]` でつなぎ、時間や場所が変わる所は `gap_below = 14` のように広げると、間が伝わる。広げたぶんは、ほかのコマが縮んで合わせる。

段のほかに、`[layout]` には次の項目も書ける。

| 項目 | 意味 | 省略時 |
| --- | --- | --- |
| `top` | 1段目の上に、余白のほかに空ける高さ（mm）。題名を置くときに使う（下の「題名」を参照） | `0` |
| `gutter` | このページだけの空白。`{ rows = 4 }` のように、変えるほうだけ書ける | `komagumi.toml` の値 |
| `background_color` | このページだけの紙の色。回想のページを `"#1e242c"` にするなど | `komagumi.toml` の値 |
| `page_number` | `false` で、このページの番号を消す | `true` |

### [[panel]]

| 項目 | 意味 | 省略時 |
| --- | --- | --- |
| `id` | ページ内で重複しない名前 | 必須 |
| `image` | 作品フォルダからの画像のパス。フォルダの外（`../` や絶対パス）は使えない | 画像なし |
| `focus` | 画像のうちコマの中心に置きたい点。画像の左上が0,0、右下が1,1 | `[0.5, 0.5]` |
| `zoom` | 拡大率。1でコマをちょうど覆う | `1` |
| `flip` | 画像を左右反転する。`focus` と `keepout` は、反転する前の画像の位置のまま書く | `false` |
| `bleed` | 断ち切りにする辺。`["top", "left"]` など。ページの外側に面した辺だけ | なし |
| `border` | 枠線を引くか | `true` |
| `polygon` | 頂点 `[[x, y], …]`（ページ左上からのmm）で形を直接決める。`layout` には書かない。ほかのコマに重ねると、あとに書いたコマが手前になり、下の絵と枠線を隠す | なし |
| `keepout` | 見せたい範囲 `[{ label = "顔", rect = [左, 上, 幅, 高さ] }]`。画像に対する0〜1の割合。コマやページの端で切れたときと、フキダシやしっぽが隠したときに注意が出る。`label` はしっぽの相手としても使える | なし |
| `cutout` | 枠線より手前に描く、背景が透明な人物の絵。枠から飛び出させるときに使う（下の「枠から飛び出す人物」を参照） | なし |

### 枠から飛び出す人物

コマの絵とは別に、人物だけを切り抜いた絵を用意すると、枠線の手前に描いて、上のコマや余白へ飛び出させられる。

```toml
[[panel]]
id = "p3"
image = "assets/park.png"            # 背景
cutout = { image = "assets/boy.png", edges = ["top"], at = [0.3, 0.5], height = 1.3 }
```

| 項目 | 意味 | 省略時 |
| --- | --- | --- |
| `image` | 背景が透明なPNGかWebP | 必須 |
| `edges` | 飛び出してよい辺。`["top", "left"]` など。ほかの辺では枠線の内側で切れる | どの辺でも切れる |
| `at` | 人物の中心の位置。フキダシの `at` と同じ、コマに対する割合 | `[0.5, 0.5]` |
| `height` | 人物の高さ。コマの高さに対する割合 | `1` |
| `pick` | 何人かが離れて写っているとき、1人だけを使う。その人の体のどこかの点 `[横, 縦]`（画像に対する割合） | 全員 |
| `flip` | 左右反転する。`pick` と `keepout` は、反転する前の位置のまま書く | `false` |
| `keepout` | この絵の中の顔など。書き方はコマの `keepout` と同じ。`label` はしっぽの相手に使え、枠の外の顔にもしっぽが届く | なし |

- `at` と `height` は、透明な余白を除いた、人物そのものの大きさで測る
- `at` と `height` を両方とも省略し、`cutout` の縦横比がコマの `image` と同じなら、`image` にぴったり重なる。1枚の絵から人物だけを切り抜いたときは、こう書くと、`focus` や `zoom` を変えても一緒に動く
- 頭だけを出すなら `edges = ["top"]`。髪や肘が横にも広いときは、左右の辺も書く。書き忘れると、飛び出した所がまっすぐ切れて見え、`cutout-cut` の注意が出る
- 描く順は、コマの絵、枠線、飛び出す人物、フキダシ。人物どうしは、あとに書いたコマのほうが手前になる
- `komagumi show 1 --json` の `cutout` は、今の `at` と `height`、写っている人物ごとの `pick` を返す

### [[balloon]]

書いた順に描く（後のものが上）。コマの枠からはみ出した所は、枠線や隣のコマの上に重なる。枠から出したくないものには `clip = true` と書く。

| 項目 | 意味 | 省略時 |
| --- | --- | --- |
| `id` | ページ内で重複しない名前 | 必須 |
| `panel` | 基準にするコマ。`header` と書くと1段目のコマより上（題名など）、`page` と書くとページ全体 | 必須 |
| `at` | 中心の位置。コマの左上が0,0、右下が1,1（`keepout` の `rect` は画像に対する割合なので、値は一致しない。下の「位置の決め方」を参照）。`bleed` で広げた部分は含めないので、そこに置くときは0未満や1より大きい値を書く | 必須 |
| `text` | セリフ。改行した所で行が変わる。1行6〜8字くらいが読みやすい。ルビも書ける（下を参照） | 必須 |
| `shape` | `ellipse`（楕円）/ `burst`（叫びのトゲ）/ `cloud`（考えごとの雲。しっぽは泡になる）/ `wavy`（ゆれた線。脱力や震え声）/ `flash`（放射状の線で囲むウニフラッシュ。強い驚き）/ `box`（ナレーションの四角）/ `none`（文字だけ） | `ellipse` |
| `style` | `komagumi.toml` の書体スタイル。文字の色、フキダシの塗りと線、角の丸みもここで決まる | `normal` |
| `size` | 大きさ `[幅, 高さ]`（mm） | 文字量から自動 |
| `tail_to` | しっぽの先。同じコマの `keepout` の `label` か、`at` と同じ基準の位置 `[横, 縦]` | しっぽなし |
| `tail_gap` | しっぽの先と `keepout` の間（mm）。`tail_to` に `label` を書いたときだけ効く | 相手の大きさから自動 |
| `connect_to` | つなぐ相手のフキダシのID。2つを1つの形にする（下の「つなぐ」を参照） | つながない |
| `clip` | `true` で、コマの枠の中だけに描く。はみ出す所は、形もしっぽも文字も、枠線の内側で切れる。コマの中のフキダシだけで使える。つないだものは、先に書いたほうに合わせる | `false` |
| `font_scale` | 文字の倍率 | `1` |
| `wrap` | 1行の字数の上限。`0` で自動の改行をやめる | 自動 |
| `horizontal` | `true` で横書きにする。行は中央にそろう | `false` |
| `angle` | 文字を回す角度（度）。正の値で時計回り。`shape = "none"` のときだけ使える | `0` |

### 位置の決め方

`at` と `tail_to` はコマに対する割合、`focus` と `keepout` は画像に対する割合で書く。画像はコマに合わせて切り抜かれるので、絵の中の同じ点でも値が違う。

- `komagumi show 1 --json` の `panels` にある `keepout` は、顔などの位置を `at` と同じ基準の `[左, 上, 右, 下]` に直したもの。これを避けて `at` を決める
- `komagumi render 1 --grid` で、コマごとに `at` の0.1ごとの線が重なる。`.2` などの数字は、コマの上と左の外側に出る。`--ids` と一緒に使える

### 描き文字

`shape = "none"` の文字は、`angle` で傾けられる。勢いを出すなら、-15〜15度くらいが読みやすい。

```toml
[[balloon]]
id = "s1"
panel = "p2"
shape = "none"
style = "sfx"
at = [0.30, 0.25]
angle = -12
text = "ドーン!!"
```

### 題名

`layout.top` で1段目の上を空け、`panel = "header"` の文字を置く。`header` は、紙の上の端から1段目のコマまで、左右の余白を除いた範囲。`at = [0.5, 0.5]` と書けば、`top` や判型を変えても、いつも空きの真ん中に来る。

```toml
[layout]
top = 12
rows = [{ height = 1, panels = ["p1"] }]

[[balloon]]
id = "title"
panel = "header"
shape = "box"            # 帯にのせる。文字だけなら none
style = "title"          # komagumi.toml に作る
horizontal = true
at = [0.5, 0.5]
text = "放課後のクリームソーダ"
```

上の余白が14mmなら、`top = 12` で高さは26mmになる。文字は紙の端から3mm以上離す。帯の大きさは `size` ではなく、スタイルの `padding` で決めると、題名を変えても崩れない。

紙の好きな所に置くときは `panel = "page"` と書く。`at` はページ全体に対する割合になる。

### しっぽ

そのコマでしゃべるのが、絵にいる1人だけなら、`tail_to` を書かない。誰のセリフか迷わず、しっぽが絵を横切らない。次のときは付ける。

- 絵に2人以上いる
- 絵にいるのは1人でも、コマの外にいる人もしゃべる。絵にいる人のセリフに付け、外の人のセリフには付けないか、その人のいる側へ向ける
- フキダシが、別の人のいるコマにかかっている

心の声は `shape = "cloud"` にする。しっぽのない楕円だけでは、口に出したセリフと区別しにくい。`cloud` のしっぽは心の声を示す泡になるので、1人のコマで付けてもよい。

付けるときは、話す人の顔を `keepout` に書き、その `label` を `tail_to` に書くのが簡単。先は、顔の手前で口の高さへ向かう所に決まり、フキダシや画像を動かしても付いてくる。

```toml
[[panel]]
id = "p1"
image = "assets/cut01.png"
keepout = [
  { label = "顔", rect = [0.32, 0.25, 0.11, 0.17] },
  { label = "友人の顔", rect = [0.57, 0.17, 0.12, 0.14] },
]

[[balloon]]
id = "b1"
panel = "p1"
at = [0.90, 0.28]
tail_to = "友人の顔"
text = "もっと奥に"
```

- `rect` は眉からあごまでを、髪を含めずに囲む
- フキダシが顔に近いときは、しっぽが自動で短くなり、先が `rect` の縁に少しだけかかることもある。間を自分で決めるなら `tail_gap = 1` のように書く
- 1つのコマに2人いるときは、`label` を別の名前にする
- 画像の外にいる人を指すときなどは、`tail_to = [0.50, 0.75]` のように位置で書く

### つなぐ

同じ人が続けて話すときは、2つめのフキダシに `connect_to` を書くと、雪だるまのように1つにつながる。間の取り方と、読む順がはっきりする。

```toml
[[balloon]]
id = "b3"
panel = "p2"
at = [0.78, 0.25]
tail_to = "顔"
text = "ねえ、聞いた?"

[[balloon]]
id = "b4"
panel = "p2"
at = [0.58, 0.48]        # 左下へ少しずらし、端が触れるくらいに置く
connect_to = "b3"
text = "駅前に新しいお店ができたの"
```

- 離れていれば細い帯でつなぎ、重なっていればそのまま1つの形になる。重なりの注意は、文字どうしが重なったときだけ出る
- しっぽは、どちらか1つに付ける
- 塗りと線は、先に書いたほうのスタイルになる。文字の書体と色は、それぞれのスタイルのまま
- 3つ以上もつなげる（`b5` に `connect_to = "b4"`）。`flash` と `none` はつなげない

### 改行

原稿に改行があれば、そのまま使う。改行がなければ、禁則を守って自動で折る。

- 10字を超える文は、読みやすい字数で折る
- それより短い文も、フキダシの中では「、」「!」「…」などのあとで2行に分ける（「じゃあ、／全部変える!」）。5字までの文と、`box` と `none` は1行のまま
- 1行のままにしたいときは `wrap = 0` と書く

横書きの `box` と `none` は、長くても自動では折らない。

折った所の空白は消えるので、「決めた! 次は八段!」のように書いてよい。`size` を書いたときは、その大きさに収まる折り方を選ぶ。

文節の切れ目を選び、言葉の途中では切らない。造語や人名など、切れ目を見つけられないこともあるので、気になる所は自分で改行する。

### 話す順と絵の左右

右から読む作品では、先に話す人が右にいると読みやすい。先に話す人が絵の左にいるときは、コマに `flip = true` と書くと絵が左右反転し、並びが入れ替わる。`focus` と `keepout` はそのままでよい。`tail_to` に `keepout` の名前を書いていれば、しっぽも付いていく。フキダシの `at` は変わらないので、先に話すほうを右に置く。

絵の中の文字、名札、持つ手、髪の分け目なども反転するので、描いて確かめる。

### ルビ

`｜麺《めん》` のように、親文字の始まりに `｜`、読みを `《》` で書く。親文字が漢字だけなら `｜` を省ける（`漢字《かんじ》`）。親文字のない `《必殺》` は、そのまま文字として出る。

### 文字の向き

- 半角の数字3桁までと、半角の `!` `?` 3つまで：横に並べる（縦中横）
- 半角の大文字と数字の2〜3字の略語（`AI`、`3D`）と、全角文字：1文字ずつ立てる
- それ以外の半角文字：右に90度寝かせる

## 検査と直し方

1. `komagumi check` で検査し、エラーと注意を直す
2. `komagumi render 1` で描き、画像を目で見る。`--panel p1` でコマ1つを拡大し、`--ids` でIDと `keepout` の範囲を、`--grid` で `at` の目盛りを重ねられる
3. 顔や手が隠れていたら `at` を動かす。人物が切れていたら `focus` と `zoom` を変える
4. ページが2つ以上あれば、`komagumi overview` で全ページを見開きの形に並べ、流れを見る。`overview 2 3` のように絞ると大きく写る。`--first-side right` か `left` で、1ページ目を置く側を変えて見られる
5. 切れたり隠れたりしては困る顔や手は `keepout` に書いておくと、検査で見つかる
6. 仕上がりは `komagumi export` で1冊のPDFにする。1ページずつの画像は `komagumi render --dpi 300` でPNGに、`--format jpeg` か `--format webp`（劣化なし）でほかの形式になる。`--format psd` は、絵、枠線、フキダシ、文字のレイヤーが分かれたPSDで、CLIP STUDIO PAINTなどで仕上げの加筆ができる（文字も絵になる）

「印刷用の注意」は、`komagumi check --print`（MCPの `check` では `print: true`）と、印刷用に書き出すときにだけ出る。紙の本にしないなら気にしなくてよい。

重なり、紙の端、コマの境の注意は、わざとそうしたのなら残してよい。

`komagumi check --json` は、直し方の候補 `fixes` も返す。エラーがあると終了コードが1になる。

| ルール | 見つけるもの | 重さ |
| --- | --- | --- |
| `invalid-manuscript` | 原稿の書き間違い | エラー |
| `image-unreadable` | 読めない画像、作品フォルダの外の画像 | エラー |
| `panel-collapsed` | つぶれたコマ | エラー |
| `text-overflow` | フキダシからはみ出した文字 | エラー |
| `missing-glyph` | 書体にない文字 | エラー |
| `text-hidden` | ほかのフキダシか、しっぽの下に隠れた文字 | エラー |
| `text-cut` | `clip = true` のフキダシで、コマの枠で切れた文字 | エラー |
| `out-of-page` | ページの端から3mm以内の文字 | エラー |
| `bleed-inner` | ページの外側に面していない `bleed` | 注意 |
| `focus-stopped` | 画像の端で止まった `focus` | 注意 |
| `keepout-cut` | コマやページの端で切れた `keepout` | 注意 |
| `covers-keepout` | フキダシが1割より多く隠したか、しっぽが中央にかかった `keepout`。つないだ所の帯や、ほかのコマから飛び出した人物が隠したものも | 注意 |
| `cutout-opaque` | 背景が透明でない `cutout` の画像 | 注意 |
| `cutout-cut` | 飛び出した所が、`edges` に書いていない辺の延長でまっすぐ切れている人物 | 注意 |
| `low-resolution` | 仕上がりで200dpiに満たない画像。印刷用に書き出すとき（`--bleed` か350dpi以上）は、350dpiに満たない白黒の画像も | 注意 |
| `reading-order` | 同じコマの中で、書いた順と読む順が逆のフキダシ | 注意 |
| `text-too-small` | 12級より小さい文字 | 注意 |
| `tail-target` | コマの外か、フキダシの中を指すしっぽ | 注意 |
| `balloon-overlap` | 重なったり触れたりしているフキダシ、文字の隠れた描き文字、ページ番号にかかったもの | 注意 |
| `tail-crosses-balloon` | 別のフキダシや、下にある描き文字にかかったしっぽと、つないだ所の帯 | 注意 |
| `balloon-near-edge` | ページの端から3mm以内にあるフキダシの形 | 注意 |
| `text-across-panel` | コマの外にはみ出したか、`clip` で切れた描き文字（`shape = "none"`）と、コマの枠にかかった題名 | 注意 |
| `many-panels` | 1ページに9つ以上のコマ | 注意 |
| `gap-order` | 段と段の間より広い、横に並んだコマの間。読む順を、上下に取り違えやすい | 注意 |
| `bleed-binding` | 本の綴じる側に付けた `bleed`。開いても見えず、綴じ目に絵が入り込む | 印刷用の注意 |
| `text-in-margin` | 余白にはみ出したセリフ。裁ち落としや綴じ目に近い | 印刷用の注意 |
| `page-count` | 4の倍数でないページ数 | 印刷用の注意 |
| `font-changed` | `fonts.lock` の記録と違うフォント。このままでよければ `komagumi lock` | 注意 |

## 編集命令

原稿は直接書き換えてもよい。人が同時に編集しているときは、編集命令を使うと上書きの事故を防げる。

1. `komagumi show 1 --json` で、版（`version`）と、計算後の位置（mm）を読む
2. 編集命令を書いて、`komagumi apply 1 edits.json` で適用する（`-` で標準入力。`--dry-run` で確かめるだけ）

```json
{
  "version": "3019742257c6",
  "edits": [
    { "op": "set", "target": "b1", "at": [0.70, 0.35], "font_scale": 0.9 },
    { "op": "set", "target": "p1", "keepout": null },
    { "op": "add", "balloon": { "id": "b9", "panel": "p2", "at": [0.5, 0.3], "text": "えっ" }, "after": "b1" },
    { "op": "move", "target": "b3", "before": "b1" },
    { "op": "remove", "target": "b2" }
  ]
}
```

- `target` はコマかフキダシのID、または `layout`。`null` を書くと項目が消える
- `add` は `balloon` か `panel` を足す。場所は `before` か `after` で決め、省くと最後に入る
- 1つでも失敗すると、何も変わらない。版が違うときは拒否し、`--json` なら今の内容も返す
- `check --json` の `fixes` は、1つ選んで `edits` にそのまま入れられる

### 元に戻す

`komagumi undo 1` で1つ前の状態に戻り、`komagumi redo 1` でやり直せる。まとめて適用した編集は、まとめて戻る。`komagumi history` で履歴を見て、`komagumi undo 1 --to 3019742257c6` のように版を選んでもよい。

原稿を直接書き換えたときは、`render` か `export` をしたときと、次に編集命令を使ったときの内容が残る。

### ページを足す、動かす、消す

`komagumi add` で最後に、`komagumi add 5` で5ページ目に、ひな形を作る。`--from page.toml` で、書いた原稿をそのまま入れられる（`-` で標準入力）。今あるページは書き換えない。

- `komagumi move 5 2` で、5ページ目を2ページ目へ動かす。間のページは1つずつ後ろへずれる。間に新しいページを入れるときは、最後に足してから動かす
- `komagumi remove 3` で消し、続きの番号を詰める。`komagumi remove 3 4` のように、まとめて消してもよい
- 足す、動かす、消すは、どれも `komagumi undo pages` で元に戻せる。ページの編集の履歴は、番号が変わっても付いていく

ファイル名を直接変えると履歴が付いていかないので、並びはこのコマンドで変える。動かした後は番号が変わっているので、ページを読み直してから編集する。`out/` の画像は前の並びのままなので、書き出し直す。

### komagumi.toml の編集

`komagumi show book --json` で版と中身を読み、`komagumi apply book edits.json` で適用する。

```json
{
  "version": "81d0c2a97f3e",
  "edits": [
    { "op": "set", "target": "book", "title": "作品名" },
    { "op": "set", "target": "page", "size": [128, 182], "bleed": null },
    { "op": "set", "target": "styles.sfx", "font": "gothic", "size": 44, "outline": 0.8 },
    { "op": "remove", "target": "styles.old" }
  ]
}
```

- ない書体スタイルを `set` すると、新しく作る
- 使っているスタイルを消すなど、どれかのページが読めなくなる編集は拒否する
- 作品フォルダの外の書体は、編集命令では指定できない。使うときは人が `komagumi.toml` に直接書く
- 全ページに効くので、適用したら `komagumi check` で全ページを検査する

## エディタでの補完

`komagumi schema page` と `komagumi schema book` が、`pages/` の原稿と `komagumi.toml` のJSON Schemaを出す。TOMLに対応したエディタに設定すると、項目の候補と書き間違いが表示される。
