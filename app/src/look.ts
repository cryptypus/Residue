import { createStore, remember, remembered } from './store';

/** Where everything is. */
export interface Shape {
  menu: 'left' | 'right' | 'top'; names: 'beside' | 'below' | 'off'; list: 'left' | 'right' | 'off'; views: 'side' | 'top'; details: 'right' | 'bottom';
  bar: boolean; panels: 'joined' | 'apart'; rows: 'compact' | 'normal' | 'roomy'; first: 'overview' | 'timeline';
}
export type Layout = 'workbench' | 'studio' | 'dashboard' | 'topdown' | 'compact' | 'free';
export type Theme = 'graphite' | 'midnight' | 'slate' | 'light' | 'paper';
export type Accent = 'plain' | 'blue' | 'green' | 'violet' | 'rose';
export type Size = 'small' | 'normal' | 'large';
export interface Look { layout: Layout; own: Shape; theme: Theme; accent: Accent; size: Size; zoom: number; listWidth: number; detailsWidth: number; viewsWidth: number; detailsHeight: number; codeWidth: number; splitRatio: number }

const workbench: Shape = { menu: 'left', names: 'below', list: 'left', views: 'side', details: 'right', bar: false, panels: 'joined', rows: 'normal', first: 'timeline' };
export const shapes: Record<Exclude<Layout, 'free'>, Shape> = {
  workbench,
  studio: { ...workbench, names: 'off', bar: true, first: 'overview' },
  dashboard: { ...workbench, names: 'beside', list: 'off', views: 'top', panels: 'apart', rows: 'roomy', first: 'overview' },
  topdown: { ...workbench, menu: 'top', names: 'beside', list: 'off', views: 'top', details: 'bottom', first: 'overview' },
  compact: { ...workbench, names: 'off', views: 'top', rows: 'compact' },
};
export const layouts: [Layout, string][] = [['workbench', 'Workbench'], ['studio', 'Studio'], ['dashboard', 'Dashboard'], ['topdown', 'Top down'], ['compact', 'Compact'], ['free', 'Free']];
export const themes: [Theme, string][] = [['graphite', 'Graphite'], ['midnight', 'Midnight'], ['slate', 'Slate'], ['light', 'Light'], ['paper', 'Paper']];
export const accents: [Accent, string][] = [['plain', 'Plain'], ['blue', 'Blue'], ['green', 'Green'], ['violet', 'Violet'], ['rose', 'Rose']];

export const usual: Look = { layout: 'workbench', own: shapes.workbench, theme: 'graphite', accent: 'plain', size: 'normal', zoom: 100, listWidth: 240, detailsWidth: 320, viewsWidth: 176, detailsHeight: 256, codeWidth: 320, splitRatio: 50 };
export type PanelSize = 'listWidth' | 'detailsWidth' | 'viewsWidth' | 'detailsHeight' | 'codeWidth' | 'splitRatio';
export const panelLimits: Record<PanelSize, [number, number]> = {
  listWidth: [140, 1600],
  detailsWidth: [160, 1600],
  viewsWidth: [120, 600],
  detailsHeight: [120, 1200],
  codeWidth: [240, 1600],
  splitRatio: [15, 85],
};
const has = <T extends string>(all: [T, string][], name: unknown): name is T => all.some(([known]) => known === name);
/** What was remembered may be from another version, so nothing unknown is taken. */
export function readLook(old: Partial<Look>, wasLight = false): Look {
  const bound = (name: PanelSize): number => {
    const value = old[name], [low, high] = panelLimits[name];
    return typeof value === 'number' && value >= low && value <= high ? value : usual[name];
  };
  const zoom = typeof old.zoom === 'number' && old.zoom >= 60 && old.zoom <= 180 ? Math.round(old.zoom) : 100;
  const own = Object.fromEntries(Object.entries(shapes.workbench).map(([name, value]) => { const known = old.own?.[name as keyof Shape]; return [name, Object.values(shapes).some(shape => shape[name as keyof Shape] === known) || (name === 'menu' || name === 'list') && known === 'right' ? known : value]; })) as unknown as Shape;
  return {
    layout: has(layouts, old.layout) ? old.layout : usual.layout, own, theme: has(themes, old.theme) ? old.theme : wasLight ? 'light' : usual.theme, accent: has(accents, old.accent) ? old.accent : 'plain',
    size: old.size === 'small' || old.size === 'large' ? old.size : 'normal', zoom,
    listWidth: bound('listWidth'), detailsWidth: bound('detailsWidth'), viewsWidth: bound('viewsWidth'), detailsHeight: bound('detailsHeight'), codeWidth: bound('codeWidth'), splitRatio: bound('splitRatio'),
  };
}
export const shapeOf = ({ layout, own }: Look): Shape => layout === 'free' ? own : shapes[layout];

export const look = createStore<Look>(readLook(remembered<Partial<Look>>('look', {}), typeof localStorage !== 'undefined' && localStorage.getItem('theme') === 'light'));
const baseFont: Record<Size, number> = { small: 14.5, normal: 16, large: 18 };
/** The colours and distances are in the style sheet, which goes by these. */
export function show(now: Look): void {
  const { views, details, panels, rows } = shapeOf(now);
  Object.assign(document.documentElement.dataset, { theme: now.theme, accent: now.accent, size: now.size, views, details, panels, rows });
  document.documentElement.style.fontSize = now.zoom === 100 ? '' : `${(baseFont[now.size] * now.zoom / 100).toFixed(2)}px`;
  document.documentElement.style.setProperty('--details', `${now.detailsWidth}px`);
  document.documentElement.style.setProperty('--details-h', `${now.detailsHeight}px`);
  document.documentElement.style.setProperty('--views', `${now.viewsWidth}px`);
  document.documentElement.style.setProperty('--code', `${now.codeWidth}px`);
}
export const changeZoom = (delta: number): number => {
  const next = Math.round(Math.min(180, Math.max(60, look.get().zoom + delta)));
  setLook({ zoom: next });
  return next;
};
export const resetZoom = (): void => setLook({ zoom: 100 });
look.subscribe(() => { remember('look', look.get()); show(look.get()); });

export const setLook = (change: Partial<Look>): void => look.set(now => ({ ...now, ...change }));
/** A layout with something changed is the person's own, unless that makes it another known one. */
export const setShape = (change: Partial<Shape>): void => look.set(now => {
  const own = { ...shapeOf(now), ...change };
  const known = (Object.keys(shapes) as (keyof typeof shapes)[]).find(name => (Object.keys(own) as (keyof Shape)[]).every(part => shapes[name][part] === own[part]));
  return known ? { ...now, layout: known } : { ...now, layout: 'free', own };
});
let lastNames: Shape['names'] | null = null;
export const toggleNames = (): void => { const { names, menu } = shapeOf(look.get()); if (names !== 'off') lastNames = names; setShape({ names: names === 'off' ? lastNames ?? (menu === 'top' ? 'beside' : 'below') : 'off' }); };
export const nextTheme = (): void => look.set(now => ({ ...now, theme: themes[(themes.findIndex(([name]) => name === now.theme) + 1) % themes.length]![0] }));
