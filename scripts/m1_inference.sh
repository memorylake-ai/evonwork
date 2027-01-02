#!/bin/sh
# Called only by the fixed evonci SSH command. No paths or scripts from SSH.
set -eu
umask 077
export PATH=/usr/bin:/bin:/usr/sbin:/sbin LC_ALL=C
test "$(id -un)" = evonci
case " $(id -Gn) " in *' admin '*) exit 1;; esac
test "$(sysctl -n kern.hv_vmm_present)" = 0
test "$(sysctl -n hw.memsize)" = 17179869184
test "$(sysctl -n machdep.cpu.brand_string)" = 'Apple M1 Pro'
base="$HOME/.evonwork-ci"
weights="$base/iq1-research-v1"
mkdir -p "$weights"
mkdir "$base/busy" || exit 1
trap 'rm -f "$base/busy/input"; rmdir "$base/busy"' EXIT
trap 'exit 1' HUP INT TERM
case "$1" in
    iq1-info)
        echo live-v1
        for f in evon-00001-of-00002.gguf evon-00002-of-00002.gguf evon-iq1.json; do
            if test -f "$weights/$f"; then shasum -a 256 "$weights/$f" | cut -d' ' -f1; fi
        done
        exit 0 ;;
    iq1-first)
        file=evon-00001-of-00002.gguf
        size=10131267680
        sha=8bafb60f164c7da5b4e65df029e2c443fbf173764769bf9d6d43f5e8fbf6d934 ;;
    iq1-second)
        file=evon-00002-of-00002.gguf
        size=11520258240
        sha=419b93856e79a6f2338160d98d3b6b75042c57786af92c3010405b7b808dc4b4 ;;
    iq1-manifest)
        file=evon-iq1.json
        size=417
        sha=13c16f4596ec87be6103e43d623a7ee2ec5601834718dd9417ecc42c16dba5c8 ;;
    run)
        # The parent already verified the DMG, signing team and source.
        engine="$2/Contents/Resources/local-engine"
        env -i HOME="$HOME" PATH="$PATH" LC_ALL=C \
          "$engine/python/bin/python3.12" -ISB "$HOME/.ssh/evonwork-live/scripts/m1_inference.py" \
          "$engine" "$3" "$4" "$5" "$6" "$weights" "$7" </dev/null
        exit 0 ;;
    *) exit 1 ;;
esac
test "$(df -k "$base" | awk 'NR==2 {print $4}')" -gt "$((size/1024 + 6291456))"
(ulimit -f "$((size/512 + 1))" && cat > "$base/busy/input")
test "$(stat -f %z "$base/busy/input")" = "$size"
test "$(shasum -a 256 "$base/busy/input" | cut -d' ' -f1)" = "$sha"
mv "$base/busy/input" "$weights/$file"
echo "$sha"
