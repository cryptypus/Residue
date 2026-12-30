import { expect, test } from 'vitest';
import { chunksForRows, MAX_SCROLL_H, minimapLayout, PART, ROW_H, rowFromMinimapY, scrollHeightOf, scrollTopForRow, topRowFromScroll, totalRowsOf } from './bytesView';

test('small files map scroll positions 1:1 with rows', () => {
  const rows = totalRowsOf(9000);
  expect(rows).toBe(563);
  expect(scrollHeightOf(rows, 500)).toBe(rows * ROW_H);
  expect(scrollTopForRow(120, rows, 500)).toBe(120 * ROW_H);
  expect(topRowFromScroll(120 * ROW_H, rows, 500)).toBe(120);
});

test('huge files clamp scroll height and round-trip rows cleanly', () => {
  const rows = totalRowsOf(256 * 1024 * 1024); // 256 MB -> 16,777,216 rows
  expect(scrollHeightOf(rows, 600)).toBe(MAX_SCROLL_H);
  const mid = Math.floor(rows / 2);
  const st = scrollTopForRow(mid, rows, 600);
  expect(Math.abs(topRowFromScroll(st, rows, 600) - mid)).toBeLessThanOrEqual(2);
  expect(topRowFromScroll(MAX_SCROLL_H - 600, rows, 600)).toBe(rows - 30);
});

test('minimap fits small files and slides smoothly for large files', () => {
  const small = minimapLayout(0, 25, 100, 500);
  expect(small.miniStartRow).toBe(0);
  expect(small.miniRowCount).toBe(100);
  expect(small.sliderTop).toBe(0);

  const largeTop = minimapLayout(0, 30, 50_000, 400);
  expect(largeTop.miniStartRow).toBe(0);
  expect(largeTop.miniRowCount).toBe(200);
  expect(largeTop.sliderTop).toBe(0);

  const largeEnd = minimapLayout(49_970, 30, 50_000, 400);
  expect(largeEnd.miniStartRow).toBe(49_800);
  expect(Math.round(largeEnd.sliderTop + largeEnd.sliderH)).toBe(400);
  expect(rowFromMinimapY(0, largeTop, 50_000, 400)).toBe(0);
  expect(rowFromMinimapY(400, largeTop, 50_000, 400)).toBe(49_970);
});

test('chunksForRows returns all overlapping 1 MB chunks', () => {
  expect(chunksForRows(0, 40, 9000)).toEqual([0]);
  const boundaryRow = PART / 16;
  expect(chunksForRows(boundaryRow - 2, boundaryRow + 2, PART * 3)).toEqual([0, PART]);
});
