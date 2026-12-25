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

    secrets = [
        "S3cr3tReqHdr01_9fK2mQ7xV4pL8nR6",
        "S3cr3tResHdr02_8gJ3nP6wU5oT7mQ9",
        "S3cr3tQuery03_7hH4oQ5vT6nU8lP2",
        "S3cr3tReset04_6iG5pR4uS7mT9kO3",
        "S3cr3tInvite05_5jF6qS3tR8lV2nP4",
        "S3cr3tUsers06_4kE7rT2sQ9kU1mO5",
        "S3cr3tCreds07_3lD8sU1rP2jT3nR7",
        "S3cr3tCookie08_2mC9tV0qO1iS4mQ8",
        "S3cr3tJson09_1nB0uW9pN2hR5lS3",
        "S3cr3tForm10_0oA1vX8oM3gQ6kP4",
        "S3cr3tText11_9pZ2wY7nL4fP7jO5",
        "S3cr3tCustom12_8qY3xZ6mK5eO8iN2",
        "S3cr3tRedirect13_7rX4aW5jJ6dN9hM1",
        "S3cr3tStatus14_6sW5bV4iI7cM0gL2",
    ]
    (
        req_hdr,
        res_hdr,
        query,
        path_reset,
        path_invite,
        path_user,
        url_cred,
        cookie,
        json_body,
        form_body,
        text_body,
        custom_field,
        response_redirect,
        custom_status,
    ) = secrets
    privacy_har = folder / "privacy.har"
    privacy_har.write_text(json.dumps({"log": {"version": "1.2", "entries": [
        {
            "startedDateTime": f"2026-12-24T00:00:00.000Z-{custom_status}",
            "time": 12.0,
            "request": {
                "method": "POST",
                "url": (
                    f"https://api.example.invalid/users/{path_user}/profile"
                    f"?page=2&api_key={query}&next=https://example.test/reset/{path_reset}"
                ),
                "headers": [
                    {"name": "Accept", "value": "application/json"},
                    {"name": "Authorization", "value": f"Bearer {req_hdr}"},
                    {"name": "Cookie", "value": f"sid={cookie}"},
                    {"name": "X-Custom", "value": f"https://example.test/invite/{path_invite}"},
                    {"name": f"X-Custom-{custom_field}", "value": "plain"},
                ],
                "queryString": [
                    {"name": "page", "value": "2"},
                    {"name": "api_key", "value": query},
                    {"name": "view", "value": f"https://example.test/reset/{path_reset}"},
                ],
                "postData": {
                    "mimeType": "application/json",
                    "text": json.dumps({
                        "order": 42,
                        "status": "ok",
                        "custom_unexpected": json_body,
                        "nested": {"note": f"https://example.test/users/{path_user}/items"},
                    }),
                },
                "customRequestField": {"secret": custom_status},
            },
            "response": {
                "status": 302,
                "statusText": f"OK {custom_status}",
                "headers": [
                    {"name": "Content-Type", "value": "text/html; charset=utf-8"},
                    {"name": "Set-Cookie", "value": f"sid={res_hdr}; HttpOnly"},
                    {"name": "Location", "value": f"https://example.test/callback?code={response_redirect}"},
                ],
                "content": {
                    "mimeType": f"text/html; marker={custom_status}",
                    "text": (
                        f'<p>Keep me</p><a href="https://example.test/reset/{path_reset}">x</a>'
                        f"<p>token={text_body}</p>"
                    ),
                },
                "redirectURL": f"https://example.test/callback?secret={response_redirect}",
            },
            "customEntryField": custom_status,
            "timings": {"wait": 4.0, "receive": 1.0},
        },
        {
            "startedDateTime": "2026-12-24T00:00:01.000Z",
            "time": 5.0,
            "request": {
                "method": "POST",
                "url": f"https://svc:{url_cred}@api.example.invalid/plain/items?page=3",
                "headers": [{"name": "Accept", "value": "text/plain"}],
                "postData": {
                    "mimeType": "application/x-www-form-urlencoded",
                    "text": f"note=hello&custom_field={form_body}&count=7",
                },
            },
            "response": {
                "status": 200,
                "statusText": "OK",
                "headers": [{"name": "Content-Type", "value": "application/json; charset=utf-8"}],
                "content": {
                    "mimeType": "application/json",
                    "text": json.dumps({"status": "accepted", "note": "keep me", "unexpected": json_body}),
                },
            },
            "timings": {"wait": 4.0, "receive": 1.0},
        },
        {
            "startedDateTime": "2026-12-24T00:00:02.000Z",
            "time": 3.0,
            "request": {
                "method": "GET",
                "url": "https://example.test/docs/start?page=2&sort=asc",
                "headers": [{"name": "Accept", "value": "application/json"}],
            },
            "response": {
                "status": 200,
                "statusText": "OK",
                "headers": [{"name": "Content-Type", "value": "text/plain"}],
                "content": {"mimeType": "text/plain", "text": "keep me"},
            },
            "timings": {"wait": 2.0, "receive": 1.0},
        },
    ]}}))
    before_privacy = digest(privacy_har)
    result = subprocess.run([CLI, "har", privacy_har], cwd=folder, capture_output=True, check=True, timeout=60)
    output = (result.stdout + result.stderr).decode()
    for secret in secrets:
        assert secret not in output, f"HAR secret leaked: {secret}"
    assert "S3cr3t" not in output
    privacy_report = json.loads(result.stdout)
    assert privacy_report["total_entries"] == privacy_report["matched_entries"] == 3
    shown = json.dumps(privacy_report)
    for plain in ["application/json", "docs/start", "page=2", "sort=asc", "OK", "text/plain"]:
        assert plain in shown, f"plain HAR value missing: {plain}"
    assert privacy_report["entries"][0]["status_text"] == "[REDACTED]"
    assert digest(privacy_har) == before_privacy
    print("HAR privacy passed with 14 synthetic secrets and plain values kept")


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
