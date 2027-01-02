# komagumi manuscript format (schema = 1)

Each project is a single folder. Lengths are in mm, and text sizes are in Q (1 Q = 0.25 mm).

```text
my-manga/
├── komagumi.toml     project-wide settings
├── fonts.lock        font lockfile (generated on export)
├── pages/001.toml    page manuscripts (one file per page)
├── assets/           artwork (PNG / JPEG / WebP)
└── out/              exported files (English edition goes in out/en/)
```

## komagumi.toml

```toml
schema = 1
title = "Title"
authors = ["Author"]     # one or more; written to PDF and e-book metadata
language = "ja"          # project language: ja = Japanese, en = English (see "Comics in English" below)

[page]
size = [182, 257]        # trim size [width, height] (B5)
bleed = 3                # bleed area
direction = "rtl"        # reading direction: rtl = right to left, ltr = left to right
border = 0.8             # panel border width
border_color = "#000000" # panel border color (also the default for balloon outlines)
margin = { top = 14, bottom = 14, left = 13, right = 13 }
gutter = { rows = 6, panels = 3 } # gutter width: rows = between rows, panels = between panels in a row
background_color = "#ffffff" # page background color (paper color)
page_number = false      # page number: true or { start = 1, position = "outer" }

[styles.normal]          # referenced by balloons via style
font = "antique"         # antique / gothic / English: comic, comic-italic, bangers / relative path to a font file
size = 20                # in Q
line_height = 1.4
color = "#000000"        # text color
outline = 0              # text outline width (mm)
outline_color = "#ffffff" # text outline color
```

Omitted keys use the defaults above (`authors` defaults to empty).

For sound effects placed directly over artwork (`shape = "none"`), define a style with a text outline. In color projects, you can also vary the color to match the scene.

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

Specify colors as `#` followed by 6 hex digits, such as `"#384250"`. On color pages, dark gray panel borders often blend more naturally than pure black, so you can set `border_color = "#384250"` in `[page]`. To use a different color only for balloon outlines, set `balloon_border_color`. Do not add colors to projects intended for black-and-white printing.

If `color` is a two-color array, the text renders as a vertical gradient from the top to the bottom of the text block. This works well for chapter titles and dramatic panels.

```toml
[styles.sfx-hot]
font = "gothic"
size = 60
color = ["#ffd94a", "#e8352b"]   # yellow at the top, red at the bottom
outline = 0.8
```

Light text over a bright background is easier to read with a second outline or a drop shadow.

```toml
[styles.sfx-bright]
font = "gothic"
size = 44
color = "#ffd94a"
outline = 0.6                    # inner outline (white)
outer_outline = 0.4              # outer outline width (mm)
outer_outline_color = "#b8620a"
shadow = { offset = [0.8, 0.8], color = "#000000", opacity = 0.3 } # offset [right, down] (mm), color, opacity (no blur)
letter_spacing = 0.1             # letter spacing as a ratio of text size (negative values tighten)
```

### Automatic styles by balloon shape

List balloon shapes in `shapes` to apply a style automatically whenever a balloon of that shape omits `style`. For example, this lets you set every shout balloon to a bold font by default.

```toml
[styles.shout]
font = "gothic"
size = 28
shapes = ["burst", "flash"]      # applied automatically to these shapes when style is omitted
```

An explicit `style` on a balloon always takes precedence. Each shape can only be assigned to one style.

### Balloon decoration (fill, outline, shadow)

Balloon fill, outline, and corner rounding are also defined in styles and referenced via `style` (they cannot be set directly on individual balloons).

```toml
[styles.title]                   # rounded pale-green title banner
font = "gothic"
size = 30
fill_color = "#d8f2ea"
corner_radius = 20               # half the height or more gives pill-shaped ends
padding = [9, 2.5]               # 9 mm horizontal, 2.5 mm vertical inner padding
border_color = "#5fae98"
balloon_shadow = { offset = [0.8, 0.8], opacity = 0.25 }

[styles.narration]               # semi-transparent caption without an outline
font = "antique"
size = 16
fill_color = "#fff3c4"
fill_opacity = 0.8
border_width = 0
corner_radius = 2

[styles.monologue]               # double-bordered monologue
font = "antique"
size = 20
double_border = 1.0
```

| Key | Meaning | If omitted |
| --- | --- | --- |
| `fill_color` | Balloon fill color | `"#ffffff"` |
| `fill_opacity` | Fill opacity (0 to 1). Lower values let more artwork show through; the outline and text remain opaque | `1` |
| `border_color` | Outline color | `balloon_border_color` in `[page]` |
| `border_width` | Outline width (mm). Use `0` for no outline | `0.5` |
| `corner_radius` | Corner radius (mm). Applies only to `shape = "box"`. Large values create a pill-shaped banner | `0` |
| `padding` | Inner padding between text and outline, `[horizontal, vertical]` (mm). Applies only to `shape = "box"` without `size`. The box resizes automatically with the same padding when text changes | Auto (from text size) |
| `double_border` | Inset distance for a second inner outline (mm); around `1.0` is typical. Works with all shapes except `flash` | `0` (off) |
| `balloon_shadow` | Drop shadow for the balloon itself, using the same syntax as `shadow` (`shadow` applies to text) | None |

