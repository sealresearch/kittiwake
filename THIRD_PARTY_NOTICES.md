# Third-party notices

## Ocellus (`bin/ocellus.exe`)

The model, which setup downloads, started from [Holo-3.1-0.8B](https://huggingface.co/Hcompany/Holo-3.1-0.8B) by H Company (Apache-2.0), itself made from Qwen3.5-0.8B by the Qwen team (Apache-2.0). The weights were changed. The full list, with the training data, comes with the [model](https://huggingface.co/Sealresearch/ocellus).

The gated-delta GPU kernels were compiled from [flash-linear-attention](https://github.com/fla-org/flash-linear-attention), under this licence:

```text
MIT License

Copyright (c) 2023-2026 Songlin Yang, Yu Zhang, Zhiyuan Li

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Cheep (`bin/cheep.exe`)

Built on [Shearwater](https://github.com/sealresearch/shearwater) (Apache-2.0). The [model](https://huggingface.co/Sealresearch/cheep), which setup downloads, isn't in this repository and has its own licence, CC BY 4.0. It's derived from NVIDIA's [parakeet-tdt-0.6b-v3](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3) (CC BY 4.0); Shearwater's README has the full list.

## Text field (`src/text_input.rs`)

Adapted from `examples/input.rs` in [GPUI](https://github.com/zed-industries/zed) by Zed Industries, [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0). It was restyled, and can be filled from code.

## Rust libraries

`Cargo.lock` and `cheep/Cargo.lock` list every library and version.

## Artwork

The mark, the icons and the illustrations are made for Kittiwake and generated in `src/assets.rs`. `assets/kittiwake.ico` is the same mark.
