# komagumi manual

[日本語](manual.md)

Bring your artwork and dialogue, and komagumi lays them out as comic pages. The panel layout and the position of the dialogue are kept in a "manuscript", a text file in TOML format. You can write it yourself or leave it to an AI.

If this is your first time, go through the chapters in order. By the end of chapter 3, you will have your first page.

1. [What you need](#1-what-you-need)
2. [Installation](#2-installation)
3. [Make your first page](#3-make-your-first-page)
4. [Work with an AI](#4-work-with-an-ai)
5. [Edit in the editor](#5-edit-in-the-editor)
6. [Undo edits](#6-undo-edits)
7. [Finish and export](#7-finish-and-export)
8. [Quick reference](#8-quick-reference)
9. [Troubleshooting](#9-troubleshooting)

## 1. What you need

- A PC running Windows, macOS, or Linux
- Artwork (PNG / JPEG / WebP), one image per panel. If you have none at hand, you can follow chapter 3 with the sample images that come with komagumi
- A text editor (Notepad, VS Code, and so on)

komagumi does not draw, add screentone, or generate images. You make pages with commands in a terminal (PowerShell on Windows) or through an AI, and you can fine-tune the result in the [editor](#5-edit-in-the-editor), which has a graphical interface.

## 2. Installation

Download the file for your OS from the [download page](https://github.com/musenq/komagumi/releases).

| OS | File name |
| --- | --- |
| Windows (x64) | `komagumi-<version>-windows-x64.zip` |
| macOS (Intel / Apple silicon) | `komagumi-<version>-macos.tar.gz` |
| Linux (x64) | `komagumi-<version>-linux-x64.tar.gz` |

### Windows

1. Right-click the downloaded ZIP file and choose "Extract All..."
2. Rename the extracted `komagumi-<version>-windows-x64` folder to `komagumi` and move it to `C:\Users\<your name>`. Make sure that `komagumi.exe` and `komagumi-editor.exe` are inside
3. Search for "environment variables" in the Start menu and open "Edit environment variables for your account"
4. Choose `Path` in the upper list, click "Edit" and then "New", add `C:\Users\<your name>\komagumi`, and close the windows with "OK"
5. Open a new PowerShell window and run the following (the first line removes the block that Windows puts on downloaded files)

   ```powershell
   Unblock-File "$HOME\komagumi\*.exe"
   komagumi --version
   ```

`komagumi.exe` is a command-line program, so run it from PowerShell instead of double-clicking it. The editor, `komagumi-editor.exe`, starts with a double-click.

### macOS

1. Double-click the downloaded file to extract it
2. Open Terminal and go to the extracted folder (type `cd ` and drop the folder onto the Terminal window to enter its path)
3. Run the following (the first line removes the quarantine attribute that macOS puts on downloaded files; you will be asked for the password of your Mac along the way)

   ```sh
   xattr -dr com.apple.quarantine komagumi komagumi-editor.app
   sudo mkdir -p /usr/local/bin
   sudo cp komagumi /usr/local/bin/
   komagumi --version
   ```

   If the first line prints `No such xattr`, there is no restriction to remove, so just go on
4. Move the editor, `komagumi-editor`, to the Applications folder

### Linux

Run the following in the folder with the downloaded file.

```sh
tar -xzf komagumi-*-linux-x64.tar.gz
sudo cp komagumi-*-linux-x64/komagumi komagumi-*-linux-x64/komagumi-editor /usr/local/bin/
komagumi --version
```

The editor, `komagumi-editor`, needs Ubuntu 22.04, Debian 12, or later (the `komagumi` command also runs on older systems).

On every OS, the installation is complete when a version such as `komagumi 0.4.0` is shown at the end. The extracted folder also contains sample images, which you will use in the next chapter.

### Installing with npm

If you have [Node.js](https://nodejs.org/) (18 or later), you can install the `komagumi` command and the MCP server from npm.

```sh
npm install -g komagumi
komagumi --version
```

To update, run `npm install -g komagumi@latest`. The npm version does not include the editor or the sample images, so get them from the download page above if you need them.

### Building from source

If you have [Rust](https://rustup.rs/), run `cargo install --path crates/komagumi-cli` at the root of the repository. For the editor, run `cargo install --path crates/komagumi-editor`.

## 3. Make your first page

![The finished page](images/manual-en-3.png)

You will make this page.

### Create a project folder

Each project is one folder. Run the following anywhere you like.

```sh
komagumi new my-comic --language en
cd my-comic
```

These are the four files and folders you will use most.

| Path | Purpose |
| --- | --- |
| `assets/` | Your artwork |
| `pages/001.toml` | The manuscript of page 1 (page 2 is `002.toml`) |
| `komagumi.toml` | Settings of the whole project, such as the page size and styles |
| `out/` | Exported images and PDFs (made automatically) |

With `--language en`, the project starts with settings for English: horizontal text, reading from left to right, and the US comic book size. For a manga in Japanese (vertical text, right to left, B5), use `--language ja`. If you leave out `--language`, the project uses the display language. "Comics in English" in `komagumi format` explains how English dialogue is written. To add an English edition to a Japanese project, see [chapter 7](#make-an-english-edition-of-a-japanese-project).

Run the commands from here on inside the `my-comic` folder. To run them from another folder, set the project folder with `-p`, as in `komagumi -p my-comic render`.

### Lay out the panels and place the images

Copy four images to `assets/`. Use `cut01.png` to `cut04.png` in `sample/assets/` of the folder you extracted during installation (if you built from source, they are in `examples/sample/assets/` of the repository).

Open `pages/001.toml` and replace everything in it with the following.

```toml
schema = 1

[layout]
rows = [
  { height = 3, panels = ["p1"] },
  { height = 3, panels = ["p2", "p3"], widths = [2, 3], lean = [7] },
  { height = 3, panels = ["p4"] },
]

[[panel]]
id = "p1"
image = "assets/cut01.png"

[[panel]]
id = "p2"
image = "assets/cut02.png"

[[panel]]
id = "p3"
image = "assets/cut03.png"
keepout = [{ label = "face", rect = [0.34, 0.36, 0.40, 0.50] }]

[[panel]]
id = "p4"
image = "assets/cut04.png"
```

- `rows` lists the rows from top to bottom. `height` is the height of the row as a ratio, so these three rows are equally high
- `panels` lists the panel IDs **in reading order**. This project reads from left to right, so `p2` is on the left and `p3` on the right in the second row
- `widths` are the panel widths as ratios, and `lean` is the slant of the border between the panels
- `keepout` is a protected area, which balloons and so on should not hide. `rect` is `[left, top, width, height]` from the top left of the image, as ratios from 0 to 1

Save the file and export it as an image.

```sh
komagumi render
```

This makes `out/001.png`. Open it and take a look.

![The page with images](images/manual-en-1.png)

### Place the dialogue

Add the following to the end of `pages/001.toml`.

```toml
[[balloon]]
id = "b1"
panel = "p1"
at = [0.78, 0.40]
text = "How many minutes until the deadline?"

[[balloon]]
id = "b2"
panel = "p3"
shape = "burst"
at = [0.25, 0.45]
text = "Ten minutes?!"

[[balloon]]
id = "b3"
panel = "p4"
at = [0.80, 0.45]
text = "I asked an AI, and it's **already done!**"
```

- `panel` is the ID of the panel the balloon belongs to
- `at` is the center of the balloon, relative to the panel (`[0, 0]` is the top left and `[1, 1]` the bottom right)
- `text` is the dialogue. Write it in normal upper and lower case; the font draws it in capitals. It wraps to fit the shape of the balloon, and the balloon takes the size that fits the text. Text inside `**` is emphasized
- `shape = "burst"` gives the balloon spikes, for shouting. `komagumi.toml` sets the heavy `shout` style for this shape

Run `komagumi render` again, and this warning appears.

```text
warning: page 1, p3/b2 [covers-keepout] It hides 11% of the protected area (keepout) "face" of panel "p3". Move it with at, or make it smaller with font_scale or size
```

![The page with a balloon over the face](images/manual-en-2.png)

Balloon `b2` in panel `p3` overlaps the face set in `keepout`. Like this, komagumi tells you about the problems it finds and how to fix them.

### Fix the warning

Change `at` of `b2` as follows to move it up and to the left.

```toml
at = [0.17, 0.25]
```

Run `komagumi render` once more. When the warning is gone, you have finished the page shown at the start of this chapter.

To add a page, run `komagumi add` (the file with the next number is made in `pages/`).

Use these commands to move and remove pages. The other pages are renumbered automatically.

| To do this | Command |
| --- | --- |
| Move page 5 to page 2 | `komagumi move 5 2` |
| Remove page 3 | `komagumi remove 3` |
| Insert a new page in the middle | Add it at the end with `komagumi add`, then move it with `komagumi move` |

Images in `out/` keep their old page numbers, so export them again with `komagumi render` at the end.

Once you have several pages, `komagumi overview` makes one image with all pages laid out as spreads (`out/overview.png`), so that you can check the flow and the page turns. Limit the pages to see them larger, as in `komagumi overview 2 3`. By default, page 1 stands alone, as in an ordinary book. To make pages 1 and 2 a spread, add `--first-side left` (`right` for works read from right to left).

## 4. Work with an AI

You do not have to edit the manuscript by hand. Tell an AI "move this line a little to the left", and it does the work: it edits the manuscript, looks at the drawn page, and even clears the warnings of the check.

### Connect the MCP server

You can use komagumi from any AI client that supports MCP (Model Context Protocol). Add it in the way your client needs.

If you have [Node.js](https://nodejs.org/) (18 or later), one command is enough. You do not need to install `komagumi` first, and the latest version is used each time.

#### Claude Code

Run this in the project folder.

```sh
claude mcp add komagumi -- npx -y komagumi@latest mcp
```

komagumi works on the folder that is open in Claude Code. Add it once for each project folder.

#### Codex

Run this command.

```sh
codex mcp add komagumi -- npx -y komagumi@latest mcp
```

komagumi works on the folder that is open in Codex. The setting is shared by all folders, so add it once and use it for every project. Start Codex in the project folder and type `/mcp`; if `komagumi` is listed, it is connected.

#### Antigravity

Replace `/path/to/my-comic` with the path of your project folder and run this.

```sh
agy mcp add komagumi -- npx -y komagumi@latest -p /path/to/my-comic mcp
```

Antigravity does not pass on the folder that is open, so always set the project folder with `-p`. To switch to another project, run the command again with the new path, and the setting is replaced.

To add komagumi in the settings file `mcp_config.json` instead of using the `agy` command, write the following. On Windows, double the backslashes in the path, as in `C:\\Users\\name\\my-comic` (not needed when you use the command).

```json
{
  "mcpServers": {
    "komagumi": {
      "command": "npx",
      "args": ["-y", "komagumi@latest", "-p", "/path/to/my-comic", "mcp"]
    }
  }
}
```

Open the settings file as follows. If other servers are already listed, add only the `komagumi` entry inside `mcpServers`.

- **Antigravity (app)**: copy the path with "Copy Config File Path" in the "MCP Servers" heading, and open it
- **Antigravity IDE**: at the top of the agent panel, choose "..." → "MCP Servers" → "Manage MCP Servers" → "View raw config"

To keep separate settings for each project, save the same content as `.agents/mcp_config.json` in the project folder. It takes effect once you trust that folder in Antigravity.

#### Other clients

Write the same content as `mcp_config.json` above in the MCP server settings of your client. See its documentation for the location and format of the settings file.

#### Using an installed komagumi

If you do not use Node.js, replace `npx -y komagumi@latest` with `komagumi` in each command above. For Codex, for example, it looks like this.

```sh
codex mcp add komagumi -- komagumi mcp
```

In a settings file, set `command` to `komagumi` and `args` to `["-p", "/path/to/my-comic", "mcp"]`. For Claude Code, you can write this in `.mcp.json` directly in the project folder.

#### After adding it

Start a new conversation, and allow the `komagumi` tools when you are asked.

### What to ask for

For the first layout of a page, tell the AI which image files to use, what happens, and how you want the dialogue.

> Lay out page 1 with cut01.png to cut04.png in assets, in that order. Someone panics just before a deadline: panel 2 is a clock, panel 3 a shout, and panel 4 a happy ending. I leave the dialogue to you.

Then look at the page and ask for small changes.

- "Make panel 3 bigger"
- "Change the last line to 'Made it!'"
- "Fix the balloons that cover a face"
- "Look at all pages as spreads and tell me where the flow is hard to follow"
- "Move page 5 in front of page 2"
- "Check all pages and clear the errors and warnings"
- "Undo the last change"
- "Read the dialogue of all pages and point out inconsistent spelling or tone"
- "Replace 'grey' with 'gray' on all pages"
- "Put a title at the top of the page"
- "Make 'SCREECH!!' light blue and tilt it a little"
- "Put the title on a pale green band with rounded corners"
- "Give 'BA-DUMP' a gradient from yellow at the top to red at the bottom"
- "Connect the two balloons that are spoken one after the other"
- "Show page numbers, but not on the title page"
- "Export all pages as 300 dpi PNG files"
- "Export page 3 as a PSD with layers so that I can add finishing touches"
- "Set the author and the cover, and export an EPUB"
- "Make an English edition of this project: translate the dialogue and check all pages"

To see the result, run `komagumi render` and open the images in `out/`, or look at the pages in the editor.

### Good to know

- **You can always go back**: tell the AI "undo the last change", or run `komagumi undo` (see [chapter 6](#6-undo-edits))
- **Edits do not overwrite each other**: if you edit the manuscript yourself, save it before you ask the AI. If the manuscript has changed since the AI read it, komagumi blocks the edit and has the AI read the latest version again (this works when the AI edits through MCP or the command line)
- **Access is limited**: the MCP server reads and writes only inside the project folder you set

## 5. Edit in the editor

With `komagumi-editor`, you make and adjust pages with the mouse while looking at the finished result.

Double-click the icon on Windows and macOS, or run `komagumi-editor` on Linux. Then drop a project folder onto the window. To make a new project, click "New..." at the left of the toolbar.

### Create, add, and delete

| To do this | How |
| --- | --- |
| Create a project | Click "New..." and set the title, the language (Japanese or English), and where to save it |
| Add a page | Click "Page" at the top left (the page is inserted after the selected one) |
| Move or delete a page | Use the arrows, the move menu, and the trash icon under the selected page in the page list on the left. If you make a mistake, go back with "Undo pages" at the top left |
| Lock a finished page | Click the lock icon at the lower right of the selected page in the list, or "Lock this page" in the right panel (click again to unlock) |
| Duplicate the current page | With nothing selected, click "Edit source (TOML)..." → "Add as next page" in the right panel |
| Place an image in a panel | Select the panel and click "Choose an image..." in the right panel (or drop an image file while the panel is selected) |
| Run one image across a spread | Place the image in a panel that touches the spine side, and click "Continue across the spread" in the right panel. To adjust the position, drag the image in the panel it starts from |
| Split a panel | Turn on "Split" above the page and drag a line across the panel (vertical, horizontal, or slanted; you can split again and again, and Esc ends it). You can also right-click and choose "Split here into left and right" or "Split here into top and bottom" |
| Use a layout template | Choose one from the right panel with nothing selected, or from "Panel" → "Layout templates..." above the page. There are also templates with a tall panel across rows. Existing images and balloons are carried over in reading order |
| Place a breakout image | Select the panel, click "Choose a breakout image..." in the right panel, and choose a PNG or WebP with a transparent background. Set the edges it may cross, and drag it into place on the page (if the image has several parts, you can also pick one of them) |
| Set protected areas (faces and so on) | Select the panel, click "Drag to add an area" in the right panel, and draw a box around a face or hand on the page. The check warns you if a balloon covers it or if it is cut off |
| Add several images to the project at once | With nothing selected, click "Image..." above the page (the images are copied to `assets/`) |
| Add a balloon | Right-click where you want it and choose "Add a balloon here", or select a panel and click "Balloon" above the page |
| Add a panel next to another | Select the panel, and click an arrow in the "Panel" menu above the page or in the right panel (the selected panel or row is divided in two) |
| Add an inset panel | Right-click where you want it and choose "Add an inset panel here" (drag the corners to change its shape, and the frame to move it) |
| Add a title | Click "Title" above the page (adds horizontal text in the header above the panels) |
| Make an English edition | Click "Settings" → "Create an English edition". After that, switch with "Japanese" and "English edition" in the toolbar (see [Make an English edition of a Japanese project](#make-an-english-edition-of-a-japanese-project)) |
| Import dialogue from a script | Click "Dialogue" in the toolbar, then "Import script...", and paste the script (see [Script format](#script-format) below) |
| Delete a balloon or panel | Select it and click "Delete" in the right panel, or use the right-click menu (deleting a panel also deletes the balloons in it) |

#### Script format

In general, one line becomes one balloon. When you paste a script, the right side shows where each line will go, and you can change the page and panel one by one.

```text
PAGE ONE
Panel 1
MIA: Good morning!
KEN (thinking): So sleepy...
Panel 2
CAPTION: Later that day.
SFX: CRASH
```

Scripts in Japanese can be read too (headings such as `1ページ` and `1コマ目`, and lines such as `太郎「おはよう」`).

- Names of the speakers are not put in the balloons
- `(thinking)` becomes a cloud, `CAPTION:` a box, and `SFX:` text only
- Lines without a speaker are treated as descriptions and left out (they are listed at the bottom of the preview)
- Empty balloons, such as the ones from a template, are filled first, and new ones are added if there are not enough
- If the script has more pages than the project, "Add missing pages" adds pages with the right number of panels
- New balloons are placed clear of other balloons and protected areas, but only roughly. After importing, adjust them while looking at the check results

### Edit, adjust, and view

| To do this | How |
| --- | --- |
| Edit dialogue | Click a balloon and type in the right panel |
| See and edit the dialogue of all pages | Click "Dialogue" in the toolbar (you can edit right there, and clicking an ID jumps to the balloon) |
| Find and replace dialogue | Open the dialogue list with `Ctrl+F` (`Command+F` on macOS), type the words to find and the replacement, and click "Replace all" (right after that, you can go back with "Undo all") |
| Move a balloon | Drag it. It snaps to the edges and centers of nearby balloons, the center of the panel, and the margins, and guide lines appear (hold `Ctrl` / `Command` while dragging to turn snapping off) |
| Select several balloons | `Shift+click`, or `Shift+drag` to draw a box around them. `Ctrl+A` (`Command+A` on macOS) selects all balloons on the page, and `Esc` clears the selection |
| Change several balloons at once | With several selected, drag them or use the arrow keys to move them, change the shape, style, and text scale in the right panel, or press `Delete` to delete them |
| Align or space out balloons | Select several and use the "Align and distribute" icons in the right panel (with three or more, you can space them evenly) |
| Copy, paste, and duplicate balloons | Copy with `Ctrl+C` and paste with `Ctrl+V` on the page you want (`Command` on macOS). If a panel is selected, they are pasted into it. You can also right-click and choose "Paste balloon here", or duplicate with `Ctrl+D` |
| Fine-tune with the keyboard | Select a balloon or a free-form panel, click it once more to leave the text field, and move it with the arrow keys in steps of 0.5 mm (5 mm with `Shift`) |
| Resize a balloon | Drag the handles at its corners, or type numbers under "Size" in the right panel ("Auto" goes back to the size that fits the text) |
| Change how text wraps | Choose "Auto", "Don't wrap", or "Set length" under "Wrap" in the right panel |
| Change the reading or stacking order | Drag the items of the "Reading order and stacking" list in the right panel, shown for the page or a selected balloon (lower items are read later and drawn in front) |
| Move a balloon to another panel | Choose the panel under "Placed in" in the right panel |
| Adjust a tail | Drag the handle at its tip, shown when the balloon is selected. Add or remove a tail in the right panel or the right-click menu |
| Make a tail follow the face of the speaker | First register the face as a protected area of the panel, then choose it under "Tail points to" in the right panel of the balloon. Adjust the space with "Set gap to target" |
| Move or resize a protected area | Drag an edge of the green box, shown when the panel is selected, to move it, or a corner to resize it |
| Set a style for a balloon shape | In "Settings" → "Styles", choose the style and turn on shapes such as Burst under "Use for shapes" |
| Change the shape, style, or text scale of a balloon | Select the balloon and use the right panel |
| Change the page size, margins, gutters, frames, or page numbers | Use "Settings" → "Pages and panels" in the toolbar (drag numbers left and right, or click to type) |
| Create or edit styles | Use "Settings" → "Styles", which has a preview (the pencil icon in the right panel of a balloon also opens it) |
| Clip a balloon to its panel | Switch between "Cross border" and "Clip to panel" in the right panel or the right-click menu of the balloon |
| Connect balloons | Select the balloon that is read later, and choose the earlier one under "Connected to" in the right panel |
| Set horizontal text and rotation | Use "Horizontal text" and "Rotation" in the right panel (rotation works when the shape is "Text only") |
| Adjust the position and size of an image in a panel | Select the panel and drag the image to move it. Use the "Zoom" slider in the right panel to resize it |
| Adjust the position, slant, or space of a border between panels | Drag the border to move it. Click it to select it, and adjust the slant and space with the sliders in the right panel or the handles at its ends |
| Swap the contents of two panels | Select a panel and click an arrow under "Swap with a neighbor" in the right panel (the images and balloons are swapped) |
| Give panels a free shape | Select a panel and click "Convert to free polygons" in the right panel. Drag the corners to change the shape, or the middle of an edge to add a corner (the whole page switches to polygons, and borders can no longer be dragged as usual) |
| Set the background color, space, or page number of one page | Click the margin to clear the selection, and use the page settings in the right panel |
| Rename the ID of a panel or balloon | Select it and click the tag icon next to its ID in the right panel |
| Set mirroring, the frame, or bleeds | Select the panel and use the right panel |
| See and fix check results | Click an item in the check results at the bottom to jump to it. If it has a fix button, one click applies the fix. The badges in the page list, which show the number of warnings, also jump there |
| Turn on the checks for print | Turn on "Include print checks" in the check results |
| Set the authors, cover, and contents of an e-book | Set the authors and cover in "Settings" → "Pages and panels". For the contents, type a "Chapter title" in the page settings of the page where the chapter starts |
| Undo, or go back in the history | Use the arrows in the toolbar or `Ctrl+Z` (`Command+Z` on macOS). The clock icon opens the edit history, where "Go back" returns to any version |
| Edit the manuscript (TOML) directly | Click "Edit source (TOML)..." in the page settings (if there is a mistake, the reason is shown and it is not saved) |
| Export a PDF, EPUB, images, or PSD files | Click "Export..." at the right of the toolbar, and set the recipient or format, the pages, and the resolution (write ranges like `1-3, 5`) |
| See all pages as spreads | Click the icon with four squares at the top left ("Save as image" saves it as `out/overview.png`) |
| Show IDs, the grid, the safe area, or the reading order | Use the "Guides" menu above the page (they are not included in exported images) |
| Zoom in, zoom out, or show the whole page | `Ctrl` (`Command` on macOS) + mouse wheel, or the magnifier icons in the toolbar. Double-click the page to show all of it again |
| Edit two facing pages side by side | Turn on "Spread" above the page (the page with the blue frame is the one you edit; click the other page to switch) |
| Change the width of the side panels | Drag the edge of the page list or the right panel |

### More about the editor

- **Display language**: Japanese if your OS is set to Japanese, and English otherwise. To change it, use "表示言語 / Display language" on the start screen, or the globe icon at the top right of "Settings". The commands and the MCP server on the same PC follow it too (the language of your projects does not change)
- **Saving**: dialogue is saved automatically when you click outside the text field or switch to another app
- **Working at the same time as an AI**: when an AI changes the manuscript, the screen is updated at once and the changes are highlighted. If you both edit the same place, nothing is overwritten on its own; you are asked which version to keep
- **Seeing and following the AI**: while an AI works through MCP, the toolbar shows "AI at work" and the page it is on gets an "AI" badge (they stay for about 20 seconds after its last action, as it may be thinking). With "Follow AI" on, the editor moves to a page when the AI starts to edit it (but not while you are typing or dragging, or after you have gone to another page yourself)
- **Page lock**: a locked page cannot be edited or deleted, either in the editor or by an AI (exporting and moving it still work, and changes in "Settings" also show on locked pages; direct edits in a text editor cannot be prevented)
- **Images and fonts from outside**: if you choose an image outside the project folder, it is copied to `assets/`, and a font is copied to `fonts/` (the original file does not change, and the copy stays even if you undo)
- **What Undo covers**: "Undo" in the toolbar takes back the edits of the page on screen one by one, including those of an AI. To take back adding, moving, or deleting pages, use "Undo pages" at the top left. While "Settings" is open, it takes back changes to the settings
- **Where files are exported**: to `out/` in the project folder, unless you choose another folder with "Change..." in the export window

## 6. Undo edits

Every edit of the manuscript is recorded in the history, so you can go back at any time.

| To do this | Command |
| --- | --- |
| Undo the last edit (can be repeated) | `komagumi undo` |
| Undo on page 6 only | `komagumi undo 6` |
| Undo adding, moving, or removing pages | `komagumi undo pages` |
| Redo an edit that was undone | `komagumi redo` |
| See the edit history | `komagumi history` / `komagumi history 6` |
| Go back to a version | `komagumi undo 6 --to <version>` |

`<version>` is an ID such as `3019742257c6`, shown at the start of each line of `komagumi history`.

- Changes that an AI made in one edit through MCP or the command line are undone together
- Direct edits in a text editor are recorded at the next `komagumi render` or the next edit
- Pages removed with `komagumi remove` can be restored, but not if you delete or rename the files in `pages/` yourself
- Image files that you replace are not part of the history
- The history is stored in `.komagumi/` in the project folder. Deleting it does not harm the project, but the history and removed pages can no longer be restored

## 7. Finish and export

Before you export, check all pages.

```sh
komagumi check
```

**Errors** are problems that spoil the output, such as cut-off text, so always fix them. **Warnings** can stay if that is what you intend.

| For | Command | Output |
| --- | --- | --- |
| The web | `komagumi render` | `out/001.png` and so on (994 px wide at the US comic book size) |
| Smaller images | `komagumi render --format jpeg` | `out/001.jpg` and so on (`--format webp` makes lossless WebP) |
| Reading as a PDF | `komagumi export` | `out/book.pdf` |
| E-book stores | `komagumi export --format epub` | `out/book.epub` (fixed-layout EPUB) |
| A printer (black and white) | `komagumi export --for print-mono` | 600 dpi grayscale PSD files in `out/print-mono/` |
| A printer (color) | `komagumi export --for print-color` | 350 dpi PSD files in `out/print-color/` |
| An Amazon KDP paperback | `komagumi export --for kdp` | `out/kdp/book.pdf` |
| Finishing in paint software | `komagumi render --format psd --bleed` | 350 dpi PSD files with layers (`out/001.psd` and so on) |

"Export..." in the editor makes the same files.

### Sending files to a printer

`--for` ("Send to" in the editor) sets the format, resolution, and bleed area all at once. `print-mono` and `print-color` are based on what Japanese comic printers ask for, and they also do the following.

- **Hidden page numbers**: pages that show no number get a small one at the edge on the spine side (it prevents missing or misplaced pages, and can hardly be seen once the book is bound)
- **File names based on page numbers**: if the number of page 1 is set to 3, the file is `003.psd`. Set the first number in "Settings" → "Page numbers". If you do not want numbers on ordinary pages, set the position to "Hidden (for print only)"

Every printer has its own requirements. If yours differ, do not use `--for` (choose "Custom (set by hand)" in the editor) and set each option yourself.

| The printer wants | Options |
| --- | --- |
| Black and white (1-bit) | `--format psd-flat --color bw --dpi 600 --bleed --hidden-numbers` (grays become halftone dots) |
| Crop marks | `--marks` (many printers do not need them, and Amazon KDP does not accept them) |
| PNG instead of PSD | `--format png` |

For example, for 1-bit black and white with crop marks, run `komagumi export --format psd-flat --color bw --dpi 600 --marks --hidden-numbers`.

To see the safe area, where text and faces are not lost in trimming or binding, use "Guides" → "Safe area" in the editor, or `komagumi render --safe` (the lines are 5 mm inside the trim, and 10 mm on the spine side).

Before you send the files, also run `komagumi check --print` to find problems that matter only in print (bleeds on the spine side, dialogue in the margins, the number of pages, and so on). Keep these points in mind too.

- **Bleed area**: 3.175 mm (1/8 inch) on every side in English projects, and 3 mm in Japanese ones. To change it, set `bleed` under `[page]` in `komagumi.toml`. For panels whose art should run to the edge of the paper, set `bleed` on the panel in the page manuscript (see [chapter 8](#8-quick-reference))
- **Amazon KDP**: a book needs at least 24 pages and an even number of pages. You are warned when you export if there are too few pages or the margins are too small
- **Screentone and moire**: turning images that already have dot screentone into 1-bit black and white can cause moire. If you plan to print in 1-bit, it is safer to prepare the artwork in grayscale
- **Color**: color files are RGB. They cannot be sent as they are to printers that require CMYK
- **Resolution of black and white art**: you are warned when you export for print if it is too low. For sharp line art, prepare it at 600 dpi in print (about 4000 px across a US comic book page)
- **Image compression in PDFs**: to keep files small, `komagumi export` may turn color images into high-quality JPEG (black and white line art stays lossless). Add `--lossless` to embed every image without loss
- **PSD files**: images, frames, balloons, and text are on separate layers, so that you can add to them in CLIP STUDIO PAINT or Photoshop (not tested in those apps yet). Text is turned into pixels, so finish the dialogue in komagumi before you export. Changes made in the PSD cannot be brought back into the manuscript
- **No PDF/X**: the PDFs do not follow the PDF/X standard. If your printer requires it, ask whether they take PSD or PNG files

### Making an e-book (EPUB)

- Set the title (`title`) and authors (`authors`) in `komagumi.toml` ("Settings" in the editor)
- If the story starts on page 1, prepare a separate cover image and set it with `cover = "assets/cover.png"` (otherwise, page 1 becomes the cover). For the US comic book size, 1655 x 2560 px fits without blank space
- Before you publish, always open the file in Kindle Previewer or an e-book reader, and check the page order, the spreads, and how easy it is to read
- For Kindle, the cover image for the store page (2560 px high and 1600 px wide is recommended) is uploaded separately from the EPUB
- Some stores want smaller page images. Change the height with, for example, `--height 1600`
- Stores change their guidelines from time to time, so check the latest requirements before you submit

### Make an English edition of a Japanese project

You can keep an English edition in the same project folder as the Japanese one: the images and the layout are shared, and only the dialogue is in English. The Japanese dialogue is kept, and the book still reads from right to left, as is usual for manga in English.

In the editor:

1. Click "Settings" → "Create an English edition", and type the English title in the right panel
2. Open "Dialogue" and type the translation in the field under each Japanese line (you can also click the balloons on the page one by one, or import an English script at once with "Import script...")
3. Look at the page and adjust the position and size of the balloons (the Japanese edition does not change)
4. Click "Export..." (the English edition goes to `out/en/`)

Switch between the two at any time with "Japanese" and "English edition" in the toolbar.

- The images, layout, and page size are shared. To change them, switch to "Japanese" (the English edition follows)
- Balloon sizes are worked out again for the English text, and the fonts are chosen from the Japanese styles. To adjust them, switch to the English edition and open "Settings" → "Styles"
- For balloons that belong in only one edition, such as sound effects and notes, use "Show in" in the right panel. "Remove" in the English edition keeps the balloon in the Japanese one
- The reading order is shared
- Lines that are not translated yet are shown in Japanese, and the check warns you about them
- Page lock and undo work on both editions together

On the command line, `--edition en` works on the English edition.

```sh
komagumi --edition en lines
komagumi --edition en check
komagumi --edition en export
```

To have an AI do it, say "make an English edition". Have the translation read by a native speaker, or read it over yourself.

### Not tested yet

We could not test the following on the real apps and services. Before you print or publish for real, try it with a few pages.

- **PSD (not tested)**: opening the files in CLIP STUDIO PAINT and Photoshop, and sending them to a printer (automated tests confirm that the merged image in the PSD matches the PNG output)
- **EPUB (not tested)**: Kindle Previewer, the preview tools of the stores, and e-book readers (EPUBCheck reports no errors or warnings)
- **PDF for Amazon KDP paperbacks (not tested)**: uploading to KDP and its preview

## 8. Quick reference

These are the keys you will use most in page manuscripts (`pages/001.toml` and so on).

| To do this | Write this |
| --- | --- |
| Adjust which part of the image shows in the panel | `focus = [0.4, 0.3]` on the panel (if it stops at the edge of the image, raise `zoom`) |
| Enlarge the image | `zoom = 1.3` on the panel |
| Mirror the image | `flip = true` on the panel |
| Slant the border between rows | `slant = 8` on the row |
| Slant the border between panels in a row | `lean = [6]` on the row |
| Make a tall panel across rows | `["p1", { rows = [{ height = 1, panels = ["p2"] }, { height = 1, panels = ["p3"] }] }]` in `panels` of the row |
| Change one space between panels | `gap_below = 12` for the space to the next row, and `gap_between = [0]` for the space within the row (at 0, the frames touch) |
| Change the space between panels on the whole page | `gutter = { rows = 4, panels = 2 }` in `[layout]` |
| Let an image break out of the frame | `cutout = { image = "assets/boy.png", edges = ["top"], height = 1.3 }` on the panel (an image with a transparent background) |
| Let a panel bleed | `bleed = ["top", "right"]` on the panel |
| Run one image across a spread | `continues = "p1"` on the panel that continues it (the ID of the panel it starts from) |
| Point a tail at the speaker | `tail_to = "face"` on the balloon (a label in `keepout` of the panel) |
| Make a thought balloon (cloud) | `shape = "cloud"` on the balloon |
| Make a trembling or weak voice (wavy line) | `shape = "wavy"` on the balloon |
| Show strong surprise (radiating lines) | `shape = "flash"` on the balloon |
| Connect two balloons | `connect_to = "b1"` on the balloon that is read later |
| Keep a balloon inside the frame | `clip = true` on the balloon |
| Make a caption (box) | `shape = "box"` on the balloon |
| Make a sound effect (text only) | `shape = "none"` on the balloon |
| Tilt a sound effect | `angle = -12` on a balloon with `shape = "none"` (positive values turn clockwise) |
| Use horizontal text in a Japanese project | `horizontal = true` on the balloon |
| Place a title | `top = 12` in `[layout]`, and a balloon with `panel = "header"` and `at = [0.5, 0.5]` |
| Adjust the text size | `font_scale = 1.2` on the balloon |
| Add a chapter to the contents of an e-book | `chapter = "Chapter 1"` in `[layout]` of the page where it starts |
| Emphasize words | `**really**` in the text (italic in English, bold gothic in Japanese) |
| Add ruby (furigana) to Japanese text | `漢字《かんじ》` or `｜漢字《かんじ》` in the text |
| Make a project in English | `language = "en"` in `komagumi.toml` |
| Add English text to a Japanese project | `en = { text = "Good morning!" }` on the balloon (export with `--edition en`) |
| Show a balloon in one edition only | `only = "ja"` or `only = "en"` on the balloon |
| Set the default style of a balloon shape | `shapes = ["burst"]` on the style in `komagumi.toml` (and leave out `style` on the balloon) |

`komagumi lines` lists the dialogue of all pages, and `komagumi replace grey gray` replaces words everywhere (add `--dry-run` to see the changes first).

Tails are mainly for panels with two or more people. If only one person in the picture can be speaking, the page looks cleaner without a tail.

Change the page size, background color, margins, styles, text colors, frame colors, balloon decoration, and page numbers in `komagumi.toml` ("Settings" in the editor).

`komagumi format` explains every key and every rule of the check, and `komagumi --help` lists the commands.

When you edit a manuscript by hand, overlaying the IDs and a grid makes it easier to find positions.

```sh
komagumi render 1 --ids --grid
```

## 9. Troubleshooting

| Problem | What to do |
| --- | --- |
| The `komagumi` command is not found | Open a new terminal. If that does not help, go through [chapter 2](#2-installation) again. On Windows, make sure that `komagumi.exe` is in the folder you added to `Path` |
| Commands or the MCP server show the wrong language | They follow the language of your OS. Choose one under "Display language" in the editor, or set the environment variable `KOMAGUMI_LANG` to `en` (English) or `ja` (Japanese). In WSL without a language setting, the language of Windows is used |
| The OS blocks komagumi because the developer cannot be verified | Run the command in [chapter 2](#2-installation) that removes the block or quarantine attribute (the programs are not signed yet; they may not run on Windows with Smart App Control turned on) |
| "There are no project settings (komagumi.toml)" | Go to the project folder with `cd`, or set it with `-p` |
| "pages/002.toml does not exist" | Add the page with `komagumi add` (the file names have three digits, as in `002.toml`) |
| "Cannot load the image ..." | Check the spelling of the file name, including upper and lower case. Image files must be inside the project folder |
| "The manuscript is not valid TOML" | Look near the line number in the error. Most often, a `"` or `]` is missing, or a key is misspelled |
| Image paths cause errors on Windows | Use `/` instead of `\`, as in `assets/cut01.png` |
| "The file is not in UTF-8" | Set the encoding to UTF-8 in your text editor and save the file again |
| "The image resolution is low" | Use a larger image or make the panel smaller. For the web only, you can leave it |
| `komagumi-editor` says "The window could not be opened" | Update your graphics driver. Over remote desktop or in a virtual machine, it may not start because OpenGL is not supported |
| The PDF is too large | If you use `--lossless`, leave it out. If it is still too large, lower the resolution of the artwork |
| The AI client cannot connect to komagumi | Set `command` in the MCP settings to the full path of `komagumi` (find it with `which komagumi` on macOS and Linux, or `where.exe komagumi` on Windows) |
| The AI does not use the komagumi tools | Start a new conversation and say "use the komagumi MCP tools". If that does not help, check the path of the project folder in the settings file |
| The AI works on another folder, or says there is no project | Set the folder with `-p <project folder>` before `mcp` when you add the server (always needed for Antigravity) |