These keys have no effect with `shape = "none"` (text only).

### Background color and page numbers

`background_color` fills the page margins, empty panels, and the area behind transparent images. To override it on a single page, set it in that page's `[layout]`.

Setting `page_number = true` places the page number in the bottom outer margin. For finer control, use an inline table:

```toml
[page]
page_number = { start = 1, position = "outer", style = "number" }
```

- `start`: starting number assigned to `pages/001.toml`
- `position`: `outer` (fore-edge, away from the spine) / `center` / `inner` (spine side) / `hidden` (hidden page number: omitted normally, printed small near the spine edge only on print exports)
- `style`: style name to use. If omitted, renders at 12 Q in black or white to contrast with the background

Page numbers are drawn on top of all other elements. To hide the number on a specific page (such as a title page), set `page_number = false` in that page's `[layout]`.

Japanese print shops typically require a page number on every page. When exporting with `komagumi export --for print-mono` (black and white) or `--for print-color` (color), pages without a visible page number automatically receive a hidden page number, and output filenames match those page numbers. If your story starts on page 3, set `start = 3`.

Which edge counts as outer depends on how page 1 is placed. By default, page 1 stands alone and pages 2-3 form the first spread, matching standard book binding. To make pages 1-2 a spread instead, set `first_side = "right"` in `[page]` for right-to-left projects, or `first_side = "left"` for left-to-right projects.

### E-book cover and table of contents (EPUB)

`komagumi export --format epub` generates a fixed-layout EPUB for e-book stores at `out/book.epub`. Output passes EPUBCheck with zero errors, though display has not been verified in Kindle Previewer or reader apps. `title` is required.

- **Cover**: the standalone opening page. If omitted, page 1 is used as the cover. If your story starts on page 1, specify a separate cover image at the top level of `komagumi.toml` (before `[page]`) with `cover = "assets/cover.png"`. The image scales to fit the page size without cropping, adding blank margins if aspect ratios differ
- **Table of contents**: set `chapter = "Chapter 1"` in `[layout]` on the starting page of each chapter to include it in the table of contents
- **Spreads**: blank pages are inserted automatically where needed so left and right pages pair up correctly
- **Image size and format**: page images export as JPEGs at 2560 px tall (override with e.g. `--height 1600`). Pass `--lossless` for PNG output, though PNG is not recommended for Kindle
- **Book ID**: derived from the title and authors, so re-exporting keeps the same book ID

### Mixed fonts (separate fonts for kanji and kana)

You can specify separate fonts or scale factors for kanji and kana. `font` applies to Latin letters, digits, and any unspecified character class. Japanese punctuation and brackets count as `kana`.

```toml
[styles.mixed]
font = "antique"
size = 20
kanji = { font = "gothic", scale = 0.95 }
kana = { scale = 1.05, shift = 0.02 }   # scale = glyph scale (advance unchanged), shift = rightward offset (vertical text only)
```

### Emphasis

Wrapping dialogue in `**words**` applies emphasis. By default, Japanese projects switch to `gothic`, English projects using `comic` switch to `comic-italic`, and other fonts use faux italic slant (horizontal text only). Set `emphasis` to customize this behavior.

```toml
[styles.normal]
font = "antique"
size = 20
emphasis = { font = "gothic", scale = 1.1 }
```

### Comics in English

Set `language = "en"` for an English comic. Running `komagumi new my-comic --language en` (or calling `create_project` with `language: "en"` in MCP) initializes a project from the English template.

```toml
schema = 1
language = "en"
title = "My Comic"

[page]
size = [168.275, 260.35] # US comic trim size (English manga is typically [127, 190.5])
bleed = 3.175

[styles.normal]
font = "comic"           # English dialogue font
size = 14
line_height = 1.15
uppercase = true         # renders all letters in uppercase (manuscript keeps normal case)

[styles.shout]
font = "bangers"         # bold display font for shouts and sound effects
size = 22
line_height = 1.1
uppercase = true
shapes = ["burst", "none"]
```

Setting `language = "en"` changes these defaults (explicitly specified keys still take precedence).

| Key | Default with `en` |
| --- | --- |
| `direction` | `"ltr"` (left to right) |
| Balloon `horizontal` | `true` (horizontal text) |
| `normal` style | `comic`, 14 Q, line height 1.15, `uppercase = true` |

English dialogue typesetting rules:

- Write dialogue in normal mixed case. Styles with `uppercase = true` render it in all caps (set `uppercase = false` to preserve lowercase)
- Use `**really**` for emphasis instead of all caps
- Do not insert manual line breaks. Text wraps automatically at word boundaries with longer middle lines to fit the balloon shape. Words are never hyphenated automatically (to split a long word, insert `-` and a line break manually)
- Straight quotes (`"` and `'`) convert automatically to curly quotes. Dashes (`--` or Unicode em-dashes) render as written
- In the `comic` font, capital `I` gets crossbars (serifs) only for the pronoun `I`, following American comic lettering conventions
- `wrap` counts characters including spaces, not words
- Position the first speaker on the left (balloons with a smaller horizontal `at` value are read first)

### English edition of a Japanese project

