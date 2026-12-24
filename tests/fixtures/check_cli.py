"""Run after cargo all. Exercise privacy and interrupted recovery in a disposable directory."""

import hashlib
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import time

from PIL import Image

CLI = Path(__file__).resolve().parents[2] / "target/debug" / ("quirehut-cli.exe" if sys.platform == "win32" else "quirehut-cli")


def digest(path):
    return hashlib.sha256(path.read_bytes()).digest()


def check_har(folder):
    source = folder / "requests.har"
    entries = [
        {"request": {"method": "GET", "url": f"/items/{i}?token=PRIVATE_QUERY"}, "response": {"status": 200}}
        for i in range(501)
    ]
    headers = [{"name": "X-Count", "value": str(i)} for i in range(200)]
    headers.append({"name": "Referer", "value": "https://example.test/?access_token=PRIVATE_REF"})
    entries[0]["request"]["headers"] = headers
    entries[-1]["response"].update({
        "headers": [{"name": "Location", "value": "../next?code=PRIVATE_REDIRECT"}],
        "content": {"text": "PRIVATE_BODY"},
    })
    source.write_text(json.dumps({"log": {"entries": entries}}))
    before = digest(source)
    result = subprocess.run([CLI, "har", source], cwd=folder, capture_output=True, check=True, timeout=60)
    assert b"PRIVATE_" not in result.stdout + result.stderr
    report = json.loads(result.stdout)
    assert report["total_entries"] == report["matched_entries"] == len(report["entries"]) == 501
    first = report["entries"][0]["request_headers"]
    assert len(first) == 201 and first[-1]["redacted"]
    assert report["entries"][-1]["response_headers"][0]["redacted"]
    assert digest(source) == before
    print("HAR passed with 501 entries and 201 headers on the first request")


def picture(index):
    data = bytes((17, 23, index)) * 256 * 192
    return struct.pack("<2sIHHIIiiHHIIiiII", b"BM", 54 + len(data), 0, 0, 54, 40,
                       256, 192, 1, 24, 0, len(data), 0, 0, 0, 0) + data


def check_recovery(folder):
    names = [f"{i:03}.bmp" for i in range(100)]
    for i, name in enumerate(names):
        (folder / name).write_bytes(picture(i))
    broken = folder / names[-1]
    broken.write_bytes(b"truncated")
    originals = {path: digest(path) for path in folder.glob("*.bmp")}
    out = folder / "out"
    out.mkdir()
    collision = out / "000.png"
    collision.write_bytes(b"collision")
    command = [CLI, "convert", "--to", "png", "-o", "out", "--speed", "eco", "--json"]

    def snapshot():
        return {p: (digest(p), p.stat().st_mtime_ns) for p in out.glob("*.png")}

    def retry():
        run = subprocess.run([*command, "--retry-failed", "state.json", *names],
                             cwd=folder, capture_output=True, timeout=120)
        assert run.returncode in (0, 1), run.stderr
        return json.loads(run.stdout)["summary"]

    deadline = time.monotonic() + 60
    with subprocess.Popen([*command, "--state", "state.json", *names],
                          cwd=folder, stdout=subprocess.DEVNULL) as first:
        try:
            while len(list(out.glob("*.png"))) < 10:
                assert first.poll() is None and time.monotonic() < deadline, "Batch did not reach interruption point"
                time.sleep(0.005)
        finally:
            first.kill()
            first.wait(timeout=10)
    done = snapshot()
    assert 10 <= len(done) < 100
    result = retry()
    assert result == {"total": 101 - len(done), "completed": 100 - len(done), "failed": 1}, result
    assert all(digest(p) == original for p, original in originals.items())
    assert done.items() <= snapshot().items()
    broken.write_bytes(picture(99))
    originals[broken] = digest(broken)
    fixed = retry()
    assert fixed == {"total": 1, "completed": 1, "failed": 0}
    saved = snapshot()
    idle = retry()
    assert idle["total"] == 0 and saved == snapshot()
    assert collision.read_bytes() == b"collision"
    assert all(digest(p) == original for p, original in originals.items())
    outputs = set(saved) - {collision}
    assert sorted(int(path.name[:3]) for path in outputs) == list(range(100))
    for path in outputs:
        with Image.open(path) as image:
            assert image.format == "PNG" and image.size == (256, 192)
            assert image.convert("RGB").tobytes() == bytes((int(path.name[:3]), 23, 17)) * 256 * 192
    print(f"Stopped after {len(done) - 1} outputs. All 100 recovered images matched.")


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Run with Python assertions enabled")
    with tempfile.TemporaryDirectory() as work:
        check_har(Path(work))
        check_recovery(Path(work))
