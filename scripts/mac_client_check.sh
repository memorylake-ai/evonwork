#!/bin/sh
# Executed by the release owner on each physical Mac. Standard input carries
# the reviewed DMG or one pinned IQ1 shard. Keep stdout machine readable and free of identifiers.
set -eu
export PATH=/usr/bin:/bin:/usr/sbin:/sbin LC_ALL=C
umask 077
# The M1 Pro installs this script behind a forced SSH command. Accept no shell
# fragments, file paths or executable names from the connecting client.
if test "$#" = 0; then
    set -f
    # Split the protocol fields only. Glob expansion is off.
    # shellcheck disable=SC2086
    set -- m1-pro-16 ${SSH_ORIGINAL_COMMAND:-}
    case "$#:${2:-}" in
        2:inventory) set -- m1-pro-16 ;;
        2:iq1-info|2:iq1-first|2:iq1-second|2:iq1-manifest)
            exec /bin/sh "$HOME/.ssh/evonwork-live/scripts/m1_inference.sh" "$2" ;;
        5:check|5:iq1|5:iq1-startup|5:iq1-tools|5:iq1-work)
            mode=$2
            case "$3$4$5" in *[!a-zA-Z0-9.-]*) exit 1;; esac
            case "$3$4" in *[!a-f0-9]*) exit 1;; esac
            test "${#3}" = 64 && test "${#4}" = 40 || exit 1
            set -- m1-pro-16 "$3" "$4" "$5" ;;
        *) exit 1;;
    esac
fi
test "$(uname -s)" = Darwin
test "$(uname -m)" = arm64
guest=$(sysctl -n kern.hv_vmm_present)
test "$guest" = 0
chip=$(sysctl -n machdep.cpu.brand_string)
ram=$(sysctl -n hw.memsize)
model=$(sysctl -n hw.model)
case "$model" in *Virtual*|'') exit 1;; esac
case "$1:$chip:$ram" in
    'm1-pro-16:Apple M1 Pro:17179869184')
        test "$(id -un)" = evonci
        case " $(id -Gn) " in *' admin '*) exit 1;; esac ;;
    'm2-max-96:Apple M2 Max:103079215104') ;;
    *) echo "Unexpected physical Mac for $1" >&2; exit 1;;
esac
printf '%s\t%s\t%s\t%s\t%s\n' "$chip" "$ram" "$model" "$(sw_vers -productVersion)" "$(sw_vers -buildVersion)"
test "$#" != 1 || exit 0

root=$(mktemp -d /private/tmp/evonwork-mac.XXXXXXXX)
volume="$root/volume"
image="$root/EvonWork.dmg"
cleanup() {
    if test -n "${mounted:-}"; then
        hdiutil detach "$volume" >&2 || exit 1
    fi
    rm -rf "$root"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
mkdir "$volume" "$root/home"
(ulimit -f 2097152 && cat > "$image")
digest=$(shasum -a 256 "$image")
test "${digest%% *}" = "$2"
echo sha256
codesign --verify --strict "$image"
spctl --assess --type open --context context:primary-signature "$image"
echo disk-image
hdiutil attach -readonly -nobrowse -mountpoint "$volume" "$image" >&2
mounted=yes
app="$volume/EvonWork.app"
test "$(readlink "$volume/Applications")" = /Applications
codesign --verify --strict -R '=anchor apple generic and certificate leaf[subject.OU] = "9G82U8LM4Y" and identifier "app.evoninfer.studio"' "$app"
codesign --verify --deep --strict "$app"
spctl --assess --type execute "$app"
echo signed-app
plist="$app/Contents/Info.plist"
test "$(plutil -extract EvonSourceCommit raw "$plist")" = "$3"
test "v$(plutil -extract CFBundleShortVersionString raw "$plist")" = "$4"
echo identity
if test "${mode:-}" = iq1 || test "${mode:-}" = iq1-startup || test "${mode:-}" = iq1-tools || test "${mode:-}" = iq1-work; then
    /bin/sh "$HOME/.ssh/evonwork-live/scripts/m1_inference.sh" run "$app" "$image" "$2" "$3" "$4" "$mode"
    exit 0
fi
cd "$root/home"
offline() {
    env -i HOME="$PWD" TMPDIR="$PWD" PATH="$PATH" LC_ALL=C \
        sandbox-exec -p '(version 1)(allow default)(deny network*)' "$@" </dev/null >&2
}
offline "$app/Contents/Resources/evoninfer-client-host" selftest
echo client-host
offline "$app/Contents/Resources/harness/evonbot" --version
echo work-cli
