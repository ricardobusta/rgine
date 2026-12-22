"""Optional local integration test. Requires Codex app-server, Git and the web toolchain.
No model turn, authentication, publication or changes to the user's Codex config.
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
import tomllib
import zipfile

ROOT = Path(__file__).resolve().parents[1]


def prepare(engine, game, committed):
    env = os.environ.copy()
    for key in ("GIT_DIR", "GIT_INDEX_FILE", "GIT_WORK_TREE", "CARGO_TARGET_DIR"):
        env.pop(key, None)
    env.update(GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1", CARGO_NET_OFFLINE="true")
    toolchain = ROOT / ".toolchain"
    if (toolchain / "cargo/bin/cargo").exists():
        env.update(PATH=str(toolchain/"cargo/bin")+os.pathsep+env["PATH"],
                   CARGO_HOME=str(toolchain/"cargo"), RUSTUP_HOME=str(toolchain/"rustup"))

    def run(*command, cwd=engine):
        return subprocess.check_output(command, cwd=cwd, env=env, text=True).strip()

    if committed:
        # An isolated, local-only clone of HEAD. Never dirty the user's checkout.
        head = run("git", "rev-parse", "HEAD", cwd=ROOT)
        origin = run("git", "remote", "get-url", "origin", cwd=ROOT)
        run("git", "clone", "-q", "--local", "--no-hardlinks", ROOT, engine, cwd=engine.parent)
        run("git", "remote", "set-url", "origin", origin)
        assert run("git", "rev-parse", "HEAD") == head
        fixture = engine / "fixtures/contracts"
    else:
        # Exercise uncommitted build inputs in a disposable repository.
        engine.mkdir()
        for name in ("Cargo.toml", "Cargo.lock", "LICENSE", ".gitignore"):
            shutil.copy2(ROOT / name, engine / name)
        for name in ("crates", "vendor", "web"):
            shutil.copytree(ROOT / name, engine / name, ignore=shutil.ignore_patterns(".git", ".DS_Store"))
        (engine / "tools").mkdir()
        for name in ("cargo", "build-web", "licenses.py"):
            shutil.copy2(ROOT / "tools" / name, engine / "tools" / name)
        run("git", "init", "-q")
        run("git", "remote", "add", "origin", "https://example.invalid/rgine.git")
        run("git", "add", ".")
        run("git", "-c", "user.name=Engine Test", "-c", "user.email=test@example.invalid",
            "commit", "-q", "-m", "Standalone engine build inputs", "-m",
            "Co-authored-by: Rgine Fixture Generator <rgine-fixture@example.invalid>")
        fixture = ROOT / "fixtures/contracts"
    shutil.copytree(fixture, game, ignore=shutil.ignore_patterns(".rgine", ".codex", "rgine.lock"))
    commit = run("git", "rev-parse", "HEAD")
    run("git", "init", "-q", game)
    run("tools/cargo", "build", "-q", "--locked", "-p", "rgine")
    run("tools/build-web")
    assert run("git", "status", "--porcelain") == ""
    cli = engine / "target/debug/rgine"
    link = json.loads(run(cli, "--project", ".", "link", cwd=game))
    assert tomllib.loads((game / "rgine.lock").read_text())["commit"] == commit
    assert link["engine"]["commit"] == commit
    assert "rgine.lock" in run("git", "-C", game, "ls-files", "--others", "--exclude-standard").splitlines()
    assert run("git", "-C", game, "check-ignore", ".rgine/local.toml", ".codex/config.toml").splitlines() == [
        ".rgine/local.toml", ".codex/config.toml"]
    check_release(cli, game, engine, commit, env)
    return commit, link["codexServer"]


def check_release(cli, game, engine, commit, env):
    # Launch from the game folder. No --host or current-directory dependency.
    out = game / ".rgine/temp/cli.zip"
    args = [cli, "--project", ".", "export", "--itch", "--output", out]
    def reject(reason):
        failed = subprocess.run(args, cwd=game, env=env, capture_output=True, text=True)
        assert failed.returncode and reason in failed.stderr, failed
        assert not out.exists()

    result = json.loads(subprocess.check_output(args, cwd=game, env=env))
    assert result["engine"]["runningSource"]["commit"] == commit
    host = engine / "target/web-host"
    with zipfile.ZipFile(out) as archive:
        assert "rgine-host.lock" not in archive.namelist()
        assert archive.read("rgine_render_bg.wasm") == (host / "rgine_render_bg.wasm").read_bytes()
    out.unlink()
    receipt = host / "rgine-host.lock"
    original = receipt.read_bytes()
    assert original.splitlines()[0].decode() == commit
    try:
        receipt.unlink()
        reject("missing browser host receipt")
    finally:
        receipt.write_bytes(original)
    pin = game / "rgine.lock"
    for path, replacement, reason in [
        (pin, pin.read_bytes().replace(commit.encode(), b"0"*len(commit)), "does not match rgine.lock"),
        (receipt, b"development\n", "clean pinned commit"),
        (receipt, original.replace(b"\n\n", b"\nphysics-2d\n", 1), "wrong modules"),
        (receipt, original.replace(commit.encode(), b"0"*len(commit)), "clean pinned commit"),
        (host / "rgine_render_bg.wasm", b"unexpected runtime", "differ from their build receipt"),
    ]:
        saved = path.read_bytes()
        try:
            path.write_bytes(replacement)
            reject(reason)
        finally:
            path.write_bytes(saved)
    print("Sibling CLI release, incorrect pin, missing receipt, stale host, development host and altered Wasm checks passed", flush=True)


def exercise(process, game, engine, server, commit):
    number = 0

    def rpc(method, params, notify=False):
        nonlocal number
        number += 1
        request = dict(method=method, params=params)
        if not notify:
            request["id"] = number
        print(json.dumps(request), file=process.stdin, flush=True)
        if notify:
            return
        while True:
            message = json.loads(process.stdout.readline())
            if message.get("id") == number:
                assert "result" in message, message
                return message["result"]

    hello = rpc("initialize", dict(clientInfo=dict(name="rgine_probe", title="Rgine", version="1"),
                                   capabilities=dict(experimentalApi=True)))
    print(hello["userAgent"], flush=True)
    rpc("initialized", {}, True)
    thread = rpc("thread/start", dict(cwd=str(game), ephemeral=True))["thread"]["id"]
    inventory = rpc("mcpServerStatus/list", dict(threadId=thread, serverName=server))["data"]
    entry = next(entry for entry in inventory if entry["name"] == server)
    assert entry["runtimeStatus"] == "connected", entry["runtimeStatus"]
    assert {"project_inspect", "build_export", "job_start", "job_status", "job_cancel"} <= set(entry["tools"])

    def tool(name, **args):
        response = rpc("mcpServer/tool/call", dict(threadId=thread, server=server, tool=name, arguments=args))
        assert not response.get("isError"), response
        return response["structuredContent"]

    def read(uri):
        result = rpc("mcpServer/resource/read", dict(threadId=thread, server=server, uri=uri))
        return result["contents"][0]["text"]

    def wait(job):
        deadline = time.monotonic() + 45
        while not job["terminal"]:
            assert time.monotonic() < deadline, job
            time.sleep(0.05)
            job = tool("job_status", jobId=job["jobId"])
        return job

    assert "build_export" in read("rgine://project/guide")
    capabilities = tool("project_inspect", view="capabilities")["content"]
    assert capabilities["engine"]["runningSource"]["commit"] == commit
    started = tool("preview_start", seed=7)
    edit = dict(scene="board", pointer="/data/columns", value=5)
    plan = tool("project_plan_edit", **edit)
    assert plan["revision"] == started["appliedRevision"]
    assert tool("project_apply_edit", edit=edit, operation="layout", revision=plan["revision"]) == plan
    active = tool("preview_reload")
    revision = plan["nextRevision"]
    assert active["appliedRevision"] == revision and active["state"]["board"]["columns"] == 5
    assert tool("test_run", scenario="offline")["assertions"] > 5
    profile = tool("profile_run", scenario="offline", warmup=2, frames=30, render=True)
    assert profile["cpuUpdateUs"]["samples"] == 30
    assert profile["renderRequested"]
    def report_render(label, result):
        print(label, result["backend"], result["adapter"], result["gpuTimingScope"],
              "coverage", result["gpuTimestampCoverage"], result["gpuMs"], flush=True)
        if not result["renderAvailable"]:
            assert result["backend"] == "unavailable" and result["renderError"]
        if result["gpuTimestampSupported"]:
            assert result["gpuMs"] and result["gpuMs"]["samples"] > 0, result["gpuMs"]
            assert result["gpuTimestampCoverage"] == result["gpuMs"]["samples"] / result["frames"]
        else:
            assert result["gpuMs"] is None and result["gpuTimestampCoverage"] is None

    report_render("Direct", profile)
    cpu_profile = tool("profile_run", scenario="offline", warmup=1, frames=5)
    assert cpu_profile["cpuUpdateUs"]["samples"] == 5 and not cpu_profile["renderRequested"]
    cancellation = tool("job_start", revision=revision, operation="cancel-profile",
                        task=dict(kind="profile", scenario="offline", warmup=0,
                                  frames=100000, render=False))
    cancellation = tool("job_cancel", jobId=cancellation["jobId"])
    cancellation = wait(cancellation)
    assert cancellation["status"] == "cancelled", cancellation
    profile_job = tool("job_start", revision=revision, operation="profile-job",
                       task=dict(kind="profile", scenario="offline", warmup=1,
                                 frames=5, render=True))
    profile_job = wait(profile_job)
    assert profile_job["status"] == "succeeded", profile_job
    assert profile_job["result"]["cpuUpdateUs"]["samples"] == 5
    assert profile_job["result"]["renderRequested"]
    report_render("Job", profile_job["result"])
    build = dict(revision=revision, profile="release", target="itch-html5-zip")
    job = tool("build_export", operation="zip", **build)
    assert tool("preview_step", ticks=1)["tick"] == active["tick"] + 1
    job = wait(job)
    assert job["status"] == "succeeded", job
    result = job["result"]
    manifest = json.loads(read(result["manifestUri"]))
    package = Path(result["path"])
    assert package.parent == game / ".rgine/builds"
    with zipfile.ZipFile(package) as archive:
        assert archive.testzip() is None and manifest == json.loads(archive.read("project.json"))
    assert manifest["buildProfile"] == "release" and manifest["revision"] == revision
    assert manifest["engine"]["commit"] == commit and not manifest["engine"]["override"]
    assert "reference" not in str(manifest["files"])
    subprocess.run(["python3", ROOT / "tools/test-itch-package.py", package], check=True)
    # Changing the linked engine after the server started must invalidate release builds.
    (engine / "dirty.txt").write_text("intentional fixture-only change")
    failed = wait(tool("build_export", operation="dirty", **build))
    assert failed["status"] == "failed" and "uncommitted" in failed["error"], failed
    assert list(package.parent.iterdir()) == [package]
    print("Codex discovery, edit, reload, test, capability-aware direct and job profiles, job cancellation, release ZIP and manifest read passed", commit)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--committed", action="store_true", help="exercise a local clone of the current engine HEAD")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="rgine-codex-") as directory:
        base = Path(directory).resolve()
        engine, game, home = base / "engine", base / "game", base / "home"
        commit, server = prepare(engine, game, args.committed)
        home.mkdir()
        (home / "config.toml").write_text(f'[projects.{json.dumps(str(game))}]\ntrust_level = "trusted"\n')
        env = {k: os.environ[k] for k in ("PATH", "TMPDIR", "LANG", "USER") if k in os.environ}
        env.update(CODEX_HOME=str(home), HOME=str(home))
        with subprocess.Popen(["codex", "app-server", "--stdio"], cwd=game, env=env,
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as process:
            try:
                exercise(process, game, engine, server, commit)
            finally:
                process.stdin.close()
                try:
                    process.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    process.terminate()
                    process.wait(timeout=10)


if __name__ == "__main__":
    main()
