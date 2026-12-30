"""Makes the listening half of a speech model smaller: shrink.py <from.gguf> <to.gguf> <Q4_0|Q5_0|Q8_0>
llama.cpp's own tool does this only for the writing half."""
import sys
import numpy as np
import gguf

source, target, kind = sys.argv[1], sys.argv[2], gguf.GGMLQuantizationType[sys.argv[3]]
r = gguf.GGUFReader(source)
arch = r.fields['general.architecture'].contents()
w = gguf.GGUFWriter(target, arch, endianess=r.endianess)
for f in r.fields.values():
    if f.name.startswith('GGUF.') or f.name in ('general.architecture', 'general.file_type', 'general.quantization_version'):
        continue
    t = f.types[0]
    w.add_key_value(f.name, f.contents(), t, sub_type=f.types[-1] if t == gguf.GGUFValueType.ARRAY else None)
w.add_quantization_version(gguf.GGML_QUANT_VERSION)
small = kept = 0
for t in r.tensors:
    big = t.tensor_type in (gguf.GGMLQuantizationType.F16, gguf.GGMLQuantizationType.BF16)
    # Only what is multiplied as a table. The small filters stay as they are.
    if big and len(t.shape) == 2 and t.shape[0] % 32 == 0 and t.shape[1] >= 64:
        data = gguf.quants.quantize(gguf.quants.dequantize(t.data, t.tensor_type).astype(np.float32), kind)
        w.add_tensor(t.name, data, raw_dtype=kind)
        small += 1
    else:
        w.add_tensor(t.name, t.data, raw_dtype=t.tensor_type)
        kept += 1
w.write_header_to_file()
w.write_kv_data_to_file()
w.write_tensors_to_file()
w.close()
print(target, sys.argv[3], small, 'made smaller,', kept, 'kept')
