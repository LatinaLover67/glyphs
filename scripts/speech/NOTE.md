The listening half of [Cohere Transcribe 2.0 Nano](https://huggingface.co/CohereLabs/cohere-transcribe-2.0-nano), made smaller for Glyphs: the file `mmproj-cohere-transcribe-2.0-nano-BF16.gguf` from [ggml-org](https://huggingface.co/ggml-org/cohere-transcribe-2.0-nano-GGUF), with its large tables stored in 4 bits (Q4_0) instead of 16 by `scripts/speech/shrink.py`. Nothing else about it was changed.

Glyphs downloads it by itself. You don't need it to install Glyphs: that is on the [latest release](https://github.com/LatinaLover67/glyphs/releases/latest).

The model is by Cohere Labs, under the Apache License 2.0, which is attached.
