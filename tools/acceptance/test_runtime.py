"""Proposed scene and Rhai interfaces. Each case exercises a real engine replay."""
from project import ProjectCase, ROOT


class Runtime(ProjectCase):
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
