/**
 * Longest Common Subsequence (LCS) line diff producing minimal unified hunks.
 * Never produces spurious deletions when a single line is inserted.
 */
export function computeLineDiff(oldText, newText) {
  const a = oldText.split("\n");
  const b = newText.split("\n");
  const m = a.length;
  const n = b.length;

  // DP table of size (m+1) x (n+1)
  const dp = new Array(m + 1);
  for (let i = 0; i <= m; i += 1) {
    dp[i] = new Int32Array(n + 1);
  }
  for (let i = m - 1; i >= 0; i -= 1) {
    for (let j = n - 1; j >= 0; j -= 1) {
      if (a[i] === b[j]) dp[i][j] = dp[i + 1][j + 1] + 1;
      else dp[i][j] = dp[i + 1][j] >= dp[i][j + 1] ? dp[i + 1][j] : dp[i][j + 1];
    }
  }

  const ops = [];
  let i = 0;
  let j = 0;
  while (i < m && j < n) {
    if (a[i] === b[j]) {
      ops.push({ type: "ctx", text: a[i], oldLine: i + 1, newLine: j + 1 });
      i += 1;
      j += 1;
    } else if (dp[i + 1][j] >= dp[i][j + 1]) {
      ops.push({ type: "del", text: a[i], oldLine: i + 1 });
      i += 1;
    } else {
      ops.push({ type: "add", text: b[j], newLine: j + 1 });
      j += 1;
    }
  }
  while (i < m) {
    ops.push({ type: "del", text: a[i], oldLine: i + 1 });
    i += 1;
  }
  while (j < n) {
    ops.push({ type: "add", text: b[j], newLine: j + 1 });
    j += 1;
  }
  return ops;
}
