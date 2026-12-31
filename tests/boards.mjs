import { test } from "node:test";
import assert from "node:assert/strict";
import { newBoard, addTiles, removeTile, readBoards, move, resolveTiles, reviewed, maxX, capacity, sheet } from "../src/boards.ts";

test("restart restores freeform coordinates, cover, palette, annotations and locks", () => {
  const board = newBoard("Inspiration");
  addTiles(board, [8,3,8]);
  board.layout = "Freeform";
  board.palette.push("#002244");
  board.cover = 3;
  const tile = board.tiles[0];
  tile.note = "Keep this texture";
  move(tile,64,128);
  tile.pin = true;
  move(tile,0,0);
  const [reopened] = readBoards(JSON.stringify([board]));
  assert.deepEqual(reopened,board);
  assert.deepEqual(reopened.tiles[0],{id:8,x:64,y:128,note:"Keep this texture",pin:true});
  assert.equal(reopened.tiles.length,2);
  move(reopened.tiles[1],9999,-2);
  assert.equal(reopened.tiles[1].x,maxX);
  assert.equal(reopened.tiles[1].y,0);
});

test("missing sources are omitted, and private sources require explicit review", () => {
  const b = newBoard("test");
  addTiles(b,[1,2,3]);
  const live = new Map([[2,{id:2,private:true}],[3,{id:3,private:false}]]);
  const entries = resolveTiles(b.tiles,live);
  assert.deepEqual(reviewed(entries,[]).map(e=>e.source.id),[3]);
  assert.deepEqual(reviewed(entries,[2]).map(e=>e.source.id),[2,3]);
  assert.equal(b.tiles.length,3);
  removeTile(b,1);
  assert.equal(b.cover,2);
  removeTile(b,2);
  removeTile(b,3);
  assert.equal(b.cover,null);
});

test("capacity is atomic, invalid saved data is rejected", () => {
  const b = newBoard("test");
  addTiles(b,[1]);
  assert.throws(()=>addTiles(b,Array.from({length:capacity},(_,i)=>i+2)));
  assert.equal(b.tiles.length,1);
  assert.throws(()=>readBoards("bad"));
  b.tiles[0].x = -1;
  assert.throws(()=>readBoards(JSON.stringify([b])));
  assert.deepEqual(readBoards(null),[]);
});

test("2x contact sheets fit comparison pairs and full boards without clipping", () => {
  assert.deepEqual(sheet(2),{columns:2,width:1020,height:540,scale:2});
  const {columns,width,height,scale} = sheet(capacity);
  assert.equal(width*scale,3020);
  assert.equal(height*scale,6792);
  assert.equal(columns,3);
  assert.throws(()=>sheet(0));
});
