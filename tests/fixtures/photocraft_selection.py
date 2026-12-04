"""Regenerate the two reference PNGs with the PhotoCraft CLI at revision 4c8b12c5f.

Use photocraft-cli from PATH, or pass its executable path with --cli.
PixelPlacer never participates in producing the expected pixels.
"""
import argparse
import json
import subprocess
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--cli", default="photocraft-cli", help="PhotoCraft CLI executable")
cli = parser.parse_args().cli


def export(name, width, height, steps):
    document = dict(width=width, height=height, background="transparent")
    args = [cli, "run", "--new", json.dumps(document)]
    for command, params in steps:
        args.extend(["--cmd", command, "--params", json.dumps(params)])
    subprocess.run([*args, "--out", Path(__file__).with_name(name)], check=True)


def ellipse(x, y, width, height, mode="replace"):
    return "select.rect", dict(x=x, y=y, width=width, height=height, ellipse=True, mode=mode)


def lasso(points, mode):
    return "select.lasso", dict(points=points, mode=mode, antiAlias=True)


export("photocraft-selection.png", 82, 29, [
    ellipse(-3, 1, 79, 26),
    ellipse(35, -4, 41, 31, "subtract"),
    lasso([[0.3, 0.4], [78.8, 5.7], [66.2, 27.6], [5.25, 26.8]], "intersect"),
    lasso([[60.4, 3.2], [82.2, 6.7], [68.6, 26.1]], "add"),
    ("edit.fillForeground", {}),
])

export("photocraft-bucket.png", 81, 33, [
    ellipse(1, 1, 75, 28),
    ("edit.fillBackground", {}),
    ("select.deselect", {}),
    ("paint.bucket", dict(x=0, y=0, color=[0, 0, 0, 1], tolerance=255, antiAlias=True)),
])
