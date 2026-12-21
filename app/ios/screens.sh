#!/bin/bash
# Runs the UI tests against the built-in mock NAS and saves a screenshot of every
# screen to app/ios/build/screens/, to compare with the mockups.
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p build
command -v xcodegen >/dev/null || brew install xcodegen
[ -d ../shared/build/XCFrameworks/release/LanrollShared.xcframework ] ||
  (cd .. && ./gradlew --no-daemon -q :shared:assembleLanrollSharedReleaseXCFramework)
xcodegen generate --quiet

UDID=$(xcrun simctl list devices available -j | python3 -c '
import json, sys
d = json.load(sys.stdin)["devices"]
ios = sorted((k for k in d if "iOS" in k), key=lambda k: [int(x) for x in k.split("iOS-")[1].split("-")])
for k in reversed(ios):
    for dev in d[k]:
        if dev["name"].startswith("iPhone"):
            print(dev["udid"]); sys.exit()
')
echo "== simulator $UDID"

rm -rf build/screens build/UITests.xcresult
set +e
TEST_RUNNER_SCREENSHOT_DIR="$PWD/build/screens" xcodebuild test \
  -project Lanroll.xcodeproj -scheme Lanroll \
  -destination "id=$UDID" \
  -derivedDataPath build/DerivedData \
  -resultBundlePath build/UITests.xcresult \
  -only-testing:LanrollUITests \
  CODE_SIGN_IDENTITY=- CODE_SIGN_STYLE=Manual DEVELOPMENT_TEAM= \
  >build/screens.log 2>&1
RC=$?
set -e
grep -E "error:|Test Case .*(passed|failed)|Executed [0-9]+ tests" build/screens.log | sort -u | head -40 || true
echo "== screenshots:"
ls build/screens 2>/dev/null || echo "(none)"
exit $RC
