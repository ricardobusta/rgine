"""Pack the six source materials. Mesh UVs control repetition in world space."""
from pathlib import Path
from PIL import Image

SOURCE = Path(__file__).resolve().parent
ATLAS = SOURCE.parent / "assets/textures/materials.png"
TILE = 1024
SOURCES = ("meadow-grass", "packed-earth", "foothill-rock",
           "oak-bark", "oak-leaves", "oak-leaf-cutout")

if __name__ == "__main__":
    atlas = Image.new("RGBA", (TILE * 3, TILE * 2))
    for index, name in enumerate(SOURCES):
        with Image.open(SOURCE / "texture-sources" / (name + ".png")) as source:
            tile = source.convert("RGBA").resize((TILE, TILE), Image.Resampling.LANCZOS)
            atlas.paste(tile, (index % 3 * TILE, index // 3 * TILE))
    atlas.save(ATLAS, optimize=True)
