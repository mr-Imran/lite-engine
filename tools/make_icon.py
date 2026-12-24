"""Makes the icon of the program from the same outlines the window draws (crates/ui/src/logo.rs).

    python tools/make_icon.py        needs Pillow
"""
import re
from pathlib import Path
from PIL import Image, ImageDraw

HERE = Path(__file__).resolve().parent.parent
SOURCE = (HERE / "crates/ui/src/logo.rs").read_text(encoding="utf-8")
OUT = HERE / "crates/app/res"
SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]


def outline(name):
    """The points of a path that only has M, L, C and Z in it."""
    data = re.search(rf'const {name}: &str = "([^"]+)"', SOURCE).group(1)
    points, here = [], (0.0, 0.0)
    for command, numbers in re.findall(r"([MLCZ])([^MLCZ]*)", data):
        values = [float(number) for number in re.findall(r"-?\d*\.?\d+", numbers)]
        pairs = list(zip(values[::2], values[1::2]))
        if command == "C":
            for a, b, end in zip(pairs[::3], pairs[1::3], pairs[2::3]):
                for step in range(1, 33):
                    t = step / 32
                    parts = [(1 - t) ** 3, 3 * t * (1 - t) ** 2, 3 * t * t * (1 - t), t**3]
                    points.append(tuple(sum(p * q[i] for p, q in zip(parts, (here, a, b, end))) for i in (0, 1)))
                here = end
        elif pairs:
            points += pairs
            here = pairs[-1]
    return points


def colours():
    return ["#" + value.replace("_", "") for value in re.findall(r"hex\(0x([0-9A-F_]+)\)", SOURCE)]


def draw(size):
    much = 8
    side = size * much
    image = Image.new("RGBA", (side, side))
    pen = ImageDraw.Draw(image)
    one = side / 24
    back, hill, play = colours()
    pen.rounded_rectangle((one, one, 23 * one, 23 * one), radius=side * 0.25, fill=back)
    for name, colour in (("HILL", hill), ("PLAY", play)):
        pen.polygon([(x * one, y * one) for x, y in outline(name)], fill=colour)
    return image.resize((size, size), Image.LANCZOS)


if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    images = {size: draw(size) for size in SIZES}
    images[256].save(OUT / "app.ico", sizes=[(size, size) for size in SIZES], append_images=[images[size] for size in SIZES[:-1]])
    draw(512).save(OUT / "logo.png")
