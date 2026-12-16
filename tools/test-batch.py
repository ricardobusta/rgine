"""Cross-process revision checks and interruption recovery in isolated games."""
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import shutil
import subprocess
import tempfile


def run(*args, error=None):
    result = subprocess.run(["target/debug/rgine", "--project", str(root), *args],
                            text=True, capture_output=True)
    if error:
        assert result.returncode and error in result.stderr, result
        return
    assert result.returncode == 0, result.stderr
    return json.loads(result.stdout)


def apply(name, **kwargs):
    return run("apply", file, "--revision", plan["revision"], "--next-revision",
               plan["nextRevision"], "--operation", name, **kwargs)


with tempfile.TemporaryDirectory() as directory:
    root = Path(directory) / "project"
    shutil.copytree("fixtures/contracts", root, ignore=shutil.ignore_patterns(".rgine"))
    file = Path(directory) / "batch.json"
    batch = dict(changes=[
        dict(op="set_lighting", scene="board", lighting=dict(
            ambient=[0.3, 0.125, 0.2], sunlight=[0.7, 0.5, 0.8], direction=[0, 0, 1])),
        dict(op="prefab_field", prefab="piece", pointer="/color/0", value=148),
        dict(op="source", path="board.rhai", content=(root / "board.rhai").read_text()+"\n// coordinated\n"),
    ])
    file.write_text(json.dumps(batch))
    plan = run("plan", file)
    assert plan["files"] == ["board.json", "board.rhai", "piece.json"]
    assert not (root / ".rgine").exists()
    originals = {name: (root / name).read_bytes().decode() for name in plan["files"]}
    with ThreadPoolExecutor(max_workers=4) as pool:
        assert list(pool.map(apply, ["once"] * 4)) == [plan] * 4
    apply("different", error="revision conflict")
    assert run("validate")["revision"] == plan["nextRevision"]
    assert run("test", "--scenario", "reflow", "--target", "web")["assertions"] > 0
    updated = {name: (root / name).read_bytes() for name in plan["files"]}
    transactions = root / ".rgine/transactions"
    pending = transactions / "pending.json"
    receipt = transactions / "edit-once.json"
    record = json.loads(receipt.read_bytes())
    journal = dict(operation="once", request=record["request"], result=record["result"],
                   batch=record["request"]["batch"], originals=originals)
    receipt.unlink()
    # Stop after two replacements. A normal reader must never see that snapshot.
    pending.write_text(json.dumps(journal))
    (root / "piece.json").write_bytes(originals["piece.json"].encode())
    run("validate", error="interrupted edit")
    external = b"// preserve an outside writer\n" + updated["board.rhai"]
    (root / "board.rhai").write_bytes(external)
    run("recover", error="recovery conflict")
    assert (root / "board.rhai").read_bytes() == external and pending.exists()
    assert (root / "board.json").read_bytes() == updated["board.json"]
    (root / "board.rhai").write_bytes(updated["board.rhai"])
    assert run("recover") == dict(status="rolledBack", revision=plan["revision"])
    assert not pending.exists() and not receipt.exists()
    for name, before in originals.items():
        assert (root / name).read_bytes() == before.encode()
    # Retrying a partial batch rolls back before replanning.
    pending.write_text(json.dumps(journal))
    (root / "board.json").write_bytes(updated["board.json"])
    assert apply("once") == plan and receipt.exists()
    # Stop after all replacements but before the durable receipt.
    receipt.unlink()
    pending.write_text(json.dumps(journal))
    assert run("recover") == dict(status="committed", revision=plan["nextRevision"])
    assert apply("once") == plan and receipt.exists() and not pending.exists()
    assert run("recover") == dict(status="clean")
    assert run("validate")["revision"] == plan["nextRevision"]
    # Typed f32 coordinates serialize through a JSON value in the receipt.
    # Exact replay must survive decimal-to-binary conversion on both reads.
    coordinates = [dict(op="add_entity", scene="board", entity=dict(
        id=f"node-{i}", position=[i/11, i/13, i/17])) for i in range(90)]
    file.write_text(json.dumps(dict(changes=coordinates)))
    plan = run("plan", file)
    assert apply("coordinates") == plan
    assert apply("coordinates") == plan
    print("Batch planning, concurrent retries, conflict preservation and recovery passed.")
