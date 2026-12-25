"""Keep the gallery scores playable across scene and level changes."""
import json
import struct
import tomllib
import unittest
import wave

from project import ROOT


class GalleryAudio(unittest.TestCase):
    def test_gallery_scores(self):
        root = ROOT / "samples/gallery"
        manifest = tomllib.loads((root / "game.toml").read_text(encoding="utf8"))
        scores = {}
        for name, path in manifest["scenes"].items():
            scene = json.loads((root / path).read_text(encoding="utf8"))
            music = scene.get("music")
            self.assertTrue(music, name)
            self.assertGreater(music.get("gain", 1), 0, name)
            folder = path.split("/")[1]
            game = scene["data"]["mode"] if folder == "pocket-arcade" else folder
            track = music["asset"]
            self.assertEqual(scores.setdefault(game, track), track, name)

        files = {manifest["assets"][track]["path"] for track in scores.values()}
        self.assertEqual(len(files), len(scores), "Each game needs its own score")
        for path in files:
            with self.subTest(path=path), wave.open(str(root / path)) as wav:
                self.assertEqual(wav.getsampwidth(), 2)
                self.assertEqual(wav.getnchannels(), 2)
                self.assertGreater(wav.getnframes(), 10 * wav.getframerate())
                first = struct.unpack("<hh", wav.readframes(1))
                wav.setpos(wav.getnframes() - 1)
                last = struct.unpack("<hh", wav.readframes(1))
                for a, b in zip(first, last):
                    self.assertLess(abs(a - b), 512, "Discontinuity at loop boundary")
