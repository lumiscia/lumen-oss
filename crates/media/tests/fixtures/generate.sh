#!/usr/bin/env bash
# Writes the demux fixtures into ./generated. FFMPEG needs lavfi, libx264 and the native AAC
# encoder. WEBM_FFMPEG (default FFMPEG) needs libvpx-vp9, libopus and the PNG and WAV readers.
set -eu
cd "$(dirname "$0")"
mkdir -p generated
ff=${FFMPEG:-ffmpeg}
webm=${WEBM_FFMPEG:-$ff}
raw=$(mktemp -d)
trap 'rm -rf "$raw"' EXIT
tone="sine=frequency=440:sample_rate=48000:duration=4"
avc() {
  "$ff" -hide_banner -loglevel error -y -f lavfi -i "testsrc2=size=320x180:rate=30:duration=4" -f lavfi -i "$tone" \
    -threads 4 -g 30 -c:v libx264 -preset veryfast "$@"
}
avc -bf 3 -c:a aac -movflags +faststart generated/avc.mp4
avc -bf 3 -c:a aac -use_editlist 0 generated/noedit.mp4
"$ff" -hide_banner -loglevel error -y -itsoffset 0.5 -i generated/avc.mp4 -i generated/avc.mp4 -map 0:v -map 1:a -c copy generated/late.mp4
avc -x264-params open-gop=1:keyint=12:min-keyint=12:scenecut=0:bframes=3:b-adapt=0 -an generated/open.mp4
avc -vf "select='not(eq(mod(n,20),10))'" -fps_mode vfr -bf 3 -c:a aac generated/vfr.mp4
avc -vf "select='not(eq(mod(n,20),10))'" -fps_mode vfr -bf 3 -enc_time_base:v 1/1000 -an generated/rounded.mp4
"$ff" -hide_banner -loglevel error -y -ss 0.391 -i generated/avc.mp4 -t 0.010 -c copy generated/short.mp4
# FFmpeg display rotations are counterclockwise.
"$ff" -hide_banner -loglevel error -y -display_rotation 90 -i generated/avc.mp4 -map 0:v -c copy generated/rotated.mp4

"$ff" -hide_banner -loglevel error -y -f lavfi -i "$tone" "$raw/tone.wav"
mkdir "$raw/cfr" "$raw/alpha"
"$ff" -hide_banner -loglevel error -y -f lavfi -i "testsrc2=size=320x180:rate=30:duration=4" "$raw/cfr/%03d.png"
"$ff" -hide_banner -loglevel error -y -f lavfi -i "testsrc2=size=160x90:rate=30:duration=4,format=rgba,colorchannelmixer=aa=0.5" "$raw/alpha/%03d.png"
vp9() {
  "$webm" -hide_banner -loglevel error -y -framerate 30 -i "$raw/$1/%03d.png" -i "$raw/tone.wav" -threads 4 -g 30 \
    -c:v libvpx-vp9 -deadline realtime -cpu-used 8 -c:a libopus "${@:2}"
}
vp9 cfr -pix_fmt yuv420p -b:v 300k generated/vp9.webm
vp9 alpha -pix_fmt yuva420p -b:v 200k generated/alpha.webm
"$webm" -hide_banner -loglevel error -y -stream_loop 14 -i generated/vp9.webm -map 0:v -c copy generated/long.webm
