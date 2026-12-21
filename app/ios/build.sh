#!/bin/bash
# Builds the iPhone app and runs its tests on a simulator, then checks that
# app logic (Lanroll/Kit) has at least 95% line coverage. Needs Xcode and a JDK 17+.
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p build

if ! command -v xcodegen >/dev/null; then
  echo "== installing XcodeGen with Homebrew"
  brew install xcodegen
fi

if [ ! -d ../shared/build/XCFrameworks/release/LanrollShared.xcframework ]; then
  (cd .. && ./gradlew --no-daemon -q :shared:assembleLanrollSharedReleaseXCFramework)
fi

xcodegen generate --quiet

# The newest available iPhone simulator.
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

rm -rf build/Tests.xcresult
set +e
xcodebuild test \
  -project Lanroll.xcodeproj -scheme Lanroll \
  -destination "id=$UDID" \
  -derivedDataPath build/DerivedData \
  -resultBundlePath build/Tests.xcresult \
  -enableCodeCoverage YES \
  -only-testing:LanrollTests \
  CODE_SIGN_IDENTITY=- CODE_SIGN_STYLE=Manual DEVELOPMENT_TEAM= \
  >build/xcodebuild.log 2>&1
RC=$?
set -e
grep -E "error:|Test Case .*failed|Executed [0-9]+ tests|\*\* (TEST|BUILD) " build/xcodebuild.log | sort -u | head -80 || true
if [ $RC -ne 0 ]; then echo "== xcodebuild failed (exit $RC); full log: app/ios/build/xcodebuild.log"; exit $RC; fi

xcrun xccov view --report --json build/Tests.xcresult > build/coverage.json
python3 - <<'PY'
import json
r = json.load(open("build/coverage.json"))
cov = exe = 0
rows = []
for t in r["targets"]:
    for f in t["files"]:
        if "/Lanroll/Kit/" in f["path"]:
            cov += f["coveredLines"]; exe += f["executableLines"]
            rows.append((f["lineCoverage"], f["name"], f["coveredLines"], f["executableLines"]))
for pct, name, c, e in sorted(rows):
    print(f"  {pct*100:6.2f}%  {c:4}/{e:<4} {name}")
pct = 100.0 * cov / exe if exe else 0
print(f"== app logic (Lanroll/Kit) line coverage: {pct:.2f}% ({cov}/{exe})")
raise SystemExit(0 if pct >= 95 else 1)
PY
