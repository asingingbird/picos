# Real-ESRGAN to ONNX

`convert.py` makes the two ONNX files AI upscale downloads from the model
mirror (DESIGN.md §6.8): Real-ESRGAN's `realesr-general-x4v3` (Fast) and
`RealESRGAN_x4plus` (Quality), which Real-ESRGAN publishes only as PyTorch
weights. `archs.py` holds the two networks, copied from Real-ESRGAN
(BSD-3-Clause) and BasicSR (Apache-2.0) with their notices, so nothing but
PyTorch is needed.

## Run it

With [uv](https://docs.astral.sh/uv/), in a folder of your own:

```sh
uv venv --python 3.14 venv
uv pip install --python venv/bin/python -r requirements.txt \
    --index-url https://download.pytorch.org/whl/cpu --extra-index-url https://pypi.org/simple
venv/bin/python -B convert.py <output folder> --check <a photo>
```

(`venv\Scripts\python.exe` on Windows.) It downloads both `.pth` files into
the output folder, checks their size and SHA-256, and writes
`realesr-general-x4v3.onnx` and `RealESRGAN_x4plus.onnx` beside them, printing
each file's size and SHA-256. With `--check` it also upscales a crop of the
photo with PyTorch and with ONNX Runtime and prints the largest difference.

## What it made (2026-12-09)

| File | Bytes | SHA-256 | Largest difference from PyTorch |
|---|---|---|---|
| `realesr-general-x4v3.onnx` | 4,866,418 | `5518a106453e751655edc12f208973207ab8355d0cafc1816b8a9041b01810dd` | 1.1 × 10⁻⁶ |
| `RealESRGAN_x4plus.onnx` | 67,051,640 | `bf63beab74f7be18123d07f47e686367ff44d4b937fb0555d561fce10f1c468d` | 6.3 × 10⁻⁶ |

With the versions in `requirements.txt` on Windows, three runs made the same
bytes, which are the ones `picos_ai::models` and buddy's
`tool/model_mirror/sources.json` pin. Other versions of PyTorch or onnx may
make other bytes: then publish them as a new version (`v2`) rather than
replacing `v1`.

## Publish it

With buddy's mirror tool, from the buddy repository:

```sh
dart run tool/model_mirror.dart prepare --only upscale/realesr-general-x4v3 \
    --only upscale/realesrgan-x4plus --from <output folder>
dart run tool/model_mirror.dart upload --only upscale/realesr-general-x4v3 \
    --only upscale/realesrgan-x4plus
dart run tool/model_mirror.dart verify-remote --only upscale/realesr-general-x4v3 \
    --only upscale/realesrgan-x4plus
```

Then pin each site's new commit in `crates/picos-ai/src/models/catalog.rs`.
