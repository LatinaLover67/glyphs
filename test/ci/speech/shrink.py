"""Makes the listening half of a speech model smaller: shrink.py <from.gguf> <to.gguf> <Q4_0|Q3_K|Q2_K|…> <libggml-base.so>
llama.cpp's own tool does this only for the writing half."""
import ctypes, sys
import numpy as np
import gguf

source, target, kind = sys.argv[1], sys.argv[2], gguf.GGMLQuantizationType[sys.argv[3]]
ggml = ctypes.CDLL(sys.argv[4])
ggml.ggml_quantize_chunk.restype = ctypes.c_size_t
ggml.ggml_quantize_chunk.argtypes = [ctypes.c_int, ctypes.POINTER(ctypes.c_float), ctypes.c_void_p, ctypes.c_int64, ctypes.c_int64, ctypes.c_int64, ctypes.c_void_p]

def pack(x, kind):
    x = np.ascontiguousarray(x, dtype=np.float32)
    out = np.zeros(gguf.quant_shape_to_byte_shape(x.shape, kind), dtype=np.uint8)
    n = ggml.ggml_quantize_chunk(kind.value, x.ctypes.data_as(ctypes.POINTER(ctypes.c_float)), out.ctypes.data, 0, x.shape[0], x.shape[1], None)
    assert n == out.nbytes, (n, out.nbytes)
    return out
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
        # The smallest kinds come in blocks of 256.
        k = kind if t.shape[0] % gguf.GGML_QUANT_SIZES[kind][0] == 0 else gguf.GGMLQuantizationType.Q4_0
        w.add_tensor(t.name, pack(gguf.quants.dequantize(t.data, t.tensor_type), k), raw_dtype=k)
        small += 1
    else:
        w.add_tensor(t.name, t.data, raw_dtype=t.tensor_type)
        kept += 1
w.write_header_to_file()
w.write_kv_data_to_file()
w.write_tensors_to_file()
w.close()
print(target, sys.argv[3], small, 'made smaller,', kept, 'kept')
