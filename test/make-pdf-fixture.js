// Usage: node test/make-pdf-fixture.js fixture.jpg fixture.pdf
// The JPEG must be the 1200 × 420 RGB image made from make-fixture.ps1.
import fs from 'node:fs/promises';
const [jpegPath, pdfPath] = process.argv.slice(2);
if (!jpegPath || !pdfPath) throw new Error('JPEG- und PDF-Pfad angeben.');
const jpeg = await fs.readFile(jpegPath);
const chunks = [], offsets = [0];
let length = 0;
function append(data) { const b = Buffer.isBuffer(data) ? data : Buffer.from(data); chunks.push(b); length += b.length; }
function object(n, data) {
  offsets[n] = length;
  append(n + ' 0 obj\n'); append(data); append('\nendobj\n');
}
append('%PDF-1.4\n');
object(1, '<< /Type /Catalog /Pages 2 0 R >>');
object(2, '<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>');
const page = '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 288 100.8] /Resources << /XObject << /Im 5 0 R >> >> /Contents 6 0 R >>';
object(3, page); object(4, page);
offsets[5] = length;
append('5 0 obj\n<< /Type /XObject /Subtype /Image /Width 1200 /Height 420 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length ' + jpeg.length + ' >>\nstream\n');
append(jpeg); append('\nendstream\nendobj\n');
const drawing = 'q 288 0 0 100.8 0 0 cm /Im Do Q\n';
object(6, '<< /Length ' + Buffer.byteLength(drawing) + ' >>\nstream\n' + drawing + 'endstream');
const xref = length;
append('xref\n0 7\n0000000000 65535 f \n');
for (const n of offsets.slice(1)) append(String(n).padStart(10, '0') + ' 00000 n \n');
append('trailer\n<< /Size 7 /Root 1 0 R >>\nstartxref\n' + xref + '\n%%EOF\n');
await fs.writeFile(pdfPath, Buffer.concat(chunks));
