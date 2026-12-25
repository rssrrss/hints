#!/bin/sh
# record-demo.sh - record docs/demo.gif: hints driving the demo pages in a Chromium-based browser on Hyprland.
#
# Needs: hints on PATH (or HINTS=/path/to/hints), wf-recorder, ffmpeg, jq, curl, and a browser started with
# --remote-debugging-port=9222 (override with PORT). It opens two temporary tabs (docs/demo.html and
# docs/scroll-demo.html), feeds the overlay scripted keys (HINTS_KEYS) since nobody is typing, records the page
# area of the browser window only, and closes the tabs again. Hyprland has to be showing the browser.
set -eu

HINTS=${HINTS:-hints}
PORT=${PORT:-9222}
CLASS=${CLASS:-brave-browser}
DELAY=${HINTS_KEY_DELAY:-900}
here=$(cd "$(dirname "$0")/.." && pwd)
out=${OUT:-$here/docs/demo.gif}
work=$(mktemp -d)
mp4=$work/rec.mp4
export HINTS_KEY_DELAY=$DELAY

for c in "$HINTS" wf-recorder ffmpeg jq curl hyprctl; do command -v "$c" >/dev/null || { echo "missing: $c" >&2; exit 1; }; done

new_tab() { curl -s -X PUT "http://127.0.0.1:$PORT/json/new?$(printf '%s' "$1" | jq -sRr @uri)"; }
visible_tab() {
	curl -s "http://127.0.0.1:$PORT/json/list" | jq -r '.[] | select(.type == "page") | .id' | head -1
}
focus() {
	for _ in 1 2 3 4 5; do
		hyprctl dispatch "hl.dsp.focus({ window = \"class:$CLASS\" })" >/dev/null
		sleep 0.5
		[ "$(hyprctl activewindow -j | jq -r .class)" = "$CLASS" ] && return 0
	done
	echo "could not focus $CLASS" >&2; return 1
}
key() { hyprctl dispatch "hl.dsp.send_shortcut({ mods = \"\", key = \"$1\" })" >/dev/null; }

prev=$(visible_tab)
pointer=$(hyprctl cursorpos -j)
demo=$(new_tab "file://$here/docs/demo.html" | jq -r .id)
scroll=$(new_tab "file://$here/docs/scroll-demo.html" | jq -r .id)
cleanup() {
	pkill -INT -x wf-recorder 2>/dev/null || true
	curl -s "http://127.0.0.1:$PORT/json/close/$demo" >/dev/null 2>&1 || true
	curl -s "http://127.0.0.1:$PORT/json/close/$scroll" >/dev/null 2>&1 || true
	[ -n "$prev" ] && curl -s "http://127.0.0.1:$PORT/json/activate/$prev" >/dev/null 2>&1 || true
	hyprctl dispatch "hl.dsp.cursor.move({ x = $(echo "$pointer" | jq .x), y = $(echo "$pointer" | jq .y) })" >/dev/null 2>&1 || true
}
trap cleanup EXIT

curl -s "http://127.0.0.1:$PORT/json/activate/$demo" >/dev/null
sleep 1.5
focus

# the page area of the browser window: below the tab strip and the address bar, so none of the user's tabs show
win=$(hyprctl activewindow -j)
x=$(echo "$win" | jq '.at[0]'); y=$(( $(echo "$win" | jq '.at[1]') + 82 ))
w=$(echo "$win" | jq '.size[0]'); h=$(( $(echo "$win" | jq '.size[1]') - 82 ))

# labels for what to pick, found with the tool's own dump
subscribe=$($HINTS dump | jq -r '[.[] | select(.[0][1][1] < 160 and .[0][1][0] > 1100)] | sort_by(.[0][1][0]) | last | .[0][0]')
para=$($HINTS text dump | jq -r '.[] | select(.[1] | startswith("Hint mode puts")) | .[0][0]')
read -r first last <<WORDS
$($HINTS words dump | jq -r '[.[] | select(.[0][1][1] > 285 and .[0][1][1] < 312)] | sort_by(.[0][1][0]) | "\(.[0][0][0]) \(.[5][0][0])"')
WORDS
echo "labels: subscribe=$subscribe paragraph=$para words=$first..$last" >&2

wf-recorder -g "$x,$y ${w}x${h}" -f "$mp4" >/dev/null 2>&1 &
sleep 1.5

HINTS_KEYS="$subscribe" $HINTS          # links: the pointer lands on the Subscribe button
sleep 1.2
HINTS_KEYS="$para" $HINTS text          # text blocks: the paragraph is copied
sleep 1.2
HINTS_KEYS="$first $last" $HINTS words  # words: a range from one word to another is copied
sleep 1.2

curl -s "http://127.0.0.1:$PORT/json/activate/$scroll" >/dev/null
sleep 1.2
HINTS_KEYS="s" $HINTS scroll            # scroll: the sidebar becomes the section the keys scroll
for _ in 1 2 3; do key Page_Down; sleep 0.45; done
HINTS_KEYS="d" $HINTS scroll            # ...then the chat panel
for _ in 1 2 3; do key Page_Down; sleep 0.45; done
HINTS_KEYS="a" $HINTS scroll            # ...then the page itself
for _ in 1 2; do key Page_Down; sleep 0.45; done
sleep 1

pkill -INT -x wf-recorder || true
wait 2>/dev/null || true
sleep 1

# mp4 -> gif: the bottom 30px are cut off (the browser's link-hover bubble shows a local path there), 10 fps,
# scaled down, one palette for the whole clip
ffmpeg -loglevel error -y -i "$mp4" -vf "crop=iw:ih-30:0:0,fps=10,scale=960:-1:flags=lanczos,split[a][b];[a]palettegen=max_colors=96[p];[b][p]paletteuse=dither=bayer:bayer_scale=4" "$out"
echo "wrote $out ($(du -h "$out" | cut -f1))" >&2
rm -rf "$work"
