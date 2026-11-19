#!/usr/bin/env bash
# Virtual audio sinks for QSSTV, bridged to the FT-991A USB codec via PipeWire/Pulse.
#
#   radio RX audio --> [qsstv_rx sink] --monitor--> QSSTV input
#   QSSTV output   --> [qsstv_tx sink] --monitor--> radio TX audio
#
# In QSSTV (Options > Configuration > Sound, Pulse):
#   input  = "Monitor of QSSTV RX"
#   output = "QSSTV TX"
#
# Usage: qsstv_sink.sh up|down|status
# Override the radio devices with RADIO_SRC / RADIO_SINK.

RADIO_SRC="${RADIO_SRC:-alsa_input.usb-Burr-Brown_from_TI_USB_Audio_CODEC-00.analog-stereo}"
RADIO_SINK="${RADIO_SINK:-alsa_output.usb-Burr-Brown_from_TI_USB_Audio_CODEC-00.analog-stereo}"
TAG="qsstv_sink"   # marks our modules so 'down' only removes ours

modules() { pactl list short modules | awk -v t="$TAG" '$0 ~ t {print $1}'; }

up() {
    if [ -n "$(modules)" ]; then echo "already up"; status; return 0; fi
    pactl list short sources | grep -q "^[0-9]*[[:space:]]$RADIO_SRC[[:space:]]" ||
        { echo "radio source not found: $RADIO_SRC (radio on/USB plugged in?)" >&2; exit 1; }

    pactl load-module module-null-sink sink_name=qsstv_rx \
        sink_properties="device.description=\"QSSTV-RX\" $TAG=1" \
        rate=48000 channels=2 >/dev/null || exit 1
    pactl load-module module-null-sink sink_name=qsstv_tx \
        sink_properties="device.description=\"QSSTV-TX\" $TAG=1" \
        rate=48000 channels=1 channel_map=mono >/dev/null || exit 1  # mono: QSSTV only drives the left channel, mono upmixes to both

    # radio -> RX sink ; TX sink monitor -> radio
    pactl load-module module-loopback source="$RADIO_SRC" sink=qsstv_rx \
        latency_msec=50 source_dont_move=true sink_dont_move=true \
        sink_input_properties="$TAG=1" >/dev/null
    pactl load-module module-loopback source=qsstv_tx.monitor sink="$RADIO_SINK" \
        latency_msec=50 source_dont_move=true sink_dont_move=true \
        sink_input_properties="$TAG=1" >/dev/null
    echo "up"; status
}

down() {
    # unload in reverse order so loopbacks go before the sinks
    for m in $(modules | tac); do pactl unload-module "$m"; done
    # modules loaded without our tag in module args: remove by name
    pactl list short modules | awk '/module-null-sink/ && /qsstv_(rx|tx)/ {print $1}' |
        while read -r m; do pactl unload-module "$m"; done
    echo "down"
}

status() {
    pactl list short sinks   | grep qsstv || echo "no qsstv sinks"
    pactl list short sources | grep qsstv
}

case "${1:-}" in
    up) up ;;
    down) down ;;
    status) status ;;
    *) echo "usage: $0 up|down|status" >&2; exit 2 ;;
esac
