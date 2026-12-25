# hints

Keyboard hint mode for the whole desktop on Hyprland, like Vimium but outside the browser tab.
It draws labels on a layer-shell overlay and never clicks on a link or button: picking a hint moves the pointer,
copies text or selects a scroll area.

- `hints`: labels every link, button and input on the page; the label moves the pointer there.
- `hints text`: labels every block of text (paragraph, heading, list item, code); the label copies it.
- `hints words`: labels every word; type a start label, then an end label, to copy that range (Enter after the start copies one word).
- `hints scroll`: labels every scrollable section (the page, a sidebar, a panel); typing a label puts the pointer on it and focuses it, so wheel and keyboard scrolling act on that section.
- `hints grid`: the screen grid.

These page modes work in Chromium-based browsers (Brave, Chromium, Chrome). In any other window `hints text` and `hints words` read the text on screen with tesseract (see below); `hints` falls back to the screen grid, and `hints scroll` just says there is nothing to scroll.

Screen grid: two keys pick a cell (column, row), then `qwe/asd/zxc` narrow it down by ninths.
Tab switches mode (links to grid, text to words), Backspace deletes a key, Esc or Space quits.

Scroll mode only selects: typing a section's label moves the pointer onto it, focuses it and sends one click to a
plain spot inside it (no link, button or input), then the overlay closes. The click is what makes Vimium's `j`/`k`
follow the section: Vimium takes its scroll target from the last real click, and ignores focus changes.
Scroll afterwards with the touchpad (the wheel follows the pointer) or with the keyboard (arrows,
Page Up/Down, Vimium's `j`/`k`, or your own scroll binds).

## Demo

![demo](docs/demo.gif)

Links (the pointer lands on Subscribe), a text block, a range of words, then scroll sections: the sidebar, the chat
panel and the page each scroll on their own. The recording was made without a keyboard, with the keys fed to the
real overlay by `HINTS_KEYS` (see Development); `scripts/record-demo.sh` makes it again.

## Screenshots

`hints`: links, buttons and inputs on the page

![links](docs/links.png)

`hints text`: one label per block of text, typing it copies the block

![text](docs/text.png)

`hints words`: one label per word, pick a start and an end to copy the range

![words](docs/words.png)

`hints scroll`: one label per scrollable section (here the page, the sidebar and the chat panel); typing a label
moves the pointer onto it and focuses it

![scroll](docs/scroll.png)

`hints grid`: the fallback for anything that exposes nothing

![grid](docs/grid.png)

The page used in these shots is `docs/demo.html`. `docs/scroll-demo.html` has three independent scroll areas
(a sidebar, a chat panel and the page itself) for trying `hints scroll`.

## Text from other windows (OCR)

In a terminal, a PDF viewer or any window that is not a browser page, `hints text` and `hints words` capture the
window (`grim`), prepare it (grayscale, inverted if it is dark, enlarged 2x) and read it with tesseract. The result is
the same as in the browser: one label per paragraph (copy it) or per word (pick a start and an end). Reading a
window takes about a second. It also runs when a browser has no debug port, or its page has no text.

It only finds text. A button with an icon, or text drawn in a very small or stylised font, can be missed or misread;
raising `set ocr-scale` to 3 helps with small text at the cost of speed. Language data is per language, so for
Indonesian text install `tesseract-data-ind` and use `set ocr-lang eng+ind`.

## Requirements

- Hyprland. Tested on 0.57, where the pointer is moved with the Lua dispatcher
  (`hl.dsp.cursor.move`); on older versions it falls back to `hyprctl dispatch movecursor`.
- A compositor with `wlr-layer-shell` (Hyprland has it) and a monospace font (`ttf-dejavu` or anything fontconfig
  resolves for `monospace:bold`)
- `wl-clipboard` for the copy modes
- `notify-send` (libnotify), optional: used for the "copied" popup, otherwise messages go to stderr
- `tesseract` with language data, `grim` and ImageMagick (`magick`), optional: only for text from windows that are not a browser page
- For the page modes, a Chromium-based browser (Brave, Chromium, Chrome) started with `--remote-debugging-port=<port>`
- To build it: a Rust toolchain (`rustup default stable`, or `pacman -S rust`)

Arch: `pacman -S wl-clipboard libnotify ttf-dejavu`, and for OCR `pacman -S tesseract tesseract-data-eng grim imagemagick`

`hints` is one self-contained binary: it talks to Wayland directly and does not need GTK or Python. If something is
missing it says what (and shows it as a notification) instead of failing with a backtrace.

## Setup

```sh
git clone <this repo> ~/hints && cd ~/hints
cargo build --release
ln -s "$PWD/target/release/hints" ~/.local/bin/hints
mkdir -p "${XDG_CONFIG_HOME:-$HOME/.config}/hints"
cp hints.conf.example "${XDG_CONFIG_HOME:-$HOME/.config}/hints/hints.conf"
```

(`cargo install --path .` works too and puts the binary in `$CARGO_HOME/bin`, `~/.cargo/bin` by default.)

Start the browser with its debug port, for example in `brave-flags.conf` / `chromium-flags.conf`:

```
--remote-debugging-port=9222
```

The port in `hints.conf` must match the one the browser uses, per window class
(`hyprctl activewindow -j | jq .class` with the browser focused). One port per browser, since two browsers cannot
share a port. Typically `brave-browser`, `chromium` and `google-chrome`.

Bind it in `hyprland.lua`:

```lua
hl.bind("SUPER + F",         hl.dsp.exec_cmd("hints"))
hl.bind("SUPER + SHIFT + F", hl.dsp.exec_cmd("hints grid"))
hl.bind("SUPER + T",         hl.dsp.exec_cmd("hints text"))
hl.bind("SUPER + SHIFT + T", hl.dsp.exec_cmd("hints words"))
hl.bind("SUPER + R",         hl.dsp.exec_cmd("hints scroll"))
```

## Config

`$XDG_CONFIG_HOME/hints/hints.conf` (default `~/.config/hints/hints.conf`), then each directory in
`$XDG_CONFIG_DIRS` (default `/etc/xdg`); the first file found wins. Without one, Brave uses port 9222 and
Chromium 9223. See `hints.conf.example`.

```
brave-browser 9222        # window class, debug port
set calibrate on          # optional, see below
set ocr off               # do not read the screen with tesseract (default on)
set ocr-lang eng+ind      # tesseract languages (default eng)
set ocr-scale 3           # enlarge the capture 1 to 4 times before reading it (default 2)
```

**Where the page sits.** By default hints assumes the page fills the browser window right down to its bottom and
right edges, with the toolbar above it. A sidebar, vertical tabs or docked devtools break that and shift the labels.
`set calibrate on` measures it instead: hints moves the pointer to two spots over the page, reads where the page saw
them, and puts the pointer back. It costs about a quarter of a second at start.

## Notes and limits

- The browser debug port lets any local process control that browser. It listens on localhost only.
- Text in iframes is not found. Open shadow roots are.
- Text covered by a painted element (a modal) is skipped; transparent overlay links and screen-reader-only copies
  are ignored.
- Labels are 1, 2 or 3 letters depending on how many targets there are; at most 2000 targets.
- The overlay is drawn at one pixel per logical pixel. On a fractionally scaled monitor the compositor scales it up
  and it looks a little soft; positions are still right.
- OCR words below 40% confidence are dropped; `hints scroll` and links have no OCR version, since a screenshot shows
  neither scroll areas nor clickable things.
- Scroll mode finds containers with `overflow: auto|scroll` taller than their box, plus the page itself. It gives a
  section without a `tabindex` one (`-1`) so it can take focus. The click is dispatched through the debug port at a
  spot with nothing interactive under it; a page with a click handler on plain content would still see it. If no
  such spot exists it only focuses the section.
- Debug: `hints dump`, `hints text dump`, `hints scroll dump` print the targets as JSON without opening the overlay.

## Development

```sh
cargo test                 # unit tests, the websocket client, and the page scripts in a headless browser
cargo clippy --all-targets
```

The browser tests need a Chromium-based browser (`chromium`, `brave`, `google-chrome-stable` on the path, or
`CHROMIUM=/path/to/browser`); without one they are skipped. The OCR test needs tesseract and ImageMagick and is
skipped without them. `HINTS_DEBUG=1 hints` prints the keys the overlay receives and how long each tab scan took;
`HINTS_TEST_PNG_DIR=/some/dir cargo test render` writes the pictures the render tests draw.

`HINTS_KEYS="a s Return"` feeds the overlay a script of key presses, one every `HINTS_KEY_DELAY` milliseconds
(default 800), as if typed: special keys by name (`Escape`, `Return`, `Tab`, `BackSpace`, `space`), anything else one
character at a time, so a label like `sh` is written as is. It is for recordings and for trying the overlay without
a keyboard. `scripts/record-demo.sh` uses it with `wf-recorder` and `ffmpeg` to record `docs/demo.gif` from the demo
pages in a browser.

```
src/main.rs, cli.rs    arguments, environment checks, running a session
src/state.rs           what each key does (no Wayland, unit tested)
src/overlay.rs         the layer-shell window and keyboard (smithay-client-toolkit)
src/render.rs          drawing with tiny-skia and fontdue
src/pages.rs           finding targets in the browser tab, mapping them onto the screen
src/ocr.rs             reading text from the screen with tesseract
src/cdp.rs             websocket client for the DevTools protocol
src/hypr.rs            hyprctl wrappers
src/config.rs          hints.conf
js/*.js                the scripts that run inside the page
tests/                 websocket client and headless-browser tests
scripts/record-demo.sh  records docs/demo.gif
```

## License

MIT, see `LICENSE`.