You can maintain an English edition inside the same project folder as a Japanese project, sharing all artwork and panel layouts. Add `[en]` to `komagumi.toml` and `en` to individual balloons, specifying **only what differs from the Japanese edition**. Japanese output remains completely unaffected.

```toml
[en]                     # komagumi.toml (not allowed when language = "en")
title = "Melon Bread"    # authors and cover can also be overridden (omitted keys inherit from Japanese)

[en.styles.normal]       # overrides the matching Japanese style (optional)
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
only = "ja"              # shown only in the Japanese edition (use "en" for English only)
```

- Keys that can be overridden in `en`: `text`, `at`, `size`, `panel`, `shape`, `style`, `tail_to`, `tail_gap`, `connect_to`, `clip`, `font_scale`, `wrap`, `horizontal`, and `angle`. Omitted keys inherit from the Japanese edition, except `size`, `wrap`, and `horizontal`, which are recalculated for English rather than inheriting Japanese vertical-text values
- To suppress a tail or balloon connection only in the English edition, set `tail_to = ""` or `connect_to = ""`
- Balloons without `text` in `en` render in Japanese and trigger an `untranslated` warning
- Reading direction (right to left), layout, images, background color, and reading order are shared with the Japanese edition
- Styles convert automatically from the Japanese edition (`gothic` becomes `bangers`, all others become `comic`, size scales by 0.7x with a 12 Q floor, line height becomes 1.15, and uppercase is enabled; colors and outlines are inherited). Only add `[en.styles.<name>]` when you need to adjust `font`, `size`, `line_height`, `letter_spacing`, `uppercase`, or `emphasis`
- Set English chapter titles in the page's `[layout]` as `en = { chapter = "Chapter 1" }`
- Dialogue formatting rules are the same as in "Comics in English" above

Pass `--edition en` to any CLI command to target the English edition (or set `edition: "en"` on MCP tools). **When editing the English edition, standard edit commands automatically write to the `en` field**, so you never need to construct `en` tables by hand.

1. Run `komagumi --edition en lines` to view the source text (`original`) and find untranslated lines (where `text` is empty)
2. Fetch the current version with `komagumi --edition en show 1 --json`, then apply edits such as `{ "op": "set", "target": "b1", "text": "I **finally** got one!" }` via `komagumi --edition en apply 1 edits.json`
3. Check the result with `komagumi --edition en check` and `komagumi --edition en render` (repositioning balloons with `--edition en` leaves the Japanese edition untouched)
4. Export with `komagumi --edition en export` (files write to `out/en/`, leaving Japanese exports intact)

Balloons added in the English edition automatically receive `only = "en"`, and removing an existing balloon from the English edition marks it `only = "ja"`. Panels, images, and `[layout]` (other than `chapter`) are shared and cannot be modified from the English edition. Changing reading order updates both editions.

## pages/001.toml

