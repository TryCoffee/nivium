#!/bin/bash
# A sound card for a test desktop that nobody hears, so that pages play as they do on a real computer. For `do` in a run's
# script, before the engine that plays starts: Gecko does not look again. Only in a test desktop: its own PipeWire, which knows no hardware and ends with it.
[[ "$XDG_RUNTIME_DIR" = /tmp/latency.* && "$LATENCY_BENCH" = "$XDG_RUNTIME_DIR" && -S "$SWAYSOCK" ]] || exit 1
[ -S "$XDG_RUNTIME_DIR/pulse/native" ] && exit 0
export XDG_CONFIG_HOME=$XDG_RUNTIME_DIR/sound XDG_STATE_HOME=$XDG_RUNTIME_DIR/sound DBUS_SESSION_BUS_ADDRESS=disabled: ; unset PIPEWIRE_REMOTE PULSE_SERVER; mkdir -p "$XDG_CONFIG_HOME"
wait_for() { for _ in $(seq 50); do "$@" > /dev/null 2>&1 && return; sleep .1; done; exit 1; }
pipewire > /dev/null 2>&1 & all=$!; wait_for [ -S "$XDG_RUNTIME_DIR/pipewire-0" ]
wireplumber -p policy > /dev/null 2>&1 & all="$all $!"; pipewire-pulse > /dev/null 2>&1 & all="$all $!"; wait_for [ -S "$XDG_RUNTIME_DIR/pulse/native" ]
pw-cli create-node adapter '{ factory.name=support.null-audio-sink node.name=silence media.class=Audio/Sink object.linger=true audio.position=[FL FR] }' > /dev/null 2>&1
(while [ -S "$SWAYSOCK" ]; do sleep 1; done; kill $all) > /dev/null 2>&1 &
exit 0
