#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")"
mkdir -p generated
ff=${FFMPEG:-ffmpeg}
encode() {
  "$ff" -hide_banner -loglevel error -y -f lavfi -i "$1" -f lavfi -i sine=frequency=440:sample_rate=48000:duration=4 \
    -threads 4 -g 30 -color_range tv -colorspace bt709 -color_primaries bt709 -color_trc bt709 "${@:2}"
}
video="testsrc2=size=${SIZE:-1280x720}:rate=30:duration=4"
encode "$video" -c:v libx264 -preset veryfast -bf 3 -c:a aac -movflags +faststart generated/avc.mp4
encode "$video" -vf "select='not(eq(mod(n,20),10))'" -fps_mode vfr -c:v libx264 -preset veryfast -bf 3 -c:a aac generated/vfr.mp4
encode "$video" -c:v libvpx-vp9 -deadline realtime -cpu-used 6 -b:v 2M -c:a libopus generated/vp9.webm
encode "testsrc2=size=320x180:rate=30:duration=4,format=yuva420p,colorchannelmixer=aa=0.5,format=yuva420p" -c:v libvpx-vp9 -deadline realtime -cpu-used 6 -b:v 500k -c:a libopus generated/alpha.webm

for file in avc.mp4 vp9.webm; do
  "$ff" -hide_banner -loglevel error -y -stream_loop 14 -i "generated/$file" -map 0:v -c copy "generated/long.${file##*.}"
done
