#!/bin/sh
set -eu

stop_suite() {
    trap - INT TERM HUP
    exit 130
}
trap stop_suite INT TERM HUP

usage() {
    printf '%s\n' \
        'Usage: tools/macos-ui-automation/run.sh [--scenario NAME | --suite | --nsh-scenario NAME | --nsh-suite | --list | --self-test] [--artifact-dir ABSOLUTE_DIR]' \
        'GPUI scenarios: onboarding, onboarding-busy, issues, issues-overview, comment-split, relationships, rich-content, comment-confirmation, issue-watch, updates, team, settings, virtualized, alert, assignee, components' \
        'Opt-in NSH fixtures: nsh-onboarding, nsh-workspace, nsh-compact' >&2
}

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(CDPATH= cd -- "$script_dir/../.." && pwd)
if [ "$(uname -s)" != Darwin ]; then
    printf '%s\n' 'macOS UI automation requires Darwin.' >&2
    exit 2
fi
if [ ! -f "$repo_root/Cargo.toml" ] || [ ! -d "$repo_root/.git" ]; then
    printf '%s\n' "could not identify repository root: $repo_root" >&2
    exit 2
fi

scenario=''
suite=0
list=0
self_test=0
nsh_mode=0
nsh_suite=0
nsh_scenario=''
artifact_dir=''
while [ "$#" -gt 0 ]; do
    case "$1" in
        --scenario)
            [ "$#" -ge 2 ] || { usage; exit 2; }
            scenario=$2
            shift 2
            ;;
        --suite)
            suite=1
            shift
            ;;
        --list)
            list=1
            shift
            ;;
        --self-test)
            self_test=1
            shift
            ;;
        --nsh-suite)
            nsh_mode=1
            nsh_suite=1
            shift
            ;;
        --nsh-scenario)
            [ "$#" -ge 2 ] || { usage; exit 2; }
            nsh_mode=1
            nsh_scenario=$2
            shift 2
            ;;
        --artifact-dir)
            [ "$#" -ge 2 ] || { usage; exit 2; }
            artifact_dir=$2
            shift 2
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            usage
            exit 2
            ;;
    esac
done

scenarios='onboarding onboarding-busy issues issues-overview comment-split relationships rich-content comment-confirmation issue-watch updates team settings virtualized alert assignee components'
if [ "$list" -eq 1 ]; then
    if [ -n "$scenario" ] || [ "$suite" -eq 1 ] || [ "$self_test" -eq 1 ] || [ "$nsh_mode" -eq 1 ] || [ -n "$artifact_dir" ]; then
        usage
        exit 2
    fi
    printf '%s\n' onboarding onboarding-busy issues issues-overview comment-split relationships rich-content comment-confirmation issue-watch updates team settings virtualized alert assignee components nsh-onboarding nsh-workspace nsh-compact
    exit 0
fi
if [ "$self_test" -eq 1 ] && { [ -n "$scenario" ] || [ "$suite" -eq 1 ] || [ "$nsh_mode" -eq 1 ]; }; then
    usage
    exit 2
fi
if [ "$nsh_mode" -eq 1 ] && { [ -n "$scenario" ] || [ "$suite" -eq 1 ]; }; then
    usage
    exit 2
fi
if [ "$self_test" -eq 0 ] && { [ "$suite" -eq 1 ] && [ -n "$scenario" ] || [ "$nsh_suite" -eq 1 ] && [ -n "$nsh_scenario" ]; }; then
    usage
    exit 2
fi
if [ "$self_test" -eq 0 ] && [ "$nsh_mode" -eq 0 ] && [ "$suite" -eq 0 ] && [ -z "$scenario" ]; then
    suite=1
fi
if [ "$nsh_mode" -eq 1 ]; then
    case " nsh-onboarding nsh-workspace nsh-compact " in
        *" $nsh_scenario "*) ;;
        *) if [ "$nsh_suite" -eq 0 ]; then printf 'unknown NSH fixture: %s\n' "$nsh_scenario" >&2; exit 2; fi ;;
    esac
