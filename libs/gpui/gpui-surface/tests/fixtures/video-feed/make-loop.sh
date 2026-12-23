#!/bin/sh
# The video feed's test clip, made from ffmpeg's own synthetic sources and nothing else (no
# camera, no microphone, no downloaded or recorded footage). A 10 s, 640 x 360, 30 fps loop with no sound track:
#
# - left, 400 x 360: `mandelbrot` zooming in for 5 s, then the same 5 s reversed, so the loop meets itself;
# - right, 240 x 360: `cellauto` (rule 110, a seeded random first row) scrolling, ping-ponged the same way;
# - over the left, bottom corner: `testsrc2` at 160 x 90 (its moving pattern and its own frame clock), 10 s straight.
#
# H.264 (yuv420p, the profile AVFoundation and every browser read), +faststart, under 1 MB. Rerun from this folder to
# remake `loop.mp4`; the bytes depend on the ffmpeg build, the frame count, size and rate do not (the reader test pins
# those). License: the clip is generated, so it is as free as this script (MIT OR Apache-2.0).
set -eu
cd "$(dirname "$0")"
ffmpeg -hide_banner -loglevel error -y \
  -f lavfi -i "mandelbrot=size=400x360:rate=30:start_scale=3:end_scale=0.3:inner=convergence:bailout=10:maxiter=1024" \
  -f lavfi -i "cellauto=rule=110:size=240x360:rate=30:random_fill_ratio=0.5:random_seed=20:scroll=1" \
  -f lavfi -i "testsrc2=size=160x90:rate=30:duration=10" \
  -filter_complex "\
[0:v]trim=duration=5,setpts=PTS-STARTPTS[m];\
[1:v]trim=duration=5,setpts=PTS-STARTPTS,format=yuv420p,colorchannelmixer=rr=0.2:gg=0.9:bb=1.0[c];\
[m][c]hstack=inputs=2,format=yuv420p,split[f][b];\
[b]reverse[r];\
[f][r]concat=n=2:v=1:a=0,setpts=N/30/TB[loop];\
[loop][2:v]overlay=x=12:y=258:shortest=1,format=yuv420p[out]" \
  -map "[out]" -an -r 30 -frames:v 300 \
  -c:v libx264 -preset slow -crf 30 -pix_fmt yuv420p -profile:v high -movflags +faststart \
  loop.mp4
ffprobe -v error -count_frames -select_streams v:0 \
  -show_entries stream=width,height,r_frame_rate,nb_read_frames -of csv=p=0 loop.mp4
wc -c < loop.mp4
