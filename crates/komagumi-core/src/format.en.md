# komagumi manuscript format (schema = 1)

One project is one folder. Lengths are in mm, and text sizes are in Q (1 Q = 0.25 mm).

```text
my-manga/
├── komagumi.toml     settings of the whole project
├── fonts.lock        record of the fonts in use (made when you export)
├── pages/001.toml    page manuscripts (one file per page)
├── assets/           artwork (PNG / JPEG / WebP)
└── out/              exported files (the English edition goes to out/en/)
```

## komagumi.toml

```toml
schema = 1
title = "Title"
authors = ["Author"]     # one or more; added to the metadata of PDFs and e-books
language = "ja"          # language of the project: ja = Japanese / en = English (see "Comics in English" below)

[page]
size = [182, 257]        # trimmed size [width, height] (B5)
bleed = 3                # bleed area
direction = "rtl"        # rtl = read right to left / ltr = read left to right
border = 0.8             # thickness of panel frames
border_color = "#000000" # color of panel frames (also the default for balloon outlines)
margin = { top = 14, bottom = 14, left = 13, right = 13 }
gutter = { rows = 6, panels = 3 } # rows = space between rows, panels = space between panels in a row
background_color = "#ffffff" # background color of the page (paper color)
page_number = false      # page number: true or { start = 1, position = "outer" }

[styles.normal]          # balloons refer to this name with style
font = "antique"         # antique / gothic / for English: comic, comic-italic, bangers / relative path of a font file
size = 20                # in Q
line_height = 1.4
color = "#000000"        # text color
outline = 0              # thickness of the text outline (mm)
outline_color = "#ffffff" # color of the outline
```

Keys you leave out get the default values above (`authors` is empty if left out).

For sound effects placed directly on the art (`shape = "none"`), make a style with an outline. In color works, you can also change the color to suit the scene.

```toml
[styles.sfx]
font = "gothic"
size = 44
outline = 0.8

[styles.sfx-cold]
font = "gothic"
size = 44
color = "#4fc3e8"        # light blue, for an icy sound
outline = 0.8
outline_color = "#ffffff"
```

Write colors as `#` and 6 hex digits, such as `"#384250"`. On color pages, dark gray frames often look better than pure black, so you can set `border_color = "#384250"` in `[page]`. To give only the balloon outlines another color, set `balloon_border_color`. Do not add colors to works that will be printed in black and white.

If `color` is a list of two colors, the text blends from the top of the text block to the bottom. This is useful for titles and big moments.

```toml
[styles.sfx-hot]
font = "gothic"
size = 60
color = ["#ffd94a", "#e8352b"]   # yellow at the top, red at the bottom
outline = 0.8
```

Light text on a bright background is easier to read with a second outline or a shadow.

```toml
[styles.sfx-bright]
font = "gothic"
size = 44
color = "#ffd94a"
outline = 0.6                    # inner outline (white)
outer_outline = 0.4              # thickness of a second outline around it (mm)
outer_outline_color = "#b8620a"
shadow = { offset = [0.8, 0.8], color = "#000000", opacity = 0.3 } # offset [right, down] (mm), color, opacity (no blur)
letter_spacing = 0.1             # space between letters, relative to the text size (negative values tighten)
```

### Styles chosen by balloon shape

List balloon shapes in `shapes`, and this style is used for balloons of those shapes that have no `style`. This is handy when, for example, every shout should be in a bold font.

```toml
[styles.shout]
font = "gothic"
size = 28
shapes = ["burst", "flash"]      # balloons of these shapes without style use shout
```

A `style` written on the balloon always wins. The same shape cannot be assigned to more than one style.

### Balloon decoration (fill, outline, shadow)

The fill, outline, and rounded corners of a balloon are also set in the style, and the balloon refers to it with `style`. They cannot be written on the balloon itself.

```toml
[styles.title]                   # pale green title band with rounded corners
font = "gothic"
size = 30
fill_color = "#d8f2ea"
corner_radius = 20               # half the height or more gives round ends
padding = [9, 2.5]               # 9 mm left and right of the text, 2.5 mm above and below
border_color = "#5fae98"
balloon_shadow = { offset = [0.8, 0.8], opacity = 0.25 }

[styles.narration]               # half-transparent caption without an outline
font = "antique"
size = 16
fill_color = "#fff3c4"
fill_opacity = 0.8
border_width = 0
corner_radius = 2

[styles.monologue]               # monologue with a double border
font = "antique"
size = 20
double_border = 1.0
```

| Key | Meaning | If omitted |
| --- | --- | --- |
| `fill_color` | Fill color of the balloon | `"#ffffff"` |
| `fill_opacity` | Opacity of the fill (0 to 1). The smaller it is, the more the art shows through (the outline and text stay opaque) | `1` |
| `border_color` | Color of the outline | `balloon_border_color` in `[page]` |
| `border_width` | Thickness of the outline (mm). `0` for no outline | `0.5` |
| `corner_radius` | Radius of the corners (mm). Only for `shape = "box"`. Large values make a pill-shaped band | `0` |
| `padding` | Space between the text and the outline, `[horizontal, vertical]` (mm). Only for `shape = "box"` without `size`. The box resizes with the same padding when the text changes | Based on the text size |
| `double_border` | Distance of a second line inside the outline (mm). About `1.0` is typical. Works with every shape except `flash` | `0` (off) |
| `balloon_shadow` | Shadow of the balloon itself, written like `shadow` (`shadow` is the shadow of the text) | None |

