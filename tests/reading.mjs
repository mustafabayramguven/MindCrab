// Run with node --test tests/reading.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { totals } from "../web/reading.js";

test("reading totals count active dates once and include inactive days as zero", () => {
  const days = [{ seconds: 60, pages: 2 }, { seconds: 0, pages: 0 }, { seconds: 30, pages: 0 }];
  assert.deepEqual(totals(days), { seconds: 90, pages: 2, active: 2 });
  assert.deepEqual(totals([]), { seconds: 0, pages: 0, active: 0 });
});
