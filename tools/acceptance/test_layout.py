"""Project layout: scaffolding, file creation, moves, import refresh and HUD assets."""
import json
import struct
import subprocess
import sys
import zlib
from project import CLI, ROOT, ProjectCase
from test_import import GLTF, GODOT, UNITY


def png(red, green, blue):
    """A 2 by 2 image of one opaque colour."""
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    rows = (b"\0" + bytes([red, green, blue, 255]) * 2) * 2
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 2, 2, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


class Layout(ProjectCase):
    def scaffold(self, name="Layout probe"):
        subprocess.run([CLI, "new", self.root, "--name", name], cwd=ROOT, check=True,
                       capture_output=True, text=True)

    def ids(self):
        guide = subprocess.run([CLI, "--project", self.root, "guide"], check=True,
                               capture_output=True, text=True).stdout
        return [line for line in guide.splitlines()
                if line.startswith(("Entry scene", "Scenes:", "Prefabs:", "Assets:", "Scenarios:"))]

    def test_m2_35_new_project(self):
        (self.root / ".gitignore").write_text("*.tmp\n")
        self.scaffold('Quotes "and" more')
        self.assertEqual(self.invoke("validate")["name"], 'Quotes "and" more')
        guide = subprocess.run([CLI, "--project", self.root, "guide"], cwd=ROOT,
                               check=True, capture_output=True, text=True).stdout
        self.assertIn("rgine validate", guide)
        self.assertIn("generated files that Git would add", guide)
        self.assertEqual(self.invoke("test", "--scenario", "start")["assertions"], 2)
        self.assertEqual(self.invoke("test", "--scenario", "start", "--target", "web")["assertions"], 2)
        rules = (self.root / ".gitignore").read_text().splitlines()
        self.assertEqual(rules[0], "*.tmp")
        for rule in ("/.rgine/", "/.codex/config.toml", "/.claude/settings.local.json",
                     "/.claude/projects/", "/.claude/transcripts/", "/symbols/", "/build/", "/dist/",
                     "*.apk", "*.ipa", "/tmp/", "/test-results/", "*.log"):
            self.assertEqual(rules.count(rule), 1, rule)
        # Authored files stay in game/, apart from the generated folder.
        roots = {path.name for path in self.root.iterdir()}
        self.assertEqual(roots, {"game.toml", "game", ".gitignore", ".rgine"})
        for folder in (self.root / "game").rglob("*"):
            self.assertTrue(folder.is_file() or any(folder.iterdir()), folder)
        before = {path: path.read_bytes() for path in self.root.rglob("*") if path.is_file()}
        again = subprocess.run([CLI, "new", self.root], capture_output=True, text=True)
        self.assertNotEqual(again.returncode, 0)
        self.assertIn("already exists", again.stderr)
        self.assertEqual({path: path.read_bytes() for path in before}, before)

    def test_m2_35_new_project_creates_its_folder(self):
        fresh = self.root / "fresh"
        subprocess.run([CLI, "new", fresh], cwd=ROOT, check=True, capture_output=True, text=True)
        self.assertTrue((fresh / "game.toml").is_file())
        self.assertIn("/.rgine/", (fresh / ".gitignore").read_text())

    def test_m2_35_generated_files_warn_without_hiding_authored_files(self):
        self.scaffold()
        subprocess.run(["git", "init", "-q", self.root], check=True, capture_output=True)
        generated = self.root / "out/web/rgine_render_bg.wasm"
        generated.parent.mkdir(parents=True)
        generated.write_bytes(b"wasm")
        (self.root / "game/source").mkdir()
        (self.root / "game/source/art.blend").write_bytes(b"source")
        warnings = self.invoke("validate")["warnings"]
        self.assertEqual(len(warnings), 1)
        self.assertIn("out/web/", warnings[0])
        subprocess.run(["git", "-C", self.root, "add", "out/web/rgine_render_bg.wasm"],
                       check=True, capture_output=True)
        warnings = self.invoke("validate")["warnings"]
        self.assertEqual(len(warnings), 1)
        self.assertIn("version control (1)", warnings[0])

    def test_m2_35_create_files(self):
        self.scaffold()
        manifest = self.root / "game.toml"
        manifest.write_text("# keep this comment\n" + manifest.read_text())
        before = manifest.read_text()
        plan = self.invoke("create", "scene", "town", "--plan")
        self.assertFalse(plan["applied"])
        self.assertEqual(manifest.read_text(), before)
        self.assertFalse((self.root / "game/scenes/town.json").exists())
        made = self.invoke("create", "scene", "town")
        self.assertEqual(made["nextRevision"], plan["nextRevision"])
        self.invoke("create", "hud", "town")
        self.invoke("create", "prefab", "crate")
        self.invoke("create", "script", "game/scripts/town/logic.rhai", "--scene", "town")
        self.invoke("create", "scene", "harbour", "--script", "game/scripts/town/logic.rhai",
                    "--path", "game/scenes/coast/harbour.json")
        self.assertIn("# keep this comment\n", manifest.read_text())
        scene = json.loads((self.root / "game/scenes/town.json").read_text())
        self.assertEqual(scene["script"], "game/scripts/town/logic.rhai")
        for path in ("game/ui/town.html", "game/prefabs/crate.json", "game/scenes/coast/harbour.json"):
            self.assertTrue((self.root / path).is_file(), path)
        self.assertEqual(self.invoke("validate")["scenes"], 3)
        self.invoke("create", "scene", "town", reject="already exists")
        self.invoke("create", "scene", "bad", "--path", "../bad.json", reject="project-relative path")
        self.invoke("create", "scene", "bad", "--path", ".rgine/bad.json", reject="project-relative path")
        # A file that is not registered is never overwritten.
        other = self.root / "game/scenes/other.json"
        other.write_text("mine")
        self.invoke("create", "scene", "other", reject="already exists")
        self.assertEqual(other.read_text(), "mine")
        # A repeated command must act again after the project was restored.
        self.invoke("create", "scene", "again")
        kept = manifest.read_text()
        for name in ("scenes/again.json", "scripts/again.rhai"):
            (self.root / "game" / name).unlink()
        manifest.write_text(kept.replace('again = "game/scenes/again.json"\n', ""))
        self.invoke("create", "scene", "again")
        self.assertEqual(manifest.read_text(), kept)
        self.assertTrue((self.root / "game/scenes/again.json").is_file())
        # One batch can create a scene and fill it.
        batch = self.root / "batch.json"
        batch.write_text(json.dumps({"changes": [
            {"op": "create_prefab", "prefab": "post", "components": {"bounds": [1, 2, 1], "color": [9, 9, 9]}},
            {"op": "create_scene", "scene": "yard"},
            {"op": "add_entity", "scene": "yard", "entity": {"id": "gate", "position": [0, 0, -3], "prefab": "post"}},
        ]}))
        plan = self.invoke("plan", batch)
        self.invoke("apply", batch, "--revision", plan["revision"], "--next-revision",
                    plan["nextRevision"], "--operation", "yard")
        yard = json.loads((self.root / "game/scenes/yard.json").read_text())
        self.assertEqual(yard["entities"][0]["prefab"], "post")

    def test_m2_35_flat_projects_stay_flat(self):
        self.write()
        self.invoke("create", "scene", "extra")
        self.assertTrue((self.root / "extra.json").is_file())
        self.assertFalse((self.root / "game").exists())

    def test_m2_35_moves_keep_ids(self):
        self.copy_project("samples/gallery")
        ids = self.ids()
        replay = self.invoke("test", "--scenario", "crossing")
        scene = self.root / "game/sunwake/scenes/court.json"
        text = scene.read_text()
        chime = (self.root / "game/sunwake/assets/audio/chime.wav").read_bytes()
        changes = [{"op": "move_file", "from": old, "to": new} for old, new in {
            "game/sunwake/scenes/court.json": "game/dawn/scenes/court.json",
            "game/sunwake/scripts/sanctuary.rhai": "game/dawn/scripts/yard.rhai",
            "game/sunwake/assets/audio/chime.wav": "game/shared/assets/audio/chime.wav",
            "game/sunwake/ui/court.html": "game/dawn/ui/court.html",
            "game/sunwake/prefabs/prism.json": "game/shared/prefabs/prism.json",
            "game/sunwake/tests/crossing.json": "game/dawn/tests/crossing.json",
        }.items()]
        batch = self.root / "batch.json"
        batch.write_text(json.dumps({"changes": changes}))
        plan = self.invoke("plan", batch)
        self.assertTrue(scene.exists())
        apply = ("apply", batch, "--revision", plan["revision"], "--next-revision",
                 plan["nextRevision"], "--operation", "dawn")
        self.assertEqual(self.invoke(*apply), plan)
        self.assertEqual(self.invoke(*apply), plan)
        self.assertEqual(self.ids(), ids)
        for change in changes:
            self.assertFalse((self.root / change["from"]).exists(), change)
            self.assertTrue((self.root / change["to"]).is_file(), change)
        self.assertEqual((self.root / "game/shared/assets/audio/chime.wav").read_bytes(), chime)
        # Only the script path changes in the scene, and comments survive.
        self.assertEqual((self.root / "game/dawn/scenes/court.json").read_text(),
                         text.replace("game/sunwake/scripts/sanctuary.rhai", "game/dawn/scripts/yard.rhai"))
        self.assertIn("# target-run\n", (self.root / "game.toml").read_text())
        moved = self.invoke("test", "--scenario", "crossing")
        self.assertEqual(moved["snapshot"]["state"], replay["snapshot"]["state"])
        self.invoke("move", "game.toml", "game/game.toml", reject="not a registered")
        self.invoke("move", "README.md", "game/README.md", reject="not a registered")
        self.invoke("move", "game/shared/prefabs/prism.json", "game/dawn/scenes/court.json",
                    reject="already exists")
        self.invoke("move", "game/shared/prefabs/prism.json", "/tmp/prism.json",
                    reject="project-relative path")
        self.invoke("move", "game/shared/prefabs/prism.json", "game/shared/")
        self.assertTrue((self.root / "game/shared/prism.json").is_file())
        if sys.platform != "win32":
            outside = self.root.parent / "outside"
            outside.mkdir()
            (self.root / "game/link").symlink_to(outside)
            self.invoke("move", "game/shared/prism.json", "game/link/prism.json", reject="invalid new edit target")
            self.assertEqual(list(outside.iterdir()), [])

    def test_m2_35_interrupted_move_recovers(self):
        self.copy_project("samples/gallery")
        moves = {"game/sunwake/assets/audio/chime.wav": "game/new/audio/chime.wav",
                 "game/sunwake/scripts/sanctuary.rhai": "game/new/court.rhai"}
        batch = {"changes": [{"op": "move_file", "from": a, "to": b} for a, b in moves.items()]}
        file = self.root / "batch.json"
        file.write_text(json.dumps(batch))
        plan = self.invoke("plan", file)
        self.assertEqual(plan["moves"], moves)
        originals = {name: (self.root / name).read_text() for name in plan["files"]}
        before = {name: (self.root / name).read_bytes() for name in (*originals, *moves)}
        request = dict(batch=batch, operation="cut", revision=plan["revision"], nextRevision=plan["nextRevision"])
        transactions = self.root / ".rgine/transactions"
        transactions.mkdir(parents=True)
        (transactions / "edit.lock").touch()
        pending = transactions / "pending.json"
        journal = json.dumps(dict(operation="cut", request=request, result=plan, batch=batch, originals=originals,
                                  folders=["game/new", "game/new/audio"]))

        def interrupt():
            pending.write_text(journal)
            for folder in ("game/new", "game/new/audio"):
                (self.root / folder).mkdir()
            first = "game/sunwake/assets/audio/chime.wav"
            (self.root / first).rename(self.root / moves[first])

        # Stop after the first of two moves.
        interrupt()
        self.invoke("validate", reject="interrupted edit")
        self.assertEqual(self.invoke("recover"), dict(status="rolledBack", revision=plan["revision"]))
        self.assertEqual({name: (self.root / name).read_bytes() for name in before}, before)
        self.assertFalse((self.root / "game/new").exists())
        # A copy at the old path is an outside edit and stops the recovery.
        interrupt()
        old = self.root / "game/sunwake/assets/audio/chime.wav"
        old.write_bytes(b"outside")
        self.invoke("recover", reject="")
        self.assertEqual(old.read_bytes(), b"outside")
        self.assertTrue((self.root / "game/new/audio/chime.wav").exists() and pending.exists())
        old.unlink()
        # Retrying the request rolls back and applies it completely.
        apply = ("apply", file, "--revision", plan["revision"], "--next-revision",
                 plan["nextRevision"], "--operation", "cut")
        self.assertEqual(self.invoke(*apply), plan)
        self.assertEqual(self.invoke("validate")["revision"], plan["nextRevision"])
        # Stop after every write but before the receipt.
        (transactions / "edit-cut.json").unlink()
        pending.write_text(journal)
        self.assertEqual(self.invoke("recover"), dict(status="committed", revision=plan["nextRevision"]))
        self.assertFalse(pending.exists())

    def check_refresh(self, adapter, name, text, meta=None):
        self.scaffold()
        source = self.root / "originals" / name
        source.parent.mkdir()
        source.write_text(text)
        if meta:
            source.with_suffix(source.suffix + ".meta").write_text(meta)

        def imported(*extra, source=f"originals/{name}", scene="stage", **options):
            return self.invoke("import", "--adapter", adapter, "--adapter-version", "1",
                               "--source", source, "--scene", scene, "--apply", *extra, **options)

        first = imported()
        self.assertEqual(first["scenePath"], "game/scenes/stage.json")
        self.assertEqual(first["scriptPath"], "game/scripts/stage.rhai")
        other = imported("--folder", "game/puzzle", scene="other")
        self.assertEqual(other["scenePath"], "game/puzzle/scenes/other.json")
        script = self.root / first["scriptPath"]
        script.write_text(script.read_text() + "// ported behaviour\n")

        # Move the scene with the tool and its script by hand.
        self.invoke("move", first["scenePath"], "game/scenes/town/stage.json")
        scene = self.root / "game/scenes/town/stage.json"
        moved = self.root / "game/scripts/town/stage.rhai"
        moved.parent.mkdir()
        script.rename(moved)
        scene.write_text(scene.read_text().replace("game/scripts/stage.rhai", "game/scripts/town/stage.rhai"))
        self.assertEqual(self.invoke("validate")["scenes"], 3)
        source.write_text(text.replace("3, 0, 0", "6, 0, 0").replace("x: 3", "x: 6"))
        fresh = imported()
        self.assertEqual(fresh["scenePath"], "game/scenes/town/stage.json")
        self.assertEqual(fresh["ids"], first["ids"])
        document = json.loads(scene.read_text())
        self.assertEqual(document["script"], "game/scripts/town/stage.rhai")
        self.assertEqual([e["position"] for e in document["entities"]][1], [6, 0, 0])
        self.assertIn("// ported behaviour\n", moved.read_text())
        self.assertFalse((self.root / first["scenePath"]).exists())

        # The original can move too. A copy at another path is a different source.
        copy = source.with_name("copy" + source.suffix)
        copy.write_bytes(source.read_bytes())
        imported(source=f"originals/{copy.name}", reject="belongs to a different source")
        copy.unlink()
        away = self.root / "imports" / name
        away.parent.mkdir()
        for path in list(source.parent.iterdir()):
            path.rename(away.parent / path.name)
        self.assertEqual(imported(source=f"imports/{name}")["ids"], first["ids"])
        document = json.loads(scene.read_text())
        self.assertEqual(document["data"]["rgineImport"]["source"], f"imports/{name}")
        # A refresh still refuses to overwrite an edited scene.
        document["entities"][1]["position"] = [8, 0, 0]
        scene.write_text(json.dumps(document))
        imported(source=f"imports/{name}", reject="contains edits")

    def test_m2_35_godot_refresh_after_move(self):
        self.check_refresh("godot", "stage.tscn", GODOT)

    def test_m2_35_unity_refresh_after_move(self):
        self.check_refresh("unity", "stage.prefab", UNITY,
                           "fileFormatVersion: 2\nguid: 0123456789abcdef0123456789abcdef\n")

    def test_m2_35_unreal_refresh_after_move(self):
        self.check_refresh("unreal", "stage.gltf", GLTF)

    def test_m2_35_hud_assets_are_checked(self):
        self.scaffold()
        self.invoke("create", "scene", "town")
        self.invoke("create", "hud", "town")
        # No replay opens this scene, so only validation can find the defect.
        hud = self.root / "game/ui/town.html"
        for markup, message in (
            ('<link rel="stylesheet" href="town.css">', "cannot link a stylesheet"),
            ('<style>@import "town.css";</style>', "cannot import a stylesheet"),
            ('<style>div{background:URL( "icons/coin.png")}</style>', 'data-image="ID"'),
            ('<div style="background-image:url(https://example.com/a.png)"></div>', 'data-image="ID"'),
            ('<img src="coin.png">', 'data-image="ID"'),
            ('<div data-image="coin"></div>', "must name a PNG asset"),
        ):
            hud.write_text(markup)
            self.invoke("validate", reject=message)
            self.invoke("export", "--development", "--output", self.root.parent / "out", reject=message)
        hud.write_text('<style>/* url(a.png) */ div{background:url("data:image/png;base64,AA==")}</style>')
        self.invoke("validate")
        icon = self.root / "game/assets/sprites/coin.png"
        icon.parent.mkdir(parents=True)
        icon.write_bytes(png(255, 200, 0))
        manifest = self.root / "game.toml"
        manifest.write_text(manifest.read_text().replace(
            "[assets]\n", '[assets]\ncoin = { path = "game/assets/sprites/coin.png" }\n'))
        hud.write_text('<div data-image="coin"></div>')
        self.invoke("validate", reject="required assets of scene town")
        scene = self.root / "game/scenes/town.json"
        scene.write_text(json.dumps(dict(json.loads(scene.read_text()), required=["coin"])))
        self.invoke("validate")

    def test_m2_35_hud_images(self):
        self.scaffold()
        icons = self.root / "game/assets/sprites"
        icons.mkdir(parents=True)
        (icons / "red.png").write_bytes(png(255, 0, 0))
        (icons / "green.png").write_bytes(png(0, 255, 0))
        manifest = self.root / "game.toml"
        manifest.write_text(manifest.read_text().replace(
            "[assets]\n", '[assets]\nred = { path = "game/assets/sprites/red.png" }\n'
                          'green = { path = "game/assets/sprites/green.png" }\n'))
        scene = self.root / "game/scenes/main.json"
        scene.write_text(json.dumps(dict(json.loads(scene.read_text()), required=["red", "green"])))
        hud = self.root / "game/ui/main.html"
        images = ('<div data-image="red" style="position:absolute;left:0;top:0;width:100px;height:100px"></div>'
                  '<div data-image="green" style="position:absolute;left:100px;top:0;width:100px;height:100px{}"></div>')
        # Plain boxes use the engine canvas. A border needs the browser.
        for mode, extra in (("canvas", ""), ("browser", ";border-radius:1px")):
            hud.write_text(images.format(extra))
            output = self.root / ".rgine/builds" / mode
            self.invoke("export", "--development", *(["--encrypt-assets"] if extra else []), "--output", output)
            subprocess.run(["node", "tools/test-hud-images.mjs", output, mode], cwd=ROOT, check=True, timeout=90)
        subprocess.run(["node", "tools/test-hud-images.mjs", "--preview", self.root], cwd=ROOT, check=True, timeout=90)

    def test_m2_35_linux_layout_export(self):
        self.copy_project("samples/gallery", "sunwake-title")
        out = self.root / ".rgine/builds/linux"
        report = self.invoke("export", "--development", "--target", "linux", "--output", out)
        self.assertEqual(report["revision"], self.invoke("validate")["revision"])
        probe = json.loads(subprocess.check_output([out / report["entrypoint"], "--probe-ticks", "3"],
                                                   cwd=self.root.parent, timeout=30))
        self.assertEqual(probe["revision"], report["revision"])
        self.assertEqual((probe["snapshot"]["scene"], probe["snapshot"]["tick"]), ("sunwake-title", 3))
        shipped = json.loads((out / "share/rgine/project.json").read_text())["files"]
        self.assertIn("game/sunwake/assets/audio/chime.wav", shipped)
        self.assertFalse([path for path in shipped if "/tests/" in path or "/source/" in path])
