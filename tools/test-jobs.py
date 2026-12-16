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
    assert {"build_export","job_start","job_status","job_cancel"} <= operations
    assert operations == set(tool("project_inspect", view="capabilities")["content"]["operations"])
    first = tool("preview_start", seed=7)
    revision = first["appliedRevision"]
    tool("job_status", failure="unknown job", jobId="../game.toml")
    build = dict(revision=revision, target="itch-html5-zip", profile="development")
    tool("build_export", failure="unknown field", operation="unsafe", path="../a.zip", **build)
    tool("build_export", failure="unknown variant", operation="other", **dict(build, target="mobile"))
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
    # A later edit must not change the manifest of a finished build.
    tool("project_apply_edit", edit=dict(edit,value=4), revision=new, operation="restore")
    assert manifest == json.loads(rpc("resources/read", uri=uri)["contents"][0]["text"])
    cli = root / ".rgine/temp/cli.zip"
    subprocess.run(["target/debug/rgine", "--project", root, "export", "--development",
                    "--itch", "--host", host, "--output", cli], stdout=subprocess.DEVNULL, check=True)
    assert cli.read_bytes() != package.read_bytes()
    subprocess.run([sys.executable, "tools/test-itch-package.py", package], check=True)
    until(tool("build_export", operation="disconnect", **dict(build,revision=tool("project_inspect")["revision"])), "compress")
    return {static, package}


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
