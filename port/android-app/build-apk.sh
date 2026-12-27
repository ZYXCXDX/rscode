#!/bin/bash
# Membungkus librscode_android.so menjadi APK bertanda tangan debug, tanpa Gradle.
# Perlu ANDROID_HOME, ANDROID_NDK_LATEST_HOME dan hasil cargo build --release.
set -euo pipefail
cd "$(dirname "$0")"
# Aplikasi percobaan kalau tidak diisi; editor mengisi LIB, MANIFEST, ASSETS dan OUT dengan path absolut.
LIB=${LIB:-target/aarch64-linux-android/release/librscode_android.so}
MANIFEST=${MANIFEST:-AndroidManifest.xml}
OUT=${OUT:-target/rscode-android.apk}
NDK="$ANDROID_NDK_LATEST_HOME/toolchains/llvm/prebuilt/linux-x86_64"
TOOLS=$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -1)
JAR=$(ls "$ANDROID_HOME"/platforms/android-*/android.jar | sort -V | tail -1)

# NativeActivity gagal saat dibuka kalau dua simbol ini hilang.
SYMBOLS=$("$NDK/bin/llvm-nm" -D --defined-only "$LIB")
grep -qw ANativeActivity_onCreate <<<"$SYMBOLS"
grep -qw android_main <<<"$SYMBOLS" || echo "catatan: android_main tidak diekspor (dipanggil dari dalam library)"

rm -rf target/apk && mkdir -p target/apk/lib/arm64-v8a
cp "$LIB" target/apk/lib/arm64-v8a/
NEEDED=$("$NDK/bin/llvm-readelf" -d "$LIB")
echo "$NEEDED" | grep NEEDED
if grep -q libc++_shared <<<"$NEEDED"; then
  cp "$NDK/sysroot/usr/lib/aarch64-linux-android/libc++_shared.so" target/apk/lib/arm64-v8a/
fi

"$TOOLS/aapt2" link -o target/apk/unsigned.apk --manifest "$MANIFEST" -I "$JAR" \
  ${ASSETS:+-A "$ASSETS"} --version-code 1 --version-name 0.1
(cd target/apk && zip -q -r unsigned.apk lib)
"$TOOLS/zipalign" -f -p 4 target/apk/unsigned.apk target/apk/aligned.apk
# Kunci debug dibuat baru tiap kali: hapus aplikasi lama sebelum memasang build baru.
keytool -genkeypair -keystore target/apk/debug.keystore -storepass android -keypass android \
  -alias debug -keyalg RSA -keysize 2048 -validity 30 -dname "CN=Android Debug"
"$TOOLS/apksigner" sign --ks target/apk/debug.keystore --ks-pass pass:android \
  --out "$OUT" target/apk/aligned.apk
ls -lh "$OUT"