These keys have no effect with `shape = "none"` (text only).

### Background color and page numbers

`background_color` fills the margins and also shows in panels without an image and behind transparent images. To change it on one page only, write it in `[layout]` of that page.

With `page_number = true`, the page number appears in the bottom margin on the outside of the page. For more control, write it like this.

```toml
[page]
page_number = { start = 1, position = "outer", style = "number" }
```

- `start`: the number given to `pages/001.toml`
- `position`: `outer` (away from the spine) / `center` / `inner` (spine side) / `hidden` (a hidden page number: not shown normally, and placed small at the spine edge only when exporting for a printer)
- `style`: the name of the style to use. If omitted, the number is 12 Q and black or white depending on the background

Page numbers are drawn in front of everything else. To hide the number on a page such as a title page, write `page_number = false` in `[layout]` of that page.

Japanese printers usually require a number on every page. When you export with `komagumi export --for print-mono` (black and white) or `--for print-color` (color), pages without a visible number get a hidden one, and the files are named after the page numbers. If the story of your book starts on page 3, set `start = 3`.

Which side is the outside depends on where page 1 is. By default, page 1 stands alone and pages 2-3 form a spread, as in an ordinary book. To make pages 1-2 a spread, write `first_side = "right"` in `[page]` for a right-to-left work, or `first_side = "left"` for a left-to-right one.

### Cover and contents of an e-book (EPUB)

`komagumi export --format epub` makes a fixed-layout EPUB for e-book stores at `out/book.epub`. It passes EPUBCheck with no errors, but it has not been tested in Kindle Previewer or in reader apps. `title` is required.

- **Cover**: the first page, shown by itself. If nothing is set, page 1 becomes the cover. If the story starts on page 1, set a separate cover image at the top level of `komagumi.toml` (before `[page]`) with `cover = "assets/cover.png"`. The image is fitted to the page size without cropping, and blank space is added if the proportions differ
- **Contents**: write `chapter = "Chapter 1"` in `[layout]` of the page where a chapter starts to list it in the contents
- **Spreads**: blank pages are added where needed so that left and right pages pair up correctly
- **Image size and format**: page images are JPEG files 2560 px high (change it with, for example, `--height 1600`). `--lossless` uses PNG instead, but do not use it for Kindle
- **Book ID**: made from the title and authors, so exporting again still gives the same book

### Mixed fonts (separate fonts for kanji and kana)

You can set a different font or scale for kanji and for kana. `font` is used for Latin letters, digits, and everything not set. Japanese punctuation and brackets count as `kana`.

```toml
[styles.mixed]
font = "antique"
size = 20
kanji = { font = "gothic", scale = 0.95 }
kana = { scale = 1.05, shift = 0.02 }   # scale = magnification (the advance does not change), shift = offset to the right (vertical text only)
```

### Emphasis

Text enclosed like `**words**` in the dialogue is emphasized. By default, Japanese projects use `gothic`, `comic` in English projects uses the italic `comic-italic`, and other fonts are slanted (horizontal text only). To change this, set `emphasis`.

```toml
[styles.normal]
font = "antique"
size = 20
emphasis = { font = "gothic", scale = 1.1 }
```

### Comics in English

To make a comic in English, set `language = "en"`. `komagumi new my-comic --language en` (in MCP, `create_project` with `language: "en"`) creates a project from a template for English.

```toml
schema = 1
language = "en"
title = "My Comic"

[page]
size = [168.275, 260.35] # US comic book size (English manga is often [127, 190.5])
bleed = 3.175

[styles.normal]
font = "comic"           # font for English dialogue
size = 14
line_height = 1.15
uppercase = true         # draws all letters as capitals (the manuscript keeps normal case)

[styles.shout]
font = "bangers"         # heavy font for shouts and sound effects
size = 22
line_height = 1.1
uppercase = true
shapes = ["burst", "none"]
```

`language = "en"` changes these defaults (keys you write yourself still win).

| Key | Default with `en` |
| --- | --- |
| `direction` | `"ltr"` (left to right) |
| `horizontal` of balloons | `true` (horizontal text) |
| `normal` style | `comic`, 14 Q, line height 1.15, `uppercase = true` |

How English dialogue is set:

