#!/bin/bash
set -euo pipefail
root=$(cd "$(dirname "$0")" && pwd)
for sr in 100 101 179; do
  args=(discover -s tests)
  if [ "$sr" = 179 ]; then args+=(-t .); fi
  echo "SR-$sr"
  timeout 90s bwrap --unshare-all --die-with-parent --new-session \
    --ro-bind /usr /usr --ro-bind /lib /lib --ro-bind /lib64 /lib64 \
    --proc /proc --dev /dev --tmpfs /tmp --ro-bind "$root/sr-$sr" /src \
    --chdir /src --clearenv --setenv PATH /usr/bin:/bin --setenv HOME /tmp \
    --setenv TMPDIR /tmp --setenv LANG C.UTF-8 --setenv PYTHONDONTWRITEBYTECODE 1 \
    /usr/bin/python3 -B -m unittest "${args[@]}"
done
