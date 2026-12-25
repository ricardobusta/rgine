"""Exercise a real stdio server against an isolated writable project."""
import json
from pathlib import Path
from shutil import copytree
import subprocess
import sys
from statistics import median
from time import perf_counter_ns
import tempfile


def exercise(server, root):
    number = 0

    def rpc(method, params=None, notify=False):
        nonlocal number
        number += 1
        request = dict(jsonrpc="2.0", method=method, params=params or {})
        if not notify:
            request["id"] = number
        print(json.dumps(request), file=server.stdin, flush=True)
        if notify:
            return
        response = json.loads(server.stdout.readline())
        assert response["id"] == number and "result" in response, response
        return response["result"]

    def tool(name, arguments=None, error=None):
        result = rpc("tools/call", dict(name=name, arguments=arguments or {}))
        if error is not None:
            assert result["isError"] and error in result["content"][0]["text"], result
            return
        assert not result.get("isError"), result
        assert json.loads(result["content"][0]["text"]) == result["structuredContent"]
        return result["structuredContent"]

    protocol = "2025-06-18"
    assert rpc("initialize", dict(protocolVersion=protocol))["protocolVersion"] == protocol
    rpc("notifications/initialized", notify=True)
    guide = "rgine://project/guide"
    uris = [r["uri"] for r in rpc("resources/list")["resources"]]
    assert guide in uris
    assert "rgine://project/prefabs/piece" in uris
    assert "rgine://project/assets/ui-board" in uris
    assert "rgine://project/tests/offline" in uris
    guide_text = rpc("resources/read", dict(uri=guide))["contents"][0]["text"]
    assert "board" in guide_text and "project_read_source" in guide_text
    assert "project_plan_source" in guide_text and "test_run" in guide_text
    assert "prefabs/ID" in guide_text
    assert "project_plan_prefab_edit" in guide_text
    assert "move_file" in guide_text and "`game/`" in guide_text
    assert "project_plan_batch" in guide_text and "rgine://project/source-scenes/board" in uris
    tools = {t["name"]: t["inputSchema"] for t in rpc("tools/list")["tools"]}
    assert {"batch","operation","revision","nextRevision"} == set(tools["project_apply_batch"]["required"])
    assert "changes" in tools["project_plan_batch"]["required"]
    assert "revision" in tools["project_apply_edit"]["required"]
    assert "prefab" in tools["project_plan_prefab_edit"]["required"]
    assert "content" in tools["project_plan_source"]["required"]
    assert tool("test_run", dict(scenario="offline"))["assertions"] > 5
    revision = tool("project_inspect")["revision"]
    capabilities = tool("project_inspect", dict(view="capabilities"))["content"]
    if "--timing" in sys.argv:
        tool("preview_start")
        tool("preview_input", dict(viewport=dict(width=400, height=800),
            pointers=[dict(id=1, phase="down", x=350, y=50)]))
        tick = tool("preview_input", dict(pointers=[dict(id=1, phase="up", x=350, y=50)]))["tick"]
        for multi in [False, True]:
            total, reloads = [], []
            for i in range(55):
                columns = 5 if (i + int(multi)) % 2 == 0 else 4
                field = dict(scene="board", pointer="/data/columns", value=columns)
                edit = dict(changes=[
                    dict(op="scene_field", **field),
                    dict(op="prefab_field", prefab="piece", pointer="/color/0", value=230+columns),
                    dict(op="scene_field", scene="bank", pointer="/data/level", value=columns)
                ]) if multi else field
                kind = "batch" if multi else "edit"
                start = perf_counter_ns()
                plan = tool("project_plan_" + kind, edit)
                request = {kind: edit, "operation": f"bench-{kind}-{i}", "revision": plan["revision"]}
                if multi:
                    request["nextRevision"] = plan["nextRevision"]
                assert tool("project_apply_" + kind, request) == plan
                before = perf_counter_ns()
                active = tool("preview_reload")
                end = perf_counter_ns()
                assert active["tick"] == tick and active["appliedRevision"] == plan["nextRevision"]
                assert active["state"]["centerX"] == (350 if columns == 4 else 280)
                if i >= 5:
                    total.append((end-start)/1e6)
                    reloads.append((end-before)/1e6)
            for phase, samples in [("reload", reloads), ("plan/apply/reload", total)]:
                print(kind, phase, "ms", "median", round(median(samples),2), "p95", round(sorted(samples)[47],2))
        return
    assert "project_read_source" in capabilities["operations"]
    assert capabilities["exportTargets"] == ["web-static", "itch-html5-zip"] + (
        {"darwin": ["macos", "ios"], "linux": ["linux"], "win32": ["windows"]}.get(sys.platform, [])) + ["android"]
    assert set(capabilities["pendingExportTargets"]) == set()
    assert capabilities["renderingTier"] == {
        "manifestField": "tier", "minimum": "portable",
        "targetMaximums": {"web-static": "standard", "itch-html5-zip": "standard",
                           "android": "standard", "ios": "standard",
                           "macos": "advanced", "linux": "advanced", "windows": "advanced"},
    }
    assert set(capabilities["pendingExportTargets"]).isdisjoint(capabilities["exportTargets"])
    assert "asset_cook" in capabilities["operations"]
    assert "target" in tools["asset_cook"]["required"]
    assert "android_device" in capabilities["operations"]
    assert {"package", "serial", "logLines"} == set(tools["android_device"]["properties"])
    tool("android_device", dict(package="invalid/package"), error="invalid Android package ID")
    assert {"text", "symbols"} == set(tools["error_explain"]["properties"])
    copied = "RG-SCRIPT: stage.rhai:1:1: failed\nBuild: 0123456789abcdef (release)\n"
    tool("error_explain", dict(text=copied), error="no archive for build 0123456789abcdef")
    assert set(capabilities["cookTargets"]) == {"web", "windows", "macos", "linux", "ios", "android"}
    cooked = tool("asset_cook", dict(target="web"))
    assert cooked["revision"] == revision and cooked["target"] == "web"
    assert cooked["bootstrapBytes"] > 0 and cooked["bootstrapFiles"] > 0
    assert Path(cooked["index"]).resolve().parent == (root / ".rgine/cache").resolve()
    assert tool("asset_cook", dict(target="web"))["bundle"] == cooked["bundle"]
    replay = tool("test_run", dict(scenario="offline", target="web"))
    assert replay["cook"]["bundle"] == cooked["bundle"]
    assert replay["bundleReads"]["bytes"] > 0 and replay["assertions"] > 5
    assert replay["bundleStreaming"]["readBatches"] > 0
    assert replay["bundleStreaming"]["stagingBytes"] == 0
    tool("asset_cook", dict(target="unknown"), error="unknown variant")
    summary = tool("project_inspect", dict(view="project"))["content"]
    assert summary["entry"] == "board" and "offline" in summary["tests"]
    assert "piece" in summary["prefabs"]
    prefabs = tool("project_inspect", dict(view="prefabs"))["content"]
    assert prefabs["piece"] == "piece.json"
    prefab = tool("project_inspect", dict(view="prefabs/piece"))["content"]["content"]
    assert prefab["bounds"] == [0.4, 1.6, 0.3]
    assets = tool("project_inspect", dict(view="assets"))["content"]
    assert assets["ui-board"]["path"] == "board.html"
    assert tool("project_inspect", dict(view="assets/ui-board"))["content"]["path"] == "board.html"
    tests = tool("project_inspect", dict(view="tests"))["content"]
    assert tests["offline"] == "offline.json"
    scenario = tool("project_inspect", dict(view="tests/offline"))["content"]["scenario"]
    assert scenario["steps"]
    source = tool("project_read_source", dict(path="board.rhai"))
    assert source["revision"] == revision
    assert source["content"] == (root / "board.rhai").read_text()
    assert source["bytes"] == len(source["content"].encode())
    assert tool("preview_start", dict(seed=12))["appliedRevision"] == revision
    assert tool("preview_input", dict(pointers=[dict(phase="down", id=8, x=2, y=8)]))["state"]["captured"] == 8
    assert tool("preview_step", dict(ticks=2))["tick"] == 3
    tool("preview_step", dict(ticks=0), error="outside")
    edit = dict(scene="board", pointer="/data/columns", value=5)
    plan = tool("project_plan_edit", edit)
    assert plan["revision"] == revision and plan["before"] == 4
    request = dict(edit=edit, revision=revision, operation="first")
    assert tool("project_apply_edit", request) == plan
    assert tool("project_apply_edit", request) == plan
    tool("project_apply_edit", dict(request, operation="stale"), error="revision conflict")
    tool("project_apply_edit", dict(request, edit=dict(edit, value=7)), error="already used")
    assert tool("preview_snapshot")["appliedRevision"] == revision
    after = tool("preview_reload")
    assert after["appliedRevision"] == plan["nextRevision"] and after["tick"] == 3
    assert after["state"]["board"]["columns"] == 5 and after["state"]["captured"] == 8
    prefab_edit = dict(prefab="piece", pointer="/color/0", value=230)
    prefab_plan = tool("project_plan_prefab_edit", prefab_edit)
    assert prefab_plan["revision"] == plan["nextRevision"]
    assert prefab_plan["before"] == 235 and prefab_plan["after"] == 230
    prefab_request = dict(edit=prefab_edit, revision=prefab_plan["revision"], operation="prefab")
    assert tool("project_apply_prefab_edit", prefab_request) == prefab_plan
    assert tool("project_apply_prefab_edit", prefab_request) == prefab_plan
    tool("project_apply_prefab_edit", dict(prefab_request, operation="prefab-stale"),
         error="revision conflict")
    prefab_frame = tool("preview_reload")
    assert prefab_frame["appliedRevision"] == prefab_plan["nextRevision"]
    assert tool("project_inspect", dict(view="prefabs/piece"))["content"]["content"]["color"][0] == 230
    tool("project_plan_prefab_edit", dict(prefab="missing", pointer="/color/0", value=1),
         error="unknown prefab")
    tool("project_plan_prefab_edit", dict(prefab="piece", pointer="/color/0", value=999),
         error="piece.json")
    script = root / "board.rhai"
    script_before = script.read_text()
    html_source = tool("project_read_source", dict(path="board.html"))
    assert html_source["content"] == (root / "board.html").read_text()
    assert html_source["revision"] == prefab_plan["nextRevision"]
    script_edit = dict(path="board.rhai", content=script_before + "\n// reviewed agent edit\n")
    script_plan = tool("project_plan_source", script_edit)
    assert script_plan["revision"] == prefab_plan["nextRevision"]
    assert script_plan["beforeHash"] != script_plan["afterHash"]
    script_request = dict(edit=script_edit, revision=script_plan["revision"], operation="script")
    assert tool("project_apply_source", script_request) == script_plan
    assert tool("project_apply_source", script_request) == script_plan
    tool("project_apply_source", dict(script_request, operation="script-stale"), error="revision conflict")
    tool("project_plan_source", dict(path="../escape.rhai", content=""), error="editable")
    source_frame = tool("preview_reload")
    assert source_frame["appliedRevision"] == script_plan["nextRevision"] and source_frame["tick"] == 3
    html = root / "board.html"
    html_edit = dict(path="board.html", content=html.read_text() + "\n<!-- reviewed UI edit -->\n")
    html_plan = tool("project_plan_source", html_edit)
    html_request = dict(edit=html_edit, revision=html_plan["revision"], operation="html")
    assert tool("project_apply_source", html_request) == html_plan
    after = tool("preview_reload")
    assert after["appliedRevision"] == html_plan["nextRevision"] and after["tick"] == 3
    tool("project_plan_source", dict(path="board.rhai", content="fn invalid("), error="board.rhai")
    tool("profile_run", dict(scenario="offline", warmup=1, frames=10))
    backup = script.read_bytes()
    script.write_text("fn invalid(")
    tool("preview_reload", error="board.rhai")
    assert tool("preview_snapshot") == after
    # Printed lines arrive once with the next preview result, also when a tick fails.
    script.write_text(script_before.replace("{", "{ print(event.phase);", 1).replace(
        'if "bank" in', 'if "p" in input.actions { throw "stop here"; }\n    if "bank" in', 1))
    printed = tool("preview_reload")["log"]
    assert [(r["source"], r["message"]) for r in printed] == [("board.rhai:2", "reload")], printed
    assert tool("preview_step", dict(ticks=2))["log"][0]["count"] == 2
    assert "log" not in tool("preview_snapshot")
    tool("preview_input", dict(actions=["p"]), error="Runtime error: stop here")
    script.write_bytes(backup)
    after = tool("preview_reload")
    assert after["tick"] == 5
    if "--capture" in sys.argv:
        capture = tool("preview_snapshot", dict(capture=True))["capture"]
        assert Path(capture["path"]).read_bytes().startswith(b"\x89PNG")
        print("Preview captured on", capture["backend"], capture["adapter"])
    # A child may refer to a parent later in the batch. Source keeps local
    # coordinates, while the resolved view and targeting use world space.
    def change(op, **args):
        return dict(op=op, scene="board", **args)

    lighting = dict(ambient=[0.125, 0.25, 0.5], sunlight=[0.5, 0.5, 0.5], direction=[0, 0, 1])
    batch = dict(changes=[
        change("reparent", id="cat", parent="anchor"),
        change("add_entity", entity=dict(id="anchor", position=[2, 0, 0])),
        change("set_position", id="anchor", position=[3, 0, 0]),
        change("move_entity", id="anchor", before="cat"),
        change("set_lighting", lighting=lighting),
        change("scene_field", pointer="/data/columns", value=6),
        dict(op="add_entity", scene="bank", entity=dict(id="token", position=[0, 0, -1])),
        dict(op="prefab_field", prefab="piece", pointer="/color/1", value=123),
        dict(op="source", **dict(script_edit, content=script_edit["content"] + "// batch\n")),
        dict(op="source", path="board.html", content=html.read_text() + "<!-- batch -->\n")
    ])
    plan = tool("project_plan_batch", batch)
    assert plan["files"] == ["bank.json", "board.html", "board.json", "board.rhai", "piece.json"]
    assert plan["changes"][0]["after"] == "anchor" and plan["changes"][0]["before"] is None
    assert plan["revision"] == after["appliedRevision"]
    assert tool("project_inspect")["revision"] == plan["revision"]
    commit = dict(operation="arrange", batch=batch, revision=plan["revision"], nextRevision=plan["nextRevision"])
    tool("project_apply_batch", dict(commit, nextRevision="wrong"), error="mismatch")
    tool("project_plan_batch", dict(changes=[]), error="1 to 256")
    tool("project_plan_batch", dict(changes=[batch["changes"][0]]), error="missing parent")
    for bad, error in [
        (change("reparent", id="anchor", parent="cat"), "cycle"),
        (change("add_entity", entity=dict(id="cat", position=[1, 0, 0])), "duplicate ID"),
        (change("set_lighting", lighting=dict(direction=[0,0,0])), "light direction"),
        (change("set_lighting", lighting=dict(ambient=[0,2,0])), "RGB"),
        (dict(op="source", path="../escape.rhai", content=""), "editable"),
        (dict(op="source", path="bank.rhai", content="fn invalid("), "bank.rhai")
    ]:
        invalid = dict(changes=batch["changes"] + [bad])
        tool("project_apply_batch", dict(commit, batch=invalid), error=error)
        assert tool("project_inspect")["revision"] == plan["revision"]
    assert tool("project_apply_batch", commit) == plan
    assert tool("project_apply_batch", commit) == plan
    tool("project_apply_batch", dict(commit, operation="old"), error="revision conflict")
    tool("project_apply_batch", dict(commit, nextRevision="wrong"), error="already used")
    assert tool("preview_snapshot")["appliedRevision"] == plan["revision"]
    active = tool("preview_reload")
    assert active["tick"] == 5 and active["state"]["board"]["columns"] == 6
    assert active["appliedRevision"] == plan["nextRevision"]
    assert tool("preview_step", dict(ticks=1))["target"] is None
    local = tool("project_inspect", dict(view="source-scenes/board"))["content"]
    world = tool("project_inspect", dict(view="scenes/board"))["content"]
    assert local["entities"][1]["position"] == [0, 0, -2]
    anchor, cat = world["entities"]
    assert anchor["id"] == "anchor" and cat["position"] == [3, 0, -2]
    assert world["lighting"] == lighting and cat["components"]["color"][1] == 123
    assert tool("project_inspect",dict(view="scenes/bank"))["content"]["entities"][0]["id"] == "token"
    assert "batch" in script.read_text() and "batch" in html.read_text()
    undo = dict(changes=[
        change("remove_entity", id="anchor"),
        change("reparent", id="cat", parent=None),
        change("replace_entity", entity=dict(id="cat", position=[0,0,-2], prefab="piece")),
    ])
    restore = tool("project_plan_batch", undo)
    request = dict(operation="detach", batch=undo, revision=restore["revision"], nextRevision=restore["nextRevision"])
    assert tool("project_apply_batch", request) == restore
    assert tool("project_apply_batch", request) == restore
    assert tool("project_apply_batch", commit) == plan

    # Create a scene, then move a sound and a script.
    files = dict(changes=[dict(op="create_scene", scene="yard", path="yard/scenes/yard.json", script="yard/scripts/yard.rhai"),
                          dict(op="add_entity", scene="yard", entity=dict(id="post", position=[0, 0, -2])),
                          dict(op="move_file", **{"from":"click.wav", "to":"yard/audio/click.wav"}),
                          dict(op="move_file", **{"from":"board.rhai", "to":"yard/scripts/board.rhai"})])
    assets = tool("project_inspect", dict(view="project"))["content"]["assets"]
    layout = tool("project_plan_batch", files)
    assert tool("project_apply_batch", dict(operation="layout", batch=files, revision=layout["revision"],
                                            nextRevision=layout["nextRevision"])) == layout
    summary = tool("project_inspect", dict(view="project"))["content"]
    assert summary["assets"] == assets and "yard" in summary["scenes"]
    assert "update" in tool("project_read_source", dict(path="yard/scripts/board.rhai"))["content"]
    back = dict(changes=[dict(op="move_file", **{"from":c["to"], "to":c["from"]}) for c in files["changes"][2:]])
    returned = tool("project_plan_batch", back)
    tool("project_apply_batch", dict(operation="return", batch=back, revision=returned["revision"],
                                     nextRevision=returned["nextRevision"]))
    assert tool("project_inspect")["revision"] == returned["nextRevision"]
    tool("preview_reload")
    assert tool("preview_step", dict(ticks=1))["target"] == "cat"
    assert tool("preview_stop")["stopped"]
    print("Stdio discovery, project edits, retry, conflicts, preview, replay and profiling passed.")


with tempfile.TemporaryDirectory() as directory:
    root = copytree("fixtures/contracts", Path(directory) / "game")
    executable = "target/debug/rgine" + (".exe" if sys.platform == "win32" else "")
    with subprocess.Popen([executable, "mcp", "--project", root],
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as server:
        try:
            exercise(server, root)
        finally:
            server.stdin.close()
            server.wait(timeout=10)
        assert server.returncode == 0
