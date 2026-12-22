"""Check asynchronous MCP jobs, cancellation and publication from a separate process."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import zipfile


def exercise(process, root, host):
    sequence = 0

    def rpc(method, **params):
        nonlocal sequence
        sequence += 1
        print(json.dumps(dict(jsonrpc="2.0", id=sequence, method=method, params=params)),
              file=process.stdin, flush=True)
        response = json.loads(process.stdout.readline())
        assert response["id"] == sequence, response
        return response["result"]

    def tool(name, failure=None, **arguments):
        reply = rpc("tools/call", name=name, arguments=arguments)
        if failure:
            assert reply["isError"] and failure in reply["content"][0]["text"], reply
            return
        assert not reply.get("isError"), reply
        return reply["structuredContent"]

    def until(job, state=None):
        deadline = time.monotonic() + 30
        while not job["terminal"] and job["progress"]["stage"] != state:
            assert time.monotonic() < deadline, job
            time.sleep(0.005)
            job = tool("job_status", jobId=job["jobId"])
        if state:
            assert job["progress"]["stage"] == state and not job["terminal"], job
        return job

    def succeed(job):
        done = until(job)
        assert done["status"] == "succeeded" and not done["error"], done
        assert done["result"]["revision"] == done["revision"]
        assert tool("job_cancel", jobId=done["jobId"]) == done
        return done["result"]

    rpc("initialize", protocolVersion="2025-06-18")
    operations = {t["name"] for t in rpc("tools/list")["tools"]}
    assert {"build_export","build_export_profile","job_start","job_status","job_cancel"} <= operations
    assert operations == set(tool("project_inspect", view="capabilities")["content"]["operations"])
    project_file = root / "game.toml"
    with project_file.open("a") as manifest_file:
        manifest_file.write("""
