#!/bin/sh
# Builds nosysnooper.apk with Ubuntu's Android tools. No Gradle or Google SDK needed:
#   sudo apt install aapt apksigner zipalign dalvik-exchange android-sdk-platform-23 default-jdk-headless libzxing-core-java
set -eu
cd "$(dirname "$0")"
JAR=/usr/lib/android-sdk/platforms/android-23/android.jar
# Reads the pairing QR code (ZXing, Apache License 2.0).
ZXING=/usr/share/java/core.jar
[ -f "$ZXING" ] || { echo "Missing $ZXING: sudo apt install libzxing-core-java" >&2; exit 1; }
OUT=build
KEY="${NOSYSNOOPER_KEYSTORE:-$HOME/.android/nosysnooper-debug.keystore}"
# "android" is for local test builds. A release key has its own password, which
# is passed through the environment so that it never shows in the process list.
export NOSYSNOOPER_KEYSTORE_PASSWORD="${NOSYSNOOPER_KEYSTORE_PASSWORD:-android}"
rm -rf "$OUT"
mkdir -p "$OUT/gen" "$OUT/classes" "$OUT/stubs"
aapt package -f -m -J "$OUT/gen" -M AndroidManifest.xml -S res -I "$JAR"
# Newer Android classes, for the compiler only. They stay out of the app.
javac -nowarn -source 8 -target 8 -classpath "$JAR" -d "$OUT/stubs" $(find stubs -name '*.java')
javac -nowarn -source 8 -target 8 -classpath "$JAR:$ZXING:$OUT/stubs" -d "$OUT/classes" $(find src "$OUT/gen" -name '*.java')
dalvik-exchange --dex --output="$OUT/classes.dex" "$OUT/classes" "$ZXING"
aapt package -f -M AndroidManifest.xml -S res -I "$JAR" -F "$OUT/unaligned.apk"
python3 manifest.py "$OUT/unaligned.apk"
(cd "$OUT" && aapt add unaligned.apk classes.dex >/dev/null)
zipalign -f 4 "$OUT/unaligned.apk" "$OUT/aligned.apk"
if [ ! -f "$KEY" ]; then
    # A personal signing key. Keep it: updates must be signed with the same one.
    mkdir -p "$(dirname "$KEY")"
    keytool -genkeypair -keystore "$KEY" -storepass:env NOSYSNOOPER_KEYSTORE_PASSWORD -keypass:env NOSYSNOOPER_KEYSTORE_PASSWORD -alias nosysnooper \
        -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=NosySnooper"
fi
apksigner sign --ks "$KEY" --ks-pass env:NOSYSNOOPER_KEYSTORE_PASSWORD --out "$OUT/nosysnooper.apk" "$OUT/aligned.apk"
apksigner verify "$OUT/nosysnooper.apk"
echo "Built apps/android/$OUT/nosysnooper.apk"
