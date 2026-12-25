#!/usr/bin/env bash
# Kills the app at every step of a save, of a delete and of their repair, then checks what a new process finds.
#
#   apps/android/kill-test.sh <emulator-serial> <folder of shared storage>
#
# The debug and androidTest APKs are installed, and the app was granted that folder in its picker.
set -euo pipefail
[[ $# -eq 2 && $1 == emulator-* ]] || { echo "usage: $0 <emulator-serial> <folder, such as Documents/Scratch>" >&2; exit 2; }
serial=$1
shared=/sdcard/$2
tree="content://com.android.externalstorage.documents/tree/primary%3A${2//\//%2F}"
failures=0
cases=0

device() { "${ANDROID_HOME:-$HOME/Library/Android/sdk}/platform-tools/adb" -s "$serial" shell "$@" </dev/null; }

# run <test> <name value>...: one test in a new process.
run() {
    local test=$1 extras=""
    shift
    while [[ $# -gt 0 ]]; do extras+=" -e $1 '$2'"; shift 2; done
    device "am instrument -w -e scratchTree '$tree' -e class 'build.mycelium.datalith.InterruptionTest#$test' $extras \
        build.mycelium.datalith.test/androidx.test.runner.AndroidJUnitRunner" 2>&1
}

# interrupted <operation> <step> <expected files> [<command between the two processes> [<step of the repair>]]
interrupted() {
    local folder output repair="" note=""
    folder=$(uuidgen)
    output=$(run killed folder "$folder" operation "$1" killAt "$2")
    [[ $output == *"Process crashed"* ]] || note=" (step not reached)"
    [[ -z ${4:-} ]] || { device "cd '$shared' && f=$folder && $4"; }
    if [[ -n ${5:-} ]]; then
        repair=" then $5"
        output=$(run killed folder "$folder" killAt "$5")
        [[ $output == *"Process crashed"* ]] || repair+=" (not needed)"
    fi
    [[ ${4:-} != mv* && ${4:-} != *"; mv"* ]] || folder=$folder-moved
    output=$(run reopened folder "$folder" expected "$3")
    device "rm -rf '$shared/$folder'"
    cases=$((cases + 1))
    if [[ -z $note && $output == *"OK (1 test)"* ]]; then
        echo "ok   $1 killed at $2$repair${4:+, $4}: $3"
    else
        failures=$((failures + 1))
        echo "FAIL $1 killed at $2$note$repair${4:+, $4}: expected $3"
        grep -m3 -E "Error|Exception|crashed" <<<"$output" || true
    fi
}

for repair in "" created replay-drafted replay-restored cleaned; do
    for step in prepared created staged backed-up; do interrupted save $step "Note.md=old" "" $repair; done
    for step in installed replay-restored cleaned; do interrupted save $step "Note.md=new" "" $repair; done
    for step in prepared moved removed; do interrupted delete $step "Note.md=old" "" $repair; done
done

# Another app writes in the folder before the repair.
write='echo outside > $f/Note.md'
interrupted save staged "Note 1.md=new,Note.md=outside" "$write"
interrupted save backed-up "Note 1.md=new,Note.md=outside" "$write"
interrupted save backed-up "Note 1.md=new,Note.md=outside" "$write" cleaned
interrupted save installed "Note 1.md=old,Note.md=outside" "$write"
interrupted save backed-up "Note.md=new" 'rm $f/Datalith-backup-*'
interrupted save backed-up "Note.md=old" 'mv $f $f-moved'
interrupted delete moved "Note 1.md=old,Note.md=outside" "$write"
interrupted delete removed "Note.md=outside" "$write"

# The core's own operations: it resumes above the repair, which must come first.
core() {
    local folder output killed
    folder=$(uuidgen)
    killed=$(run killedInTheCore folder "$folder" operation "$1" killAt "$2")
    output=$(run reopenedInTheCore folder "$folder" expected "$3")
    device "rm -rf '$shared/$folder'"
    cases=$((cases + 1))
    if [[ $killed == *"Process crashed"* && $output == *"OK (1 test)"* ]]; then
        echo "ok   core $1 killed at $2: $3"
    else
        failures=$((failures + 1))
        echo "FAIL core $1 killed at $2: expected $3"
        grep -m4 -E "Error|Exception|crashed|^OK" <<<"$killed"$'\n'"$output" || true
    fi
}
# Three deletions: the note, the links, the folder.
for number in 1 2 3; do
    for step in prepared moved removed; do core delete "$step#$number" old; done
done
# Three restorations, each created under a temporary name, then renamed.
for step in created#1 renamed#1 created#2 renamed#2 renamed#3; do core undo $step old; done
core rename renamed renamed
for step in prepared created staged backed-up; do core rename $step renamed; done
for step in prepared created staged backed-up; do core save $step old; done
for step in installed replay-restored cleaned; do core save $step new; done

for operation in copy duplicate; do
    for step in created copy-staged; do core "$operation" "$step" old; done
    core "$operation" copy-installed "$operation"
done

draft_stop() {
    local extension=$1 step=$2 replay=${3:-} second=""
    draft="$(uuidgen).$extension"
    test="am instrument -w -e scratchTree '$tree' -e class 'build.mycelium.datalith.VaultTest#killedDuringInput' -e draftPath '$draft'"
    if [[ $extension == creation.md ]]; then
        test="${test/killedDuringInput/killedWhileCreating}"
    fi
    runner=build.mycelium.datalith.test/androidx.test.runner.AndroidJUnitRunner
    killed=$(device "$test -e killAt $step $runner")
    if [[ -n $replay ]]; then
        second=$(device "$test -e recovery true -e killAt $replay $runner")
        step+=" then $replay"
    fi
    output=$(device "$test $runner")
    cases=$((cases + 1))
    if [[ $killed == *"Process crashed"* && $output == *"OK (1 test)"* &&
          ( -z $replay || $second == *"Process crashed"* ) ]]; then
        echo "ok   $extension draft killed at $step"
    else
        failures=$((failures + 1))
        echo "FAIL $extension draft killed at $step"
        echo "$killed" "$second" "$output"
    fi
}
for extension in md todotxt; do
    for step in input prepared created staged backed-up installed replay-restored cleaned journaled; do
        draft_stop "$extension" "$step"
    done
done
draft_stop blank.todotxt input

draft_stop creation.md before-title
for step in before-create created note-created prepared staged backed-up installed replay-restored cleaned; do
    draft_stop creation.md "$step"
    draft_stop creation.md before-title "$step"
done
draft_stop creation.md created staged

# Replay confirmed shares with the original stream gone. Exercise both publications.
for step in share-confirmed share-attached created copy-staged copy-installed created#2 copy-staged#2 copy-installed#2; do
    folder=$(uuidgen)
    test="am instrument -w -e shareTree '$tree' -e folder '$folder' -e class build.mycelium.datalith.ShareInterruptionTest"
    runner=build.mycelium.datalith.test/androidx.test.runner.AndroidJUnitRunner
    killed=$(device "$test -e killAt '$step' $runner")
    output=$(device "$test $runner")
    cases=$((cases + 1))
    if [[ $killed == *"Process crashed"* && $output == *"OK (1 test)"* ]]; then
        echo "ok   incoming share killed at $step"
    else
        failures=$((failures + 1))
        echo "FAIL incoming share killed at $step"
        echo "$killed" "$output"
    fi
done

# Later after both publications, then resume in a fresh process.
folder=$(uuidgen)
test="am instrument -w -e postponeTree '$tree' -e folder '$folder' -e class build.mycelium.datalith.PostponedShareTest"
killed=$(device "$test -e killAt later $runner")
output=$(device "$test $runner")
cases=$((cases + 1))
if [[ $killed == *"Process crashed"* && $output == *"OK (1 test)"* ]]; then
    echo "ok   incoming share killed after Later"
else
    failures=$((failures + 1))
    echo "FAIL incoming share killed after Later"
    echo "$killed" "$output"
fi

echo "$cases cases, $failures failures"
[[ $failures -eq 0 ]]
