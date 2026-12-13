// Checks the Day Sheet card's formatting helpers: focus time, water,
// token counts and count averages. Run with `npm run test:daysheet`.
import assert from "node:assert/strict";
import test from "node:test";

import {
  formatCount,
  formatFocusMs,
  formatTokenCount,
  formatWaterMl,
} from "../src/app/format.ts";

test("focus minutes read as hours and minutes", () => {
  assert.equal(formatFocusMs(0), "0m");
  assert.equal(formatFocusMs(45 * 60_000), "45m");
  assert.equal(formatFocusMs(65 * 60_000), "1h 05m");
  assert.equal(formatFocusMs(150 * 60_000), "2h 30m");
});

test("water reads as millilitres, then litres", () => {
  assert.equal(formatWaterMl(250), "250 ml");
  assert.equal(formatWaterMl(999), "999 ml");
  assert.equal(formatWaterMl(1000), "1 L");
  assert.equal(formatWaterMl(1400), "1.4 L");
  assert.equal(formatWaterMl(2000), "2 L");
});

test("token counts stay raw below a thousand, then compact", () => {
  assert.equal(formatTokenCount(0), "0");
  assert.equal(formatTokenCount(842), "842");
  assert.equal(formatTokenCount(1_500), "2K");
  assert.equal(formatTokenCount(980_000), "980K");
  assert.equal(formatTokenCount(1_240_000), "1.2M");
});

test("count averages keep one useful decimal", () => {
  assert.equal(formatCount(3), "3");
  assert.equal(formatCount(3.04), "3");
  assert.equal(formatCount(3.25), "3.3");
  assert.equal(formatCount(0.5), "0.5");
});
