#!/usr/bin/env bash
# Runs the full pre-commit gate on a Windows machine over ssh, from a worktree
# on Linux or macOS. See docs/windows-check.md.
#   scripts/windows-check.sh <ssh-host>         the commits on this worktree's HEAD
#   scripts/windows-check.sh <ssh-host> main    current main on GitHub
set -u

# Refused by Windows over ssh for a standard user, not broken in Skein; the
# doc has the reasons. Sorted (LC_ALL=C).
known='a_restarted_daemon_runs_its_harnesses_with_no_client
a_stop_request_ends_the_daemon_and_its_harness
diff_ignores_directory_link_and_still_reports_real_changes
dispatch::remote_scope::tests::a_junction_out_of_the_root_is_refused
opencode_sidecar::tests::sweep_kills_a_matching_orphan_and_spares_a_mismatch
setting::on_and_off_while_running_keep_pairings_and_harnesses
status_ignores_directory_link
tests::smoke_samples_in_range
workspaces::tests::browse_omits_a_symlink_to_outside_and_refuses_to_enter_it'
# Same reason, but these fail only now and then, so both outcomes are fine.
sometimes='opencode_sidecar::tests::stop_takes_the_childs_descendants_with_it'

if [ "${1:-}" != --on-vm ]; then
    # On this side: copy this script (and the branch) over, run it there.
    set -e
    top=$(git rev-parse --show-toplevel)
    run=$(basename "$top") # one folder per worktree, so rooms never share files
    dir="skein-check/$run" # relative to the home folder there
    host=${1:-}
    mode=${2:-branch}
    case "$host:$mode" in
    :* | -*) echo "usage: $0 <ssh-host> [main]"; exit 2 ;;
    *:main | *:branch) ;;
    *) echo "usage: $0 <ssh-host> [main]"; exit 2 ;;
    esac
    ssh "$host" "New-Item -ItemType Directory -Force $dir | Out-Null"
    # Windows refuses to overwrite a script that is running, so this also stops
    # a second run from this worktree before it can replace the bundle.
    scp -q "$top/scripts/windows-check.sh" "$host:$dir/check.sh" ||
        { echo "copy failed: is a check of this worktree already running?"; exit 1; }
    if [ "$mode" = branch ]; then
        [ -z "$(git status --porcelain)" ] || echo "note: uncommitted changes are not checked"
        bundle=$(mktemp)
        trap 'rm -f "$bundle"' EXIT
        git bundle create -q "$bundle" HEAD ^origin/main ||
            { echo "no commits beyond origin/main? then use: $0 $host main"; exit 1; }
        scp -q "$bundle" "$host:$dir/branch.bundle"
    fi
    ssh -o ServerAliveInterval=30 "$host" \
        "\$global:LASTEXITCODE = 1; & 'C:\\Program Files\\Git\\bin\\bash.exe' --login $dir/check.sh --on-vm $run $mode; exit \$LASTEXITCODE"
    exit
fi

# On the Windows machine, in Git Bash.
export LC_ALL=C
base=$HOME/skein-check
clone=$HOME/skein
logs=$base/$2/logs
lock=$base/lock
if ! mkdir "$lock"; then
    echo "another run has the clone: $(cat "$lock/owner")"
    exit 1
fi
trap 'rm -rf "$lock"' EXIT
echo "$2, started $(date '+%F %T')" > "$lock/owner"
rm -rf "$logs"
mkdir -p "$logs"

[ -d "$clone" ] ||
    git -c credential.helper= clone https://github.com/timeloop-vault/skein.git "$clone" || exit 1
cd "$clone" || exit 1
git -c credential.helper= fetch -q origin main || exit 1
if [ "$3" = branch ]; then git fetch -q "$base/$2/branch.bundle" HEAD || exit 1; fi
# -f: a run can leave a rewritten Cargo.lock; nobody works in this clone.
git checkout -q -f --detach FETCH_HEAD || exit 1
echo "checking $(git log -1 --format='%h %s')"

bad=0
step() {
    local name=$1 code
    shift
    "$@" > "$logs/$name.log" 2>&1
    code=$?
    if [ $code = 0 ]; then echo "pass  $name"; else echo "FAIL  $name (exit $code)"; fi
    return $code
}

if step hook bash .githooks/pre-commit; then
    echo "RESULT: the whole hook passed"
    exit 0
fi
# The hook stops at its first error, so run what comes after it.
stopped=$(grep '^=== pre-commit' "$logs/hook.log" | tail -1)
echo "      stopped at: $stopped"
case "$stopped" in *"cargo test (workspace)"*) ;; *) bad=1 ;; esac
step test-workspace cargo test --workspace --no-fail-fast
step test-tauri cargo test --manifest-path app/src-tauri/Cargo.toml --no-fail-fast || bad=1
cd app || exit 1
step tsc npx --no-install tsc --noEmit || bad=1
step vitest npx --no-install vitest run || bad=1
step biome npx --no-install biome check . || bad=1

names() { sed -n 's/^test \(.*\) \.\.\. FAILED.*/\1/p' "$@" | sort; }
failed=$(names "$logs"/test-*.log)
allowed=$(printf '%s\n' "$known" "$sometimes" | sort)
# The hook's own run counts too: a test may fail there and pass the second time.
new=$({ comm -13 <(echo "$allowed") <(echo "$failed")
    comm -13 <(echo "$allowed") <(names "$logs/hook.log"); } | sort -u)
gone=$(comm -23 <(echo "$known") <(echo "$failed"))
# A test binary that did not build or crashed lists no failed tests.
broken=$(grep -hE "could not compile|didn't exit successfully" "$logs"/test-*.log | grep -v 'exit code: 101')
# Other output can split a "... FAILED" line, so check the names against the totals.
for log in "$logs/hook.log" "$logs"/test-*.log; do
    total=$(sed -n 's/.*test result: FAILED\. [0-9]* passed; \([0-9]*\) failed.*/\1/p' "$log" |
        awk '{ n += $1 } END { print n + 0 }')
    listed=$(names "$log" | wc -l)
    [ "$total" -eq "$listed" ] ||
        { bad=1; echo "$(basename "$log"): $total tests failed but only $listed names were found"; }
done
[ -z "$new" ] || { bad=1; printf 'NEW failed tests:\n%s\n' "$new"; }
[ -z "$gone" ] || { bad=1; printf 'known failures that did not fail this time:\n%s\n' "$gone"; }
[ -z "$broken" ] || { bad=1; printf 'did not build, or crashed:\n%s\n' "$broken"; }
if [ $bad = 0 ]; then
    echo "RESULT: healthy, only the known failures"
else
    echo "RESULT: NOT healthy, logs in $logs"
fi
exit $bad