```toml
schema = 1

[layout]
rows = [                 # top row to bottom row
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

A page with `locked = true` immediately after `schema` is locked as a finished page. Do not edit its file directly either (see [Page lock](#page-lock)).

### layout.rows

| Key | Meaning |
| --- | --- |
| `height` | Row height ratio |
| `panels` | Panel IDs **in reading order** (rightmost first when `direction = "rtl"`). Replace an ID with `{ rows = [...] }` to subdivide that slot into nested rows (see "Tall panels across rows" below) |
| `widths` | Panel width ratios (matching the order of `panels`). Equal widths if omitted |
| `slant` | Lower border slant (mm). Positive values lower the left end and raise the right end. Ignored on the bottom row |
| `lean` | Slant of vertical borders between panels (mm). Positive values lean like "/". Provide one value per internal border |
| `gap_below` | Space below this row (mm). Defaults to `gutter.rows`. Ignored on the bottom row |
| `gap_between` | Horizontal gutter between panels (mm), one value per internal border in the same order as `lean`. Omitted borders use `gutter.panels` |

Slants (`slant` and `lean`) are measured as the vertical or horizontal offset between the two ends of the border in mm, not as angles. Across a B5 live width of 156 mm, `slant = 10` is roughly 4 degrees.

Setting a gutter to `0` makes adjacent panels touch and share a single border line. Varying gutters helps pace a scene: link a continuous action with `gap_between = [0]`, or pause for a scene change with `gap_below = 14`. Remaining panels shrink proportionally to compensate.

#### Tall panels across rows

To create a tall panel spanning multiple rows, subdivide only the adjacent slot into nested rows using `{ rows = [...] }`.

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

In a right-to-left project, tall panel `p1` sits on the right, `p2` and `p3` stack to its left, and `p4` and `p5` sit in the row below.

- Nested rows accept the same keys as outer rows (`widths`, `slant`, `lean`, `gap_below`, `gap_between`). `height` is relative to the nested slot
- `widths` and `lean` count the entire `{ rows = [...] }` block as a single panel
- To place the tall panel on the opposite side, write `panels = [{ rows = [...] }, "p3"]` (the stacked panels are read top to bottom before the tall panel)
- `{ rows = [...] }` blocks can be nested further
- As with top-level rows, `bleed` only applies to edges facing the outer perimeter of the page

#### Other [layout] keys

| Key | Meaning | If omitted |
| --- | --- | --- |
| `top` | Extra space above the first row beyond the top margin (mm), useful for titles (see "Placing a title" below) | `0` |
| `gutter` | Per-page gutter override. Specify only the axis to change, e.g. `{ rows = 4 }` | `komagumi.toml` value |
| `background_color` | Per-page background color (e.g. `"#1e242c"` for a flashback) | `komagumi.toml` value |
| `chapter` | Chapter title starting on this page (added to the e-book table of contents; omit on subsequent pages) | None |
| `page_number` | Set to `false` to hide the page number on this page | `true` |
| `en` | English edition chapter title (e.g. `{ chapter = "Chapter 1" }`) | Same as Japanese edition |

### [[panel]]

| Key | Meaning | If omitted |
| --- | --- | --- |
| `id` | Unique panel ID on the page | Required |
| `image` | Image path relative to the project folder (PNG / JPEG / WebP). Paths outside the folder (`../` or absolute paths) are rejected | No image |
| `art` | What to draw in this panel. Write it before the artwork exists (e.g. `"Rooftop. A girl laughing, waist up, from the front"`). Never appears in the finished page or exports (see "When the artwork does not exist yet" under "Layout direction") | None |
| `focus` | Image point centered in the panel (`[0, 0]` is top-left of the image, `[1, 1]` is bottom-right) | `[0.5, 0.5]` |
| `zoom` | Zoom factor. At `1`, the image just fills the panel | `1` |
| `flip` | Flips the image horizontally (`focus` and `keepout` coordinates remain in unflipped image space) | `false` |
| `bleed` | Edges that bleed to the paper edge (e.g. `["top", "left"]`; outer page edges only) | None |
| `border` | Whether to draw the panel border | `true` |
| `polygon` | Freeform polygon vertices `[[x, y], ...]` (mm from top-left of the page). Omit the panel from `layout`. Overlapping panels stack in definition order, with later panels hiding the image and borders underneath | None |
| `keepout` | Protected areas `[{ label = "face", rect = [left, top, width, height] }]` (0 to 1, relative to the image). Triggers a warning if cropped at a panel or page edge, or covered by a balloon or tail. A `label` can also serve as a `tail_to` target | None |
| `cutout` | Transparent image drawn in front of panel borders (see "Breakout images" below) | None |
| `continues` | Source panel ID on the facing page to span one image across a spread (see "Continuing an image across a spread" below) | None |

### Continuing an image across a spread (continues)

To span one image across two facing pages, set `image` on the source panel and `continues` on the matching panel of the facing page.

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
continues = "p1"       # continues p1's image from page 2
bleed = ["top", "left"]
```

