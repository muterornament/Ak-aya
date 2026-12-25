"""Measure the real Reader desktop pipe with a private, disposable workspace."""

import argparse
import json
import math
from pathlib import Path
import statistics
import subprocess
import tempfile
import time


CAPACITY = 2000
PAGE = 12
QUERY = 'site:example.org "memory safety" intitle:guide வணக்கம்'


def check(ok, message):
    if not ok:
        raise RuntimeError(message)


def snapshot(index):
    return {
        "source": f"https://docs.example.org/part/{index}?private=drop#section",
        "title": f"Guide {index}",
        "body": "Rust memory safety. வணக்கம் தமிழ். Reading notes. " * 16
        + f" record{index}",
    }


def run(binary, folder, count, samples):
    db = folder / "personal.sqlite"

    def request(action, expected_error=None, **fields):
        payload = {"op": "reading", "request": {"action": action, **fields}}
        result = subprocess.run(
            [str(binary), "workspace", str(db), "desktop"],
            input=json.dumps(payload, ensure_ascii=False).encode("utf-8"),
            capture_output=True,
            timeout=60,
            cwd=folder,
        )
        error = result.stderr.decode("utf-8", errors="replace").strip()
        if expected_error is not None:
            check(result.returncode != 0 and expected_error in error,
                  f"Expected {expected_error!r} from {action}, got {error!r}")
            return
        check(result.returncode == 0, f"{action} failed: {error}")
        return json.loads(result.stdout)

    start = time.perf_counter()
    for index in range(count):
        item = request("save", **snapshot(index))
        check(item["id"] == index + 1 and not item["duplicate"], "Unexpected save ID")
        check(item["source"] == f"https://docs.example.org/part/{index}", "Source mismatch")
    save_seconds = time.perf_counter() - start
    storage = sum(f.stat().st_size for f in folder.glob("personal.sqlite*"))
    if count == CAPACITY:
        request("save", "full", **snapshot(count))
    check(request("save", **snapshot(0))["duplicate"], "Duplicate inserted")

    # Every term matches every document. The UI fetches summaries in pages of 12.
    elapsed = []
    for _ in range(samples):
        start = time.perf_counter()
        first = request("list", query=QUERY)
        elapsed.append((time.perf_counter() - start) * 1000)
        check(len(first["items"]) == min(count, PAGE), "First page size mismatch")
        check(first["more"] == (count > PAGE), "Incorrect paging flag")
        check(all("body" not in row for row in first["items"]), "Full article in list")
    offset = (count - 1) // PAGE * PAGE
    last = request("list", query=QUERY, offset=offset)
    check(len(last["items"]) == count - offset and not last["more"], "Last page mismatch")

    check(request("open", id=1)["body"] == snapshot(0)["body"], "Lost Unicode text")
    state = request("mark", id=1, revision=1, starred=True, finished=True)
    duplicate = request("save", **snapshot(0))
    check(duplicate["revision"] == state["revision"] and duplicate["starred"]
          and duplicate["finished"], "Duplicate reset reading status")
    check(len(request("list", filter="starred")["items"]) == 1, "Star filter mismatch")
    check(not request("list", filter="unread", query="record0")["items"], "Read state lost")
    request("remove", "changed", id=1, revision=1)
    request("remove", id=1, revision=state["revision"])
    check(not request("list", query="record0")["items"], "Deleted entry still indexed")
    check(request("save", **snapshot(count))["id"] > count, "Deleted ID reused")

    return {
        "snapshots": count,
        "database_bytes_after_saves": storage,
        "save_seconds": round(save_seconds, 3),
        "first_page_samples": samples,
        "first_page_median_ms": round(statistics.median(elapsed), 2),
        "first_page_p95_ms": round(sorted(elapsed)[math.ceil(0.95 * samples) - 1], 2),
        "capacity_checked": count == CAPACITY,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, help="Path to the Akshaya Search executable")
    parser.add_argument("--count", type=int, default=100, help="1 to 2000 snapshots")
    parser.add_argument("--samples", type=int, default=20, help="1 to 100 first-page queries")
    options = parser.parse_args()
    if not options.binary.is_file():
        parser.error("Provide the path to a built executable")
    if not 1 <= options.count <= CAPACITY or not 1 <= options.samples <= 100:
        parser.error("Use 1 to 2000 snapshots and 1 to 100 queries")
    with tempfile.TemporaryDirectory(prefix="akshaya-reader-") as folder:
        report = run(options.binary.resolve(), Path(folder).resolve(), options.count, options.samples)
        print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
