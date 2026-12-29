// Applies committed security & R8 hardening to Tauri's generated Android project.
// Run immediately after `cargo tauri android init --ci`.
import { copyFileSync, existsSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const overlayDir = dirname(fileURLToPath(import.meta.url));
const defaultAndroidRoot = join(overlayDir, "..", "src-tauri", "gen", "android");

export function hardenManifest(xml) {
  let out = xml;
  if (/android:allowBackup\s*=/.test(out)) {
    out = out.replace(/android:allowBackup\s*=\s*"[^"]*"/g, 'android:allowBackup="false"');
  } else {
    out = out.replace(/<application\b/, '<application android:allowBackup="false"');
  }
  if (/android:usesCleartextTraffic\s*=/.test(out)) {
    out = out.replace(/android:usesCleartextTraffic\s*=\s*"[^"]*"/g, 'android:usesCleartextTraffic="false"');
  } else {
    out = out.replace(/<application\b/, '<application android:usesCleartextTraffic="false"');
  }
  if (/<activity\b[^>]*MainActivity[^>]*>/.test(out) && !/<activity\b[^>]*MainActivity[^>]*android:exported=/.test(out)) {
    out = out.replace(/(<activity\b[^>]*MainActivity)/, '$1 android:exported="true"');
  }
  return out;
}

export function hardenGradle(gradle) {
  let out = gradle;
  if (/isMinifyEnabled\s*=\s*false/.test(out)) {
    out = out.replace(/isMinifyEnabled\s*=\s*false/g, "isMinifyEnabled = true");
  }
  if (!/isShrinkResources\s*=/.test(out)) {
    out = out.replace(/isMinifyEnabled\s*=\s*true/, "isMinifyEnabled = true\n            isShrinkResources = true");
  }
  return out;
}

export function applyOverlay(androidRoot = defaultAndroidRoot) {
  const manifestPath = join(androidRoot, "app", "src", "main", "AndroidManifest.xml");
  const gradlePath = join(androidRoot, "app", "build.gradle.kts");
  const proguardDst = join(androidRoot, "app", "proguard-rules.pro");

  if (!existsSync(manifestPath)) {
    throw new Error(`AndroidManifest.xml not found at ${manifestPath}`);
  }
  writeFileSync(manifestPath, hardenManifest(readFileSync(manifestPath, "utf8")));

  if (!existsSync(gradlePath)) {
    throw new Error(`build.gradle.kts not found at ${gradlePath}`);
  }
  writeFileSync(gradlePath, hardenGradle(readFileSync(gradlePath, "utf8")));

  copyFileSync(join(overlayDir, "proguard-rules.pro"), proguardDst);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  applyOverlay(process.argv[2] || defaultAndroidRoot);
  console.log("Applied hardened Android manifest, Gradle R8 settings, and proguard-rules.pro");
}
