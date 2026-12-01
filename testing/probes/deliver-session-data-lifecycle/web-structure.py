"""SDL-002 structural probe for deliver-session-data-lifecycle. Run in checkout root with Python 3."""
import hashlib
import json
import re
import subprocess
from pathlib import Path

BASE_COMMIT = "4144a44f77e6c3bd82e1daf215b746d01e968bbb"
src = Path("clients/web/src")
files = sorted(src.rglob("*.ts"))
edges = {}
failures = []


def check(ok: bool, problem: str) -> None:
    if not ok:
        failures.append(problem)


def layer(path: Path):
    part = path.relative_to(src).parts[0]
    return {
        "protocol": 0,
        "views": 0,
        "pairing": 1,
        "management": 1,
        "workbench": 2,
        "main.ts": 3,
    }.get(part)


for file in files:
    content = file.read_text(encoding="utf8")
    rel = file.relative_to(src).as_posix()
    limit = {
        "main.ts": 250,
        "management/session-protocol.ts": 120,
        "management/session-view-display.ts": 650,
        "management/history-page-view.ts": 650,
        "management/source-session-view.ts": 650,
        "management/native-import-view.ts": 650,
        "management/session-delete-view.ts": 650,
    }.get(rel)
    if rel.startswith(("workbench/", "management/session-protocol/")):
        limit = 650
    if limit:
        lines = len(content.splitlines())
        print(f"{rel} {lines}/{limit}")
        check(lines <= limit, f"line budget {rel}: {lines} > {limit}")
    check(
        not re.search(r"\b(innerHTML|outerHTML|insertAdjacentHTML)\b", content),
        f"HTML sink {rel}",
    )
    edges[file] = []
    for spec in re.findall(
        r"""(?:\bfrom\s*|\bimport\s*\(?\s*)["'](\.[^"']+)["']""", content
    ):
        target = file.parent.joinpath(spec).resolve().relative_to(Path.cwd())
        target = next(
            (p for p in (Path(str(target) + ".ts"), target / "index.ts") if p in files),
            None,
        )
        if target is not None:
            edges[file].append(target)
            if layer(file) is not None and layer(target) is not None:
                check(
                    layer(target) <= layer(file),
                    f"reverse dependency {rel} -> {target}",
                )


def visit(file: Path, path: list[Path]) -> None:
    if file in path:
        failures.append(f"cycle {path[path.index(file):]} -> {file}")
    elif file not in seen:
        seen.add(file)
        for dependency in edges[file]:
            visit(dependency, path + [file])


seen = set()
for file in files:
    visit(file, [])

check(
    not json.loads(Path("clients/web/package.json").read_text(encoding="utf8")).get(
        "dependencies"
    ),
    "runtime dependencies",
)

barrel_diff = subprocess.check_output(
    [
        "git",
        "diff",
        "--unified=0",
        BASE_COMMIT,
        "--",
        str(src / "management/session-protocol.ts"),
    ],
    text=True,
)
for line in barrel_diff.splitlines():
    if line.startswith(("+", "-")) and not line.startswith(("+++", "---")):
        check(line.startswith("+export "), f"barrel {line}")

for untouched in ("main.ts",):
    diff_out = subprocess.check_output(
        ["git", "diff", "--unified=0", BASE_COMMIT, "--", str(src / untouched)],
        text=True,
    )
    check(not diff_out.strip(), f"forbidden modification in {untouched}")

manifest = Path("clients/web/tests/browser/independent-dom/FIXTURE-SHA256.md")
for row in manifest.read_text(encoding="utf8").splitlines():
    if not row.strip():
        continue
    size, _, digest, name = row.split()
    data = Path(name).read_bytes()
    check(
        len(data) == int(size) and hashlib.sha256(data).hexdigest() == digest,
        f"fixture mutated: {name}",
    )

print(f"{len(files)} source modules, {sum(map(len, edges.values()))} import edges")
for failure in failures:
    print(failure)
raise SystemExit(bool(failures))
