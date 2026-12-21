#!/bin/bash
# Double-click in Finder (or run in Terminal) to build and test the iOS side on
# this Mac. Writes the full log and a one-line result to app/ios/build/logs/.
cd "$(dirname "$0")/.." || exit 1          # app/
LOGS="ios/build/logs"
mkdir -p "$LOGS"
STAMP=$(date +%Y%m%d-%H%M%S)
LOG="$LOGS/run-$STAMP.log"
STATUS="$LOGS/status.txt"
echo "running $STAMP" >"$STATUS"

# A subshell, so its `exit` ends only the logged part and the result is still written.
(
  echo "== $(date)  $(sw_vers -productName) $(sw_vers -productVersion) $(uname -m)"
  xcodebuild -version
  xcrun simctl list runtimes | grep -i ios

  # Gradle needs a JDK 17+: use one macOS knows about, else Android Studio's.
  if ! JAVA_HOME=$(/usr/libexec/java_home -v 17+ 2>/dev/null); then
    for j in "/Applications/Android Studio.app/Contents/jbr/Contents/Home" \
             "$HOME/Applications/Android Studio.app/Contents/jbr/Contents/Home"; do
      [ -x "$j/bin/java" ] && JAVA_HOME="$j" && break
    done
  fi
  export JAVA_HOME
  echo "== JAVA_HOME=$JAVA_HOME"
  "$JAVA_HOME/bin/java" -version 2>&1

  STEP=0
  run() { STEP=$((STEP+1)); echo; echo "== step $STEP: $*"; "$@"; }
  run ./gradlew --no-daemon :shared:iosSimulatorArm64Test &&
  run ./gradlew --no-daemon :shared:assembleLanrollSharedReleaseXCFramework &&
  run ios/build.sh &&
  run ios/screens.sh
  RC=$?
  echo
  echo "== exit $RC"
  exit $RC
) >"$LOG" 2>&1
RC=$?

if [ $RC -eq 0 ]; then RESULT="PASS"; else RESULT="FAIL (exit $RC)"; fi
echo "$RESULT $STAMP $LOG" >"$STATUS"
echo "$RESULT — log: app/$LOG"
tail -25 "$LOG"