- Write the manuscript in normal upper and lower case. Styles with `uppercase = true` turn it into capitals when drawing (set `uppercase = false` to keep the lower case)
- For emphasis, use `**really**` instead of capitals
- Do not add line breaks by hand. Text wraps between words so that the middle lines are the longest, to fit the shape of the balloon. Words are never hyphenated automatically (to split a long word, add `-` and a line break yourself)
- `"` and `'` become curly quotes automatically. Dashes (`--` / `—`) are drawn as written
- In the `comic` font, the capital `I` has serifs (crossbars) only when it is the pronoun `I`, as is the custom in American comics
- `wrap` counts characters including spaces, not words
- Place the person who speaks first on the left (the balloon with the smaller horizontal value in `at` is read first)

### English edition of a Japanese project

You can keep an English edition in the same project folder as the Japanese one, sharing the images and the layout. Add `[en]` to `komagumi.toml` and `en` to each balloon, and write **only what differs from the Japanese edition**. The output of the Japanese edition is not affected at all.

```toml
[en]                     # komagumi.toml (not allowed in a project with language = "en")
title = "Melon Bread"    # authors and cover can also be set (keys left out are shared with the Japanese edition)

[en.styles.normal]       # overrides the Japanese style of this name (optional)
size = 15
```

```toml
[[balloon]]              # pages/001.toml
id = "b1"
panel = "p1"
at = [0.78, 0.40]
text = "やっと買えた〜!"
en = { text = "I **finally** got one!", at = [0.80, 0.35] }

[[balloon]]
id = "b2"
panel = "p1"
at = [0.20, 0.80]
shape = "none"
text = "コソ…"
only = "ja"              # shown only in the Japanese edition ("en" shows it only in the English edition)
```

- These keys can be overridden in `en`: `text`, `at`, `size`, `panel`, `shape`, `style`, `tail_to`, `tail_gap`, `connect_to`, `clip`, `font_scale`, `wrap`, `horizontal`, and `angle`. Keys left out come from the Japanese edition, except `size`, `wrap`, and `horizontal`: these are meant for vertical Japanese text, so they are worked out again for English
- To remove a tail or a connection only in the English edition, set `tail_to = ""` or `connect_to = ""`
- Balloons without `text` in `en` are drawn in Japanese, with the warning `untranslated`
- The reading direction (right to left), layout, images, background color, and reading order are shared with the Japanese edition
- Styles are converted from the Japanese edition automatically (`gothic` becomes `bangers`, anything else becomes `comic`, the size is 0.7 times as large [at least 12 Q], the line height is 1.15, and all capitals are on; colors and outlines are shared). Only if you need to adjust them, write `font`, `size`, `line_height`, `letter_spacing`, `uppercase`, or `emphasis` in `[en.styles.<name>]`
- Write the English chapter title in `[layout]` of the page as `en = { chapter = "Chapter 1" }`
- The rules for writing dialogue are the same as in "Comics in English" above

Add `--edition en` to any command to work on the English edition (in MCP, `edition: "en"` of each tool). **When you edit as the English edition, ordinary edit commands write to the `en` field automatically**, so you do not have to write the `en` structure by hand.

1. Use `komagumi --edition en lines` to see the original text (`original`) and the untranslated lines (`text` is empty)
2. Get the version with `komagumi --edition en show 1 --json`, and apply edits such as `{ "op": "set", "target": "b1", "text": "I **finally** got one!" }` with `komagumi --edition en apply 1 edits.json`
3. Check the result with `komagumi --edition en check` and `komagumi --edition en render` (with `--edition en`, moving balloons does not affect the Japanese edition either)
4. Export with `komagumi --edition en export` (files go to `out/en/`, so the Japanese output is not overwritten)

A balloon added in the English edition gets `only = "en"`, and removing an existing balloon from the English edition gives it `only = "ja"`. Panels, images, and `[layout]` (except `chapter`) are shared, so they cannot be changed from the English edition. Changing the reading order also changes it in the Japanese edition.

## pages/001.toml

```toml
schema = 1

[layout]
rows = [                 # from the top row down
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
text = "No way! You made it in ten minutes?!"
```

