#!/usr/bin/env bash
# Opt-in local feasibility probe only. Never attach to an existing browser,
# mount a private home, enable networking, or disable Chromium's sandbox.
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
umask 077
out="${1:-target/browser-isolation-probe}"
mkdir -- "$out"
browser=/snap/chromium/current/usr/lib/chromium-browser
if [[ ! -x /usr/bin/bwrap || ! -x "$browser/chrome" ]]; then
  echo "BLOCKED: the expected Bubblewrap/Chromium runtime is not installed."
  exit 2
fi
for mode in default namespace; do
  flags=()
  if [[ "$mode" = namespace ]]; then
    # Chromium documents a namespace alternative to its setuid helper.
    # This is not --no-sandbox. Abort if neither supported mode works.
    flags+=(--disable-setuid-sandbox)
  fi
  rc=0
  timeout 25s /usr/bin/bwrap --unshare-all --die-with-parent --new-session --clearenv \
    --setenv PATH /usr/bin:/bin --setenv HOME /tmp/home --setenv XDG_RUNTIME_DIR /tmp/runtime \
    --setenv LANG C.UTF-8 --ro-bind /usr /usr --ro-bind /lib /lib --ro-bind /lib64 /lib64 \
    --ro-bind /bin /bin --ro-bind "$browser" /browser \
    --proc /proc --dev /dev --tmpfs /tmp --dir /tmp/home --dir /tmp/runtime \
    --dir /etc --ro-bind /etc/fonts /etc/fonts --chdir /tmp \
    /browser/chrome --headless "${flags[@]}" --user-data-dir=/tmp/profile \
    --disable-dev-shm-usage --disable-background-networking --no-first-run --no-default-browser-check \
    --dump-dom 'data:text/html,<p>synthetic isolated fixture</p>' >"$out/$mode.log" 2>&1 || rc=$?
  if [[ "$rc" = 0 ]] && grep -q '<p>synthetic isolated fixture</p>' "$out/$mode.log"; then
    echo "FEASIBLE: $mode rendered the disposable fixture. Further sandbox and egress verification required."
    exit 0
  fi
  printf 'BLOCKED: %s mode exit %s\n' "$mode" "$rc"
done
echo "BLOCKED: no supported isolated browser runtime. Do not bypass sandboxing."
exit 1
