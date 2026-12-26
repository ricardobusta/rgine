"""Proposed scene and Rhai interfaces. Each case exercises a real engine replay."""
import json
import re
import struct
import subprocess
import sys
import zlib

from project import CLI, ProjectCase, ROOT


class Runtime(ProjectCase):
    def test_m1_3_parallel_required_assets_join_before_commit(self):
        self.manifest += ('\n[assets.first]\npath = "first.rgm"\n'
                          '[assets.second]\npath = "second.rgm"\n')
        self.scene["required"] = ["first", "second"]
        (self.root / "first.rgm").write_bytes((ROOT / "fixtures/lod/coarse.rgm").read_bytes())
        (self.root / "second.rgm").write_bytes((ROOT / "fixtures/lod/detail.rgm").read_bytes())
        self.write()
        authored = self.invoke("test", "--scenario", "probe")
        packed = self.invoke("test", "--scenario", "probe", "--target", "web")
        self.assertEqual(
            {key: value for key, value in packed["snapshot"].items() if key != "appliedRevision"},
            {key: value for key, value in authored["snapshot"].items() if key != "appliedRevision"})
        self.assertEqual(packed["bundleStreaming"]["decodedFiles"], 2)
        self.assertGreaterEqual(packed["bundleStreaming"]["workerCapacity"], 1)

    def test_m3_9_mesh_sections(self):
        self.manifest += '\n[assets.surface]\npath = "surface.rgm"\n'
        self.scene["required"] = ["surface"]
        self.scene["entities"] = [dict(id="surface", position=[0, 0, -5],
                                       components=dict(asset="surface"))]
        self.write()
        vertex = (0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.5, 0.5,
                  0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0)
        sections = struct.pack("<I", 2) + struct.pack("<II", 3, 1) + struct.pack("<II", 7, 1)
        mesh = b"RGM3" + sections + struct.pack("<15f", *vertex) * 6
        path = self.root / "surface.rgm"
        path.write_bytes(mesh)
        self.invoke("validate")
        self.assertEqual(self.invoke("test", "--scenario", "probe")["assertions"], 1)
        self.assertEqual(self.invoke("test", "--scenario", "probe", "--target", "web")["assertions"], 1)
        for broken in (mesh[:-4], mesh[:8] + struct.pack("<II", 3, 0) + mesh[16:],
                       mesh[:8] + struct.pack("<II", 3, 3) + mesh[16:]):
            path.write_bytes(broken)
            self.invoke("validate", reject="surface.rgm")

    def test_m2_20_script_output_reaches_logs(self):
        self.script = '''fn helper(n) { debug(#{n:n}); }
fn update(s,e) {
    if e.phase == "enter" { print("entered"); }
    if "begin" in e.input.actions {
        helper(7);
        print([1, 2]);
    }
    if "retry" in e.input.actions {
        print("before the failure");
        throw "broken rule";
    }
    if e.phase == "step" { print("tick"); }
    #{state:s}
}'''
        self.steps = [dict(input={"actions":["begin"]}, ticks=12, expect={"/tick":12})]
        self.write()
        report = self.invoke("test", "--scenario", "probe")
        found = [(r["level"], r["source"], r["message"], r["count"]) for r in report["log"]]
        self.assertEqual(found, [
            ("info", "stage.rhai:3", "entered", 1),
            ("debug", "stage.rhai:1", '#{"n": 7}', 1),
            ("info", "stage.rhai:6", "[1, 2]", 1),
            ("info", "stage.rhai:12", "tick", 12),
        ])
        log = self.root / ".rgine/logs/test.log"
        self.assertIn("INFO [stage tick 12] stage.rhai:12: tick (x12)", log.read_text())
        # Packed content loads during a tick, which then runs again. Output stays single.
        cooked = self.invoke("test", "--scenario", "probe", "--target", "web")
        self.assertEqual(cooked["log"], report["log"])
        self.steps.append(dict(input={"actions":["retry"]}, expect={"/tick":13}))
        self.write()
        for target in ([], ["--target", "web"]):
            self.invoke("test", "--scenario", "probe", *target, reject="stage.rhai:10:9: Runtime error: broken rule")
            self.assertIn("stage.rhai:9: before the failure", log.read_text())

    def test_m2_20_misspelled_keys_stop_the_replay(self):
        cases = [
            ("s.score = 1; print(s.scroe);", "stage.rhai:2:39: Property not found: scroe"),
            ("s.score = 1; s.scroe += 1;", "a property that was never set"),
            ("if e.input.actoins != () { }", "stage.rhai:2:29: Property not found: actoins"),
            ("fail(s);", ", in fail called at 2:"),
            ("fail(s);", "stage.rhai:1:16: Property not found: gone"),
        ]
        for body, reason in cases:
            with self.subTest(body=body):
                self.script = "fn fail(s) { s.gone }\nfn update(s,e) { " + body + " #{state:s} }"
                self.write()
                self.invoke("test", "--scenario", "probe", reject=reason)
        # An optional read, a new key and every documented input field stay valid.
        self.script = '''fn update(s,e) {
            s.fresh = s.get("absent") == () && !("absent" in s) && e.input.saved == ()
                && e.input.pointers == [] && e.input.lifecycle == () && e.physics == () && e.target == ();
            #{state:s}
        }'''
        self.steps = [dict(expect={"/state/fresh": True})]
        self.replay()

    def test_m2_20_hud_reports_missing_state(self):
        self.manifest += '\n[assets.ui-stage]\npath = "stage.html"\n'
        self.scene["required"] = ["ui-stage"]
        hud = self.root / "stage.html"
        self.script = 'fn update(s,e) { s.score = 1; s.empty = (); #{state:s} }'
        hud.write_text('<div data-visible="score"><output data-bind="empty"></output></div>')
        self.replay()
        for attribute in ("data-bind", "data-visible"):
            hud.write_text(f'<div><output {attribute}="scroe"></output></div>')
            for command in (["validate"], ["test", "--scenario", "probe"]):
                self.invoke(*command, reject=f'stage.html: {attribute}="scroe" names a key missing')

    def test_m2_12_cpu_particles(self):
        self.manifest += '\n[assets.tiles]\npath = "tiles.png"\n'
        (self.root / "tiles.png").write_bytes((ROOT / "samples/gallery/game/pocket-arcade/assets/textures/jump.png").read_bytes())
        self.scene["atlas"] = "tiles"
        self.scene["particles"] = dict(capacity=5, emitters={
            "puff": dict(sprite=[0, 0, 1, 1], size=[8, 2], lifetime=[3, 3],
                         velocity=[[-30, -60], [30, -30]], acceleration=[0, 60]),
            "drip": dict(sprite=[1, 0, 1, 1], size=[8, 8], lifetime=[1, 1],
                         continuous=dict(position=[6, 8], count=1, interval_ticks=4)),
        })
        self.script = '''fn update(s,e) {
            let bursts = [];
            if "begin" in e.input.actions { bursts = [#{emitter:"puff", position:[40,24], count:6}]; }
            if "retry" in e.input.actions { bursts = [#{emitter:"missing", position:[0.5,0], count:1}]; }
            #{state:s, emit_particles:bursts}
        }'''
        self.steps = [dict(input={"actions":["begin"]}, expect={"/tick":1})]
        self.write()
        for target in ([], ["--target", "web"]):
            self.invoke("test", "--scenario", "probe", *target, reject="The particles pool is full")
        # A game that drops particles on purpose says so once in its manifest.
        self.manifest = 'allow_overflow = ["particles"]\n' + self.manifest
        self.steps = [
            dict(input={"actions":["begin"]}, expect={"/particlePool/active":5,"/particlePool/overflows":1}),
            dict(input={"lifecycle":"suspend"}, ticks=10, expect={"/particlePool/active":5,"/tick":1}),
            dict(input={"lifecycle":"resume"}, ticks=2, expect={"/particlePool/active":5,"/tick":3}),
            dict(expect={"/particlePool/active":1,"/particlePool/highWater":5,"/tick":4}),
        ]
        source = self.replay()
        self.assertEqual(source["particleFirst"]["position"], [6.0, 8.0])
        self.assertEqual(source["particleFirst"]["size"], 8)
        cooked = self.invoke("test", "--scenario", "probe", "--target", "web")["snapshot"]
        self.assertEqual(cooked["particlePool"], source["particlePool"])
        self.assertEqual(cooked["particleFirst"], source["particleFirst"])
        profile = self.invoke("profile", "--scenario", "probe", "--warmup", "0", "--frames", "14")
        self.assertEqual(profile["particlePool"], dict(active=1, capacity=5, highWater=5, overflows=1))
        warmed = self.invoke("profile", "--scenario", "probe", "--warmup", "1", "--frames", "13")
        self.assertEqual(warmed["particlePool"], dict(active=1, capacity=5, highWater=5, overflows=0))
        self.steps = self.steps[:3]
        source = self.replay()
        again = self.replay()
        self.assertEqual(source["particleFirst"], again["particleFirst"])
        changed = self.invoke("test", "--scenario", "probe", "--seed", "42")["snapshot"]
        self.assertNotEqual(source["particleFirst"]["position"], changed["particleFirst"]["position"])
        self.steps.append(dict(input={"actions":["retry"]}, expect={"/tick":4}))
        self.write()
        self.invoke("test", "--scenario", "probe", reject="unknown particle emitter")

        self.script = '''fn update(s,e) {
            if e.phase != "step" { return #{state:s}; }
            let position = if "retry" in e.input.actions { [6, 8, 10] } else { [6, 8.5] };
            #{state:s, emit_particles:[#{emitter:"drip", position:position, count:1}]}
        }'''
        self.steps = [dict(expect={"/particleFirst/position": [6.0, 8.5]})]
        self.replay()
        self.steps.append(dict(input={"actions":["retry"]}, expect={"/tick":2}))
        self.write()
        self.invoke("test", "--scenario", "probe", reject="exactly two coordinates")

    def test_m2_5_performance_budgets(self):
        self.manifest += '\n[assets.tiles]\npath = "tiles.png"\n'
        (self.root / "tiles.png").write_bytes((ROOT / "samples/gallery/game/pocket-arcade/assets/textures/jump.png").read_bytes())
        self.scene.update(atlas="tiles", particles=dict(capacity=8, emitters={
            "drip": dict(sprite=[0, 0, 1, 1], size=[8, 8], lifetime=[4, 4],
                         continuous=dict(position=[6, 8], count=1, interval_ticks=1))}))
        self.steps = [dict(ticks=30, expect={"/tick":30})]
        self.write()
        manifest = self.root / "game.toml"
        source = manifest.read_text()
        target = {"linux":"linux", "darwin":"macos", "win32":"windows"}[sys.platform]
        output = self.root / ".rgine/profiles/checked.json"
        def profile(limits, *args, scenario="probe", target=target, **options):
            manifest.write_text(source + f"\n[budgets.{target}.performance.{scenario}]\n{limits}\n")
            return self.invoke("profile", "--scenario", "probe", "--warmup", "10", "--frames", "20",
                               "--output", output, *args, **options)
        def checks(report):
            return {check["limit"]: (check["measured"], check["passed"]) for check in report["performance"]["checks"]}

        wide = "max_update_p95_us = 1e9\nmax_particle_update_p95_us = 1e9\n"
        report = profile(wide + "max_live_particles = 4", "--check")
        self.assertIs(report["performance"]["passed"], True)
        self.assertEqual(report["particleUpdateUs"]["samples"], 20)
        self.assertEqual(checks(report), {
            "max_update_p95_us": (report["cpuUpdateUs"]["p95"], True),
            "max_particle_update_p95_us": (report["particleUpdateUs"]["p95"], True),
            "max_live_particles": (4, True)})
        # Without --check the report still names the limit that was missed.
        over = wide + "max_live_particles = 3"
        self.assertIs(profile(over)["performance"]["passed"], False)
        profile(over, "--check", reject="max_live_particles is 3, measured 4")
        self.assertEqual(checks(json.loads(output.read_text()))["max_live_particles"], (4, False))
        profile("max_particle_update_p95_us = 0.000001", "--check", reject="max_particle_update_p95_us is")
        # A limit that needs rendering cannot pass on a CPU profile.
        unmeasured = profile("max_triangles = 100")
        self.assertIsNone(unmeasured["performance"]["passed"])
        profile("max_triangles = 100", "--check", reject="max_triangles was not measured")

        other = "macos" if target != "macos" else "linux"
        self.assertNotIn("performance", profile(wide, target=other))
        profile(wide, "--check", target=other, reject="no performance budget for scenario")
        for limits, options, reason in [
            ("max_update_p95_us = 0", {}, "max_update_p95_us must be positive"),
            ("max_update_p95_us = inf", {}, "max_update_p95_us must be positive"),
            ("", {}, "has no limits"),
            (wide, dict(scenario="ghost"), "unknown scenario"),
            (wide, dict(target="web"), "requires a desktop target"),
        ]:
            profile(limits, reject=reason, **options)

    def test_m2_12_cpu_particle_rendering(self):
        self.manifest += '\n[assets.atlas]\npath = "atlas.png"\n'
        self.scene.update(atlas="atlas", fixed_camera=True,
            lighting_2d=dict(ambient=[0.25, 0.25, 0.25]),
            tilemap=dict(tile_size=[8, 8], cell_size=[8, 8], chunk_size=1, layers=[
                dict(id="front", phase="foreground", chunks=[dict(at=[2, 1], tiles=[3])])]),
            particles=dict(capacity=2, emitters={
                "lit": dict(sprite=[8, 0, 8, 8], size=[8, 8], lifetime=[1, 1], lit=True),
                "unlit": dict(sprite=[8, 0, 8, 8], size=[8, 8], lifetime=[1, 1]),
            }))
        self.script = '''fn update(s,e) {
            let bursts = if "begin" in e.input.actions {
                [#{emitter:"lit", position:[8,8], count:1},
                 #{emitter:"unlit", position:[14.5,8], count:1}]
            } else { [] };
            #{state:s, sprites:[[0,0,8,8,8,8]], emit_particles:bursts}
        }'''

        # Eight-pixel red, green and blue atlas regions without image dependencies.
        def chunk(kind, data):
            return (struct.pack(">I", len(data)) + kind + data
                    + struct.pack(">I", zlib.crc32(kind + data)))

        row = b"\0" + b"".join(bytes(rgb) * 8 for rgb in [
            (255, 0, 0, 255), (0, 255, 0, 255), (0, 0, 255, 255)])
        (self.root / "atlas.png").write_bytes(bytes.fromhex("89504e470d0a1a0a")
            + chunk(b"IHDR", struct.pack(">IIBBBBB", 24, 8, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(row * 8))
            + chunk(b"IEND", b""))
        self.write()
        output = self.root.parent / "web"
        self.invoke("export", "--development", "--host", ROOT / "target/web-host",
                    "--output", output)
        subprocess.run(["node", "tools/test-particles.mjs", output],
                       cwd=ROOT, check=True, timeout=90)

    def test_m2_12_sprite_lighting(self):
        import json

        self.manifest += '\n[assets.tiles]\npath = "tiles.png"\n'
        (self.root / "tiles.png").write_bytes((ROOT / "samples/gallery/game/pocket-arcade/assets/textures/jump.png").read_bytes())
        self.scene["atlas"] = "tiles"
        self.scene["tilemap"] = dict(tile_size=[1, 1], cell_size=[24, 24], chunk_size=1,
            layers=[dict(id="ground", lit=True, chunks=[dict(at=[0, 0], tiles=[1])])])
        self.write()
        light = dict(position=[8, 16], color=[1, 0.5, 0], radius=64, space="tilemap")
        lighting = dict(ambient=[0.25, 0.25, 0.25], sprites=True, lights=[light])
        change = dict(op="set_lighting_2d", scene="stage", lighting=lighting)
        batch = self.root.parent / "lighting.json"
        batch.write_text(json.dumps({"changes": [change]}))
        plan = self.invoke("plan", batch)
        self.invoke("apply", batch, "--revision", plan["revision"], "--next-revision",
                    plan["nextRevision"], "--operation", "sprite-lighting")
        self.assertEqual(json.loads((self.root / "stage.json").read_text())
                         ["lighting_2d"]["lights"][0], dict(light, intensity=1))
        self.invoke("test", "--scenario", "probe", "--target", "web")
        for lights, error in [
            ([dict(light, radius=0)], "2D light radius"),
            ([dict(light, color=[1, 2, 0])], "2D light color"),
            ([light] * 9, "up to eight 2D lights"),
        ]:
            with self.subTest(error=error):
                self.scene["lighting_2d"] = dict(lighting, lights=lights)
                self.write()
                self.invoke("validate", reject=error)
        self.scene.pop("tilemap")
        self.scene["lighting_2d"] = lighting
        self.write()
        self.invoke("validate", reject="tilemap-space light requires a tilemap")

    def test_m2_12_local_lights(self):
        import json

        self.write()
        point = dict(kind="point", position=[0, 1, 2], color=[1, 0.5, 0], range=5, intensity=2)
        spot = dict(kind="spot", position=[2, 1, 0], color=[0, 0, 1], range=8,
                    direction=[0, 0, -1], inner_angle=12, outer_angle=24)
        lighting = dict(ambient=[0.1, 0.1, 0.1], local_lights=[point, spot])
        batch = self.root.parent / "lighting.json"
        batch.write_text(json.dumps({"changes": [dict(op="set_lighting", scene="stage", lighting=lighting)]}))
        plan = self.invoke("plan", batch)
        self.invoke("apply", batch, "--revision", plan["revision"], "--next-revision",
                    plan["nextRevision"], "--operation", "local-lights")
        self.assertEqual(json.loads((self.root / "stage.json").read_text())["lighting"]["local_lights"],
                         [point, dict(spot, intensity=1)])
        self.invoke("test", "--scenario", "probe", "--target", "web")
        for lights, error in [
            ([dict(point, range=0)], "local light range"),
            ([dict(spot, inner_angle=30)], "spot angles"),
            ([dict(spot, direction=[0, 0, 0])], "spot direction"),
            ([point] * 9, "up to eight local lights"),
        ]:
            with self.subTest(error=error):
                self.scene["lighting"] = dict(lighting, local_lights=lights)
                self.write()
                self.invoke("validate", reject=error)

    def test_m2_12_layered_tilemap(self):
        self.manifest += '\n[assets.tiles]\npath = "tiles.png"\n'
        (self.root / "tiles.png").write_bytes((ROOT / "samples/gallery/game/pocket-arcade/assets/textures/jump.png").read_bytes())
        self.scene["atlas"] = "tiles"
        self.scene["tilemap"] = dict(tile_size=[1, 1], cell_size=[24, 24], chunk_size=2,
            layers=[
                dict(id="floor", chunks=[
                    dict(at=[0, 0], tiles=[1, 1, 1, 1]),
                    dict(at=[-1, 0], tiles=[2, 0, 0, 2]),
                ]),
                dict(id="canopy", phase="foreground",
                     chunks=[dict(at=[0, 0], tiles=[0, 3, 0, 0])]),
            ])
        self.script = '''fn update(s,e) {
            if "begin" in e.input.actions {
                return #{state:s, tilemap_offset:[-12,0],
                    tiles:[#{layer:"floor", cell:[1,0], tile:0},
                           #{layer:"floor", cell:[-1,0], tile:3}]};
            }
            if "retry" in e.input.actions {
                return #{state:s, tiles:[#{layer:"floor", cell:[99,0], tile:1}]};
            }
            #{state:s}
        }'''
        floor = "/tilemap/layers/floor/chunks"
        changed = {floor + "/0/revision": 1, floor + "/0/activeTiles": 3,
                   floor + "/1/revision": 1, floor + "/1/activeTiles": 3,
                   "/tilemap/layers/canopy/chunks/0/revision": 0,
                   "/tilemap/offset": [-12, 0]}
        self.steps = [dict(expect={floor + "/0/activeTiles": 4}),
                      dict(input={"actions":["begin"]}, expect=changed),
                      dict(input={"actions":["begin"]}, expect=changed)]
        authored = self.replay()
        cooked = self.invoke("test", "--scenario", "probe", "--target", "web")["snapshot"]
        self.assertEqual(cooked["tilemap"], authored["tilemap"])
        self.steps.append(dict(input={"actions":["retry"]}, expect={"/tick": 4}))
        self.write()
        self.invoke("test", "--scenario", "probe", reject="undeclared tile chunk")
        self.scene["tilemap"]["layers"][1]["chunks"][0]["tiles"] = [4294967295, 0, 0, 0]
        self.write()
        self.invoke("validate", reject="outside the tile atlas")
        self.scene["tilemap"]["layers"][1]["chunks"][0]["tiles"] = [0, 3, 0, 0]
        import json

        authored_map = self.scene.pop("tilemap")
        self.scene.pop("atlas")
        self.steps = [dict(expect={"/tick": 1})]
        self.write()
        batch = self.root.parent / "tiles.json"
        batch.write_text(json.dumps({"changes": [dict(
            op="set_tilemap", scene="stage", atlas="tiles", tilemap=authored_map)]}))
        plan = self.invoke("plan", batch)
        self.invoke("apply", batch, "--revision", plan["revision"], "--next-revision",
                    plan["nextRevision"], "--operation", "author-tilemap")
        assert json.loads((self.root / "stage.json").read_text())["tilemap"]["chunk_size"] == 2
        self.assertEqual(self.invoke("test", "--scenario", "probe")["snapshot"]
                         ["tilemap"]["layers"]["canopy"]["chunks"][0]["activeTiles"], 1)

    def test_m2_14_terrain_foot_ik(self):
        from copy import deepcopy
        import json
        import math

        source = ROOT / "fixtures/animation"
        skinned = json.loads((source / "stage.json").read_text())["entities"][0]
        (self.root / "flag.rgm").write_bytes((source / "flag.rgm").read_bytes())
        self.manifest += '\n[assets.flag]\npath="flag.rgm"\n'
        self.scene["required"] = ["flag"]
        for links in skinned["skin"]["weights"]:
            for link in links:
                link["joint"] = {"root": "hip", "tip": "foot"}[link["joint"]]
        skinned["id"] = "actor"
        chain = dict(id="leg", hip="hip", knee="knee", foot="foot", pole=[0, 0, 1],
                     probe_above=0.9, probe_below=1.2, sole_offset=0.05)
        skinned["foot_ik"] = [chain]
        second_actor = deepcopy(skinned)
        second_actor.update(id="second", position=[3, 0, 0])
        self.scene["entities"] = [skinned, second_actor]
        self.scene["skeletons"] = {"flag": {
            "joints": [
                {"id": "hip", "translation": [0, 1.6, 0]},
                {"id": "knee", "parent": "hip", "translation": [0, -0.75, 0.18]},
                {"id": "foot", "parent": "knee", "translation": [0, -0.75, -0.18]},
            ],
            "clip": {"duration_ticks": 1},
        }}

        def platform(x, height):
            return dict(desc=dict(body_type="fixed", position=[x, height - 0.25, 0],
                             shape=dict(kind="box", half_extents=[1, 0.25, 1])))

        upper = dict(desc=dict(body_type="fixed", position=[3, 0, 0], shape=dict(kind="trimesh",
            vertices=[[-1, 0.65, 1], [1, 0.65, 1], [1, 0.65, -1], [-1, 0.65, -1]],
            triangles=[[0, 1, 2], [0, 2, 3]])))
        sensor = dict(platform(0, 0.85), sensor=True)
        self.scene["physics"] = dict(dimension="3d", gravity=[0, -9.81, 0],
            bodies={"step": platform(0, 0.35), "upper": upper, "drop": platform(9, -0.8), "sensor": sensor})
        self.script = '''fn update(s,e) {
            if e.phase == "enter" { s = #{x: 0.0}; }
            if "begin" in e.input.actions { s.x += 3.0; }
            #{state:s, poses:#{actor:[s.x, 0.0, 0.0, 0.0]}}
        }'''
        self.steps = [dict(expect={"/footIk/actor/leg/grounded": True})]
        authored = self.replay()
        first = authored["footIk"]["actor"]["leg"]
        self.assertAlmostEqual(first["foot"][1], 0.4, places=5)
        self.assertAlmostEqual(authored["footIk"]["second"]["leg"]["foot"][1], 0.7, places=5)
        self.steps.append(dict(input={"actions":["begin"]}, expect={"/footIk/actor/leg/grounded": True}))
        second = self.replay()["footIk"]["actor"]["leg"]
        self.assertAlmostEqual(second["foot"][1], 0.7, places=5)
        self.assertAlmostEqual(second["foot"][0], 3.0, places=5)
        self.steps.append(dict(input={"actions":["begin"]}, expect={"/footIk/actor/leg/grounded": False}))
        missing = self.replay()["footIk"]["actor"]["leg"]
        self.assertAlmostEqual(missing["foot"][1], 0.1, places=5)
        self.steps.append(dict(input={"actions":["begin"]}, expect={"/footIk/actor/leg/clamped": True}))
        clamped = self.replay()["footIk"]["actor"]["leg"]
        for result in (first, second, clamped):
            length = math.hypot(0.75, 0.18)
            self.assertAlmostEqual(math.dist(result["hip"], result["knee"]), length, places=5)
            self.assertAlmostEqual(math.dist(result["knee"], result["foot"]), length, places=5)
        cooked = self.invoke("test", "--scenario", "probe", "--target", "web")["snapshot"]
        self.assertEqual(cooked["footIk"]["actor"]["leg"], clamped)

        self.scene["skeletons"]["flag"]["clip"]["duration_ticks"] = 2
        chain["weight_keys"] = [[0, 0.0], [1, 0.0], [2, 1.0]]
        self.steps = [dict(expect={"/footIk/actor/leg/grounded": False})]
        self.assertAlmostEqual(self.replay()["footIk"]["actor"]["leg"]["foot"][1], 0.1, places=5)
        self.steps.append(dict(expect={"/footIk/actor/leg/grounded": True}))
        self.assertAlmostEqual(self.replay()["footIk"]["actor"]["leg"]["foot"][1], 0.4, places=5)
        chain["weight"] = 0
        second_actor["foot_ik"][0]["weight"] = 0
        self.steps = [dict(expect={"/tick": 1})]
        disabled = self.replay()
        self.assertNotIn("footIk", disabled)
        self.assertEqual(disabled["skeletons"], authored["skeletons"])
        chain["knee"] = "hip"
        self.write()
        self.invoke("validate", reject="direct hip, knee and foot chain")

    def test_m2_29_console_host_has_no_desktop_dependencies(self):
        cargo = "cargo" if sys.platform == "win32" else "tools/cargo"
        tree = subprocess.check_output(
            [cargo, "tree", "--locked", "-p", "rgine-host", "--no-default-features",
             "--target", "all", "--edges", "normal,build", "--prefix", "none", "--format", "{p}"],
            cwd=ROOT, text=True)
        names = {line.split()[0] for line in tree.splitlines() if line}
        self.assertLessEqual({"rgine-runtime", "fontdue"}, names)
        # js-sys is the browser's standard library and never reaches a console.
        system = re.compile(r"(?!js-sys$)(?:wgpu|winit|gilrs|cpal|rusqlite|pollster|windows|objc|ndk|jni|x11|"
                            r"wayland|alsa|coreaudio|raw-window-handle|rgine-render|.*-sys$)")
        self.assertEqual(sorted(filter(system.match, names)), [])

    def test_m2_37_unsupported_css_warns(self):
        self.manifest += '\n[assets.ui-stage]\npath = "hud.html"\n'
        self.scene["required"] = ["ui-stage"]
        self.write()
        hud = self.root / "hud.html"
        hud.write_text("<style>p{display:flex;gap:4px;float:left}</style><p>Ready</p>", encoding="utf8")
        self.assertEqual(self.invoke("validate")["warnings"],
                         ["hud.html: native players ignore float:left"])
        hud.write_text("<style>p{display:flex;gap:4px}</style><p>Ready</p>", encoding="utf8")
        self.assertEqual(self.invoke("validate")["warnings"], [])

    def test_m2_31_reference_cycles_name_the_line(self):
        self.script = """fn update(s,e) {
    let node = #{};
    node.next = || node;
    #{state:s}
}"""
        self.write()
        self.invoke("test", "--scenario", "probe", reject="stage.rhai:3")

    def test_m2_31_targets_have_their_own_limits(self):
        self.copy_project("fixtures/memory")
        manifest = self.root / "game.toml"
        text = manifest.read_text(encoding="utf8")
        manifest.write_text(text + "\n[budgets.web]\ngpu_budget_bytes = 60000\n", encoding="utf8")
        limits = self.invoke("cook", "--target", "web")["memoryLimits"]
        self.assertEqual(limits, dict(cpu=104000, gpu=60000, audio=128 * 1024 * 1024))
        limits = self.invoke("cook", "--target", "linux")["memoryLimits"]
        self.assertEqual(limits["gpu"], 1024 * 1024 * 1024)

    def test_m2_32_soak_changes_scenes_and_survives_cyclic_scripts(self):
        self.copy_project("fixtures/memory")
        # A run this short only shows that the measurement works.
        report = self.invoke("soak", "--scenario", "cycle", "--minutes", "0.05",
                             "--limit", "100", "--fault", "knot")
        self.assertGreater(report["sceneChanges"], 10)
        self.assertEqual(report["scriptFaults"], report["rounds"])
        self.invoke("soak", "--scenario", "cycle", "--minutes", "0.05",
                    "--fault", "wave", reject="undeclared action")

    def test_harness(self):
        # Positive control so a missing CLI or malformed common fixture is visible.
        self.assertEqual(self.replay()["scene"], "stage")

    def test_m1_4_skeletal_sampling(self):
        self.scene["skeletons"] = {"arm": {
            "joints": [{"id": "root", "translation": [0, 1, 0]},
                       {"id": "tip", "parent": "root", "translation": [0, 2, 0]}],
            "clip": {"duration_ticks": 60, "loop": True, "tracks": [
                {"joint": "root", "translation": [[0, [0, 1, 0]], [60, [6, 1, 0]]]}
            ]}
        }}
        tip = "/skeletons/arm/joints/tip/worldPosition"
        self.steps = [
            dict(ticks=30, expect={tip: [3.0, 3.0, 0.0]}),
            dict(input={"lifecycle": "suspend"}, expect={tip: [3.0, 3.0, 0.0]}),
            dict(input={"lifecycle": "resume"}),
            dict(ticks=29, expect={tip: [0.0, 3.0, 0.0]}),
        ]
        self.replay()
        self.scene["skeletons"]["arm"]["joints"][0]["parent"] = "tip"
        self.write()
        self.invoke("validate", reject="cycle")

    def test_m1_4_clip_blending(self):
        import json
        from copy import deepcopy

        source = ROOT / "fixtures/animation"
        flag = json.loads((source / "stage.json").read_text())["entities"][0]
        (self.root / "flag.rgm").write_bytes((source / "flag.rgm").read_bytes())
        self.manifest += '\n[assets.flag]\npath="flag.rgm"\n'
        self.scene["required"] = ["flag"]

        def hold(x, **extra):
            return dict(duration_ticks=4, tracks=[
                dict(joint="tip", translation=[[0, [x, 0, 0]]])], **extra)

        self.scene["skeletons"] = {"flag": {
            "joints": [{"id": "root"}, {"id": "tip", "parent": "root"}],
            "clip": hold(0, loop=True),
            "clips": {"right": hold(8), "up": dict(duration_ticks=4, loop=True, tracks=[
                dict(joint="tip", translation=[[0, [0, 0, 0]], [4, [0, 4, 0]]]),
                dict(joint="root", rotation=[[0, [0, 0, 1, 0]]])])},
        }}
        first, second = deepcopy(flag), deepcopy(flag)
        first["id"], second["id"] = "first", "second"
        self.scene["entities"] = [first, second]
        # The replay calendar selects one command for each step.
        commands = {
            1: '#{first:#{clip:"right", blend_ticks:4}}',
            2: '#{first:#{clip:"default", blend_ticks:2}}',
            3: '#{first:#{clip:"right"}}',
            4: '#{first:#{clip:"right", restart:true, start_tick:3}}',
            5: '#{second:#{clip:"up", blend_ticks:2, start_tick:2}}',
        }

        def run(steps):
            # One step gives [first x, second x, second y].
            branches = "".join(f"if e.calendar == {key} {{ a = {value}; }}\n"
                               for key, value in commands.items())
            self.script = ('fn update(s,e) { let a = #{}; if e.phase == "step" {' + branches + '}\n'
                           's.seen = e.animations; #{state:s, animations:a} }')
            self.steps = [dict(input={"calendar": key}, expect={"/scene": "stage"}) for key in steps]
            return self.replay()

        def tip(snapshot, actor="first"):
            return snapshot["animations"][actor]["joints"]["tip"]["worldPosition"]

        # A blend starts at the current pose and leaves the other actor alone.
        for ticks, x in [(1, 0), (2, 2), (3, 4), (5, 8), (6, 8)]:
            snapshot = run([1] + [0] * (ticks - 1))
            self.assertAlmostEqual(tip(snapshot)[0], x, places=5)
            self.assertEqual(tip(snapshot, "second"), [0, 0, 0])
        self.assertTrue(snapshot["animations"]["first"]["finished"])
        self.assertEqual(snapshot["state"]["seen"]["first"],
                         {"clip": "right", "tick": 4, "finished": True, "weight": 1})
        # An interrupted blend continues from the pose on screen.
        self.assertAlmostEqual(tip(run([1, 0, 2]))[0], 4, places=5)
        self.assertAlmostEqual(tip(run([1, 0, 2, 0]))[0], 2, places=5)
        self.assertAlmostEqual(tip(run([1, 0, 2, 0, 0]))[0], 0, places=5)
        # Selecting the current clip continues it. A restart is explicit.
        self.assertEqual(run([3, 3, 3])["animations"]["first"]["tick"], 2)
        self.assertEqual(run([3, 0, 4])["animations"]["first"]["tick"], 3)
        # Rotations blend too, and a zero blend switches in the same tick.
        self.assertEqual(tip(run([3]))[0], 8)
        half = run([5, 0])["animations"]["second"]
        self.assertEqual((half["tick"], half["weight"]), (3, 0.5))
        # The tip is halfway to 3 and the root is halfway to 180 degrees.
        self.assertAlmostEqual(half["joints"]["tip"]["worldPosition"][0], -1.5, places=5)
        self.assertAlmostEqual(half["joints"]["tip"]["worldPosition"][1], 0, places=5)
        cooked = self.invoke("test", "--scenario", "probe", "--target", "web")["snapshot"]
        self.assertEqual(cooked["animations"]["second"], half)

        for command, message in [
            ('#{nobody:#{clip:"right"}}', "unknown skinned entity nobody"),
            ('#{first:#{clip:"left"}}', "unknown clip left"),
            ('#{first:#{clip:"right", start_tick:5}}', "past the end"),
            ('#{first:#{clip:"right", speed:2}}', "speed"),
        ]:
            commands[6] = command
            self.steps = []
            with self.assertRaises(AssertionError) as failure:
                run([6])
            self.assertIn(message, str(failure.exception))
        clips = self.scene["skeletons"]["flag"]["clips"]
        clips["default"] = hold(1)
        self.write()
        self.invoke("validate", reject="reserved")
        del clips["default"]
        clips["up"]["tracks"][0]["joint"] = "nose"
        self.write()
        self.invoke("validate", reject="unknown animated joint nose")

    def test_m1_4_clip_foot_contacts(self):
        import json

        source = ROOT / "fixtures/animation"
        actor = json.loads((source / "stage.json").read_text())["entities"][0]
        (self.root / "flag.rgm").write_bytes((source / "flag.rgm").read_bytes())
        self.manifest += '\n[assets.flag]\npath="flag.rgm"\n'
        self.scene["required"] = ["flag"]
        for links in actor["skin"]["weights"]:
            for link in links:
                link["joint"] = {"root": "hip", "tip": "foot"}[link["joint"]]
        chain = dict(id="leg", hip="hip", knee="knee", foot="foot", pole=[0, 0, 1],
                     probe_above=0.9, probe_below=1.2, sole_offset=0.05,
                     clip_weight_keys={"swing": [[0, 0.0]]})
        actor.update(id="actor", foot_ik=[chain])
        self.scene["entities"] = [actor]
        self.scene["skeletons"] = {"flag": {
            "joints": [
                {"id": "hip", "translation": [0, 1.6, 0]},
                {"id": "knee", "parent": "hip", "translation": [0, -0.75, 0.18]},
                {"id": "foot", "parent": "knee", "translation": [0, -0.75, -0.18]},
            ],
            "clip": {"duration_ticks": 1},
            "clips": {"swing": {"duration_ticks": 1}, "stand": {"duration_ticks": 1}},
        }}
        self.scene["physics"] = dict(dimension="3d", gravity=[0, -9.81, 0], bodies={
            "step": dict(desc=dict(body_type="fixed", position=[0, 0.1, 0],
                                   shape=dict(kind="box", half_extents=[1, 0.25, 1])))})
        self.script = '''fn update(s,e) {
            let a = #{};
            if "begin" in e.input.actions { a.actor = #{clip:"swing", blend_ticks:2}; }
            if "retry" in e.input.actions { a.actor = #{clip:"stand"}; }
            #{state:s, animations:a}
        }'''
        leg = "/footIk/actor/leg/grounded"
        self.steps = []
        # The clip releases the foot over the blend, then the next one plants it.
        for step, height in [
            (dict(expect={leg: True}), 0.4),
            (dict(input={"actions": ["begin"]}, expect={leg: True}), 0.4),
            (dict(expect={leg: True}), 0.25),
            (dict(expect={leg: False}), 0.1),
            (dict(input={"actions": ["retry"]}, expect={leg: True}), 0.4),
        ]:
            self.steps.append(step)
            foot = self.replay()["footIk"]["actor"]["leg"]["foot"]
            self.assertAlmostEqual(foot[1], height, places=5)
        chain["clip_weight_keys"] = {"jump": [[0, 0.0]]}
        self.write()
        self.invoke("validate", reject="unknown foot IK clip jump")

    def test_m2_2_triangle_mesh_collision(self):
        mesh = dict(kind="trimesh", vertices=[[-4, 0, -4], [4, 0, -4], [4, 0, 4], [-4, 0, 4]],
                    triangles=[[0, 2, 1], [0, 3, 2]])
        self.scene["physics"] = dict(dimension="3d", gravity=[0, -9.81, 0], bodies={
            "ground": dict(desc=dict(body_type="fixed", position=[0, 0, 0], shape=mesh)),
            "ball": dict(desc=dict(body_type="dynamic", position=[1, 3, 0],
                                   shape=dict(kind="ball", radius=0.5)))
        })
        self.steps = [dict(ticks=240, expect={"/physics/tick": 240})]
        body = self.replay()["physics"]["bodies"]["ball"]
        self.assertAlmostEqual(body["position"][1], 0.5, delta=0.03)
        self.assertAlmostEqual(body["velocity"][1], 0, delta=0.03)
        ground = self.scene["physics"]["bodies"]["ground"]
        for triangles, message in [
            ([[0, 2, 1], [0, 4, 2]], "index out of range"),
            ([[0, 2, 2]], "degenerate triangle"),
            ([], "invalid triangle mesh size"),
        ]:
            with self.subTest(triangles=triangles):
                ground["desc"]["shape"] = dict(mesh, triangles=triangles)
                self.write()
                self.invoke("validate", reject="body ground")
                self.invoke("validate", reject=message)
        ground["desc"]["shape"] = mesh
        ground["desc"]["body_type"] = "dynamic"
        self.write()
        self.invoke("validate", reject="require a fixed solid body")
        ground["desc"]["body_type"] = "fixed"
        ground["sensor"] = True
        self.write()
        self.invoke("validate", reject="require a fixed solid body")

    def test_m2_2_physics_checkpoint_continues_in_fresh_session(self):
        import json
        scene = json.loads((ROOT / "fixtures/physics/drop.json").read_text())
        self.scene["physics"] = scene["physics"]
        self.manifest = 'save_id = "probe"\n' + self.manifest
        self.script = '''fn update(s,e) {
            if e.input.saved != () { return #{state:s, restore_physics:e.input.saved.physics}; }
            if e.physics.active && e.physics.tick == 0 {
                return #{state:s, physics:#{ball:#{op:"impulse", vector:[0.25,-0.5,0.0]}}};
            }
            if e.physics.active && e.physics.tick == 9 {
                return #{state:s, checkpoint:#{version:1}, save_physics:true};
            }
            #{state:s}
        }'''
        self.steps = [dict(ticks=10, expect={"/checkpoint/version": 1})]
        save = self.replay()["checkpoint"]
        self.assertIn("physics", save)
        self.steps.append(dict(ticks=180, expect={"/physics/tick": 190}))
        uninterrupted = self.replay()["physics"]
        self.steps[0] = dict(input={"saved": save}, expect={"/physics/tick": 10})
        self.assertEqual(self.replay()["physics"], uninterrupted)

    def test_m2_2_spatial_audio_and_completion(self):
        self.manifest += '\n[assets.click]\npath="click.wav"\n'
        (self.root / "click.wav").write_bytes((ROOT / "fixtures/contracts/click.wav").read_bytes())
        self.scene["required"] = ["click"]
        self.script = '''fn update(s,e) {
            if e.tick == 1 { return #{state:s, spatial_sound:#{asset:"click", position:[2.0,0.0,0.0]}}; }
            #{state:s}
        }'''
        self.steps = [dict(expect={"/audio/voices/0/asset": "click"})]
        voice = self.replay()["audio"]["voices"][0]
        self.assertGreater(voice["rightGain"], voice["leftGain"])
        self.steps.append(dict(input={"look":[180,0]}, expect={"/audio/voices/0/id": 1}))
        turned = self.replay()["audio"]["voices"][0]
        self.assertGreater(turned["leftGain"], turned["rightGain"])
        self.assertAlmostEqual(turned["gain"], voice["gain"])
        self.steps.append(dict(ticks=120, expect={"/audio/voices": []}))
        self.replay()

    def test_m2_15_seeded_audio_variation(self):
        self.manifest += '''
[assets.soft]
path = "soft.wav"
[assets.hard]
path = "hard.wav"
[audio_cues.step]
clips = ["soft", "hard"]
volume = [0.4, 0.8]
pitch = [0.9, 1.1]
'''
        (self.root / "soft.wav").write_bytes((ROOT / "fixtures/contracts/click.wav").read_bytes())
        (self.root / "hard.wav").write_bytes((ROOT / "fixtures/contracts/spatial.wav").read_bytes())
        self.scene["streamed"] = ["soft", "hard"]
        self.script = '''fn update(s,e) {
            if e.phase == "step" { return #{state:s, sound:"step"}; }
            #{state:s}
        }'''
        events = []
        for tick in range(1, 9):
            self.steps = [dict(ticks=tick, expect={"/tick": tick})]
            frame = self.replay()
            events.append((frame["sound"], frame["soundPlayback"]))
            self.assertEqual(frame["assets"]["owners"]["sound"], [frame["sound"]])
            self.assertLessEqual(0.4 - 1e-6, frame["soundPlayback"]["gain"])
            self.assertLessEqual(frame["soundPlayback"]["gain"], 0.8 + 1e-6)
            self.assertLessEqual(0.9 - 1e-6, frame["soundPlayback"]["pitch"])
            self.assertLessEqual(frame["soundPlayback"]["pitch"], 1.1 + 1e-6)
        self.assertEqual({asset for asset, _ in events}, {"soft", "hard"})
        self.assertGreater(len({mix["gain"] for _, mix in events}), 1)
        self.assertGreater(len({mix["pitch"] for _, mix in events}), 1)
        replayed = self.replay()
        cooked = self.invoke("test", "--scenario", "probe", "--target", "web")["snapshot"]
        self.assertEqual((replayed["sound"], replayed["soundPlayback"]), events[-1])
        self.assertEqual((cooked["sound"], cooked["soundPlayback"]), events[-1])
        alternate = self.invoke("test", "--scenario", "probe", "--seed", "18")["snapshot"]
        self.assertNotEqual(alternate["soundPlayback"], replayed["soundPlayback"])

        self.script = self.script.replace('sound:"step"', 'sound:"soft"')
        legacy = self.replay()
        self.assertEqual(legacy["sound"], "soft")
        self.assertNotIn("soundPlayback", legacy)
        self.script = self.script.replace('sound:"soft"', 'sound:"step"')

        self.scene["streamed"] = ["soft"]
        self.write()
        self.invoke("test", "--scenario", "probe", reject="undeclared audio asset hard")
        self.scene["streamed"] = ["soft", "hard"]
        self.manifest = self.manifest.replace("pitch = [0.9, 1.1]", "pitch = [1.1, 0.9]")
        self.write()
        self.invoke("validate", reject="invalid pitch range")

    def test_m2_3_fake_rewards_correlate_attempts(self):
        self.manifest += '\n[services]\nrewarded_ads="fake"\n'
        self.script = '''fn update(s,e) {
            if e.phase == "enter" { s = #{credits:0}; }
            for result in e.services {
                if result.status == "confirmed" { s.credits += 1; }
            }
            if "begin" in e.input.actions || "retry" in e.input.actions {
                let id = if "begin" in e.input.actions { "a" } else { "b" };
                return #{state:s, services:[#{capability:"rewarded_ads", attempt:id}]};
            }
            #{state:s}
        }'''
        def callback(attempt, status, credits):
            return dict(input={"services": [dict(capability="rewarded_ads", attempt=attempt, status=status)]},
                        expect={"/state/credits": credits})
        self.steps = [dict(input={"actions":["begin"]}), callback("a","accepted",0),
                      callback("a","cancelled",0), dict(input={"actions":["retry"]}),
                      callback("b","accepted",0), callback("a","confirmed",0),
                      callback("b","confirmed",1), callback("b","confirmed",1)]
        self.replay()

    def test_m2_3_fake_review_and_service_diagnostics(self):
        self.manifest += '\n[services]\nreview_prompts="fake"\n'
        self.script = '''fn update(s,e) {
            if e.phase == "enter" { s = #{seen:0}; }
            for result in e.services { if result.status == "closed" { s.seen += 1; } }
            if "begin" in e.input.actions {
                return #{state:s, services:[#{capability:"review_prompts", attempt:"review-1"}]};
            }
            #{state:s}
        }'''
        def callback(attempt, status, seen, outcome):
            return dict(input={"services":[dict(capability="review_prompts", attempt=attempt, status=status)]},
                        expect={"/state/seen":seen, "/services/diagnostics/lastCallback/outcome":outcome})
        self.steps = [dict(input={"actions":["begin"]},
                           expect={"/services/reviewPrompts/attempt":"review-1",
                                   "/services/reviewPrompts/accepted":False}),
                      callback("wrong", "accepted", 0, "ignored"),
                      callback("review-1", "accepted", 0, "delivered"),
                      callback("review-1", "closed", 1, "delivered"),
                      callback("review-1", "closed", 1, "ignored")]
        snapshot = self.replay()
        self.assertEqual(snapshot["services"]["reviewPrompts"], None)
        self.assertEqual(snapshot["services"]["diagnostics"]["ignoredCallbacks"], 2)
        self.assertEqual(snapshot["services"]["providers"]["reviewPrompts"], "fake")
        self.assertEqual(self.invoke("test", "--scenario", "probe", "--target", "web")["snapshot"]["services"], snapshot["services"])
        with subprocess.Popen([CLI, "--project", self.root, "mcp"], cwd=ROOT,
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              text=True) as server:
            number = 0
            def rpc(method, params=None, notify=False):
                nonlocal number
                number += 1
                request = dict(jsonrpc="2.0", method=method, params=params or {})
                if not notify:
                    request["id"] = number
                print(json.dumps(request), file=server.stdin, flush=True)
                if notify:
                    return None
                response = json.loads(server.stdout.readline())
                self.assertEqual(response["id"], number)
                return response["result"]
            def tool(name, arguments=None):
                result = rpc("tools/call", dict(name=name, arguments=arguments or {}))
                self.assertFalse(result.get("isError"), result)
                return result["structuredContent"]
            rpc("initialize", dict(protocolVersion="2025-06-18"))
            rpc("notifications/initialized", notify=True)
            tool("preview_start", dict(seed=17))
            pending = tool("preview_input", dict(actions=["begin"]))["services"]
            self.assertEqual(pending["reviewPrompts"]["attempt"], "review-1")
            tool("preview_input", dict(services=[dict(capability="review_prompts", attempt="wrong", status="accepted")]))
            diagnostic = tool("preview_snapshot")["services"]["diagnostics"]
            self.assertEqual(diagnostic["lastCallback"]["reason"], "no_pending_attempt")
            self.assertEqual(diagnostic["ignoredCallbacks"], 1)
            server.stdin.close()
            self.assertEqual(server.wait(timeout=10), 0)

    def test_m2_10_activation_updates_collision_and_target(self):
        self.scene["spawn"] = [0, 0.9, 0]
        self.scene["move_speed"] = 3
        self.scene["entities"] = [dict(id="door", position=[0, 1, -1],
            components=dict(solid=True, bounds=[4, 2, 0.2]))]
        self.script = '''fn update(s,e) {
            if "begin" in e.input.actions { return #{state:s, active:#{door:false}}; }
            #{state:s}
        }'''
        walk = dict(movement=[0, 1])
        self.steps = [dict(ticks=30, input=walk, expect={"/blocked":True, "/target":"door"}),
                      dict(input={"actions":["begin"]}),
                      dict(ticks=30, input=walk, expect={"/blocked":False, "/target":None})]
        self.assertLess(self.replay()["position"][2], -1.5)