- Both panels must touch the spine side of their page. The inner margin and spine-side border are removed automatically, so no spine-side `bleed` is needed
- The image is cropped across the combined area of both panels. Set `image`, `art`, `focus`, `zoom`, `flip`, and `keepout` only on the panel that defines `image`
- Matching `height`, `gap_below`, `slant`, and `bleed` across both pages keeps top and bottom edges aligned at the spine (if row counts differ, match each panel's share of total `height`)
- Place each balloon in the manuscript for the page it appears on, positioned relative to that page's panel. Balloons on the continuing panel can still reference a `keepout` label from the source panel in `tail_to`
- Run `komagumi show 2` to check which pages face each other (by default page 1 stands alone, pairing 2-3 and 4-5; change this with `first_side` in `komagumi.toml`)
- Panels can be linked before the artwork exists, as long as the source panel has `art`. With neither `image` nor `art`, you get a `spread-broken` error
- If adding or moving pages breaks up a spread, `komagumi check` reports a `spread-broken` error
- In print, content near the spine disappears into the fold, so keep faces and dialogue clear of it. Since the image spans two pages, provide roughly twice the usual pixel width

### Breakout images (cutout)

A transparent-background image set via `cutout` renders in front of panel borders, allowing a character or object to break out into neighboring panels or margins.

```toml
[[panel]]
id = "p3"
image = "assets/park.png"            # background
cutout = { image = "assets/boy.png", edges = ["top"], at = [0.3, 0.5], height = 1.3 }
```

| Key | Meaning | If omitted |
| --- | --- | --- |
| `image` | PNG or WebP image with a transparent background | Required |
| `edges` | Panel edges the breakout image may cross (e.g. `["top", "left"]`). Unlisted edges clip inside the panel border | Clipped on all edges |
| `at` | Center position of the breakout image, relative to the panel (same coordinates as balloon `at`) | `[0.5, 0.5]` |
| `height` | Height as a fraction of panel height | `1` |
| `pick` | Point `[x, y]` (relative to the image) selecting one figure or part when the image contains multiple separate elements | All shown |
| `flip` | Flips the image horizontally (`pick` and `keepout` remain in unflipped image coordinates) | `false` |
| `keepout` | Protected areas within the breakout image (same format as panel `keepout`). Labels can serve as `tail_to` targets, letting tails point to faces outside the panel border | None |

- `at` and `height` are measured against the opaque bounding box, ignoring surrounding transparent padding
- If both `at` and `height` are omitted and the `cutout` image shares the same aspect ratio as the panel's `image`, it aligns directly over `image`. Use this for a foreground subject cut out from the same illustration so it tracks `focus` and `zoom` changes automatically
- To let only the head extend above the border, set `edges = ["top"]`. If hair or an elbow also crosses a side border, include that edge too (an unlisted edge that clips the figure cleanly triggers a `cutout-cut` warning)
- Render order is: panel image, panel border, breakout image, balloon. Among breakout images, later panels draw in front
- The `cutout` field in `komagumi show 1 --json` reports the resolved `at`, `height`, and detected `pick` coordinates for each separate part

### [[balloon]]

Balloons draw in definition order (later entries appear in front). Portions extending beyond the panel draw over borders and neighboring panels; set `clip = true` to confine a balloon inside its panel.

| Key | Meaning | If omitted |
| --- | --- | --- |
| `id` | Unique balloon ID on the page | Required |
| `panel` | Reference panel ID. Use `header` for the space above the first row (titles, etc.) or `page` for the full page | Required |
| `at` | Center position where `[0, 0]` is top-left of the panel and `[1, 1]` is bottom-right (`keepout` `rect` coordinates are image-relative and differ; see "Finding coordinates" below). Bleed extensions are excluded, so use values below 0 or above 1 to place balloons in the bleed area | Required |
| `text` | Dialogue text. Line breaks are preserved (Japanese reads best at roughly 6 to 8 characters per line; English needs no manual breaks). Supports ruby and `**emphasis**` | Required |
| `shape` | `ellipse` / `burst` (spiky, for shouting) / `cloud` (thoughts, with a bubble tail) / `wavy` (weak or trembling voice) / `flash` (radiating lines, for shock) / `box` (narration) / `none` (text only) | `ellipse` |
| `style` | Style name from `komagumi.toml` (controls font, text color, and balloon fill, outline, and corners) | Style matching `shapes`, or `normal` |
| `size` | Explicit size `[width, height]` (mm) | Auto (from text) |
| `tail_to` | Tail tip target: a `keepout` `label` in the same panel, or a panel-relative position `[x, y]` like `at` | No tail |
| `tail_gap` | Gap between the tail tip and `keepout` box (mm). Applies only when `tail_to` is a `label` | Auto (from target size) |
| `connect_to` | ID of another balloon to merge with (see "Connecting balloons" below) | None |
| `clip` | Set to `true` to clip the balloon body, tail, and text strictly inside the panel border. Applies only to panel balloons; connected balloons inherit the first balloon's setting | `false` |
| `font_scale` | Text scale multiplier | `1` |
| `wrap` | Maximum characters per line. Set to `0` to disable automatic wrapping | Auto |
| `horizontal` | Set to `true` for horizontal text (centered) | `false` (`true` in English projects) |
| `en` | English edition dialogue and overrides (see "English edition of a Japanese project" above) | Shown in Japanese |
| `only` | Set to `"ja"` or `"en"` to show only in that edition | Shown in both |
| `angle` | Text rotation in degrees (clockwise). Applies only to `shape = "none"` | `0` |

### Finding coordinates

`at` and `tail_to` use panel-relative coordinates, whereas `focus` and `keepout` use source-image coordinates. Because images are cropped to fit their panel, the same visual point has different coordinates in each system.

- In `komagumi show 1 --json`, each panel's `keepout` entries are converted to panel-relative `[left, top, right, bottom]` bounds matching `at`. Position `at` outside those bounds
- Run `komagumi render 1 --grid` to overlay a 0.1-step coordinate grid for `at` on every panel (labels print outside the panel; works alongside `--ids`)

### Sound effects

Text with `shape = "none"` can be rotated via `angle`. Tilting roughly -15 to 15 degrees adds energy while staying legible.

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

Reserve space above the first row with `layout.top`, then place the title using `panel = "header"`. `header` spans from the top page edge to the top of the first row (excluding left and right margins). Using `at = [0.5, 0.5]` keeps the title centered even if you change `top` or the page size.

```toml
[layout]
top = 12
rows = [{ height = 1, panels = ["p1"] }]

[[balloon]]
id = "title"
panel = "header"
shape = "box"            # boxed banner; use none for text only
style = "title"          # defined in komagumi.toml
horizontal = true
at = [0.5, 0.5]
text = "Cream Soda After School"
```

With a 14 mm top margin, `top = 12` gives a 26 mm header. Keep text at least 3 mm from the page edge. Size the banner using the style's `padding` rather than a fixed `size` so it adapts automatically if the title changes.

To place text anywhere on the page, set `panel = "page"` (`at` then uses full-page coordinates).

### When to use tails

When only one character in the panel can be speaking, omit `tail_to`. The speaker is already unambiguous, and no tail cuts across the artwork. Add a tail when:

- Two or more characters appear in the panel
- One character is in the panel, but someone off-panel also speaks (give the on-panel speaker a tail, and omit the off-panel tail or aim it toward the panel edge)
- The balloon overlaps a panel featuring another character

For internal thoughts, use `shape = "cloud"` (a tailless ellipse looks like spoken dialogue, so a `cloud` bubble tail helps even with a single character).

When adding a tail, register the speaker's face in `keepout` and reference its `label` in `tail_to`. komagumi automatically aims the tip just short of the face toward the mouth and updates it if you move the balloon or reframe the image.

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

- As a rule of thumb, size `rect` from eyebrows to chin, excluding hair
- When a balloon sits close to the face, the tail shortens automatically and its tip may slightly touch the `rect` edge. Set `tail_gap = 1` (for example) to control the clearance explicitly
- Give each `keepout` entry a unique `label` when multiple characters share a panel
- To point toward an off-panel speaker, pass explicit coordinates such as `tail_to = [0.50, 0.75]`

### Connecting balloons

When the same character continues speaking, set `connect_to` on the second balloon to join them into a double balloon, clarifying both the pause and reading order.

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
at = [0.58, 0.48]        # offset slightly so the edges just touch
connect_to = "b3"
text = "There's a new shop by the station."
```

- Separated balloons join via a narrow bridge; overlapping balloons merge into a single outline (overlap warnings fire only if the text itself overlaps)
- Attach a tail to only one of the connected balloons
- Fill and outline come from the first balloon's style; each balloon keeps its own font and text color
- Three or more balloons can be chained (`connect_to = "b4"` on `b5`). `flash` and `none` cannot be connected

### Automatic line breaks

Manual line breaks in the manuscript are preserved. Japanese text without line breaks wraps at phrase boundaries following Japanese line-breaking rules. For English, see "Comics in English" above.

- Lines longer than 10 characters wrap to a balanced line length
- Even at 10 characters or fewer, dialogue inside a balloon splits into two lines after marks such as 「、」「!」「…」 (text of 5 characters or fewer, and `box` / `none` balloons, stay on one line)
- Set `wrap = 0` to disable automatic wrapping

Horizontal Japanese text in `box` and `none` balloons never wraps automatically, regardless of length.

Spaces falling on a line break are trimmed automatically, so you can put spaces between sentences. When `size` is fixed, line breaks are chosen to fit within that box.

Phrase boundaries are detected using BudouX. If a proper noun or coined word breaks awkwardly, insert a manual line break.

### Reading order and flipping images

In a right-to-left project, eye flow feels natural when the first speaker stands on the right (or on the left in a left-to-right project). If the artwork has them reversed, set `flip = true` on the panel to flip the image horizontally. `focus` and `keepout` keep their original coordinates, and any `tail_to` referencing a `keepout` label follows automatically. Balloon `at` positions are not flipped, so place the first line on the side read first.

Text in the artwork, name tags, handedness, and hair parts flip as well, so always inspect the rendered panel.

### Ruby (furigana)

Ruby uses Aozora Bunko notation: place `｜` before the base text and enclose the reading in `《》`, as in `｜麺《めん》`. When the base text is purely kanji, `｜` can be omitted (`漢字《かんじ》`). Brackets without base text, such as `《必殺》`, render literally.

### Emphasizing words

Wrap words in `**`, such as `This is **the real one**`, to apply the emphasis style (bold gothic in Japanese, italic in English). Customize this via `emphasis` in the style definition. Unclosed `**` markers render literally.

### Character orientation in vertical text

- Half-width digits (up to 3) and half-width `!` / `?` (up to 3): set horizontally in a single vertical cell (tate-chu-yoko)
- 2- to 3-character half-width uppercase/digit abbreviations (such as `AI` or `3D`) and full-width characters: upright, one per cell
- All other half-width characters: rotated 90 degrees clockwise

## Layout direction

A guide for laying out a new page or changing a layout. If the user specifies a layout, follow it.

1. **Decide the page's role**: what the page does, such as introduction, dialogue, action, climax, or aftermath
2. **Pick the one panel that matters most**: make it larger or give it a different shape. If all panels carry equal weight, an even layout is fine
3. **Choose a layout that fits the scene and the artwork**: in MCP, `get_layouts` lists templates and the scenes they suit ("Layout templates..." in the editor). Templates are starting points, so feel free to change `widths`, `height`, `slant`, and gutters

### Choosing by scene

| Scene | Layouts that work well |
| --- | --- |
| Climax, entrance | A large panel, `bleed`, or a splash page. Smaller panels around it make it feel bigger |
| Dialogue | Regular rows. Change the size only for a reaction or a key line |
| Action, tension | Slanted borders (`slant`, `lean`) or a run of small panels |
| Full figure, height, falling | A tall panel across rows |
| Passing time, pause, aftermath | Wider gutters (`gap_below`) or panels with artwork only |

These are examples, not rules. Repeating the same rows is right for some scenes, such as 4-panel gags and quiet conversation. Use tall panels and slanted borders only when they serve what you want to show.

### When the artwork does not exist yet

Start with a storyboard: a draft with only the layout and dialogue. Choose layouts to fit the scene, not the shape of any picture.

1. Describe what to draw in each panel's `art` and leave out `image`. A panel with `art` but no image is "awaiting art"
2. View the pages with the descriptions overlaid, using `komagumi overview --art` and `komagumi render --art` (`art: true` on `render_overview` and `render_page` in MCP). `komagumi export --storyboard` makes a PDF
3. Run `komagumi art` (`get_art_list` in MCP) and compare the areas covered by balloons with `art` to make sure there is room for each character's face and hands. If not, move the balloon or change where `art` places the character. `check` cannot detect this
4. Show the images to the user and wait for approval. Do not prepare artwork or start finishing before then
5. Once approved, prepare the artwork to match the `komagumi art` list, which gives the aspect ratio, pixel size, and balloon areas for each picture. Use the suggested size, which still works if the panel later changes slightly. Keep anything that must not be cut off, such as faces and fingertips, away from the edges
6. Set the artwork with `image`, register faces and hands in `keepout`, and verify with `check` and `render`
7. Look at `komagumi art` again for pictures that do not match what is needed. It adds a note and a fix when the aspect ratio is so far off that more than half the width or height is cut off, or when a color picture is below the 350 dpi recommended for printing (tiny shortfalls are ignored). `check` does not report these, since showing only part of a picture can be intentional

A regular `check` does not report panels awaiting art. `check --print` and exports report them as `awaiting-art`. Do not delete `art` or add placeholder images just to silence it. Skip these steps if the artwork is already there.

### Matching the artwork

When you have the artwork, keep each panel close to the aspect ratio of its image. A tall image in a wide panel loses much of its top and bottom. Choose a shape that fits the faces, hands, and other parts you want to show, and that leaves room for balloons.

### Page turns

Put a hook in the last panel before the page turn, and the payoff in the first panel after it.

| | Just before the turn | Just after the turn |
| --- | --- | --- |
| Right to left (`rtl`) | Last panel of the left page (bottom left) | First panel of the right page (top right) |
| Left to right (`ltr`) | Last panel of the right page (bottom right) | First panel of the left page (top left) |

By default page 1 stands alone, so in either direction the turn comes after the last panel of each odd page, and the payoff goes at the start of each even page (`first_side` reverses this). On screens that show one page at a time, every page is a page turn.

### Comparing with nearby pages

For multi-page projects, view the pages side by side with `komagumi overview` (`render_overview` in MCP). Check that the same rows or same-sized panels do not repeat without a reason. If there is a reason, leave them as they are.

## Check and fix

1. Run `komagumi check` to validate the manuscript and fix any errors or warnings
2. Render the page with `komagumi render 1` and inspect the output (`--panel p1` zooms in on one panel, `--ids` overlays IDs and protected areas, and `--grid` adds the `at` coordinate grid)
3. If a face or hand is obscured, adjust `at`; if a character is cropped awkwardly, adjust `focus` or `zoom`
4. For multi-page projects, generate a spread overview with `komagumi overview` to check pacing and page turns (`overview 2 3` limits the range, and `--first-side right` / `left` switches the side of page 1)
5. Register faces and hands that should never be covered in `keepout` so `komagumi check` guards them automatically
6. Export the final PDF with `komagumi export`. Use `komagumi render --dpi 300` for single-page images (`--format jpeg` / `webp` / `psd`), `komagumi export --for print-mono` / `print-color` for print shops, or `--for kdp` for Amazon KDP paperbacks (PSD import into paint apps has not been tested)

Print warnings appear only when running `komagumi check --print` (`print: true` in MCP) or exporting with print presets. You can ignore them for web-only or e-book projects.

Warnings about overlaps, page edges, or panel-crossing elements can be left as is when intentional.

`komagumi check --json` includes suggested fixes as edit commands under `fixes`, and exits with code `1` if any errors are present.

| Rule | What it finds | Severity |
| --- | --- | --- |
| `invalid-manuscript` | Syntax errors or invalid settings in the manuscript | Error |
| `image-unreadable` | Unreadable image file, or path outside the project folder | Error |
| `panel-collapsed` | Panel collapsed to zero area | Error |
| `text-overflow` | Text overflows its balloon | Error |
| `missing-glyph` | Characters missing from the selected font | Error |
| `text-hidden` | Dialogue text obscured by another balloon or tail | Error |
| `text-cut` | Text clipped by the panel border in a `clip = true` balloon | Error |
| `spread-broken` | `continues` panel cannot join a panel on the facing page | Error |
| `out-of-page` | Text within 3 mm of the page edge | Error |
| `bleed-inner` | `bleed` specified on an edge not on the page perimeter | Warning |
| `focus-stopped` | Image edge reached before `focus` could be centered | Warning |
| `keepout-cut` | Protected area (`keepout`) clipped at a panel or page edge | Warning |
| `covers-keepout` | Balloon, connecting bridge, or breakout image covers more than 10% of a protected area, or a tail crosses its center | Warning |
| `cutout-opaque` | `cutout` image has no transparent pixels | Warning |
| `cutout-cut` | Breakout image cut off in a straight line along an edge not listed in `edges` | Warning |
| `low-resolution` | Effective print resolution below 200 dpi (below 350 dpi for black-and-white print exports) | Warning |
| `reading-order` | Balloons in a panel listed opposite to their actual reading order | Warning |
| `text-too-small` | Text smaller than 12 Q | Warning |
| `tail-target` | Tail pointing outside the panel or inside its own balloon | Warning |
| `balloon-overlap` | Overlapping or touching balloons, sound effects with obscured letters, or overlap with a page number | Warning |
| `tail-crosses-balloon` | Tail or connecting bridge crossing another balloon or underlying sound effect | Warning |
| `balloon-near-edge` | Balloon body within 3 mm of the page edge | Warning |
| `text-across-panel` | Sound effect extending past its panel (or cut by `clip`), or title overlapping a panel border | Warning |
| `many-panels` | 9 or more panels on a single page | Warning |
| `gap-order` | Horizontal panel gutter wider than the row gutter, which can confuse reading order | Warning |
| `spread-step` | Top or bottom edges of spread-linked panels misaligned at the spine | Warning |
| `bleed-binding` | `bleed` specified on the spine side | Print warning |
| `keepout-fold` | Protected area in a spread image within 5 mm of the spine | Print warning |
| `text-in-margin` | Dialogue extending into the page margins | Print warning |
| `awaiting-art` | Panel with `art` but no image yet. Also reported on non-print exports | Print warning |
| `page-count` | Total page count is not a multiple of 4 | Print warning |
| `untranslated` | Balloon missing English text when checking the English edition | Warning |
| `font-changed` | Font file differs from `fonts.lock` (run `komagumi lock` to accept the change) | Warning |

## Edit commands

You can edit manuscript files directly in a text editor, but when people and AI collaborate concurrently, edit commands prevent accidental overwrites.

1. Fetch the current `version` and computed layout coordinates (mm) with `komagumi show 1 --json`
2. Write the edit commands as JSON and apply them with `komagumi apply 1 edits.json` (pass `-` to read from stdin, or `--dry-run` to validate without saving)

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

- `target` is a panel ID, balloon ID, or `layout`. Setting a key to `null` removes it
- `add` inserts a `balloon` or `panel`. Position it with `before` or `after`, or omit both to append at the end
- If any command fails, the whole batch rolls back and the manuscript stays unchanged. If `version` is stale, the command is rejected (with `--json`, the latest content is returned alongside the error)
- Entries from `fixes` in `komagumi check --json` can be passed directly in `edits`

### Listing and replacing dialogue across pages

`komagumi lines` lists dialogue from all pages in reading order. Add `--find <text>` to filter to matching lines.

`komagumi replace grey gray` replaces text across all pages at once; pass `--dry-run` to preview changes first. Both commands accept trailing page numbers to restrict their scope.

- Search ignores ruby readings, `**` markers, and line breaks (English line breaks count as spaces). Words with ruby are replaced along with their ruby, so include ruby in the replacement if needed, e.g. `｜先輩《せんぱい》`
- Each modified page is saved as a single history entry, so you can undo page by page (e.g. `komagumi undo 1`)
- Balloon dimensions depend on text length, so run `komagumi check` after bulk replacements

### History, undo, and redo

`komagumi undo 1` reverts one version, and `komagumi redo 1` reapplies it. All changes from a single `apply` call undo together. Run `komagumi history` to view past versions, and jump to any version with `komagumi undo 1 --to 3019742257c6`.

Direct edits made outside komagumi are snapshotted into history on the next `render`, `export`, or edit command.

### Adding, moving, and removing pages

`komagumi add` appends a new template page at the end, and `komagumi add 5` creates page 5. Pass `--from page.toml` (or `-` for stdin) to populate it from an existing manuscript. Existing pages are never overwritten.

- `komagumi move 5 2` moves page 5 to page 2 and renumbers intermediate pages. To insert a new page mid-book, add it at the end and move it into place
- `komagumi remove 3` (or multiple pages, e.g. `komagumi remove 3 4`) deletes pages and closes numbering gaps
- All page additions, moves, and removals can be undone with `komagumi undo pages`. Each page's edit history moves with it

Renaming page files manually disconnects their edit history, so always reorder pages using these commands. Because page numbers shift after a move, re-read the target page before editing. Existing files in `out/` are not automatically updated; re-export when needed.

### Page lock

`komagumi protect 3` locks finished page 3 by adding `locked = true` to its manuscript. While locked, edit commands, full-page rewrites, text replacement, undo, and page removal are all rejected. Unlock it with `komagumi protect 3 --off`.

- Locking and unlocking are controlled by the user. An AI must never unlock a page on its own; explain why a fix is needed and ask the user to unlock it
- Checking, exporting, and moving pages still work on locked pages (locks travel with the page when moved)
- Changes to styles or margins in `komagumi.toml` still apply to locked pages
- Locking only guards operations performed through komagumi; it cannot block direct edits in external text editors
- Lock state is outside edit history, so undoing after unlocking does not re-lock the page

### Editing komagumi.toml

Fetch the current version and contents with `komagumi show book --json`, and apply changes with `komagumi apply book edits.json`.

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

- Running `set` on a nonexistent style name creates that style
- `en` sets English-edition metadata (title, authors, cover), and `en.styles.<name>` overrides a style for the English edition. Using `remove` on `en.styles.<name>` resets it to automatic defaults
- Changes that would break any page (such as deleting a style still in use) are rejected
- Edit commands cannot reference a new font file outside the project folder; add external font paths directly in `komagumi.toml`
- Project settings affect every page, so run `komagumi check` across the project after applying changes

## Completion in text editors (JSON Schema)

`komagumi schema page` and `komagumi schema book` output the JSON Schemas for page manuscripts (`pages/*.toml`) and `komagumi.toml`. Register them in a TOML-capable editor (such as Even Better TOML) for autocompletion and live validation.
