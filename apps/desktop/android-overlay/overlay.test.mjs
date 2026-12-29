import test from "node:test";
import assert from "node:assert/strict";
import { hardenManifest, hardenGradle } from "./apply-overlay.mjs";

test("hardenManifest enforces allowBackup=false, usesCleartextTraffic=false, and exported=true", () => {
  const raw = `<manifest><application android:label="CircuitForge" android:usesCleartextTraffic="true"><activity android:name=".MainActivity"></activity></application></manifest>`;
  const patched = hardenManifest(raw);
  assert.match(patched, /android:allowBackup="false"/);
  assert.match(patched, /android:usesCleartextTraffic="false"/);
  assert.match(patched, /android:exported="true"/);
});

test("hardenGradle enables R8 minify and resource shrinking", () => {
  const raw = `buildTypes { getByName("release") { isMinifyEnabled = false } }`;
  const patched = hardenGradle(raw);
  assert.match(patched, /isMinifyEnabled = true/);
  assert.match(patched, /isShrinkResources = true/);
});
