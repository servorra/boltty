#!/bin/sh
# The gates' Vulkan driver, sourced by the gate scripts. With BOLTTY_LAVAPIPE_ICD naming a lavapipe ICD file, Vulkan
# goes through that software driver; otherwise through the system's default drivers. One line on stderr says which,
# so every gate's log names the renderer it ran on. scripts/boltty_gate_app.py render_env does the same for the
# Python gates.
if [ -n "${BOLTTY_LAVAPIPE_ICD:-}" ]; then
    if [ ! -f "$BOLTTY_LAVAPIPE_ICD" ]; then
        echo "FAIL: BOLTTY_LAVAPIPE_ICD names no file: $BOLTTY_LAVAPIPE_ICD" >&2
        exit 1
    fi
    export VK_DRIVER_FILES="$BOLTTY_LAVAPIPE_ICD" VK_ICD_FILENAMES="$BOLTTY_LAVAPIPE_ICD"
    echo "render: lavapipe $BOLTTY_LAVAPIPE_ICD" >&2
else
    unset VK_DRIVER_FILES VK_ICD_FILENAMES
    echo "render: default Vulkan drivers" >&2
fi
export LIBGL_ALWAYS_SOFTWARE="${LIBGL_ALWAYS_SOFTWARE:-1}"
