import fs from 'node:fs';
import { deflateSync } from 'node:zlib';
const w = 128, raw = Buffer.alloc((w * 4 + 1) * w);
for (let y = 0; y < w; y++) for (let x = 0; x < w; x++) {
  const i = y * (w * 4 + 1) + 1 + x * 4;
  const note = ((x-48)**2/170 + (y-82)**2/100 < 1) || ((x-82)**2/170 + (y-73)**2/100 < 1)
    || (x>=56 && x<=62 && y>=33 && y<=82) || (x>=90 && x<=96 && y>=24 && y<=73)
    || (x>=56 && x<=96 && y>=33-(x-56)*.23 && y<=41-(x-56)*.23);
  raw.set(note ? [16,35,31,255] : [105,221,196,255], i);
}
function crc(b) { let c=0xffffffff; for(const v of b){c^=v;for(let i=0;i<8;i++)c=(c>>>1)^((c&1)?0xedb88320:0);}return (c^0xffffffff)>>>0; }
function chunk(type,data) { const t=Buffer.from(type), n=Buffer.alloc(4), c=Buffer.alloc(4);n.writeUInt32BE(data.length);c.writeUInt32BE(crc(Buffer.concat([t,data])));return Buffer.concat([n,t,data,c]); }
const h=Buffer.alloc(13);h.writeUInt32BE(w,0);h.writeUInt32BE(w,4);h[8]=8;h[9]=6;
const png=Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),chunk('IHDR',h),chunk('IDAT',deflateSync(raw)),chunk('IEND',Buffer.alloc(0))]);
const ico=Buffer.alloc(22);ico.writeUInt16LE(1,2);ico.writeUInt16LE(1,4);ico[6]=w;ico[7]=w;ico.writeUInt16LE(1,10);ico.writeUInt16LE(32,12);ico.writeUInt32LE(png.length,14);ico.writeUInt32LE(22,18);
fs.writeFileSync('src-tauri/icons/icon.png',png);fs.writeFileSync('src-tauri/icons/icon.ico',Buffer.concat([ico,png]));
