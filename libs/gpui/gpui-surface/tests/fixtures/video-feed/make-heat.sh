#!/bin/sh
# The feed looks' synthetic temperature clip: a gray picture computed from numbers alone (ffmpeg's `geq` over a
# `nullsrc`), no camera, no sensor, no recorded footage. Three warm blobs drift over a cool, faintly rippled ground;
# each blob's heat swells and fades a third of a loop apart, so the hottest place jumps from blob to blob. Brighter
# is warmer: a heat look reads the luma as temperature. A 10 s, 640 x 360, 30 fps loop with no sound track; every
# motion has the 10 s period, so the loop meets itself.
#
# H.264 (yuv420p, chroma neutral), +faststart, under 1 MB. Rerun from this folder to remake `heat.mp4`; the bytes
# depend on the ffmpeg build, the frame count, size and rate do not. License: the clip is generated, so it is as free
# as this script (MIT OR Apache-2.0).
set -eu
cd "$(dirname "$0")"
# P: the loop's phase (radians); B(i): blob i's heat, center and spread
P='(2*PI*T/10)'
blob() {
  # $1 phase offset, $2 $3 center, $4 $5 drift, $6 spread
  printf '(110+80*sin(%s+%s))*exp(-(pow(X-(%s+%s*sin(%s+%s)),2)+pow(Y-(%s+%s*cos(%s+%s)),2))/(2*%s*%s))' \
    "$P" "$1" "$2" "$4" "$P" "$1" "$3" "$5" "$P" "$1" "$6" "$6"
}
GROUND='38+5*sin(X/41+Y/67+'"$P"')+3*sin(Y/13)'
LUM="clip($GROUND+$(blob 0 170 150 70 45 38)+$(blob 2.0944 450 120 60 50 32)+$(blob 4.1888 330 270 90 30 44),0,255)"
ffmpeg -hide_banner -loglevel error -y \
  -f lavfi -i "nullsrc=size=640x360:rate=30:duration=10" \
  -vf "geq=lum='$LUM':cb=128:cr=128,format=yuv420p" \
  -an -r 30 -frames:v 300 \
  -c:v libx264 -preset slow -crf 26 -pix_fmt yuv420p -profile:v high -movflags +faststart \
  heat.mp4
ffprobe -v error -count_frames -select_streams v:0 \
  -show_entries stream=width,height,r_frame_rate,nb_read_frames -of csv=p=0 heat.mp4
wc -c < heat.mp4