fi
if [ -n "$scenario" ]; then
    case " $scenarios " in
        *" $scenario "*) ;;
        *) printf 'unknown scenario: %s\n' "$scenario" >&2; exit 2 ;;
    esac
fi

for tool in cargo codesign plutil xcodebuild; do
    command -v "$tool" >/dev/null 2>&1 || {
        printf 'required tool is not available: %s\n' "$tool" >&2
        exit 2
    }
done
xcodebuild -version >/dev/null

project=$script_dir/JiraDeskUITests.xcodeproj
scheme=JiraDeskUITests
host_path=$repo_root/target/debug/jira-ui-automation-host
plist_template=$script_dir/JiraDeskUITests/JiraDeskUITests-Host-Info.plist
if [ "$nsh_mode" -eq 1 ]; then
    host_path=$repo_root/target/debug/jira-nsh
    plist_template=$script_dir/JiraDeskUITests/JiraDeskNSH-Info.plist
fi

if [ -z "$artifact_dir" ]; then
    run_id=$(date -u '+%Y%m%dT%H%M%SZ')-$$
    artifact_dir=$repo_root/target/ui-automation/$run_id
fi
case "$artifact_dir" in
    /*) ;;
    *) printf '%s\n' '--artifact-dir must be an absolute path' >&2; exit 2 ;;
esac
if [ -L "$artifact_dir" ] || { [ -e "$artifact_dir" ] && [ ! -d "$artifact_dir" ]; }; then
    printf '%s\n' 'artifact directory must not be a symlink or non-directory' >&2
    exit 2
fi
mkdir -p "$artifact_dir"

if [ "$self_test" -eq 1 ]; then
    plutil -lint "$plist_template" >/dev/null
    plutil -lint "$script_dir/JiraDeskUITests/JiraDeskNSH-Info.plist" >/dev/null
    xcodebuild -list -project "$project" >/dev/null
    printf '%s\n' 'XCUITest project self-test passed.'
    exit 0
fi

if [ ! -f "$plist_template" ]; then
    printf '%s\n' "missing host Info.plist: $plist_template" >&2
    exit 2
fi
if [ "$nsh_mode" -eq 1 ]; then
    printf '%s\n' 'Building fixture-only NSH runner…'
    cargo build -p jira-nsh --features ui-automation
else
    printf '%s\n' 'Building deterministic UI automation host…'
    cargo build -p jira-gpui --features ui-automation --bin jira-ui-automation-host
fi
if [ ! -f "$host_path" ] || [ ! -x "$host_path" ]; then
    printf '%s\n' "host build did not produce executable: $host_path" >&2
    exit 2
fi

method_for_scenario() {
    case "$1" in
        onboarding) printf '%s\n' testOnboarding ;;
        onboarding-busy) printf '%s\n' testOnboardingBusy ;;
        issues) printf '%s\n' testIssues ;;
        issues-overview) printf '%s\n' testIssueOverviewDetails ;;
        comment-split) printf '%s\n' testIssueCommentSplitControlGeometry ;;
        relationships) printf '%s\n' testRelationships ;;
        rich-content) printf '%s\n' testRichContent ;;
        comment-confirmation) printf '%s\n' testCommentConfirmationActions ;;
        issue-watch) printf '%s\n' testIssueWatch ;;
        updates) printf '%s\n' testUpdates ;;
        team) printf '%s\n' testTeam ;;
        settings) printf '%s\n' testSettings ;;
        virtualized) printf '%s\n' testVirtualizedCoverage ;;
        alert) printf '%s\n' testAlertComponentSemantics ;;
        assignee) printf '%s\n' testAssigneeListConfirmation ;;
        components) printf '%s\n' testKitComponentSemanticsAndBoundedGeometry ;;
    esac
}

method_for_nsh_scenario() {
    case "$1" in
        nsh-onboarding) printf '%s\n' testNshOnboardingFixture ;;
        nsh-workspace) printf '%s\n' testNshWorkspaceFixture ;;
        nsh-compact) printf '%s\n' testNshCompactWorkspaceFixture ;;
    esac
}

run_one() {
    name=$1
    destination=$artifact_dir/$name
    if [ -e "$destination" ] || [ -L "$destination" ]; then
        printf '%s\n' "refusing to reuse existing scenario artifact directory: $destination" >&2
        return 2
    fi
    mkdir "$destination"

    derived=$destination/DerivedData
    result=$destination/TestResults.xcresult
    printf 'Building XCUITest bundle: %s\n' "$name"
    xcodebuild build-for-testing \
        -project "$project" \
        -scheme "$scheme" \
        -destination "platform=macOS,arch=$(uname -m)" \
        -derivedDataPath "$derived" \
        CODE_SIGNING_ALLOWED=YES \
        CODE_SIGNING_IDENTITY=- \
        CODE_SIGNING_REQUIRED=NO

    products="$derived/Build/Products/Debug"
    app="$products/Jira Desk UI Automation.app"
    data_root="$products/Jira Desk UI Automation Data"
    state_root="$products/Jira Desk UI Automation State"
    runner="$products/JiraDeskUITests-Runner.app"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$data_root" "$state_root"
    if [ "$nsh_mode" -eq 1 ]; then
        executable_name=jira-nsh
    else
        executable_name=jira-ui-automation-host
    fi
    cp "$host_path" "$app/Contents/MacOS/$executable_name"
    chmod 755 "$app/Contents/MacOS/$executable_name"
    cp "$plist_template" "$app/Contents/Info.plist"
    plutil -lint "$app/Contents/Info.plist" >/dev/null
    codesign --force --deep --sign - "$app" >/dev/null
    codesign --verify --deep --strict "$app"
    codesign --verify --deep --strict "$runner"

    if [ "$nsh_mode" -eq 1 ]; then
        method=$(method_for_nsh_scenario "$name")
    else
        method=$(method_for_scenario "$name")
    fi
    printf 'Running XCUITest scenario: %s\n' "$name"
    xcodebuild test-without-building \
            -project "$project" \
            -scheme "$scheme" \
            -destination "platform=macOS,arch=$(uname -m)" \
            -derivedDataPath "$derived" \
            -resultBundlePath "$result" \
            -only-testing:"$scheme/JiraDeskUITests/$method" \
            CODE_SIGNING_ALLOWED=YES \
            CODE_SIGNING_IDENTITY=- \
            CODE_SIGNING_REQUIRED=NO
}

if [ "$nsh_mode" -eq 1 ] && [ "$nsh_suite" -eq 1 ]; then
    failures=0
    for name in nsh-onboarding nsh-workspace nsh-compact; do
        if ! run_one "$name"; then failures=$((failures + 1)); fi
    done
    if [ "$failures" -ne 0 ]; then
        printf '%s\n' "$failures NSH scenario(s) failed; inspect each TestResults.xcresult and DerivedData." >&2
        exit 1
    fi
    printf '%s\n' 'All local NSH XCUITest fixtures passed.'
    exit 0
fi
if [ "$suite" -eq 1 ]; then
    failures=0
    for name in onboarding onboarding-busy issues issues-overview comment-split relationships rich-content comment-confirmation updates team settings virtualized alert assignee components; do
        if ! run_one "$name"; then
            failures=$((failures + 1))
        fi
    done
    if [ "$failures" -ne 0 ]; then
        printf '%s\n' "$failures scenario(s) failed; inspect each TestResults.xcresult and DerivedData." >&2
        exit 1
    fi
    printf '%s\n' 'All local XCUITest scenarios passed.'
    exit 0
fi
if [ "$nsh_mode" -eq 1 ]; then
    run_one "$nsh_scenario"
else
    run_one "$scenario"
fi
