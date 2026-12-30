"""Real people reading aloud (FLEURS, CC BY 4.0), and everything once more in a noisy room: clips.py <folder>"""
import csv, io, json, sys, tarfile, urllib.request, wave
import numpy as np
out, rng = sys.argv[1], np.random.default_rng(7)
HUB = 'https://huggingface.co/datasets/google/fleurs/resolve/main/data'

def save(name, x):
    with wave.open(f'{out}/{name}', 'wb') as w:
        w.setnchannels(1); w.setsampwidth(2); w.setframerate(16000)
        w.writeframes((np.clip(x, -1, 1) * 32767).astype('<i2').tobytes())

def load(data):
    import soundfile as sf
    x, rate = sf.read(io.BytesIO(data), dtype='float32')
    assert rate == 16000
    return x if x.ndim == 1 else x.mean(1)

sets, sounds = {}, {}
for lang, n in (('en_us', 140), ('de_de', 50), ('es_419', 50)):
    rows = csv.reader(io.TextIOWrapper(urllib.request.urlopen(f'{HUB}/{lang}/test.tsv'), 'utf8'), delimiter='\t', quoting=csv.QUOTE_NONE)
    text = {r[1]: r[2] for r in rows}
    got = []
    with tarfile.open(fileobj=urllib.request.urlopen(f'{HUB}/{lang}/audio/test.tar.gz'), mode='r|gz') as t:
        for m in t:
            name = m.name.split('/')[-1]
            if name not in text: continue
            x = load(t.extractfile(m).read())
            if len(x) > 28 * 16000: continue # Glyphs cuts those into parts
            x = x / max(1e-3, np.abs(x).max()) * 0.5
            save(f'{lang}-{name}', x); sounds[f'{lang}-{name}'] = x
            got.append({'file': f'{lang}-{name}', 'text': text[name], 'lang': lang[:2]})
            if len(got) == n: break
    sets[lang[:2]] = got
sets['ask'] = [{**c, 'lang': 'en'} for c in json.load(open(f'{out}/ask.json', encoding='utf8'))]
for c in sets['ask']: sounds[c['file']] = load(open(f"{out}/{c['file']}", 'rb').read())

talk = [x for k, x in sounds.items() if k.startswith(('de', 'es'))]
def room(n):
    """A fan, and three people talking further away."""
    f = np.fft.rfft(rng.standard_normal(n)); f /= np.sqrt(np.maximum(1, np.arange(len(f))))
    fan = np.fft.irfft(f, n); fan /= fan.std()
    far = sum(np.resize(talk[i], n) for i in rng.choice(len(talk), 3, replace=False)); far = far / far.std()
    x = 0.7 * fan + 0.7 * far
    return x / x.std()
def noisy(x, db):
    loud = np.sqrt(np.mean(x[np.abs(x) > 0.02] ** 2)) if (np.abs(x) > 0.02).any() else x.std()
    return x + room(len(x)) * loud * 10 ** (-db / 20)
for name, db in (('en', 8), ('ask', 8)):
    sets[f'{name}-noise'] = []
    for c in sets[name]:
        save('noise-' + c['file'], noisy(sounds[c['file']], db) * 0.7)
        sets[f'{name}-noise'].append({**c, 'file': 'noise-' + c['file']})
json.dump(sets, open(f'{out}/sets.json', 'w', encoding='utf8'))
print({k: len(v) for k, v in sets.items()})
