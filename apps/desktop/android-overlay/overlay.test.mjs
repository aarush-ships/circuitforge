import test from "node:test";
import assert from "node:assert/strict";
import { hardenGradle, hardenMainActivity, hardenManifest, hardenThemes } from "./apply-overlay.mjs";

test("hardenManifest enforces no backup, no cleartext, hardware acceleration, adjustResize, and exported without corrupting XML", () => {
  const raw = `<manifest xmlns:android="http://schemas.android.com/apk/res/android"><application android:allowBackup="true"><activity android:name=".MainActivity" android:configChanges="orientation|keyboardHidden"></activity></application></manifest>`;
  const out = hardenManifest(raw);
  assert.match(out, /android:name="\.MainActivity"/, "must never inject attributes inside android:name quotes");
  assert.match(out, /android:allowBackup="false"/);
  assert.match(out, /android:usesCleartextTraffic="false"/);
  assert.match(out, /android:hardwareAccelerated="true"/);
  assert.match(out, /android:exported="true"/);
  assert.match(out, /android:windowSoftInputMode="adjustResize"/);
  assert.doesNotMatch(out, /allowBackup="true"/);
});

test("hardenGradle enables R8 minification and resource shrinking", () => {
  const raw = `buildTypes { getByName("release") { isMinifyEnabled = false } }`;
  const out = hardenGradle(raw);
  assert.match(out, /isMinifyEnabled = true/);
  assert.match(out, /isShrinkResources = true/);
});

test("hardenThemes sets dark background, matching system bars, and shortEdges cutout mode", () => {
  const raw = `<resources><style name="Theme.circuitforge" parent="Theme.Material3.DayNight.NoActionBar"><item name="android:windowBackground">#ffffff</item></style></resources>`;
  const out = hardenThemes(raw);
  assert.match(out, /#111214/);
  assert.match(out, /android:statusBarColor">#17191c</);
  assert.match(out, /android:windowLayoutInDisplayCutoutMode">shortEdges</);
  assert.doesNotMatch(out, /#ffffff/);
});

test("hardenMainActivity injects WindowInsetsCompat system bar, cutout, and IME padding idempotently", () => {
  const emptyClass = `package dev.aarushships.circuitforge\nclass MainActivity : TauriActivity() {}\n`;
  const out = hardenMainActivity(emptyClass);
  assert.match(out, /import androidx\.core\.view\.ViewCompat/);
  assert.match(out, /WindowInsetsCompat\.Type\.systemBars\(\)/);
  assert.match(out, /WindowInsetsCompat\.Type\.displayCutout\(\)/);
  assert.match(out, /WindowInsetsCompat\.Type\.ime\(\)/);
  assert.equal(hardenMainActivity(out), out, "must be idempotent");

  const withOnCreate = `package dev.aarushships.circuitforge\nclass MainActivity : TauriActivity() {\n  override fun onCreate(savedInstanceState: Bundle?) {\n    super.onCreate(savedInstanceState)\n  }\n}\n`;
  const out2 = hardenMainActivity(withOnCreate);
  assert.match(out2, /CF_INSETS_APPLIED/);
  assert.match(out2, /setPadding\(bars\.left, bars\.top, bars\.right, bars\.bottom\)/);
});
