#!/bin/sh
set -eu

script_dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(CDPATH='' cd -- "$script_dir/../../.." && pwd)
build_script="$repo_root/packaging/macos/build-dmg.sh"
test_root=$(mktemp -d "${TMPDIR:-/tmp}/jira-dmg-test.XXXXXXXX")
cleanup() {
    rm -rf "$test_root"
}
trap cleanup EXIT HUP INT TERM

stub="$test_root/hdiutil"
cat > "$stub" <<'EOF'
#!/bin/sh
set -eu

count=$(cat "$HDIUTIL_TEST_STATE")
count=$((count + 1))
printf '%s\n' "$count" > "$HDIUTIL_TEST_STATE"
output=''
for argument do
    output=$argument
done
after_partial() {
    : > "$output"
    exit 1
}
case "$HDIUTIL_TEST_MODE" in
    busy-success)
        if [ "$count" -eq 1 ]; then
            printf '%s\n' 'hdiutil: create failed: Resource busy' >&2
            after_partial
        fi
        if [ -e "$output" ] || [ -L "$output" ]; then
            printf '%s\n' 'test hdiutil: stale partial DMG was not removed before retry' >&2
            exit 2
        fi
        : > "$output"
        printf '%s\n' 'hdiutil: create succeeded' >&2
        ;;
    non-transient)
        printf '%s\n' 'hdiutil: create failed: Permission denied' >&2
        after_partial
        ;;
    busy-exhausted)
        printf '%s\n' 'hdiutil: create failed: Resource busy' >&2
        after_partial
        ;;
    *)
        printf 'unexpected test mode: %s\n' "$HDIUTIL_TEST_MODE" >&2
        exit 2
        ;;
esac
EOF
chmod 755 "$stub"

assert_eq() {
    expected=$1
    actual=$2
    message=$3
    [ "$expected" = "$actual" ] || {
        printf 'assertion failed: %s (expected %s, got %s)\n' "$message" "$expected" "$actual" >&2
        exit 1
    }
}

run_helper() {
    mode=$1
    case_dir="$test_root/$mode"
    mkdir "$case_dir"
    state="$case_dir/state"
    printf '0\n' > "$state"
    staging="$case_dir/staging"
    mkdir "$staging"
    dmg="$case_dir/result.dmg"
    log="$case_dir/hdiutil.log"
    stderr="$case_dir/stderr"
    if HDIUTIL_BIN="$stub" \
        HDIUTIL_TEST_MODE="$mode" \
        HDIUTIL_TEST_STATE="$state" \
        JIRA_DMG_TEST_HELPER_ONLY=1 \
        sh "$build_script" "$dmg" "$staging" "$log" 2>"$stderr"; then
        status=0
    else
        status=$?
    fi
    printf '%s\n' "$status"
}

status=$(run_helper busy-success)
assert_eq 0 "$status" 'Resource busy should retry and then succeed'
assert_eq 2 "$(cat "$test_root/busy-success/state")" 'Resource busy should use two attempts'
[ -f "$test_root/busy-success/result.dmg" ]
grep -Fq 'Resource busy' "$test_root/busy-success/stderr"
grep -Fq 'create succeeded' "$test_root/busy-success/stderr"
grep -Fq 'retrying attempt 2 of 3' "$test_root/busy-success/stderr"

status=$(run_helper non-transient)
assert_eq 1 "$status" 'Non-transient failures should be returned'
assert_eq 1 "$(cat "$test_root/non-transient/state")" 'Non-transient failures should not retry'
grep -Fq 'Permission denied' "$test_root/non-transient/stderr"

status=$(run_helper busy-exhausted)
assert_eq 1 "$status" 'Retry exhaustion should fail'
assert_eq 3 "$(cat "$test_root/busy-exhausted/state")" 'Retry exhaustion should stop at three attempts'
assert_eq 3 "$(grep -c '^hdiutil: create failed: Resource busy$' "$test_root/busy-exhausted/stderr")" \
    'Retry exhaustion should preserve each Resource busy diagnostic'
assert_eq 2 "$(grep -c '^hdiutil create reported Resource busy; retrying attempt' "$test_root/busy-exhausted/stderr")" \
    'Retry exhaustion should report each retry'

# Run the real entry point against an isolated, synthetic release tree.
fixture="$test_root/fixture"
tools="$test_root/tools"
mkdir -p "$tools" "$fixture/packaging/macos" "$fixture/assets/app-icon" "$fixture/target/release"
cp "$build_script" "$fixture/packaging/macos/"
touch "$fixture/packaging/macos/Info.plist" "$fixture/assets/app-icon/dev.jiradesk.JiraDesk.svg"
touch "$fixture/target/release/jira-nsh"
chmod 755 "$fixture/target/release/jira-nsh"
cat > "$tools/stub" <<'EOF'
#!/bin/sh
set -eu
case "${0##*/}:$1" in
    uname:-s) echo Darwin ;;
    uname:-m) echo "$HOST_ARCH" ;;
    cargo:build) exit 0 ;;
    lipo:-archs)
        [ "$2" = "$PWD/target/release/jira-nsh" ]
        echo "$BINARY_ARCHS"
        ;;
    *) exit 2 ;;
esac
EOF
chmod 755 "$tools/stub"
for tool in uname cargo lipo sips iconutil codesign plutil shasum hdiutil; do
    ln -s stub "$tools/$tool"
done

expect_arch_failure() (
    cd "$fixture"
    host=$1 binary=$2 diagnostic=$3
    shift 3
    if env -i PATH="$tools:/usr/bin:/bin" HOST_ARCH="$host" BINARY_ARCHS="$binary" \
        sh packaging/macos/build-dmg.sh "$@" 2>stderr; then
        echo "unexpected packaging success for $host host and $binary binary" >&2
        exit 1
    fi
    grep -Fq "$diagnostic" stderr || { cat stderr >&2; exit 1; }
)

expect_arch_failure x86_64 arm64 'requires a native Apple silicon (arm64) host'
expect_arch_failure arm64 x86_64 'release binary must be arm64 only (got x86_64)' --skip-build
expect_arch_failure arm64 'x86_64 arm64' 'release binary must be arm64 only (got x86_64 arm64)'

printf '%s\n' 'build-dmg architecture and hdiutil retry tests passed.'
