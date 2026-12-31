import { invoke } from "@tauri-apps/api/core";
import { sheet, type Entry, type Board } from "./boards";

async function preview({id,pictureRevision}: Entry["source"]) {
  if (!pictureRevision) return;
  const rows = await invoke<[number,string][]>("thumbnails",{keys:[[id,pictureRevision]]});
  const data = rows[0]?.[1];
  if (!data?.startsWith("data:image/")) return;
  const image = new Image();
  image.src = data;
  await image.decode();
  return image;
}

export async function exportPNG(board: Board, entries: Entry[], active: () => boolean) {
  const {width,height,scale,columns} = sheet(entries.length);
  const canvas = document.createElement("canvas");
  canvas.width = width * scale;
  canvas.height = height * scale;
  try {
    const ctx = canvas.getContext("2d");
    if (!ctx) throw Error("Cannot create image");
    ctx.scale(scale,scale);
    ctx.fillStyle = "#f4f3ef";
    ctx.fillRect(0,0,width,height);
    ctx.fillStyle = "#20201f";
    ctx.font = "bold 32px sans-serif";
    ctx.fillText(board.name || "Untitled",30,52,width-60);
    board.palette.forEach((color,i) => {
      ctx.fillStyle = color;
      ctx.fillRect(30+i*56,72,52,22);
    });
    for (const [i,{tile,source}] of entries.entries()) {
      const x = 30 + (i%columns)*490, y = 120 + Math.floor(i/columns)*408;
      ctx.fillStyle = "#ffffff";
      ctx.fillRect(x,y,470,388);
      ctx.fillStyle = "#e7e4dd";
      ctx.fillRect(x,y,470,240);
      const picture = await preview(source);
      if (picture) {
        const ratio = Math.min(470/picture.width,240/picture.height);
        const w = picture.width*ratio, h = picture.height*ratio;
        ctx.drawImage(picture,x+(470-w)/2,y+(240-h)/2,w,h);
      } else {
        ctx.fillStyle = "#555";
        ctx.font = "24px sans-serif";
        ctx.fillText(source.domain,x+14,y+125,442);
      }
      ctx.fillStyle = "#20201f";
      ctx.font = "bold 18px sans-serif";
      ctx.fillText((tile.pin ? "★ " : "") + (source.title || source.domain),x+14,y+270,442);
      ctx.font = "14px sans-serif";
      const lines = tile.note.replace(/\s+/g," ").match(/.{1,50}/gu) ?? [];
      lines.forEach((line,n) => ctx.fillText(line,x+14,y+293+n*17,442));
      ctx.fillStyle = "#555";
      ctx.font = "13px sans-serif";
      ctx.fillText(source.url,x+14,y+371,442);
    }
    if (!active()) throw Error("Sources changed. Review again before exporting.");
    const image = canvas.toDataURL("image/png").split(",")[1];
    if (!image) throw Error("Not enough memory to export. Try a smaller board.");
    return await invoke<boolean>("save_board_png",{image});
  } finally {
    canvas.width = canvas.height = 0;
  }
}
