// Stands in for llama.cpp's server in the unit tests: same addresses, no model.
import { createServer } from 'node:http';

const arg = (name) => process.argv[process.argv.indexOf(name) + 1];
if (process.argv.includes('--broken')) {
  console.error('ggml: failed to allocate buffer of size 536870912');
  process.exit(1);
}
const readyAt = Date.now() + 250;
createServer((req, res) => {
  if (req.url === '/health') return res.writeHead(Date.now() > readyAt ? 200 : 503).end('{}');
  if (req.headers.authorization !== `Bearer ${process.env.LLAMA_API_KEY}` || !process.env.LLAMA_API_KEY) return res.writeHead(401).end('{}');
  if (req.url === '/tts') {
    let asked = '';
    req.on('data', (d) => { asked += d; });
    // One sample for every letter, loud enough to be kept.
    return req.on('end', () => {
      const { input, response_format: format } = JSON.parse(asked);
      if (format !== 'pcm16') return res.writeHead(400).end('{}');
      res.writeHead(200).end(Buffer.from(new Int16Array(input.length * 100).fill(8000).buffer));
    });
  }
  if (req.url !== '/v1/audio/transcriptions') return res.writeHead(404).end('{}');
  const chunks = [];
  req.on('data', (d) => chunks.push(d));
  req.on('end', () => {
    const body = Buffer.concat(chunks).toString('latin1');
    if (body.includes('CRASH')) process.exit(3);
    const language = /name="language"\r\n\r\n(\w+)/.exec(body)?.[1] ?? 'none';
    res.writeHead(200, { 'Content-Type': 'application/json' }).end(JSON.stringify({ text: ` Open the\n calculator. (${language}, ${/RIFF/.test(body) ? 'sound' : 'silence'}) ` }));
  });
}).listen(Number(arg('--port')), arg('--host'));
