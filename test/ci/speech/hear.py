"""How well, how fast and with how much memory a model writes speech down:
hear.py <name> <folder with recordings> server <llama-server> <speech.gguf> <ears.gguf>
hear.py <name> <folder with recordings> tiny <program> <folder with packs>"""
import json, os, re, subprocess, sys, time, urllib.request
import psutil
name, clips, how, exe, *files = sys.argv[1:]
sets = json.load(open(f'{clips}/sets.json', encoding='utf8'))
if os.environ.get('FEW'): sets = {k: v[:int(os.environ['FEW'])] for k, v in sets.items() if k in ('en', 'ask')}
PORT = 8123

def norm(s, lang):
    from whisper_normalizer.basic import BasicTextNormalizer
    from whisper_normalizer.english import EnglishTextNormalizer
    s = re.sub(r'\bglyph(s|\'s)\b', 'glyphs', s, flags=re.I)
    return (EnglishTextNormalizer() if lang == 'en' else BasicTextNormalizer())(s)

if how == 'server':
    env = {k: v for k, v in os.environ.items() if not re.match('LLAMA|GGML|MTMD', k)}
    p = subprocess.Popen([exe, '--model', files[0], '--mmproj', files[1], '--parallel', '1', '--cache-ram', '0', '--no-ui', '--ctx-size', '2048', '--n-gpu-layers', '0', '--no-mmproj-offload', '--device', 'none', '--host', '127.0.0.1', '--port', str(PORT)], stdout=open('server.log', 'w'), stderr=subprocess.STDOUT, env=env)
    began = time.time()
    while True:
        try:
            if urllib.request.urlopen(f'http://127.0.0.1:{PORT}/health', timeout=2).status == 200: break
        except Exception: pass
        if p.poll() is not None or time.time() - began > 120: print(name, 'did not start\n' + open('server.log', errors='replace').read()[-2500:]); sys.exit(1)
        time.sleep(0.02)
    def hear(file, lang):
        edge, body = 'x7f3k', b''
        for k, v in (('response_format', 'json'), ('language', lang)): body += f'--{edge}\r\nContent-Disposition: form-data; name="{k}"\r\n\r\n{v}\r\n'.encode()
        body += f'--{edge}\r\nContent-Disposition: form-data; name="file"; filename="s.wav"\r\nContent-Type: audio/wav\r\n\r\n'.encode() + open(file, 'rb').read() + f'\r\n--{edge}--\r\n'.encode()
        q = urllib.request.Request(f'http://127.0.0.1:{PORT}/v1/audio/transcriptions', body, {'Content-Type': f'multipart/form-data; boundary={edge}'})
        return json.load(urllib.request.urlopen(q, timeout=120))['text']
else:
    began = time.time()
    p = subprocess.Popen([exe, *files], stdin=subprocess.PIPE, stdout=subprocess.PIPE, encoding='utf8')
    assert p.stdout.readline().strip() == 'ready'
    def hear(file, lang):
        p.stdin.write(f'{lang}\t{os.path.abspath(file)}\n'); p.stdin.flush()
        return json.loads(p.stdout.readline())['text']
ready = time.time() - began

def memory():
    m = psutil.Process(p.pid).memory_info()
    own = getattr(m, 'private', None) or psutil.Process(p.pid).memory_full_info().uss
    return f'{own / 1e6:.0f} MB of its own, {m.rss / 1e6:.0f} MB with its files'

import jiwer
at_start = memory()
print(f'{name}: ready after {ready * 1000:.0f} ms, {at_start}')
wrong = []
for s, list_ in sets.items():
    said, right, spent, long = [], [], 0.0, 0.0
    for c in list_:
        t = time.time(); got = hear(f"{clips}/{c['file']}", c['lang']); spent += time.time() - t
        long += (os.path.getsize(f"{clips}/{c['file']}") - 44) / 32000
        a, b = norm(c['text'], c['lang']), norm(got, c['lang'])
        said.append(b); right.append(a)
        if s.startswith('ask') and a != b: wrong.append(f'  {s}: "{c["text"]}" became "{got.strip()}"')
    e = jiwer.process_words(right, said)
    print(f'{name} {s:10} wrong words {e.wer * 100:5.1f} %  whole sentences right {sum(a == b for a, b in zip(right, said))}/{len(said)}  {spent / len(said) * 1000:4.0f} ms each, {long / spent:.0f} times as fast as speech')
print(f'{name}: afterwards {memory()}')
print('\n'.join(wrong[:26]))
p.kill()
