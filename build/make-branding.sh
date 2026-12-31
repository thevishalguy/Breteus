#!/usr/bin/env bash
# Regenerate every bitmap and font derived from the SVG mark, plus the generated wallpapers.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
[ "${IN_BRETEUS_ENV:-}" = 1 ] || exec "$PROJECT_DIR/build/in-env.sh" build/make-branding.sh "$@"
B=$PROJECT_DIR/assets/branding F=$PROJECT_DIR/assets/fonts W=$PROJECT_DIR/assets/wallpapers
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT

rsvg-convert -w 72 -h 72 "$B/breteus.svg" -o "$B/plymouth/mark.png"
cp "$B/plymouth/mark.png" "$B/grub/mark.png"
magick -background none -fill '#a8a29e' -font "$F/SourceCodePro.ttf" -pointsize 15 -kerning 4 label:BRETEUS "$B/plymouth/word.png"
magick -size 256x6 xc:'#353534' -fill '#1c1b1b' -draw 'rectangle 1,1 254,4' "$B/plymouth/track.png"
magick -size 4x4 xc:'#f59e0b' PNG32:"$B/plymouth/fill.png"

magick -size 4x4 xc:'#262626' PNG32:"$B/grub/select_c.png"
magick -size 3x4 xc:'#f59e0b' PNG32:"$B/grub/select_w.png"
magick -size 4x4 xc:'#050505' PNG32:"$B/grub/terminal_c.png"
grub-mkfont -s 16 -n "Source Code Pro" -o "$B/grub/mono16.pf2" "$F/SourceCodePro.ttf"
grub-mkfont -s 18 -n "Work Sans" -o "$B/grub/work18.pf2" "$F/WorkSans.ttf"

# Wallpapers: neutral blacks with at most one amber accent, as the design system asks.
cp "$PROJECT_DIR/stitch_custom_black_os_ui/desktop_workspace/images/image_1.png" "$W/concrete.png"
S=1920x1080
magick -size $S -seed 7 plasma:'#101010'-'#2a2a29' -blur 0x40 -colorspace Gray -attenuate .12 +noise Gaussian -quality 90 "$W/graphite.jpg"
echo '<svg xmlns="http://www.w3.org/2000/svg" width="1920" height="1080"><defs><radialGradient id="g" cx="0.92" cy="1" r="0.8"><stop offset="0" stop-color="#f59e0b" stop-opacity=".42"/><stop offset=".45" stop-color="#b45309" stop-opacity=".12"/><stop offset="1" stop-color="#050505" stop-opacity="0"/></radialGradient></defs><rect width="1920" height="1080" fill="#070707"/><rect width="1920" height="1080" fill="url(#g)"/></svg>' > "$tmp/ember.svg"
rsvg-convert "$tmp/ember.svg" -o "$tmp/ember.png"
# The noise hides banding in the long gradient.
magick "$tmp/ember.png" -attenuate .05 +noise Gaussian -quality 92 "$W/ember.jpg"
{ echo '<svg xmlns="http://www.w3.org/2000/svg" width="1920" height="1080"><rect width="1920" height="1080" fill="#0a0a0a"/><g stroke="#1d1d1c">'
  for x in $(seq 60 60 1860); do echo "<path d='M$x.5 0V1080'/>"; done; for y in $(seq 60 60 1020); do echo "<path d='M0 $y.5H1920'/>"; done
  echo '</g><rect x="1501" y="721" width="59" height="179" fill="#262626"/><rect x="1561" y="721" width="59" height="119" fill="#f59e0b"/></svg>'; } > "$tmp/grid.svg"
rsvg-convert "$tmp/grid.svg" -o "$W/grid.png"
{ echo '<svg xmlns="http://www.w3.org/2000/svg" width="1920" height="1080"><rect width="1920" height="1080" fill="#050505"/>'
  i=0; for c in 111110 171716 1d1d1c 232322 2a2a29; do y=$((560 + i * 95)); o=$((i % 2 * 160)); echo "<path fill='#$c' d='M0 $y L$((620 + o)) $((y - 130)) L$((1180 - o)) $((y + 20)) L1920 $((y - 170)) V1080 H0z'/>"; i=$((i + 1)); done; echo '</svg>'; } > "$tmp/strata.svg"
rsvg-convert "$tmp/strata.svg" -o "$W/strata.png"
ls -la "$W" "$B/plymouth" "$B/grub"
