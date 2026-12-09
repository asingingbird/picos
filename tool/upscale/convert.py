"""Converts Real-ESRGAN's published PyTorch weights to the ONNX files picos
downloads from its model mirror for AI upscale (DESIGN.md §6.8).

    python convert.py <output folder> [--check <image>]

For each model it downloads the `.pth` file Real-ESRGAN publishes (pinned by
URL and SHA-256), builds its network from archs.py, loads the weights, and
exports ONNX: one input `input`, 1 x 3 x H x W float RGB in 0..1, and one
output `output`, 1 x 3 x 4H x 4W, with H and W free. It prints each file's
size and SHA-256; with the pinned packages in requirements.txt the bytes are
the same on every run, and match what picos's catalog records.

With --check, it also upscales a crop of <image> with PyTorch and with ONNX
Runtime and prints the largest difference between the two outputs.
"""

import argparse
import hashlib
import sys
import urllib.request
from pathlib import Path

import torch

from archs import RRDBNet, SRVGGNetCompact

# A long-established opset, which ONNX Runtime 1.31 runs. Changing it
# changes the bytes, and with them the SHA-256 the mirror pins.
OPSET = 17

MODELS = [
    {
        'name': 'realesr-general-x4v3',
        'url': 'https://github.com/xinntao/Real-ESRGAN/releases/download/v0.2.5.0/realesr-general-x4v3.pth',
        'bytes': 4_885_111,
        'sha256': '8dc7edb9ac80ccdc30c3a5dca6616509367f05fbc184ad95b731f05bece96292',
        'key': 'params',
        'network': lambda: SRVGGNetCompact(num_in_ch=3, num_out_ch=3, num_feat=64, num_conv=32, upscale=4, act_type='prelu'),
    },
    {
        'name': 'RealESRGAN_x4plus',
        'url': 'https://github.com/xinntao/Real-ESRGAN/releases/download/v0.1.0/RealESRGAN_x4plus.pth',
        'bytes': 67_040_989,
        'sha256': '4fa0d38905f75ac06eb49a7951b426670021be3018265fd191d2125df9d682f1',
        'key': 'params_ema',
        'network': lambda: RRDBNet(num_in_ch=3, num_out_ch=3, num_feat=64, num_block=23, num_grow_ch=32),
    },
]


def sha256_of(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open('rb') as file:
        while chunk := file.read(1 << 20):
            digest.update(chunk)
    return digest.hexdigest()


def fetch(model: dict, folder: Path) -> Path:
    """The model's `.pth`, downloaded into `folder` unless it is there whole."""
    path = folder / f"{model['name']}.pth"
    if not (path.exists() and path.stat().st_size == model['bytes'] and sha256_of(path) == model['sha256']):
        print(f"downloading {model['url']}")
        partial = path.with_suffix('.pth.part')
        urllib.request.urlretrieve(model['url'], partial)
        if partial.stat().st_size != model['bytes'] or sha256_of(partial) != model['sha256']:
            partial.unlink()
            sys.exit(f"{model['url']} did not match its pinned size and SHA-256")
        partial.replace(path)
    return path


def build(model: dict, weights: Path) -> torch.nn.Module:
    network = model['network']()
    state = torch.load(weights, map_location='cpu', weights_only=True)[model['key']]
    network.load_state_dict(state, strict=True)
    return network.eval()


def export(network: torch.nn.Module, path: Path) -> None:
    # The TorchScript exporter: its graph holds only the operators the
    # networks are made of (Conv, PRelu or LeakyRelu, Concat, Mul, Add,
    # Resize, DepthToSpace), and its bytes are the same on every run.
    sample = torch.rand(1, 3, 64, 64)
    torch.onnx.export(
        network,
        (sample,),
        str(path),
        dynamo=False,
        input_names=['input'],
        output_names=['output'],
        dynamic_axes={'input': {2: 'height', 3: 'width'}, 'output': {2: 'height_x4', 3: 'width_x4'}},
        opset_version=OPSET,
        do_constant_folding=True,
    )


def check(network: torch.nn.Module, onnx_path: Path, image: Path) -> float:
    """The largest absolute difference between PyTorch's and ONNX Runtime's
    outputs for a 157 x 113 crop of `image`, an odd size so nothing lines up
    by chance."""
    import numpy as np
    import onnxruntime
    from PIL import Image

    with Image.open(image) as source:
        crop = source.convert('RGB').crop((40, 30, 40 + 157, 30 + 113))
    pixels = np.asarray(crop, dtype=np.float32).transpose(2, 0, 1)[None] / 255.0
    with torch.no_grad():
        expected = network(torch.from_numpy(pixels)).numpy()
    session = onnxruntime.InferenceSession(str(onnx_path), providers=['CPUExecutionProvider'])
    actual = session.run(['output'], {'input': pixels})[0]
    if actual.shape != expected.shape:
        sys.exit(f'{onnx_path.name}: ONNX output {actual.shape}, PyTorch {expected.shape}')
    return float(np.abs(actual - expected).max())


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('output', type=Path, help='folder for the .pth downloads and the .onnx files')
    parser.add_argument('--check', type=Path, metavar='IMAGE', help='compare ONNX Runtime with PyTorch on a crop of IMAGE')
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    torch.manual_seed(0)
    for model in MODELS:
        network = build(model, fetch(model, args.output))
        onnx_path = args.output / f"{model['name']}.onnx"
        export(network, onnx_path)
        print(f"{onnx_path.name}: {onnx_path.stat().st_size} bytes, SHA-256 {sha256_of(onnx_path)}")
        if args.check:
            print(f"  max |ONNX Runtime - PyTorch| = {check(network, onnx_path, args.check):.3g}")


if __name__ == '__main__':
    main()
