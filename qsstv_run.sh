#!/usr/bin/env bash
# Start the virtual sinks (if needed) and launch QSSTV bound to them.
# Also re-points QSSTV's serial ports at the radio's CP2105 by-id links, since
# the ttyUSB numbers change whenever the radio's USB reconnects.
"$(dirname "$0")/qsstv_sink.sh" up >/dev/null || exit 1

CONF="$HOME/.config/ON4QZ/qsstv_9.0.conf"
BYID=/dev/serial/by-id
CAT_PORT=$(readlink -f "$BYID"/usb-Silicon_Labs_CP2105*-if00-port0 2>/dev/null)  # Enhanced: CAT
PTT_PORT=$(readlink -f "$BYID"/usb-Silicon_Labs_CP2105*-if01-port0 2>/dev/null)  # Standard: RTS PTT

if pgrep -x qsstv >/dev/null; then
    echo "qsstv already running; not touching its config (it rewrites it on exit)" >&2
elif [ -f "$CONF" ] && [ -c "$CAT_PORT" ] && [ -c "$PTT_PORT" ]; then
    sed -i -e "s|^serialPort=.*|serialPort=$CAT_PORT|" \
           -e "s|^pttSerialPort=.*|pttSerialPort=$PTT_PORT|" "$CONF"
    echo "serial ports: CAT=$CAT_PORT PTT=$PTT_PORT" >&2
else
    echo "warning: CP2105 ports not found; leaving QSSTV serial config alone" >&2
fi

# Watchdog: if the radio's USB reconnects the audio loopbacks die; re-create them.
(
    while sleep 3; do "$(dirname "$0")/qsstv_sink.sh" up >/dev/null 2>&1; done
) &
WATCHDOG=$!
trap 'kill $WATCHDOG 2>/dev/null' EXIT

PULSE_SOURCE=qsstv_rx.monitor PULSE_SINK=qsstv_tx qsstv "$@"
