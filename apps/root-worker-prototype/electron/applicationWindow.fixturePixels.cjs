// Controlled native PNG assertions for the real Electron fixture. Categories
// tolerate color conversion; page identity, spatial marks and visual inspection
// remain independent checks. Not a general image decoder.
const assert = require("node:assert/strict");
const zlib = require("node:zlib");
const crypto = require("node:crypto");

function features(png) {
  let width, height, channels;
  const chunks = [];
  for (let at = 8; at < png.length;) {
    const length = png.readUInt32BE(at), tag = png.toString("ascii", at + 4, at + 8);
    const data = png.subarray(at + 8, at + 8 + length);
    if (tag === "IHDR") {
      width = data.readUInt32BE(0); height = data.readUInt32BE(4);
      assert.equal(data[8], 8); assert([2, 6].includes(data[9])); assert.equal(data[12], 0);
      channels = data[9] === 2 ? 3 : 4;
    }
    if (tag === "IDAT") chunks.push(data);
    at += length + 12;
  }
  const raw = zlib.inflateSync(Buffer.concat(chunks)), stride = width * channels;
  let previous = Buffer.alloc(stride), at = 0;
  const counts = { A: 0, B: 0, root: 0, headerInk: 0, headerWhite: 0, cornerMagenta: 0 };
  for (let y = 0; y < height; y++) {
    const filter = raw[at++], row = Buffer.from(raw.subarray(at, at + stride)); at += stride;
    for (let x = 0; x < stride; x++) {
      const a = x >= channels ? row[x - channels] : 0, b = previous[x], c = x >= channels ? previous[x - channels] : 0;
      let predictor = 0;
      if (filter === 1) predictor = a;
      else if (filter === 2) predictor = b;
      else if (filter === 3) predictor = Math.floor((a + b) / 2);
      else if (filter === 4) {
        const p = a + b - c, pa = Math.abs(p - a), pb = Math.abs(p - b), pc = Math.abs(p - c);
        predictor = pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
      } else assert.equal(filter, 0);
      row[x] = (row[x] + predictor) & 255;
    }
    for (let x = 0; x < width; x++) {
      const i = x * channels, r = row[i], g = row[i + 1], b = row[i + 2];
      if (r > 150 && g > 130 && b < 175 && r > b + 45 && g > b + 35) counts.A++;
      if (b > 150 && g > 110 && r < 185 && b > r + 35 && g > r + 15) counts.B++;
      if (r < 115 && g < 130 && b < 145 && b > r + 10 && g > r + 5) counts.root++;
      if (r > 130 && b > 100 && g < 120 && r > g + 55 && b > g + 35 &&
          x > width * .8 && y > height * .8) counts.cornerMagenta++;
      if (y < height * .18 && r < 70 && g < 70 && b < 70) counts.headerInk++;
      if (y < height * .18 && r > 210 && g > 210 && b > 210) counts.headerWhite++;
    }
    previous = row;
  }
  return { width, height, area: width * height, ...counts,
    sha256: crypto.createHash("sha256").update(png).digest("hex") };
}
function pageImageFacts(png, owner, updated) {
  const value = features(png);
  assert(value[owner] > value.area * .35 &&
    value[owner === "A" ? "B" : "A"] < value.area * .01 &&
    value.root < value.area * .01, `wrong/blank ${owner} surface`);
  if (updated) assert(value.cornerMagenta > value.area * .005, "new frame marker missing");
  else assert(value.headerInk > value.area * .0005, "heading pixels missing");
  return value;
}
function rootImageFacts(png) {
  const value = features(png);
  assert(value.root > value.area * .5 && value.A + value.B < value.area * .01 &&
    value.headerWhite > value.area * .0005, "opaque root coverage missing");
  return value;
}
module.exports = { pageImageFacts, rootImageFacts };
