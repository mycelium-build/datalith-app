#!/bin/sh
set -eu
# Prepare the pinned GPUI Android backend before compiling the NativeActivity bridge.
# Git hooks export the parent repository's GIT_DIR and index. Clear them
# before discovering this worktree or running Git in the backend checkout.
for variable in $(git rev-parse --local-env-vars); do
    unset "$variable"
done
cd "$(dirname "$0")"
root=$(git rev-parse --show-toplevel)
backend="$root/target/android/gpui-mobile"
rev=7548ebc4b24f00494af9976af8852c7163ded9ce
if ! test -d "$backend/.git"; then
    git init -q "$backend"
fi
if ! git -C "$backend" cat-file -e "$rev^{commit}" 2>/dev/null; then
    git -C "$backend" fetch --depth=1 https://github.com/longbridge/gpui-mobile "$rev"
fi
git -C "$backend" checkout -q --detach "$rev"
test "$(git -C "$backend" rev-parse HEAD)" = "$rev"
if ! git -C "$backend" apply --reverse --check "$PWD/gpui-mobile.patch" 2>/dev/null; then
    git -C "$backend" apply "$PWD/gpui-mobile.patch"
fi
if ! git -C "$backend" apply --reverse --check "$PWD/android-dispatch.patch" 2>/dev/null; then
    git -C "$backend" apply "$PWD/android-dispatch.patch"
fi
# Report the status and navigation bars to GPUI, so content stays clear of them.
if ! git -C "$backend" apply --reverse --check "$PWD/android-insets.patch" 2>/dev/null; then
    git -C "$backend" apply "$PWD/android-insets.patch"
fi
# Two fingers pinch: GPUI's touch recognizer sees one finger at a time.
if ! git -C "$backend" apply --reverse --check "$PWD/android-pinch.patch" 2>/dev/null; then
    git -C "$backend" apply "$PWD/android-pinch.patch"
fi
# Hand the app each touch with the time the screen sampled it, for flings.
if ! git -C "$backend" apply --reverse --check "$PWD/android-touch-time.patch" 2>/dev/null; then
    git -C "$backend" apply "$PWD/android-touch-time.patch"
fi
# Let the focused GPUI editor handle the Android keyboard's Return action.
if ! git -C "$backend" apply --reverse --check "$PWD/android-return.patch" 2>/dev/null; then
    git -C "$backend" apply "$PWD/android-return.patch"
fi