[build_profiles.playtest]
mode = "development"
targets = ["itch-html5-zip"]
[build_profiles.playtest.options.itch-html5-zip]
harden = true
[build_profiles.mobile]
mode = "development"
targets = ["android", "ios"]
""")
    profile = tool("project_inspect", view="build-profiles")["content"]["playtest"]
    assert profile["targets"] == ["itch-html5-zip"] and profile["mode"] == "development"
    first = tool("preview_start", seed=7)
    revision = first["appliedRevision"]
    tool("job_status", failure="unknown job", jobId="../game.toml")
    build = dict(revision=revision, target="itch-html5-zip", profile="development")
    tool("build_export", failure="unknown field", operation="unsafe", path="../a.zip", **build)
    tool("build_export", failure="unknown variant", operation="other", **dict(build, target="mobile"))
    pending = until(tool("build_export", revision=revision, operation="pending-android",
                         target="android", profile="development"))
    assert pending["status"] == "failed", pending
    assert "Android application packaging is not implemented" in pending["error"], pending
    assert not pending.get("result"), pending
    long = dict(revision=revision, operation="many",
                task=dict(kind="profile", scenario="offline", frames=100000))
    started = until(tool("job_start", **long), "profile")
    assert tool("job_start", **long)["jobId"] == started["jobId"]
    tool("job_start", failure="already used", **dict(long, task=dict(kind="cook",target="web")))
    waiting = tool("build_export", operation="queued", **build)
    assert waiting["status"] == "queued"
    assert tool("job_cancel", jobId=waiting["jobId"])["status"] == "cancelled"
    stale = tool("build_export", operation="old", **build)
    assert tool("preview_step", ticks=3)["tick"] == first["tick"] + 3
    edit = dict(scene="board", pointer="/data/columns", value=5)
    new = tool("project_apply_edit", edit=edit, revision=revision, operation="columns")["nextRevision"]
    assert tool("preview_reload")["appliedRevision"] == new
    assert until(tool("job_cancel", jobId=started["jobId"]))["status"] == "cancelled"
    failed = until(stale)
    assert failed["status"] == "failed" and "revision conflict" in failed["error"]
    build["revision"] = new
    failed = until(tool("build_export", operation="no-pin", **dict(build, profile="release")))
    assert failed["status"] == "failed" and "rgine.lock" in failed["error"], failed
    builds = root / ".rgine/builds"
    running = until(tool("build_export", operation="interrupt", **build), "compress")
    assert running["progress"]["total"] > 0
    assert until(tool("job_cancel", jobId=running["jobId"]))["status"] == "cancelled"
    assert not list(builds.iterdir()), "failed or cancelled jobs leaked output or staging"

    for task in (dict(kind="cook",target="android"), dict(kind="test",scenario="offline",target="web"),
                 dict(kind="profile",scenario="offline",frames=15,warmup=1)):
        result = succeed(tool("job_start", revision=new, operation=task["kind"], task=task))
        if task["kind"] == "cook":
            assert result["target"] == "android" and Path(result["index"]).exists()
        elif task["kind"] == "test":
            assert result["assertions"] > 5 and result["bundleReads"]["count"] > 0
            assert result["bundleStreaming"]["readFiles"] > 0 and not result["bundleStreaming"]["pending"]
        else:
            assert result["cpuUpdateUs"]["samples"] == 15

    folder = succeed(tool("build_export", operation="web", **dict(build,target="web-static")))
    static = Path(folder["path"])
    assert static.parent == builds and (static/"index.html").exists()
    manifest = json.loads((static/"project.json").read_bytes())
    assert manifest["revision"] == new and manifest["buildProfile"] == "development"
    queued = tool("build_export", operation="zip", **build)
    result = succeed(queued)
    assert tool("build_export", operation="zip", **build)["jobId"] == queued["jobId"]
    uri = result["manifestUri"]
    assert uri in {resource["uri"] for resource in rpc("resources/list")["resources"]}
    package = Path(result["path"])
    assert package.parent == builds and set(builds.iterdir()) == {static,package}
    with zipfile.ZipFile(package) as archive:
        assert archive.testzip() is None
        assert manifest == json.loads(archive.read("project.json"))
        for name in archive.namelist():
            assert archive.read(name) == (static / name).read_bytes()
    hardened = succeed(tool("build_export", operation="compact", harden=True, encryptAssets=True, **build))
    compact_package = Path(hardened["path"])
    compact_manifest = json.loads(rpc("resources/read", uri=hardened["manifestUri"])["contents"][0]["text"])
    assert compact_manifest["protection"] == hardened["protection"]
    assert hardened["protection"]["packagedScriptBytes"] < hardened["protection"]["originalScriptBytes"]
    assert hardened["protection"]["sealedPayloadCount"] > 0
    with zipfile.ZipFile(compact_package) as archive:
        assert archive.read(compact_manifest["files"]["board.rhai"]) != (root / "board.rhai").read_bytes()
        assert archive.read(compact_manifest["files"]["click.wav"])[:4] != b"RIFF"
    named = dict(revision=new, operation="named", profileName="playtest", target="itch-html5-zip")
    named_job = tool("build_export_profile", **named)
    named_result = succeed(named_job)
    named_manifest = json.loads(rpc("resources/read", uri=named_result["manifestUri"])["contents"][0]["text"])
    assert named_result["buildProfileName"] == named_manifest["buildProfileName"] == "playtest"
    assert named_result["protection"]["scripts"] == "rhai-compact"
    wrong_target = until(tool("build_export_profile", **dict(named, operation="named-invalid", target="web-static")))
    assert wrong_target["status"] == "failed" and "not in build profile" in wrong_target["error"]
    published = {static, package, compact_package, Path(named_result["path"])}
    # A later edit must not change the manifest of a finished build.
    tool("project_apply_edit", edit=dict(edit,value=4), revision=new, operation="restore")
    assert tool("build_export_profile", **named)["jobId"] == named_job["jobId"]
    stale_profile = until(tool("build_export_profile", **dict(named, operation="named-stale")))
    assert stale_profile["status"] == "failed" and "revision conflict" in stale_profile["error"]
    assert manifest == json.loads(rpc("resources/read", uri=uri)["contents"][0]["text"])
    cli = root / ".rgine/temp/cli.zip"
    subprocess.run(["target/debug/rgine", "--project", root, "export", "--development",
                    "--itch", "--host", host, "--output", cli], stdout=subprocess.DEVNULL, check=True)
    assert cli.read_bytes() != package.read_bytes()
    subprocess.run([sys.executable, "tools/test-itch-package.py", package], check=True)
    source = project_file.read_text()
    project_file.write_text(source + "\n[budgets.web]\nmax_uncompressed_bytes = 1\n")
    limited_revision = tool("project_inspect")["revision"]
    over_budget = until(tool("build_export", operation="oversize", **dict(build, revision=limited_revision)))
    assert over_budget["status"] == "failed" and "size budget exceeded" in over_budget["error"], over_budget
    unpublished = f'rgine://project/builds/{over_budget["jobId"]}/project.json'
    assert unpublished not in {resource["uri"] for resource in rpc("resources/list")["resources"]}
    assert set(builds.iterdir()) == published
    project_file.write_text(source)
    until(tool("build_export", operation="disconnect", **dict(build,revision=tool("project_inspect")["revision"])), "compress")
    return published


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--host", type=Path, help="Real engine browser host for additional integration coverage")
    options = parser.parse_args()
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory).resolve() / "game"
        shutil.copytree("fixtures/contracts", root, ignore=shutil.ignore_patterns(".rgine", ".codex", "rgine.lock"))
        host = options.host
        if host is None:
            # Native CI can exercise the real packager without a wasm toolchain.
            host = root.parent / "host"
            host.mkdir()
            for name in ("rgine_render.js", "NOTICES.txt"):
                (host / name).write_text("packaging fixture")
            (host / "rgine_render_bg.wasm").write_bytes(os.urandom(2 * 1024 * 1024))
        with subprocess.Popen(["target/debug/rgine", "--project", root, "mcp", "--host", host],
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as process:
            try:
                keep = exercise(process, root, host)
            finally:
                process.stdin.close()
                assert process.wait(timeout=15) == 0
        assert set((root/".rgine/builds").iterdir()) == keep, "disconnect leaked staging"
        print("MCP background work, live editing, retry, cancellation and publication passed.")


if __name__ == "__main__":
    main()
