// Applies committed security, R8, dark splash, cutout, soft-keyboard, and
// Android 10-15 WindowInsets edge-to-edge hardening to Tauri's generated Android project.
// Run immediately after `cargo tauri android init --ci`.
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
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
  if (/android:hardwareAccelerated\s*=/.test(out)) {
    out = out.replace(/android:hardwareAccelerated\s*=\s*"[^"]*"/g, 'android:hardwareAccelerated="true"');
  } else {
    out = out.replace(/<application\b/, '<application android:hardwareAccelerated="true"');
  }
  out = out.replace(/<activity\b[^>]*>/g, (tag) => {
    if (!/\bMainActivity\b/.test(tag)) return tag;
    let updated = tag;
    if (!/android:exported\s*=/.test(updated)) {
      updated = updated.replace(/^<activity\b/, '<activity android:exported="true"');
    }
    if (/android:windowSoftInputMode\s*=/.test(updated)) {
      updated = updated.replace(/android:windowSoftInputMode\s*=\s*"[^"]*"/, 'android:windowSoftInputMode="adjustResize"');
    } else {
      updated = updated.replace(/^<activity\b/, '<activity android:windowSoftInputMode="adjustResize"');
    }
    return updated;
  });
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

export function hardenThemes(xml) {
  let out = xml;
  const items = [
    ["android:windowBackground", "#111214"],
    ["android:statusBarColor", "#17191c"],
    ["android:navigationBarColor", "#111214"],
    ["android:windowLightStatusBar", "false"],
    ["android:windowLightNavigationBar", "false"],
    ["android:windowLayoutInDisplayCutoutMode", "shortEdges"],
  ];
  if (!/<style\b[^>]*>/.test(out)) return out;
  for (const [name, val] of items) {
    const re = new RegExp(`<item\\s+name="${name.replace(/:/g, "\\:")}"[^>]*>[\\s\\S]*?<\\/item>`);
    if (re.test(out)) {
      out = out.replace(re, `<item name="${name}">${val}</item>`);
    } else {
      out = out.replace(/<\/style>/, `    <item name="${name}">${val}</item>\n    </style>`);
    }
  }
  return out;
}

export function hardenMainActivity(kt) {
  if (kt.includes("CF_INSETS_APPLIED")) return kt;
  if (!/class\s+MainActivity\b/.test(kt)) return kt;

  let out = kt;
  const imports = [
    "import android.os.Bundle",
    "import android.view.View",
    "import androidx.core.view.ViewCompat",
    "import androidx.core.view.WindowInsetsCompat",
  ];
  for (const imp of imports) {
    if (!out.includes(imp)) {
      out = out.replace(/(package\s+[^\n]+\n)/, `$1${imp}\n`);
    }
  }
  const hook = `
  // CF_INSETS_APPLIED: pad root content view away from Android status bar, camera cutout, nav bar & IME
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    val content = findViewById<View>(android.R.id.content)
    ViewCompat.setOnApplyWindowInsetsListener(content) { v, insets ->
      val bars = insets.getInsets(
        WindowInsetsCompat.Type.systemBars() or
          WindowInsetsCompat.Type.displayCutout() or
          WindowInsetsCompat.Type.ime()
      )
      v.setPadding(bars.left, bars.top, bars.right, bars.bottom)
      WindowInsetsCompat.CONSUMED
    }
  }
`;
  if (/override\s+fun\s+onCreate\s*\(/.test(out)) {
    // Inject listener immediately after super.onCreate(savedInstanceState)
    out = out.replace(
      /(super\.onCreate\s*\([^)]*\))/,
      `$1\n    // CF_INSETS_APPLIED\n    val cfContent = findViewById<View>(android.R.id.content)\n    ViewCompat.setOnApplyWindowInsetsListener(cfContent) { v, insets ->\n      val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime())\n      v.setPadding(bars.left, bars.top, bars.right, bars.bottom)\n      WindowInsetsCompat.CONSUMED\n    }`
    );
  } else if (/class\s+MainActivity[^{]*\{\s*\}/.test(out)) {
    out = out.replace(/(class\s+MainActivity[^{]*\{)\s*\}/, `$1${hook}}`);
  } else {
    out = out.replace(/(class\s+MainActivity[^{]*\{)/, `$1${hook}`);
  }
  return out;
}

function findFileRecursive(dir, targetName) {
  if (!existsSync(dir)) return null;
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    const st = statSync(full);
    if (st.isDirectory()) {
      const hit = findFileRecursive(full, targetName);
      if (hit) return hit;
    } else if (entry === targetName) {
      return full;
    }
  }
  return null;
}

export function applyOverlay(androidRoot = defaultAndroidRoot) {
  const manifestPath = join(androidRoot, "app", "src", "main", "AndroidManifest.xml");
  const gradlePath = join(androidRoot, "app", "build.gradle.kts");
  const proguardDst = join(androidRoot, "app", "proguard-rules.pro");
  const themesDir = join(androidRoot, "app", "src", "main", "res", "values");
  const themesPath = join(themesDir, "themes.xml");
  const themesNightPath = join(androidRoot, "app", "src", "main", "res", "values-night", "themes.xml");

  if (!existsSync(manifestPath)) {
    throw new Error(`AndroidManifest.xml not found at ${manifestPath}`);
  }
  writeFileSync(manifestPath, hardenManifest(readFileSync(manifestPath, "utf8")));

  if (!existsSync(gradlePath)) {
    throw new Error(`build.gradle.kts not found at ${gradlePath}`);
  }
  writeFileSync(gradlePath, hardenGradle(readFileSync(gradlePath, "utf8")));

  if (existsSync(themesPath)) {
    writeFileSync(themesPath, hardenThemes(readFileSync(themesPath, "utf8")));
  } else {
    mkdirSync(themesDir, { recursive: true });
    writeFileSync(
      themesPath,
      hardenThemes(`<resources>\n    <style name="Theme.circuitforge" parent="Theme.Material3.DayNight.NoActionBar">\n    </style>\n</resources>\n`)
    );
  }
  if (existsSync(themesNightPath)) {
    writeFileSync(themesNightPath, hardenThemes(readFileSync(themesNightPath, "utf8")));
  }

  const mainKt = findFileRecursive(join(androidRoot, "app", "src", "main", "java"), "MainActivity.kt");
  if (mainKt) {
    writeFileSync(mainKt, hardenMainActivity(readFileSync(mainKt, "utf8")));
  }

  copyFileSync(join(overlayDir, "proguard-rules.pro"), proguardDst);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  applyOverlay(process.argv[2] || defaultAndroidRoot);
  console.log("Applied hardened Android manifest, Gradle R8 settings, dark themes, WindowInsetsCompat cutout/IME padding, and proguard-rules.pro");
}
