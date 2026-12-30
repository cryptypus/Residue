/** Pure layout math for the single-page virtualized hex viewer and its VS Code-style minimap. */
export const PART = 1 << 20;
export const WIDE = 16;
export const ROW_H = 20;
export const MINI_ROW_H = 2;
export const MAX_SCROLL_H = 8_000_000;

/** Rows that can be seen from top to bottom. */
export const wholeRows = (viewH: number): number => Math.max(1, Math.floor(viewH / ROW_H));

export const totalRowsOf = (all: number): number => Math.ceil(Math.max(0, all) / WIDE);

export const scrollHeightOf = (totalRows: number, viewH: number): number =>
  Math.max(viewH, Math.min(totalRows * ROW_H, MAX_SCROLL_H));

export function topRowFromScroll(scrollTop: number, totalRows: number, viewH: number): number {
  const visible = wholeRows(viewH);
  const maxTop = Math.max(0, totalRows - visible);
  if (maxTop === 0) return 0;
  if (totalRows * ROW_H <= MAX_SCROLL_H) {
    return Math.min(maxTop, Math.max(0, Math.floor(scrollTop / ROW_H)));
  }
  const maxScroll = Math.max(1, scrollHeightOf(totalRows, viewH) - viewH);
  return Math.min(maxTop, Math.max(0, Math.round((scrollTop / maxScroll) * maxTop)));
}

export function scrollTopForRow(row: number, totalRows: number, viewH: number): number {
  const visible = wholeRows(viewH);
  const maxTop = Math.max(0, totalRows - visible);
  const clamped = Math.min(maxTop, Math.max(0, row));
  if (maxTop === 0) return 0;
  if (totalRows * ROW_H <= MAX_SCROLL_H) return clamped * ROW_H;
  const maxScroll = Math.max(0, scrollHeightOf(totalRows, viewH) - viewH);
  return (clamped / maxTop) * maxScroll;
}

export interface MinimapLayout {
  miniStartRow: number;
  miniRowCount: number;
  sliderTop: number;
  sliderH: number;
  maxTopRow: number;
}

/** Computes which rows the minimap draws and where the viewport slider sits (VS Code style). */
export function minimapLayout(topRow: number, visibleRows: number, totalRows: number, mapH: number): MinimapLayout {
  const maxTopRow = Math.max(0, totalRows - visibleRows);
  const maxMiniRows = Math.max(1, Math.floor(mapH / MINI_ROW_H));
  if (totalRows === 0 || mapH <= 0) {
    return { miniStartRow: 0, miniRowCount: 0, sliderTop: 0, sliderH: 0, maxTopRow: 0 };
  }
  if (totalRows <= maxMiniRows) {
    const contentH = totalRows * MINI_ROW_H;
    const sliderH = Math.max(16, Math.min(contentH, visibleRows * MINI_ROW_H));
    const maxSliderTop = Math.max(0, contentH - sliderH);
    const sliderTop = maxTopRow > 0 ? (topRow / maxTopRow) * maxSliderTop : 0;
    return { miniStartRow: 0, miniRowCount: totalRows, sliderTop, sliderH, maxTopRow };
  }
  const progress = maxTopRow > 0 ? Math.min(1, Math.max(0, topRow / maxTopRow)) : 0;
  const sliderH = Math.max(24, Math.min(Math.floor(mapH * 0.4), Math.round((visibleRows / maxMiniRows) * mapH)));
  const sliderTop = progress * Math.max(0, mapH - sliderH);
  const miniStartRow = Math.round(progress * (totalRows - maxMiniRows));
  return { miniStartRow, miniRowCount: maxMiniRows, sliderTop, sliderH, maxTopRow };
}

/** Maps a vertical pointer coordinate inside the minimap to the target top row. */
export function rowFromMinimapY(y: number, layout: MinimapLayout, totalRows: number, mapH: number): number {
  if (layout.maxTopRow === 0 || mapH <= 0) return 0;
  const trackH = totalRows * MINI_ROW_H < mapH ? totalRows * MINI_ROW_H : mapH;
  const travel = Math.max(1, trackH - layout.sliderH);
  const ratio = Math.min(1, Math.max(0, (y - layout.sliderH / 2) / travel));
  return Math.round(ratio * layout.maxTopRow);
}

/** 1 MB chunk start offsets overlapping `[startRow, endRow)`. */
export function chunksForRows(startRow: number, endRow: number, all: number): number[] {
  if (all <= 0 || endRow <= startRow) return [];
  const firstByte = Math.max(0, startRow * WIDE);
  const lastByte = Math.min(all - 1, endRow * WIDE - 1);
  if (lastByte < firstByte) return [];
  const fromChunk = Math.floor(firstByte / PART) * PART;
  const toChunk = Math.floor(lastByte / PART) * PART;
  const out: number[] = [];
  for (let offset = fromChunk; offset <= toChunk; offset += PART) out.push(offset);
  return out;
}
