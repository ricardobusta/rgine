"""Production sample acceptance, including lifecycle, data upgrades and scale."""
import json
import hashlib
import subprocess
import struct
import zlib

from project import ProjectCase, ROOT


def png_rows(data):
    """Width, height and the bytes of each row of an eight-bit RGBA image."""
    width, height = struct.unpack_from(">II", data, 16)
    offset, compressed = 8, bytearray()
    while offset < len(data):
        length = struct.unpack_from(">I", data, offset)[0]
        if data[offset + 4:offset + 8] == b"IDAT":
            compressed.extend(data[offset + 8:offset + 8 + length])
        offset += length + 12
    lines, stride, rows = zlib.decompress(compressed), width * 4 + 1, []
    above = bytes(width * 4)
    for y in range(height):
        kind, row = lines[y * stride], bytearray(lines[y * stride + 1:(y + 1) * stride])
        for x in range(len(row) if kind else 0):
            left, corner = (row[x - 4], above[x - 4]) if x >= 4 else (0, 0)
            up = above[x]
            nearest = min((left, up, corner), key=lambda value: abs(left + up - corner - value))
            row[x] = (row[x] + (left, up, (left + up) // 2, nearest)[kind - 1]) % 256
        rows.append(bytes(row))
        above = row
    return width, height, rows


class Workloads(ProjectCase):
    def test_m1_4_native_capture_hud(self):
        self.manifest += '\n[assets.ui-stage]\npath = "hud.html"\n'
        self.scene["required"] = ["ui-stage"]
        self.write()
        (self.root / "hud.html").write_text(
            '<div style="position:absolute;inset:0;background:#0000ff"></div>',
            encoding="utf8",
        )
        output = self.root / ".rgine/captures/hud.png"
        self.invoke("capture", "--output", output)
        data = output.read_bytes()
        self.assertEqual(data[:8], b"\x89PNG\r\n\x1a\n")
        offset = 8
        compressed = bytearray()
        while offset < len(data):
            length = struct.unpack_from(">I", data, offset)[0]
            kind = data[offset + 4:offset + 8]
            if kind == b"IDAT":
                compressed.extend(data[offset + 8:offset + 8 + length])
            offset += length + 12
        self.assertTrue(compressed)
        # The first pixel of the first PNG scanline has no left or upper
        # predictor, regardless of which PNG row filter the encoder chose.
        self.assertEqual(zlib.decompress(compressed)[1:5], bytes((0, 0, 255, 255)))

    def test_m1_4_native_capture_hud_text(self):
        self.manifest += '\n[assets.ui-stage]\npath = "hud.html"\n'
        self.scene["required"] = ["ui-stage"]
        self.write()
        hud = self.root / "hud.html"
        source = '<button style="position:absolute;left:24px;top:24px;width:128px;height:48px;background:#ff0000">{}</button>'
        hud.write_text(source.format("Begin"), encoding="utf8")
        with_text = self.root / ".rgine/captures/with-text.png"
        self.invoke("capture", "--output", with_text)
        hud.write_text(source.format(""), encoding="utf8")
        without_text = self.root / ".rgine/captures/without-text.png"
        self.invoke("capture", "--output", without_text)
        self.assertNotEqual(hashlib.sha256(with_text.read_bytes()).hexdigest(),
                            hashlib.sha256(without_text.read_bytes()).hexdigest())

    def test_m1_4_capture_bound_hud(self):
        self.manifest += '\n[assets.ui-stage]\npath = "hud.html"\n'
        self.scene["required"] = ["ui-stage"]
        self.script = '''fn update(state, event) {
    if event.phase == "enter" { return #{state:#{label:"One", show:true}}; }
    #{state:state}
}'''
        self.write()
        (self.root / "hud.html").write_text(
            '<div style="position:absolute;inset:0;background:#0000ff"></div>'
            '<button data-bind="label" data-visible="show" '
            'style="position:absolute;left:0;top:0;width:128px;height:48px;'
            'background:#ff0000;color:#ffffff"></button>', encoding="utf8")
        first = self.root / ".rgine/captures/bound-one.png"
        self.invoke("capture", "--output", first)
        (self.root / "stage.rhai").write_text(self.script.replace('label:"One"', 'label:"Two"'))
        second = self.root / ".rgine/captures/bound-two.png"
        self.invoke("capture", "--output", second)
        self.assertNotEqual(hashlib.sha256(first.read_bytes()).digest(),
                            hashlib.sha256(second.read_bytes()).digest())
        (self.root / "stage.rhai").write_text(
            self.script.replace('label:"One", show:true', 'label:"Two", show:false'))
        hidden = self.root / ".rgine/captures/bound-hidden.png"
        self.invoke("capture", "--output", hidden)
        data = hidden.read_bytes()
        offset = 8
        compressed = bytearray()
        while offset < len(data):
            length = struct.unpack_from(">I", data, offset)[0]
            if data[offset + 4:offset + 8] == b"IDAT":
                compressed.extend(data[offset + 8:offset + 8 + length])
            offset += length + 12
        self.assertEqual(zlib.decompress(compressed)[1:5], bytes((0, 0, 255, 255)))

    def test_m1_4_capture_localized_hud(self):
        self.manifest += '''
[assets.ui-stage]
path = "hud.html"
[localization]
default = "en"
fallback = "en"
[localization.locales.en]
direction = "ltr"
[localization.locales.en.messages]
greeting = "Ready"
'''
        self.scene["required"] = ["ui-stage"]
        self.write()
        hud = self.root / "hud.html"
        source = ('<div style="position:absolute;inset:0;background:#0000ff"></div>'
                  '<output style="position:absolute;left:24px;top:24px;'
                  'width:160px;height:48px;background:#ff0000;color:#ffffff"{}></output>')
        hud.write_text(source.format(' data-l10n="greeting"'), encoding="utf8")
        localized = self.root / ".rgine/captures/localized.png"
        self.invoke("capture", "--output", localized)
        hud.write_text(source.format('').replace('</output>', 'Ready</output>'), encoding="utf8")
        literal = self.root / ".rgine/captures/literal.png"
        self.invoke("capture", "--output", literal)
        self.assertEqual(hashlib.sha256(localized.read_bytes()).digest(),
                         hashlib.sha256(literal.read_bytes()).digest())

    def test_m2_37_capture_lays_out_menus(self):
        self.manifest += '\n[assets.ui-stage]\npath = "hud.html"\n'
        self.scene["required"] = ["ui-stage"]
        self.write()
        # The button has no position or size of its own.
        (self.root / "hud.html").write_text(
            '<style>main{display:grid;place-items:center;background:#0000ff}'
            'section{display:flex;width:50vw}button{flex:1;height:50vh;border:0;background:#ff0000}'
            '</style><section><button></button></section>', encoding="utf8")
        output = self.root / ".rgine/captures/menu.png"
        self.invoke("capture", "--output", output)
        width, height, rows = png_rows(output.read_bytes())
        # Pixels along the middle row change from blue to red and back.
        row = rows[height // 2]
        red = [x for x in range(width) if row[x * 4:x * 4 + 3] == bytes((255, 0, 0))]
        self.assertEqual((red[0], len(red)), (width // 4, width // 2))
        self.assertEqual(rows[height // 8][:4], bytes((0, 0, 255, 255)))

    def test_m2_37_capture_draws_arabic_and_japanese(self):
        base = self.manifest + '\n[assets.ui-stage]\npath = "hud.html"\n'
        self.scene["required"] = ["ui-stage"]

        def columns(language, direction, message, hud):
            self.manifest = base + (f"[localization]\ndefault = '{language}'\nfallback = '{language}'\n"
                                    f"[localization.locales.{language}]\ndirection = '{direction}'\n"
                                    f"messages = {{ title = '{message}' }}\n")
            self.write()
            (self.root / "hud.html").write_text(hud, encoding="utf8")
            output = self.root / ".rgine/captures/text.png"
            self.invoke("capture", "--output", output)
            width, _, rows = png_rows(output.read_bytes())
            white = bytes((255, 255, 255))
            return [x for x in range(width) if any(row[x * 4:x * 4 + 3] == white for row in rows)]

        flow = ("<style>main{display:block;background:#000}p{margin:0;font-size:40px;color:#fff}</style>"
                "<p data-l10n='title'></p>")
        # The engine has two ways to draw a HUD, and this one has no document layout.
        plain = ("<div style='position:absolute;left:0;top:0;width:100%;height:100%;background:#000'></div>"
                 "<p data-l10n='title' style='position:absolute;left:0;top:0;width:100%;height:80px;"
                 "font-size:40px;color:#fff'></p>")
        for hud, inset in ((flow, 0), (plain, 12)):
            # Arabic starts at the right. Letters that join leave no column between them.
            ink = columns("ar", "rtl", "\u0633\u0633\u0633\u0633", hud)
            self.assertLess(1280 - inset - ink[-1], 12)
            self.assertGreater(ink[0], 1000)
            self.assertEqual(ink, list(range(ink[0], ink[-1] + 1)))
            japanese = columns("ja", "ltr", "\u30a2\u30fc", hud)
            missing = columns("ja", "ltr", "\u0e01\u0e02", hud)
            self.assertLess(japanese[0], inset + 12)
            self.assertNotEqual(japanese, missing)

    def test_m1_4_pixel_capture_hud(self):
        self.manifest += ('\n[assets.ui-stage]\npath = "hud.html"\n'
                          '[pixel]\nwidth = 320\nheight = 180\nlock = "fit"\n')
        self.scene["required"] = ["ui-stage"]
        self.scene["sky"] = [[0, 1, 1], [0, 1, 1]]
        self.write()
        (self.root / "hud.html").write_text(
            '<button style="position:absolute;left:0;top:0;width:80px;height:48px;'
            'background:#ff0000"></button>', encoding="utf8")
        output = self.root / ".rgine/captures/pixel-hud.png"
        self.invoke("capture", "--output", output)
        data = output.read_bytes()
        self.assertEqual(data[:8], b"\x89PNG\r\n\x1a\n")
        self.assertEqual(struct.unpack_from(">II", data, 16), (1280, 720))
        self.assertEqual(data[24:26], bytes((8, 6)))
        offset = 8
        compressed = bytearray()
        while offset < len(data):
            length = struct.unpack_from(">I", data, offset)[0]
            if data[offset + 4:offset + 8] == b"IDAT":
                compressed.extend(data[offset + 8:offset + 8 + length])
            offset += length + 12
        scanline = zlib.decompress(compressed)[:1 + 1280 * 4]
        filtered = scanline[0]
        self.assertIn(filtered, range(5))
        row = bytearray(scanline[1:])
        for index in range(len(row)):
            left = row[index - 4] if index >= 4 else 0
            predictor = {0: 0, 1: left, 2: 0, 3: left // 2, 4: left}[filtered]
            row[index] = (row[index] + predictor) % 256
        self.assertEqual(row[:4], bytes((255, 0, 0, 255)))
        sky = row[100 * 4:101 * 4]
        self.assertGreater(sky[1], 100)
        self.assertGreater(sky[2], 100)

    def protect_save(self, failure):
        self.copy_project("samples/gallery")
        out = self.root / ".rgine/builds/recovery"
        self.invoke("export", "--development", "--output", out)
        result = subprocess.run(["node", "tools/test-save-recovery.mjs", out, failure],
                                cwd=ROOT, capture_output=True, text=True, timeout=90)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_m1_5_rejected_payload_survives_restart(self):
        self.protect_save("rejected")

    def test_m1_5_newer_checkpoint_survives_restart(self):
        self.protect_save("newer")

    def test_m1_5_checkpoint_upgraded_during_play_survives_restart(self):
        self.protect_save("concurrent")

    def route(self, name, steps):
        path = self.root / name
        path.write_text(json.dumps(dict(seed=31, steps=steps)))

    def test_m2_7_arcade_progress_upgrade(self):
        self.copy_project("samples/gallery")
        route = "game/pocket-arcade/tests/jump.json"

        def write(record, expect):
            self.route(route, [dict(input={"saved": {"version": 1, "games": {"arcade": record}}}, expect=expect)])

        upgraded = {"version": 2, "completed": ["jump", "push"]}
        write({"version": 1, "completed": ["jump", "push", "jump"]},
              {"/checkpoint/games/arcade": upgraded, "/state/saves/arcade": upgraded})
        self.invoke("test", "--scenario", "jump")
        write(upgraded, {"/state/saves/arcade": upgraded, "/state/completionCount": 2})
        self.assertNotIn("checkpoint", self.invoke("test", "--scenario", "jump")["snapshot"])
        write({"version": 999}, {"/tick": 1})
        self.invoke("test", "--scenario", "jump", reject="Unsupported save version for arcade")
        write({"version": 2, "completed": ["missing"]}, {"/tick": 1})
        self.invoke("test", "--scenario", "jump", reject="Invalid Arcade stage")

    def test_m2_8_suspension_does_not_consume_animation_ticks(self):
        self.copy_project("fixtures/instance-grid")
        self.route("tests/controls.json", [
            dict(ticks=5, expect={"/state/tick": 5}),
            dict(input={"lifecycle":"suspend"}, ticks=120, expect={"/tick":5, "/state/tick":5}),
            dict(input={"lifecycle":"resume"}, expect={"/tick":6, "/state/tick":6}),
        ])
        self.invoke("test", "--scenario", "controls")

    def test_m2_8_profile_reports_pool_and_frame_coverage(self):
        self.copy_project("fixtures/instance-grid")
        profile = self.invoke("profile", "--scenario", "field", "--warmup", "5", "--frames", "90")
        self.assertIn("presentationPool", profile)
        pool = profile["presentationPool"]
        self.assertGreater(pool["highWater"], 0)
        self.assertLessEqual(pool["active"], pool["highWater"])
        self.assertLessEqual(pool["highWater"], pool["capacity"])
        self.assertEqual(pool["overflows"], 0)
        self.assertEqual(profile["cpuUpdateUs"]["samples"], 90)
        self.assertEqual(pool, {"capacity":8,"active":2,"highWater":2,"overflows":0})

        # Two cues contend for one slot at entry. The first loop is warmup,
        # and each measured loop has one rejected cue and ends empty.
        manifest = self.root / "game.toml"
        manifest.write_text(manifest.read_text().replace('field = "tests/field-replay.json"', 'field = "tests/pool.json"'))
        scene_path = self.root / "scenes/field.json"
        scene = json.loads(scene_path.read_text())
        scene["presentation_capacity"] = 1
        scene_path.write_text(json.dumps(scene))
        (self.root / "scripts/field.rhai").write_text('''
            fn update(s,e) {
                if e.tick == 1 && e.phase == "step" {
                    return #{state:s, present:[#{text:"first",ticks:1},#{text:"second",ticks:2}]};
                }
                #{state:s}
            }
        ''')
        self.route("tests/pool.json", [
            dict(expect={"/presentationPool/active":1,"/presentationCue/text":"first","/presentationPool/overflows":1}),
            dict(expect={"/presentationPool/active":0,"/presentationCue":None}),
        ])
        self.invoke("test", "--scenario", "field", reject="The presentation pool is full")
        manifest.write_text('allow_overflow = ["presentation"]\n' + manifest.read_text())
        self.invoke("test", "--scenario", "field")
        report = self.invoke("profile", "--scenario", "field", "--warmup", "2", "--frames", "4")
        self.assertEqual(report["presentationPool"], {"capacity":1,"active":0,"highWater":1,"overflows":2})
        self.assertEqual(report["cpuUpdateUs"]["samples"], 4)

    def test_m3_2_streams_distance_lod(self):
        self.manifest = "asset_budget_bytes = 480\ngpu_budget_bytes = 472\n" + self.manifest
        self.manifest += '\n[assets.detail]\npath = "detail.rgm"\n[assets.coarse]\npath = "coarse.rgm"\n'
        self.scene["stream_distance_lod"] = True
        self.scene["entities"] = [dict(id="actor", movable=True, position=[0, 0, -5],
            components=dict(asset="detail", lod=[dict(distance=25, asset="coarse")]))]
        self.script = """fn update(s,e) {
            let far = if "begin" in e.input.actions { true }
                else if "retry" in e.input.actions { false } else { s.get("far") == true };
            let z = if far { 50.0 } else { 0.0 };
            #{state:#{far:far}, camera:[0.0,0.0,z,0.0,0.0]}
        }"""
        triangle = struct.pack("<18f", -1, 0, 0, 1, 0, 0, 1, 0, 0, 1, 0, 0, 0, 1, 0, 1, 0, 0)
        (self.root / "detail.rgm").write_bytes(b"RGM1" + triangle * 4)
        (self.root / "coarse.rgm").write_bytes(b"RGM1" + triangle)
        self.steps = [
            dict(expect={"/assets/live":1, "/assets/residentBytes":384,
                         "/assets/owners/lod":["detail"]}),
            dict(input={"actions":["begin"]}, expect={"/assets/live":1, "/assets/residentBytes":96,
                         "/assets/owners/lod":["coarse"]}),
            dict(input={"actions":["retry"]}, expect={"/assets/live":1, "/assets/residentBytes":384,
                         "/assets/owners/lod":["detail"]}),
        ]
        self.replay()
        cooked = self.invoke("test", "--scenario", "probe", "--target", "web")
        self.assertEqual(cooked["assertions"], 9)

    def test_m3_2_streams_distance_lod_in_browser(self):
        self.copy_project("fixtures/lod")
        path = self.root / "stage.json"
        scene = json.loads(path.read_text())
        scene["stream_distance_lod"] = True
        path.write_text(json.dumps(scene))
        output = self.root.parent / "web"
        self.invoke("export", "--development", "--output", output)
        subprocess.run(["node", "tools/test-lod.mjs", output, "--stream-distance-lod"],
                       cwd=ROOT, check=True, timeout=90)
        manifest = self.root / "game.toml"
        manifest.write_text("asset_budget_bytes = 250\n" +
            manifest.read_text().replace('actions = []', 'actions = ["stay"]'))
        script = self.root / "stage.rhai"
        source = script.read_text()
        old_camera = "let z = [0.0, 8.0, 24.0][e.tick % 3];"
        self.assertIn(old_camera, source)
        script.write_text(source.replace(old_camera,
            'let z = if "stay" in e.input.actions { 0.0 } else { [0.0, 8.0, 24.0][e.tick % 3] };'))
        rejected = self.root.parent / "web-budget"
        self.invoke("export", "--development", "--output", rejected)
        subprocess.run(["node", "tools/test-lod.mjs", rejected,
                        "--stream-distance-lod", "--reject-budget"],
                       cwd=ROOT, check=True, timeout=90)

    def test_m3_2_distance_lod_reduces_drawn_geometry(self):
        self.copy_project("fixtures/instance-grid")
        path = self.root / "scenes/field.json"
        scene = json.loads(path.read_text())
        scene["entities"] = [e for e in scene["entities"] if e.get("movable")]
        self.assertEqual(len(scene["entities"]), 256)
        # Keep every actor directly in front of the camera at both distances.
        for entity in scene["entities"]:
            entity["components"]["lod"] = [{"distance": 25, "asset": "coarse"}]
        (self.root / "scripts/field.rhai").write_text("fn update(s,e) { #{state:s} }")
        manifest = self.root / "game.toml"
        manifest.write_text(manifest.read_text() + '\n[assets.coarse]\npath = "coarse.rgm"\n')
        marker = (self.root / "assets/models/marker.rgm").read_bytes()
        self.assertEqual(marker[:4], b"RGM1")
        (self.root / "coarse.rgm").write_bytes(marker[:4 + 3 * 24])
        def measure(z):
            for index, entity in enumerate(scene["entities"]):
                entity["position"] = [(index % 16 - 8) / 8, (index // 16) / 8, z]
            path.write_text(json.dumps(scene))
            report = self.invoke("profile", "--scenario", "field", "--warmup", "1",
                                 "--frames", "4", "--render")
            self.assertTrue(report["renderAvailable"], report["renderError"])
            self.assertEqual(report["peakMeshInstances"], 256)
            self.assertEqual(report["peakMeshDrawCalls"], 1)
            return report["peakTriangles"]
        near, far, restored = measure(-5), measure(-50), measure(-5)
        self.assertGreater(near, far)
        self.assertEqual(near, 256 * ((len(marker) - 4) // (3 * 24)))
        self.assertEqual(far, 256)
        self.assertEqual(near, restored)

    def test_m3_2_screen_space_lod(self):
        self.copy_project("fixtures/lod")
        path = self.root / "stage.json"
        scene = json.loads(path.read_text())
        scene["entities"] = scene["entities"][:1]
        actor = scene["entities"][0]
        actor["position"] = [0, 0, -10]
        actor["components"]["lod"] = [{"screen_height": 0.20, "asset": "coarse"}]
        (self.root / "stage.rhai").write_text("fn update(s,e) { #{state:s, camera:[0.,0.,0.,0.,0.]} }")
        (self.root / "distances.json").write_text(json.dumps(
            {"seed": 44, "steps": [{"expect": {"/tick": 1}}]}))
        source = self.root / "detail.rgm"
        detail = source.read_bytes()

        def measure(fov, scale):
            import struct

            vertices = [list(v) for v in struct.iter_unpack("<6f", detail[4:])]
            source.write_bytes(detail[:4] + b"".join(
                struct.pack("<6f", *(scale * n for n in v[:3]), *v[3:]) for v in vertices))
            scene["min_horizontal_fov"] = fov
            path.write_text(json.dumps(scene))
            report = self.invoke("profile", "--scenario", "distances", "--warmup", "0",
                                 "--frames", "2", "--render")
            self.assertTrue(report["renderAvailable"], report["renderError"])
            self.assertEqual(report["peakMeshInstances"], 1)
            return report["peakTriangles"]

        self.assertEqual(measure(0, 0.5), 1)
        self.assertEqual(measure(0, 3.0), 2)
        self.assertEqual(measure(145, 3.0), 1)

    def crowd_project(self):
        """An actor with two frames in front of 500 figures that walk past the camera."""
        self.copy_project("fixtures/lod")
        path = self.root / "stage.json"
        scene = json.loads(path.read_text())
        scene["entities"] = [{"id": "actor", "position": [0, 0, -4], "movable": True,
                              "components": {"asset": "detail", "frames": ["coarse"]}}]
        scene["crowds"] = {"people": {
            "count": 500, "speed": [1, 2], "stride": 1.5,
            "members": [{"asset": "detail", "frames": ["coarse"]}],
            "paths": [{"points": [[-5, 0, -30], [5, 0, -30], [5, 0, -40], [-5, 0, -40]], "width": 2}]}}
        path.write_text(json.dumps(scene))
        (self.root / "distances.json").write_text(json.dumps(
            {"seed": 44, "steps": [{"expect": {"/tick": 1}}]}))
        return path, scene

    def test_m2_39_rejects_invalid_frames_and_crowds(self):
        path, scene = self.crowd_project()
        script = self.root / "stage.rhai"
        for result, error in [
            ("frames:#{actor:1}", None),
            ("frames:#{actor:2}", "actor has no mesh frame 2"),
            ("frames:#{other:0}", "other has no mesh frame 0"),
            ("crowds:#{people:#{count:500, tick:9.5}}", None),
            ("crowds:#{people:#{count:501}}", "unknown crowd people, or a count or tick out of range"),
            ("crowds:#{others:#{count:1}}", "unknown crowd others"),
        ]:
            with self.subTest(result=result):
                script.write_text("fn update(s,e) { #{state:s, " + result + "} }")
                self.invoke("test", "--scenario", "distances", reject=error)
        crowd = scene["crowds"]["people"]
        for field, value, error in [
            ("count", 0, "crowd count"),
            ("speed", [2, 1], "crowd speed"),
            ("paths", [{"points": [[0, 0, 0], [0, 1, 0]]}], "must differ on the ground"),
            ("members", [{"asset": "missing"}], "missing must be a registered mesh"),
        ]:
            with self.subTest(field=field):
                changed = {**scene, "crowds": {"people": {**crowd, field: value}}}
                path.write_text(json.dumps(changed))
                self.invoke("validate", reject=error)

    def test_m2_39_crowds_share_draw_calls(self):
        self.crowd_project()
        for result, instances, draws, triangles in [
            # Half of the figures show each frame of the walk.
            ("frames:#{actor:0}", 501, 2, None),
            ("frames:#{actor:0}, crowds:#{people:#{count:0}}", 1, 1, 2),
            ("frames:#{actor:1}, crowds:#{people:#{count:0}}", 1, 1, 1),
        ]:
            with self.subTest(result=result):
                (self.root / "stage.rhai").write_text(
                    "fn update(s,e) { #{state:s, camera:[0.,0.,0.,0.,0.], " + result + "} }")
                report = self.invoke("profile", "--scenario", "distances", "--warmup", "0",
                                     "--frames", "3", "--render")
                self.assertTrue(report["renderAvailable"], report["renderError"])
                self.assertEqual(report["peakMeshInstances"], instances)
                self.assertEqual(report["peakMeshDrawCalls"], draws)
                if triangles:
                    self.assertEqual(report["peakTriangles"], triangles)
                else:
                    self.assertAlmostEqual(report["peakTriangles"], 752, delta=40)

    def test_m3_2_rejects_invalid_lod(self):
        self.copy_project("fixtures/lod")
        path = self.root / "stage.json"
        scene = json.loads(path.read_text())
        lod = scene["entities"][0]["components"]["lod"]
        for levels, error in [
            ([{"distance": 0, "asset": "coarse"}], "LOD distances"),
            ([{"distance": 16, "asset": "coarse"}, {"distance": 15, "asset": "detail"}], "LOD distances"),
            ([{"distance": 15, "asset": "detail"}], "distinct registered mesh"),
            ([{"distance": 15, "asset": "missing"}], "distinct registered mesh"),
            ([{"screen_height": 0, "asset": "coarse"}], "LOD screen heights"),
            ([{"screen_height": 0.2, "distance": 15, "asset": "coarse"}], "one LOD threshold"),
        ]:
            with self.subTest(levels=levels):
                lod[:] = levels
                path.write_text(json.dumps(scene))
                self.invoke("validate", reject=error)
        lod[:] = [{"distance": 15, "asset": "coarse"}]
        scene["entities"][0]["movable"] = False
        path.write_text(json.dumps(scene))
        self.invoke("validate", reject="requires an unskinned movable mesh")
