#!/usr/bin/env bash
# Regenerates the committed demux fixtures in this directory, and next to each one the packets
# ffprobe reads from it (`<file>.v.csv`, `<file>.a.csv`: pts_time,size,pos,flags), which the tests
# compare against. FFMPEG and FFPROBE default to the ones on PATH; they need lavfi, libx264, the
# native AAC encoder, libvpx-vp9, libopus, the native Vorbis encoder and the PNG and WAV readers. The committed files came
# from Ubuntu 24.04's FFmpeg 6.1.
set -eu
cd "$(dirname "$0")"
ff=${FFMPEG:-ffmpeg}
probe=${FFPROBE:-ffprobe}
raw=$(mktemp -d)
trap 'rm -rf "$raw"' EXIT
run() { "$ff" -hide_banner -loglevel error -y "$@"; }
tone="sine=frequency=440:sample_rate=48000:duration=4"
avc() {
  run -f lavfi -i "testsrc2=size=64x36:rate=${RATE:-30}:duration=${SECONDS_LONG:-4}" -f lavfi -i "$tone" \
    -threads 1 -g 30 -c:v libx264 -preset veryfast -crf 45 -ac 1 -b:a 24k -fflags +bitexact "$@"
}
# H.264 with three reordered B-frames and AAC whose priming an edit list trims.
avc -bf 3 -c:a aac -movflags +faststart avc.mp4
avc -bf 3 -c:a aac -use_editlist 0 noedit.mp4
# The picture starts half a second after the sound.
run -itsoffset 0.5 -i avc.mp4 -i avc.mp4 -map 0:v -map 1:a -c copy -fflags +bitexact late.mp4
avc -x264-params open-gop=1:keyint=12:min-keyint=12:scenecut=0:bframes=3:b-adapt=0 -an open.mp4
# Every twentieth frame from the tenth is dropped; rounded.mp4 stores millisecond timestamps.
avc -vf "select='not(eq(mod(n,20),10))'" -fps_mode vfr -bf 3 -c:a aac vfr.mp4
avc -vf "select='not(eq(mod(n,20),10))'" -fps_mode vfr -bf 3 -enc_time_base:v 1/1000 -an rounded.mp4
# Ten milliseconds whose audio edit starts inside a packet.
run -ss 0.391 -i avc.mp4 -t 0.010 -c copy -fflags +bitexact short.mp4
# FFmpeg display rotations are counterclockwise.
run -display_rotation 90 -i avc.mp4 -map 0:v -c copy -fflags +bitexact rotated.mp4
# 30000/1001 with BT.709 tags and 4:3 pixels.
RATE=30000/1001 SECONDS_LONG=2.002 avc -bf 3 -an -vf setsar=4/3 -color_primaries bt709 -color_trc bt709 \
  -colorspace bt709 -color_range tv ntsc.mp4

run -f lavfi -i "$tone" -ac 1 "$raw/tone.wav"
mkdir "$raw/cfr" "$raw/alpha"
run -f lavfi -i "testsrc2=size=64x36:rate=30:duration=4" "$raw/cfr/%03d.png"
run -f lavfi -i "testsrc2=size=32x18:rate=30:duration=4,format=rgba,colorchannelmixer=aa=0.5" "$raw/alpha/%03d.png"
# Opus pre-skip is CodecDelay; 4 s of sound after it ends in a final DiscardPadding.
vp9() {
  run -framerate 30 -i "$raw/$1/%03d.png" -i "$raw/tone.wav" -threads 1 -g 30 \
    -c:v libvpx-vp9 -deadline realtime -cpu-used 8 -crf 63 -b:v 0 -c:a libopus -b:a 12k -fflags +bitexact "${@:2}"
}
vp9 cfr -pix_fmt yuv420p -color_primaries bt709 -color_trc bt709 -colorspace bt709 vp9.webm
vp9 alpha -pix_fmt yuva420p alpha.webm
# A minute of video exercises streaming across several Clusters with Cues at the end.
# Compare each repetition directly with the packets in vp9.webm.
run -stream_loop 14 -i vp9.webm -map 0:v -c copy -fflags +bitexact long.webm
# A second of VP9 with Vorbis sound, which the index leaves out.
run -i vp9.webm -i "$raw/tone.wav" -map 0:v -map 1:a -t 1 -c:v copy -c:a vorbis -strict experimental -ac 2 \
  -b:a 32k -fflags +bitexact vorbis.webm
# Files the index refuses: sound alone, and VP8.
run -i "$raw/tone.wav" -t 0.5 -c:a aac -b:a 24k -fflags +bitexact sound.mp4
run -i "$raw/tone.wav" -t 0.5 -c:a libopus -b:a 12k -fflags +bitexact sound.webm
run -framerate 30 -i "$raw/cfr/%03d.png" -frames:v 3 -c:v libvpx -fflags +bitexact vp8.webm

for file in *.mp4 *.webm; do
  case $file in sound.* | vp8.* | long.webm) continue ;; esac
  for stream in v a; do
    # The index leaves out Vorbis sound, so its packets are not compared.
    [ "$file.$stream" = vorbis.webm.a ] && continue
    rows=$("$probe" -v error -select_streams "$stream:0" -show_entries packet=pts_time,size,pos,flags -of csv=p=0 "$file")
    if [ -n "$rows" ]; then printf '%s\n' "$rows" >"$file.$stream.csv"; else rm -f "$file.$stream.csv"; fi
  done
done