A page with `locked = true` right after `schema` is locked. It is protected as a finished page, so do not edit its file directly either (see [Page lock](#page-lock)).

### layout.rows

| Key | Meaning |
| --- | --- |
| `height` | Height of the row, as a ratio |
| `panels` | List of panel IDs **in reading order** (with `rtl`, the first one is at the right). Write `{ rows = [...] }` in place of an ID to divide that space into rows of its own (see "Tall panels across rows" below) |
| `widths` | Panel widths, as ratios (in the same order as `panels`). Equal if omitted |
| `slant` | Slant of the lower border (mm). Positive values lower the left end and raise the right end. Ignored on the last row |
| `lean` | Slant of the borders between panels (mm). Positive values lean like "/". One value per border |
| `gap_below` | Space to the next row (mm). `gutter.rows` if omitted. Ignored on the last row |
| `gap_between` | Space between panels (mm). One value per border, in the same order as `lean`. Borders left out use `gutter.panels` |

Slants (`slant`, `lean`) are not angles but the difference in height or position between the two ends of the line (mm). On a B5 page with a live width of 156 mm, `slant = 10` is about 4 degrees.

With a space of `0`, the panels touch and share one frame line. You can use spacing for timing: join a continuous action with `gap_between = [0]`, or widen the space at a change of scene with `gap_below = 14`. The other panels shrink to make up for it.

#### Tall panels across rows

To make a tall panel that spans several rows, divide only the space beside it into rows with `{ rows = [...] }`.

```toml
[layout]
rows = [
  { height = 3, panels = ["p1", { rows = [
    { height = 1, panels = ["p2"], slant = 4 },
    { height = 2, panels = ["p3"] },
  ] }], widths = [2, 3] },
  { height = 2, panels = ["p4", "p5"] },
]
```

In a right-to-left work, the tall `p1` is on the right, `p2` and `p3` are stacked to its left, and `p4` and `p5` are in the row below.

- Nested rows take the same keys as outer rows (`widths`, `slant`, `lean`, `gap_below`, `gap_between`). `height` is a ratio within the nested space
- For `widths` and `lean`, the whole `{ rows = [...] }` counts as one panel
- To put the tall panel on the other side, write `panels = [{ rows = [...] }, "p3"]` (the stacked panels are read from the top, and then the tall one)
- A `{ rows = [...] }` can contain another `{ rows = [...] }`
- As always, only edges on the outside of the page can bleed (`bleed`)

#### Other keys of [layout]

| Key | Meaning | If omitted |
| --- | --- | --- |
| `top` | Extra space above the first row, besides the margin (mm). Used for titles and so on (see "Placing a title" below) | `0` |
| `gutter` | Space between panels on this page. You can write only the one to change, such as `{ rows = 4 }` | Value in `komagumi.toml` |
| `background_color` | Background color of this page (for example, `"#1e242c"` for a flashback) | Value in `komagumi.toml` |
| `chapter` | Title of the chapter that starts on this page (shown in the contents of an e-book; do not write it on the following pages) | None |
| `page_number` | `false` hides the page number on this page | `true` |
| `en` | Chapter title of the English edition (such as `{ chapter = "Chapter 1" }`) | Same as the Japanese edition |

### [[panel]]

| Key | Meaning | If omitted |
| --- | --- | --- |
| `id` | ID that is unique on the page | Required |
| `image` | Path of the image from the project folder (PNG / JPEG / WebP). Files outside the folder (`../` or absolute paths) cannot be used | No image |
| `focus` | Point of the image to put at the center of the panel (`[0, 0]` is the top left of the image, `[1, 1]` the bottom right) | `[0.5, 0.5]` |
| `zoom` | Magnification. At `1`, the image just covers the panel | `1` |
| `flip` | Mirrors the image (`focus` and `keepout` stay written for the image before it is mirrored) | `false` |
| `bleed` | Edges that bleed (such as `["top", "left"]`; only edges on the outside of the page) | None |
| `border` | Whether to draw the frame | `true` |
| `polygon` | Free shape given as a list of points `[[x, y], …]` (mm from the top left of the page). Leave the panel out of `layout`. Where panels overlap, the one written later is in front and hides the image and frame below | None |
| `keepout` | Protected areas `[{ label = "face", rect = [left, top, width, height] }]` (0 to 1, relative to the image). You get a warning if one is cut at the edge of the panel or page, or covered by a balloon or tail. `label` can also be the target of a tail | None |
| `cutout` | Transparent image drawn in front of the frame (see "Breakout images" below) | None |
| `continues` | To run one image across a spread, the ID of the panel it continues from, written on the panel that continues it (see "Continuing an image across a spread" below) | None |

### Continuing an image across a spread (continues)

To run one image across two facing pages, set `image` on the panel of one page and `continues` on the panel of the other page.

```toml
# pages/002.toml
[layout]
rows = [{ height = 3, panels = ["p1"] }, { height = 2, panels = ["p2", "p3"] }]

[[panel]]
id = "p1"
image = "assets/wide.png"
bleed = ["top", "right"]

# pages/003.toml
[layout]
rows = [{ height = 3, panels = ["p1"] }, { height = 2, panels = ["p2"] }]

[[panel]]
id = "p1"
continues = "p1"       # continues the image of p1 on page 2
bleed = ["top", "left"]
```

- Both panels must touch the spine side of their page. The margin and frame on the spine side are removed automatically, so no `bleed` is needed there
- The image is cropped to the area of the two panels together. Write `image`, `focus`, `zoom`, `flip`, and `keepout` only on the panel that has the image
- If `height`, `gap_below`, `slant`, and `bleed` match on both pages, the top and bottom edges meet at the spine without a step (if the number of rows differs, match the ratio to the total of `height`)
- Write each balloon in the manuscript of the page it is on, relative to the panel of that page. A balloon on the continuing panel can also use a `keepout` label of the panel with the image in `tail_to`
- `komagumi show 2` shows which page faces which (by default, page 1 stands alone, so the spreads are 2-3 and 4-5; change this with `first_side` in `komagumi.toml`)
- If adding or moving pages breaks up the spread, you get a `spread-broken` error
- In a printed book, the area near the spine is hard to see, so keep faces and dialogue away from it. The image covers two pages, so it needs about twice the usual width

### Breakout images (cutout)

An image of a person or object with a transparent background, set as `cutout`, is drawn in front of the frame and can break out into the next panel or the margin.

```toml
[[panel]]
id = "p3"
image = "assets/park.png"            # background
cutout = { image = "assets/boy.png", edges = ["top"], at = [0.3, 0.5], height = 1.3 }
```

| Key | Meaning | If omitted |
| --- | --- | --- |
| `image` | PNG or WebP image with a transparent background | Required |
| `edges` | Edges the image may cross (such as `["top", "left"]`). At the other edges, it is clipped inside the frame | Clipped at every edge |
| `at` | Center of the breakout image (relative to the panel, like `at` of a balloon) | `[0.5, 0.5]` |
| `height` | Height, relative to the height of the panel | `1` |
| `pick` | If the image has several separate figures or parts, a point `[x, y]` on the one to use (relative to the image) | All are shown |
| `flip` | Mirrors the image (`pick` and `keepout` stay written for the image before it is mirrored) | `false` |
| `keepout` | Protected areas in the breakout image (written like `keepout` of a panel). `label` can be the target of a tail, so a tail can point to a face outside the frame | None |

- `at` and `height` are measured on the visible part, without the transparent space around it
- If both `at` and `height` are omitted and the `cutout` image has the same proportions as `image` of the panel, it lies exactly on top of `image`. Use this when a figure was cut out of the same picture: it then follows changes of `focus` and `zoom`
- To let only the head stick out, use `edges = ["top"]`. If hair or an elbow also sticks out at the sides, add the side edges too (if one is missing and the image is cut in a straight line, you get a `cutout-cut` warning)
- The drawing order is panel image, frame, breakout image, balloon. Among breakout images, the one on the panel written later is in front
- `cutout` in `komagumi show 1 --json` has the current `at` and `height`, and `pick` points of the parts that were found

### [[balloon]]

Balloons are drawn in the order they are written (later ones are in front). Parts outside the panel are drawn over the frame and the neighboring panels. To keep a balloon inside the frame, set `clip = true`.

| Key | Meaning | If omitted |
| --- | --- | --- |
| `id` | ID that is unique on the page | Required |
| `panel` | ID of the panel the position is relative to. `header` is the space above the first row (for titles and so on), and `page` is the whole page | Required |
| `at` | Center position. `[0, 0]` is the top left of the panel and `[1, 1]` the bottom right (`rect` of `keepout` is relative to the image, so its coordinates are different; see "Finding coordinates" below). Space added by `bleed` is not included, so to place a balloon there, use values below 0 or above 1 | Required |
| `text` | The dialogue. Line breaks are kept (Japanese reads best with about 6 to 8 characters per line; English needs no manual line breaks). Ruby and emphasis with `**words**` can be used | Required |
| `shape` | `ellipse` / `burst` (spikes, for shouting) / `cloud` (thoughts, with a bubble tail) / `wavy` (weak or trembling voice) / `flash` (radiating lines, for strong surprise) / `box` (narration) / `none` (text only) | `ellipse` |
| `style` | Name of a style in `komagumi.toml` (it also decides the text color and the fill, outline, and corners of the balloon) | The style whose `shapes` lists this shape, or `normal` |
| `size` | Size `[width, height]` (mm) | Worked out from the text |
| `tail_to` | Tip of the tail: a `label` in `keepout` of the same panel, or a position `[x, y]` measured like `at` | No tail |
| `tail_gap` | Space between the tip of the tail and the `keepout` (mm). Only when `tail_to` is a `label` | Based on the size of the target |
| `connect_to` | ID of the balloon to connect to. The two are drawn as one (see "Connecting balloons" below) | Not connected |
| `clip` | `true` draws the balloon only inside the frame (the body, tail, and text are all clipped). Only for balloons in a panel. Connected balloons follow the first one | `false` |
| `font_scale` | Magnification of the text | `1` |
| `wrap` | Maximum number of characters per line. `0` turns off automatic wrapping | Automatic |
| `horizontal` | `true` for horizontal text (centered) | `false` (`true` in English projects) |
| `en` | Text and other overrides for the English edition (see "English edition of a Japanese project" above) | Shown in Japanese |
| `only` | `"ja"` or `"en"` shows it only in that edition | Shown in both |
| `angle` | Rotation of the text (degrees, clockwise). Only for `shape = "none"` | `0` |

### Finding coordinates

`at` and `tail_to` are relative to the panel, while `focus` and `keepout` are relative to the original image. The image is cropped to fit the panel, so the same point has different values in the two systems.

- `keepout` under `panels` in `komagumi show 1 --json` is converted to `[left, top, right, bottom]` relative to the panel, like `at`. Choose `at` so that the balloon stays clear of it
- `komagumi render 1 --grid` overlays a grid for `at` on each panel in steps of 0.1 (the numbers are shown outside the panel; it can be combined with `--ids`)

### Sound effects

Text with `shape = "none"` can be rotated with `angle`. For energy, about -15 to 15 degrees stays easy to read.

```toml
[[balloon]]
id = "s1"
panel = "p2"
shape = "none"
style = "sfx"
at = [0.30, 0.25]
angle = -12
text = "BOOM!!"
```

### Placing a title

Make space above the first row with `layout.top`, and place the title with `panel = "header"`. `header` is the area from the top of the page to the top of the first row (without the left and right margins). With `at = [0.5, 0.5]`, the title stays in the middle of that space even if you change `top` or the page size.

```toml
[layout]
top = 12
rows = [{ height = 1, panels = ["p1"] }]

[[balloon]]
id = "title"
panel = "header"
shape = "box"            # on a band; use none for text only
style = "title"          # defined in komagumi.toml
horizontal = true
at = [0.5, 0.5]
text = "Cream Soda After School"
```

If the top margin is 14 mm, `top = 12` makes the header 26 mm high. Keep the text 3 mm or more away from the edge of the page. Set the size of the band with `padding` of the style rather than a fixed `size`, so that it still fits when the title changes.

To place text anywhere on the page, use `panel = "page"` (`at` is then relative to the whole page).

### When to use tails

If only one person in the picture can be speaking, it is best to leave out `tail_to`. There is no doubt about who speaks, and no tail crosses the art. Add a tail in these cases.

- There are two or more people in the panel
- There is one person in the panel, but someone outside it also speaks (give the person in the panel a tail, and leave the other without one or point it off the panel)
- The balloon overlaps the panel of another person

For thoughts, use `shape = "cloud"` (an ellipse without a tail is hard to tell from speech, so the bubble tail of `cloud` is useful even in a panel with one person).

When you add a tail, it is easiest to register the face of the speaker in `keepout` and set `tail_to` to its `label`. The tip is then placed just short of the face, toward the mouth, and it follows when you move the balloon or the image.

```toml
[[panel]]
id = "p1"
image = "assets/cut01.png"
keepout = [
  { label = "face", rect = [0.32, 0.25, 0.11, 0.17] },
  { label = "friend", rect = [0.57, 0.17, 0.12, 0.14] },
]

[[balloon]]
id = "b1"
panel = "p1"
at = [0.90, 0.28]
tail_to = "friend"
text = "A little farther in."
```

- As a guide, `rect` should cover the face from the eyebrows to the chin, without the hair
- If the balloon is close to the face, the tail is shortened automatically, and the tip may slightly overlap the edge of `rect`. To set the space yourself, write, for example, `tail_gap = 1`
- If there are several people in a panel, give each `label` a different name
- To point at someone outside the panel, write the position directly, such as `tail_to = [0.50, 0.75]`

### Connecting balloons

When the same person keeps talking, set `connect_to` on the second balloon to join the two like a snowman. This makes the pause and the reading order clear.

```toml
[[balloon]]
id = "b3"
panel = "p2"
at = [0.78, 0.25]
tail_to = "face"
text = "Hey, did you hear?"

[[balloon]]
id = "b4"
panel = "p2"
at = [0.58, 0.48]        # a little lower and to the side, so that the edges just touch
connect_to = "b3"
text = "There's a new shop by the station."
```

- If they are apart, a narrow band joins them; if they overlap, they become one shape (you are warned only if the texts overlap)
- Put a tail on only one of them
- The fill and outline come from the style of the first balloon. The font and color of each text stay as they are
- Three or more can be chained (`connect_to = "b4"` on `b5`). `flash` and `none` cannot be connected

### Automatic line breaks

Line breaks in the manuscript are kept. Japanese text without line breaks wraps between phrases and follows the Japanese line-breaking rules. For English, see "Comics in English" above.

- Text longer than 10 characters wraps at a comfortable line length
- Even up to 10 characters, text in a balloon is split into two lines after marks such as 「、」「!」「…」 (up to 5 characters, and in `box` and `none`, it stays on one line)
- `wrap = 0` turns off automatic wrapping

Horizontal Japanese text in `box` and `none` does not wrap, even if it is long.

Spaces at a line break are removed, so you can write spaces between sentences. If `size` is fixed, the line breaks that fit the size are chosen.

Phrases are found with a trained model (BudouX). If a coined word or a name breaks in the wrong place, add a line break yourself.

### Reading order and mirroring the image

In a right-to-left work, the eye moves naturally if the person who speaks first is on the right (in a left-to-right work, on the left). If the picture has them the other way around, set `flip = true` on the panel to mirror the image. `focus` and `keepout` can stay as they are, and if `tail_to` is the name of a `keepout`, the tail follows too. `at` of the balloons is not mirrored, so place the first line on the side that is read first.

Letters, name tags, the dominant hand, and the parting of the hair in the image are mirrored too, so look at the result.

### Ruby (furigana)

Ruby is written in the style of Aozora Bunko: put `｜` before the base text and enclose the reading in `《》`, as in `｜麺《めん》`. If the base text is only kanji, `｜` can be left out (`漢字《かんじ》`). `《必殺》` without base text is drawn as it is.

### Emphasizing words

Enclose words in `**`, as in `This is **the real one**`, to use the emphasis style (bold gothic in Japanese, italic in English). You can change it with `emphasis` in the style. A `**` that is not closed is drawn as it is.

### Direction of letters in vertical text

- Half-width digits (up to 3) and half-width `!` `?` (up to 3): set side by side in one cell (tate-chu-yoko)
- Abbreviations of 2 or 3 half-width capitals and digits (`AI`, `3D`, and so on) and full-width letters: upright, one by one
- Other half-width letters: rotated 90 degrees clockwise

## Check and fix

1. Check the manuscript with `komagumi check`, and fix the errors and warnings
2. Draw the page with `komagumi render 1` and look at the image (`--panel p1` enlarges one panel, `--ids` shows the IDs and protected areas, and `--grid` shows the grid for `at`)
3. If a face or hand is hidden, adjust `at`; if a person is cut off, adjust `focus` or `zoom`
4. With several pages, make an image of all spreads with `komagumi overview`, and check the flow and the page turns (`overview 2 3` limits the pages, and `--first-side right` / `left` changes the side of page 1)
5. Register faces and hands that must not be hidden in `keepout`, and the check will watch them
6. Finally, export a PDF with `komagumi export`. For single images, use `komagumi render --dpi 300` (`--format jpeg` / `webp` / `psd`); for a printer, `komagumi export --for print-mono` / `print-color`; and for an Amazon KDP paperback, `--for kdp` (opening the PSD files in paint software has not been tested)

"Print warnings" are shown only with `komagumi check --print` (in MCP, `print: true`) or when exporting with the options for printing. If the work is only for the web or e-books, you can ignore them.

Warnings about overlaps, page edges, and crossing panels can be left as they are if that is what you intend.

`komagumi check --json` also prints suggested edit commands in `fixes`. The exit code is `1` if there is at least one error.

| Rule | What it finds | Severity |
| --- | --- | --- |
| `invalid-manuscript` | Syntax errors and wrong settings in the manuscript | Error |
| `image-unreadable` | Images that cannot be read or are outside the project folder | Error |
| `panel-collapsed` | Panels that have collapsed to nothing | Error |
| `text-overflow` | Text that does not fit in its balloon | Error |
| `missing-glyph` | Characters that the font does not have | Error |
| `text-hidden` | Text hidden under another balloon or a tail | Error |
| `text-cut` | Text cut by the frame in a balloon with `clip = true` | Error |
| `spread-broken` | `continues` that cannot join a panel on the facing page | Error |
| `out-of-page` | Text within 3 mm of the edge of the page | Error |
| `bleed-inner` | `bleed` on an edge that is not on the outside of the page | Warning |
| `focus-stopped` | The edge of the image was reached, so `focus` cannot be centered | Warning |
| `keepout-cut` | A protected area (`keepout`) cut at the edge of the panel or page | Warning |
| `covers-keepout` | A balloon, connecting band, or breakout image that hides more than 10% of a protected area, or a tail over its middle | Warning |
| `cutout-opaque` | A `cutout` image without any transparent area | Warning |
| `cutout-cut` | A breakout image cut in a straight line along an edge it may not cross | Warning |
| `low-resolution` | Images below 200 dpi in print (when exporting for print, also black and white images below 350 dpi) | Warning |
| `reading-order` | Balloons in a panel whose order in the manuscript is the reverse of the order they are read | Warning |
| `text-too-small` | Text smaller than 12 Q | Warning |
| `tail-target` | Tails that point outside the panel or inside their own balloon | Warning |
| `balloon-overlap` | Balloons that overlap or touch, sound effects with hidden letters, and overlaps with the page number | Warning |
| `tail-crosses-balloon` | Tails or connecting bands that cross another balloon or a sound effect behind them | Warning |
| `balloon-near-edge` | Balloons within 3 mm of the edge of the page | Warning |
| `text-across-panel` | Sound effects that stick out of the panel (or are cut by `clip`), and titles that overlap a frame | Warning |
| `many-panels` | 9 or more panels on a page | Warning |
| `gap-order` | Space between panels wider than the space between rows, which can mislead the reading order | Warning |
| `spread-step` | Top or bottom edges of joined panels that do not line up at the spine | Warning |
| `bleed-binding` | `bleed` on the spine side | Print warning |
| `keepout-fold` | A protected area of a spread image within 5 mm of the spine | Print warning |
| `text-in-margin` | Dialogue that runs into the margins | Print warning |
| `page-count` | A page count that is not a multiple of 4 | Print warning |
| `untranslated` | Balloons without English text, when checking the English edition | Warning |
| `font-changed` | Font files that differ from the record in `fonts.lock` (if that is fine, update it with `komagumi lock`) | Warning |

## Edit commands

You can edit the manuscript files directly in a text editor, but when people and AI work at the same time, edit commands keep them from overwriting each other.

1. Get the current version (`version`) and the calculated positions (mm) with `komagumi show 1 --json`
2. Write the edit commands as JSON and apply them with `komagumi apply 1 edits.json` (`-` reads standard input, and `--dry-run` only checks them)

```json
{
  "version": "3019742257c6",
  "edits": [
    { "op": "set", "target": "b1", "at": [0.70, 0.35], "font_scale": 0.9 },
    { "op": "set", "target": "p1", "keepout": null },
    { "op": "add", "balloon": { "id": "b9", "panel": "p2", "at": [0.5, 0.3], "text": "Huh?" }, "after": "b1" },
    { "op": "move", "target": "b3", "before": "b1" },
    { "op": "remove", "target": "b2" }
  ]
}
```

- `target` is a panel ID, a balloon ID, or `layout`. A value of `null` removes that key
- `add` adds a `balloon` or a `panel`. Set the place with `before` / `after`; if omitted, it goes at the end
- If any command fails, all of them are rolled back and the manuscript does not change. If the version does not match, the edit is refused, and with `--json` the latest content is returned too
- Items in `fixes` of `check --json` can be put in `edits` as they are

### Listing and replacing dialogue on all pages

`komagumi lines` shows the dialogue of all pages in reading order. `--find <text>` shows only the lines that contain the text.

`komagumi replace grey gray` unifies the spelling on all pages at once. `--dry-run` shows the changes beforehand. Both take page numbers at the end to limit the pages.

- Ruby, `**`, and line breaks are ignored when searching (line breaks in English count as spaces). Words with ruby are replaced together with the ruby, so if the new word needs ruby, write it like `｜先輩《せんぱい》`
- Each page is recorded in the history as one edit, so you can undo page by page, as with `komagumi undo 1`
- Balloon sizes change with the length of the text, so run `komagumi check` again after replacing

### History, undo, and redo

`komagumi undo 1` goes back one version, and `komagumi redo 1` does it again. Changes made in one `apply` are undone together. `komagumi history` lists the history, and you can go back to any version, as with `komagumi undo 1 --to 3019742257c6`.

Direct changes to a manuscript file are recorded in the history at the next `render`, `export`, or edit command.

### Adding, moving, and removing pages

`komagumi add` creates a new page from the template at the end, and `komagumi add 5` creates page 5. With `--from page.toml` (`-` for standard input), the page is made from an existing manuscript. Existing pages are never overwritten.

- `komagumi move 5 2` moves page 5 to page 2 and renumbers the pages in between. To insert a new page in the middle, add it at the end and then move it
- `komagumi remove 3` (or several, as in `komagumi remove 3 4`) removes pages and closes the gaps in the numbers
- Adding, moving, and removing can all be undone with `komagumi undo pages`. The edit history of each page moves with the page

If you rename the files yourself, the history can no longer follow them, so always use these commands to change the page order. Page numbers change after a move, so read the page again before editing it. Files in `out/` stay as they were before the change; export them again if needed.

### Page lock

`komagumi protect 3` locks the finished page 3. `locked = true` is added to the manuscript, and edit commands, rewriting the page, replacing text, undo, and removing the page are all refused. To unlock it, run `komagumi protect 3 --off`.

- Locking and unlocking are up to the user. An AI must not unlock a page on its own; it should tell the user why a fix is needed and ask them to unlock it
- Checking, exporting, and moving pages work while a page is locked (it stays locked when it is moved)
- Changes to the styles or margins in `komagumi.toml` also show on locked pages
- The lock only stops changes made through komagumi. It cannot stop direct edits in a text editor or other tools
- The lock itself is not part of the edit history, so undoing after unlocking does not lock the page again

### Editing komagumi.toml

Get the version and content with `komagumi show book --json`, and apply edits with `komagumi apply book edits.json`.

```json
{
  "version": "81d0c2a97f3e",
  "edits": [
    { "op": "set", "target": "book", "title": "Title", "authors": ["Author"], "cover": "assets/cover.png" },
    { "op": "set", "target": "page", "size": [128, 182], "bleed": null },
    { "op": "set", "target": "styles.sfx", "font": "gothic", "size": 44, "outline": 0.8 },
    { "op": "set", "target": "en", "title": "My Comic" },
    { "op": "set", "target": "en.styles.normal", "size": 15 },
    { "op": "remove", "target": "styles.old" }
  ]
}
```

- `set` on a style name that does not exist creates the style
- `en` is for the title and so on of the English edition, and `en.styles.<name>` overrides a style in the English edition. `remove` on `en.styles.<name>` returns it to the automatic values
- Changes that would make any page unreadable, such as removing a style in use, are refused
- Edit commands cannot set a new font file outside the project folder. To use one, write it directly in `komagumi.toml`
- The settings affect every page, so check all pages with `komagumi check` after applying changes

## Completion in text editors (JSON Schema)

`komagumi schema page` and `komagumi schema book` print the JSON Schema of page manuscripts in `pages/` and of `komagumi.toml`. Set them in a text editor that supports TOML (such as Even Better TOML) to get completion and syntax checks.
