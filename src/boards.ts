export type Source = {
  id: number;
  title: string;
  domain: string;
  url: string;
  private: boolean;
  pictureRevision: number;
};
export type Tile = {
  id: number;
  x: number;
  y: number;
  pin: boolean;
  note: string;
};
export type Board = {
  name: string;
  layout: "Masonry" | "Freeform";
  cover: number | null;
  palette: string[];
  tiles: Tile[];
};

export const storageKey = "stash.boards.v1";
export const capacity = 24;
export const tileWidth = 280;
export const tileHeight = 370;
export const maxX = 4 * tileWidth;
export const maxY = 9 * tileHeight;
export const isColor = (s: string) => /^#[0-9a-f]{6}$/i.test(s);
const validId = (n: number) => Number.isSafeInteger(n) && n > 0;
const inRange = (n: number, max: number) => Number.isInteger(n) && n >= 0 && n <= max;

// Reject invalid data rather than silently overwriting the local collection.
export function readBoards(raw: string | null): Board[] {
  const boards: Board[] = JSON.parse(raw ?? "[]");
  if (!Array.isArray(boards) || !boards.every(b =>
    typeof b.name === "string" && b.name.length <= 60 &&
    (b.layout === "Masonry" || b.layout === "Freeform") &&
    Array.isArray(b.palette) && b.palette.length <= 8 && b.palette.every(isColor) &&
    Array.isArray(b.tiles) && b.tiles.length <= capacity &&
    (b.cover === null || b.tiles.some(t => t.id === b.cover)) &&
    new Set(b.tiles.map(t => t.id)).size === b.tiles.length &&
    b.tiles.every(t => validId(t.id) && inRange(t.x,maxX) && inRange(t.y,maxY) &&
      typeof t.pin === "boolean" && typeof t.note === "string" && t.note.length <= 200)
  )) throw Error("Invalid board data");
  return boards;
}

export function newBoard(name: string): Board {
  return {name, layout:"Masonry", cover:null, palette:[], tiles:[]};
}

export function addTiles(b: Board, ids: number[]) {
  const fresh = [...new Set(ids)].filter(id => !b.tiles.some(t => t.id === id));
  if (fresh.length + b.tiles.length > capacity) throw Error("Choose fewer links. Boards hold up to 24.");
  for (const id of fresh) {
    let i = 0;
    while (b.tiles.some(t => t.x === i%3 * tileWidth && t.y === Math.floor(i/3) * tileHeight)) i++;
    b.tiles.push({id, x:i%3 * tileWidth, y:Math.floor(i/3) * tileHeight, pin:false, note:""});
    b.cover ??= id;
  }
}

export function removeTile(b: Board, id: number) {
  b.tiles = b.tiles.filter(t => t.id !== id);
  if (id === b.cover) b.cover = b.tiles[0]?.id ?? null;
}

export function move(t: Tile, x: number, y: number) {
  if (t.pin) return;
  t.x = Math.max(0, Math.min(maxX, Math.round(x)));
  t.y = Math.max(0, Math.min(maxY, Math.round(y)));
}

export type Entry = {tile: Tile; source: Source};
export function resolveTiles(tiles: Tile[], sources: Map<number,Source>): Entry[] {
  return tiles.flatMap(tile => {
    const source = sources.get(tile.id);
    return source ? [{source,tile}] : [];
  });
}

export function reviewed(entries: Entry[], allowed: number[]) {
  return entries.filter(({source}) => !source.private || allowed.includes(source.id));
}

// Use a predictable print grid rather than cropping overlapping freeform cards.
export function sheet(count: number) {
  if (!inRange(count,capacity) || !count) throw Error("No sources to export");
  const columns = Math.min(3,count);
  return {columns, width: columns * 490 + 40, height: 132 + Math.ceil(count / columns) * 408, scale: 2};
}
