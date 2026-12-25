"""A project's rendering tier: what it may export to and what it draws with."""
import json
import tomllib

from project import ProjectCase


class RenderingTiers(ProjectCase):
    def require(self, tier):
        self.manifest = f'tier = "{tier}"\n' + self.plain
        self.write()

    def setUp(self):
        super().setUp()
        self.plain = self.manifest

    def test_m3_8_rendering_tier_exports(self):
        host = self.root.parent / "host"
        host.mkdir()
        for file in ("rgine_render.js", "rgine_render_bg.wasm", "NOTICES.txt"):
            (host / file).write_text("synthetic export host")

        self.write()
        self.assertEqual(self.invoke("validate")["renderingTier"], "portable")
        self.require("standard")
        self.assertEqual(self.invoke("validate")["renderingTier"], "standard")
        output = self.root.parent / "standard-web"
        self.invoke("export", "--development", "--host", host, "--output", output)
        index = json.loads((output / "project.json").read_bytes())
        cooked = tomllib.loads((output / index["files"]["game.toml"]).read_text())
        self.assertEqual(cooked["tier"], "standard")

        self.require("advanced")
        self.replay()
        self.invoke("cook", "--target", "linux")
        for target, options in (("web", ["--target", "web"]), ("web", ["--itch"]),
                                ("android", ["--target", "android"]), ("ios", ["--target", "ios"])):
            output = self.root.parent / "refused"
            self.invoke("export", "--development", *options, "--output", output,
                        "--host", self.root.parent / "missing-host",
                        reject=f"{target} builds support up to the standard rendering tier")
            self.assertFalse(output.exists())
            self.invoke("cook", "--target", target, reject="game.toml requires advanced")
        self.require("unknown")
        self.invoke("validate", reject="unknown variant")

    def test_m3_8_pixel_view_is_the_same_on_every_tier(self):
        self.copy_project("fixtures/views")
        images = []
        for tier in ("portable", "standard", "advanced"):
            path = self.root.parent / f"{tier}.png"
            report = self.invoke("capture", "--tier", tier, "--output", path)
            self.assertEqual(report["renderingTier"], tier)
            images.append(path.read_bytes())
        self.assertEqual(images[0], images[1])
        self.assertEqual(images[0], images[2])
        best = self.invoke("capture", "--output", self.root.parent / "best.png")
        self.assertEqual(best["renderingTier"], "advanced")
        manifest = self.root / "game.toml"
        manifest.write_text('tier = "standard"\n' + manifest.read_text(encoding="utf8"), encoding="utf8")
        self.invoke("capture", "--tier", "portable", reject="requires the standard rendering tier")
