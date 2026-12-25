#!/usr/bin/env python3
"""Standalone live smoke test for 1music-core.

Verifies:
  1. Run 1 startup + /api/health
  2. 3-repo source sync, sandbox loading & health ranking
  3. Live search on kw / kg / tx / wy / mg / ytm
  4. Playback resolution + /api/player/queue + /api/stream/{token} HEAD & 206 Range
     with valid audio/* Content-Type and no X-Content-Type-Options: nosniff
  5. QR login start for wy and tx
  6. Run 2 fast cold restart (< 3.0s) WITH cached scripts in SQLite
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path
from typing import Any

# Direct opener that bypasses any HTTP_PROXY/ALL_PROXY env vars for 127.0.0.1 requests.
LOCAL_OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def http_request(
    url: str,
    *,
    method: str = "GET",
    json_body: Any | None = None,
    headers: dict[str, str] | None = None,
    timeout: float = 30.0,
) -> tuple[int, dict[str, str], bytes]:
    req_headers = dict(headers or {})
    data: bytes | None = None
    if json_body is not None:
        data = json.dumps(json_body).encode("utf-8")
        req_headers.setdefault("Content-Type", "application/json")
    req = urllib.request.Request(url, data=data, headers=req_headers, method=method)
    try:
        with LOCAL_OPENER.open(req, timeout=timeout) as resp:
            resp_headers = {k.lower(): v for k, v in resp.headers.items()}
            return resp.status, resp_headers, resp.read()
    except urllib.error.HTTPError as err:
        resp_headers = {k.lower(): v for k, v in err.headers.items()} if err.headers else {}
        body = err.read() if err.fp else b""
        return err.code, resp_headers, body


def http_json(
    url: str,
    *,
    method: str = "GET",
    json_body: Any | None = None,
    timeout: float = 30.0,
) -> tuple[int, Any]:
    status, _headers, body = http_request(
        url, method=method, json_body=json_body, timeout=timeout
    )
    try:
        parsed = json.loads(body.decode("utf-8")) if body else None
    except json.JSONDecodeError:
        parsed = body.decode("utf-8", errors="replace")
    return status, parsed


def tail_file(path: Path, lines: int = 30) -> str:
    if not path.exists():
        return ""
    content = path.read_text(encoding="utf-8", errors="replace").splitlines()
    return "\n".join(content[-lines:])


def start_core(
    binary: Path,
    data_dir: Path,
    download_dir: Path,
    ready_file: Path,
    log_path: Path,
    *,
    auto_sync: bool = True,
    startup_timeout: float = 15.0,
) -> tuple[subprocess.Popen[bytes], str, float]:
    if ready_file.exists():
        ready_file.unlink()
    cmd = [
        str(binary),
        "--host",
        "127.0.0.1",
        "--port",
        "0",
        "--openapi-port",
        "0",
        "--data-dir",
        str(data_dir),
        "--download-dir",
        str(download_dir),
        "--ready-file",
        str(ready_file),
    ]
    if not auto_sync:
        cmd.append("--no-auto-sync")

    log_file = log_path.open("wb")
    t0 = time.monotonic()
    proc = subprocess.Popen(
        cmd,
        stdout=subprocess.DEVNULL,
        stderr=log_file,
    )
    log_file.close()

    deadline = t0 + startup_timeout
    base_url = ""
    while time.monotonic() < deadline:
        if proc.poll() is not None:
            raise RuntimeError(
                f"1music-core exited prematurely (code={proc.returncode}):\n{tail_file(log_path)}"
            )
        if ready_file.exists():
            text = ready_file.read_text(encoding="utf-8", errors="replace").strip()
            if text.startswith("http://"):
                base_url = text.rstrip("/")
                break
        time.sleep(0.05)

    if not base_url:
        stop_core(proc)
        raise RuntimeError(
            f"Timed out waiting for ready_file {ready_file} after {startup_timeout}s:\n{tail_file(log_path)}"
        )

    # Confirm /api/health responds 200 OK
    health_ok = False
    while time.monotonic() < deadline:
        try:
            status, payload = http_json(f"{base_url}/api/health", timeout=2.0)
            if status == 200 and isinstance(payload, dict) and payload.get("ok") is True:
                health_ok = True
                break
        except Exception:
            pass
        time.sleep(0.05)

    elapsed = time.monotonic() - t0
    if not health_ok:
        stop_core(proc)
        raise RuntimeError(f"/api/health failed on {base_url}:\n{tail_file(log_path)}")
    return proc, base_url, elapsed


def stop_core(proc: subprocess.Popen[bytes] | None) -> None:
    if proc is None or proc.poll() is not None:
        return
    proc.terminate()
    try:
        proc.wait(timeout=5.0)
    except subprocess.TimeoutExpired:
        proc.kill()
        proc.wait(timeout=3.0)


def main() -> int:
    parser = argparse.ArgumentParser(description="Run live smoke tests against 1music-core")
    repo_root = Path(__file__).resolve().parent.parent
    parser.add_argument(
        "--bin",
        default=str(repo_root / "target" / "debug" / "1music-core"),
        help="Path to 1music-core binary (default: target/debug/1music-core)",
    )
    parser.add_argument(
        "--sync-timeout",
        type=float,
        default=120.0,
        help="Max seconds to wait for source sync & probe",
    )
    parser.add_argument(
        "--keep-tmp",
        action="store_true",
        help="Keep temporary data/log directory after run",
    )
    args = parser.parse_args()

    binary = Path(args.bin)
    if not binary.is_file():
        print(f"[FAIL] binary not found: {binary}", file=sys.stderr)
        print("       Run `cargo build --bin 1music-core` first.", file=sys.stderr)
        return 2

    tmp_dir = Path(tempfile.mkdtemp(prefix="1music-smoke-"))
    data_dir = tmp_dir / "data"
    download_dir = tmp_dir / "downloads"
    failures: list[str] = []
    proc: subprocess.Popen[bytes] | None = None

    def ok(msg: str) -> None:
        print(f"[PASS] {msg}")

    def fail(msg: str) -> None:
        print(f"[FAIL] {msg}", file=sys.stderr)
        failures.append(msg)

    try:
        # ------------------------------------------------------------------
        # 1. Run 1: Cold start + source sync & ranking
        # ------------------------------------------------------------------
        log1 = tmp_dir / "core_run1.log"
        proc, base_url, run1_elapsed = start_core(
            binary, data_dir, download_dir, tmp_dir / "ready1", log1, auto_sync=True
        )
        ok(f"Run 1 started & /api/health OK in {run1_elapsed:.2f}s ({base_url})")

        # Wait for initial auto-sync + probe to complete (or trigger sync if still idle)
        deadline = time.monotonic() + args.sync_timeout
        sources_payload: dict[str, Any] = {}
        triggered_manual = False
        while time.monotonic() < deadline:
            status, body = http_json(f"{base_url}/api/sources", timeout=10.0)
            if status == 200 and isinstance(body, dict):
                sources_payload = body
                snap = body.get("snapshot") or {}
                state = snap.get("state", "")
                total_scripts = int(snap.get("totalScripts") or 0)
                if state == "ready" and total_scripts > 0:
                    break
                if state == "idle" and not triggered_manual and (time.monotonic() + args.sync_timeout - deadline) > 3.0:
                    triggered_manual = True
                    http_json(f"{base_url}/api/sources/sync", method="POST", timeout=args.sync_timeout)
                    continue
            time.sleep(1.0)

        snap = sources_payload.get("snapshot") or {}
        source_list = sources_payload.get("sources") or []
        total_scripts = int(snap.get("totalScripts") or 0)
        healthy_sources = int(snap.get("healthySources") or 0)
        healthy_by_platform = snap.get("healthyByPlatform") or {}
        if total_scripts > 0:
            ok(
                f"Source sync loaded {total_scripts} scripts "
                f"(healthy={healthy_sources}, byPlatform={healthy_by_platform})"
            )
        else:
            fail(f"Source sync produced 0 scripts (snapshot={snap})")

        # Check ranking sanity: healthy sources should have positive score
        ranked_healthy = [s for s in source_list if s.get("healthyPlatforms")]
        if ranked_healthy:
            top = ranked_healthy[0]
            ok(
                f"Top ranked healthy source: {top.get('name')} "
                f"(avgScore={top.get('avgScore')}, platforms={top.get('healthyPlatforms')})"
            )
        else:
            fail("No healthy sources ranked after probe")

        # ------------------------------------------------------------------
        # 2. Live search on kw / kg / tx / wy / mg / ytm
        # ------------------------------------------------------------------
        search_results: dict[str, list[dict[str, Any]]] = {}
        search_targets = [
            ("kw", ["海阔天空", "周杰伦"], "local"),
            ("kg", ["海阔天空", "周杰伦"], "local"),
            ("tx", ["海阔天空", "周杰伦"], "local"),
            ("wy", ["海阔天空", "周杰伦"], "local"),
            ("mg", ["海阔天空", "周杰伦"], "local"),
            ("ytm", ["Jay Chou", "海阔天空"], "streaming"),
        ]
        for plat, queries, mode in search_targets:
            found: list[dict[str, Any]] = []
            for q in queries:
                qs = urllib.parse.urlencode(
                    {"q": q, "platform": plat, "mode": mode, "page": 1, "limit": 5}
                )
                status, body = http_json(f"{base_url}/api/search?{qs}", timeout=25.0)
                if status == 200 and isinstance(body, dict):
                    tracks = body.get("tracks") or []
                    if tracks:
                        found = tracks
                        break
            search_results[plat] = found
            if found:
                sample = found[0]
                ok(
                    f"Search [{plat}] returned {len(found)} tracks "
                    f"(e.g. {sample.get('singer')} - {sample.get('name')})"
                )
            else:
                fail(f"Search [{plat}] returned 0 tracks")

        # ------------------------------------------------------------------
        # 3. Playback + /api/player/queue + /api/stream/{token} HEAD & 206 Range
        # ------------------------------------------------------------------
        candidate_tracks: list[dict[str, Any]] = []
        for plat in ("kw", "tx", "wy", "kg", "mg"):
            candidate_tracks.extend(search_results.get(plat, [])[:2])

        played_snap: dict[str, Any] | None = None
        for track in candidate_tracks:
            status, body = http_json(
                f"{base_url}/api/player/play",
                method="POST",
                json_body={"track": track, "queue": candidate_tracks[:5]},
                timeout=45.0,
            )
            if (
                status == 200
                and isinstance(body, dict)
                and body.get("status") == "playing"
                and body.get("streamUrl")
            ):
                played_snap = body
                break

        if played_snap is None:
            fail("Playback failed for all searched candidate tracks")
        else:
            stream_url = str(played_snap["streamUrl"])
            ok(
                f"Playback resolved via {played_snap.get('resolvedSourceName')} "
                f"({played_snap.get('resolvedQuality')}) -> {stream_url}"
            )

            # Verify /api/player/queue
            q_status, q_body = http_json(f"{base_url}/api/player/queue", timeout=10.0)
            if (
                q_status == 200
                and isinstance(q_body, dict)
                and isinstance(q_body.get("queue"), list)
                and len(q_body["queue"]) >= 1
                and "queueIndex" in q_body
                and "playMode" in q_body
            ):
                ok(
                    f"GET /api/player/queue OK (len={len(q_body['queue'])}, "
                    f"idx={q_body['queueIndex']}, mode={q_body['playMode']})"
                )
            else:
                fail(f"GET /api/player/queue invalid response: status={q_status} body={q_body}")

            full_stream_url = f"{base_url}{stream_url}"

            # Verify HEAD /api/stream/{token}
            head_status, head_headers, head_body = http_request(
                full_stream_url, method="HEAD", timeout=25.0
            )
            head_ct = head_headers.get("content-type", "")
            head_nosniff = head_headers.get("x-content-type-options", "").lower()
            if head_status in (200, 206) and head_ct.lower().startswith("audio/") and head_nosniff != "nosniff" and len(head_body) == 0:
                ok(f"HEAD {stream_url} -> {head_status}, Content-Type={head_ct}, no nosniff")
            elif head_status in (403, 405, 501):
                # Some upstream CDNs reject HEAD while supporting GET Range; log as informational.
                print(f"[INFO] HEAD {stream_url} returned upstream HTTP {head_status} (checking GET Range)")
            else:
                fail(
                    f"HEAD {stream_url} failed: status={head_status}, ct={head_ct!r}, "
                    f"x-content-type-options={head_nosniff!r}, body_len={len(head_body)}"
                )

            # Verify GET /api/stream/{token} with Range: bytes=0-4095
            get_status, get_headers, get_body = http_request(
                full_stream_url,
                method="GET",
                headers={"Range": "bytes=0-4095"},
                timeout=30.0,
            )
            get_ct = get_headers.get("content-type", "")
            get_nosniff = get_headers.get("x-content-type-options", "").lower()
            get_cr = get_headers.get("content-range", "")
            body_prefix = get_body[:64].lstrip().lower()
            looks_html = body_prefix.startswith(b"<html") or body_prefix.startswith(b"<!doctype")

            if (
                get_status == 206
                and get_ct.lower().startswith("audio/")
                and get_nosniff != "nosniff"
                and len(get_body) > 0
                and not looks_html
            ):
                ok(
                    f"GET {stream_url} Range 0-4095 -> 206, Content-Type={get_ct}, "
                    f"Content-Range={get_cr}, bytes={len(get_body)}, no nosniff"
                )
            else:
                fail(
                    f"GET {stream_url} Range failed: status={get_status}, ct={get_ct!r}, "
                    f"content-range={get_cr!r}, x-content-type-options={get_nosniff!r}, "
                    f"bytes={len(get_body)}, looks_html={looks_html}"
                )

        # ------------------------------------------------------------------
        # 4. QR login start for wy & tx
        # ------------------------------------------------------------------
        for plat, extra in (("wy", {}), ("tx", {"channel": "qq"})):
            payload = {"platform": plat, **extra}
            status, body = http_json(
                f"{base_url}/api/streaming/accounts/qr/start",
                method="POST",
                json_body=payload,
                timeout=20.0,
            )
            if (
                status == 200
                and isinstance(body, dict)
                and body.get("sessionId")
                and str(body.get("qrImageDataUrl", "")).startswith("data:image/")
            ):
                ok(f"QR login start [{plat}] OK (sessionId={body['sessionId']})")
            else:
                fail(f"QR login start [{plat}] failed: status={status} body={body}")

        # Stop Run 1 cleanly before testing Run 2 cold restart
        stop_core(proc)
        proc = None

        # ------------------------------------------------------------------
        # 5. Run 2: Cold restart WITH cached scripts must be < 3.0s
        # ------------------------------------------------------------------
        log2 = tmp_dir / "core_run2.log"
        proc, base_url2, run2_elapsed = start_core(
            binary, data_dir, download_dir, tmp_dir / "ready2", log2, auto_sync=True
        )
        if run2_elapsed < 3.0:
            ok(f"Run 2 cold restart WITH cached scripts ready in {run2_elapsed:.2f}s (< 3.0s)")
        else:
            fail(f"Run 2 cold restart took {run2_elapsed:.2f}s (expected < 3.0s)")

        # Confirm cached scripts load asynchronously in the background
        bg_loaded = False
        bg_deadline = time.monotonic() + 25.0
        while time.monotonic() < bg_deadline:
            status, body = http_json(f"{base_url2}/api/sources", timeout=5.0)
            if status == 200 and isinstance(body, dict):
                snap2 = body.get("snapshot") or {}
                if int(snap2.get("totalScripts") or 0) > 0:
                    bg_loaded = True
                    ok(
                        f"Run 2 cached sandboxes loaded asynchronously "
                        f"(totalScripts={snap2.get('totalScripts')})"
                    )
                    break
            time.sleep(0.25)
        if not bg_loaded:
            fail("Run 2 failed to load cached scripts asynchronously within 25s")

    except Exception as exc:
        fail(f"Unexpected smoke test exception: {exc}")
    finally:
        stop_core(proc)
        if args.keep_tmp:
            print(f"[INFO] Kept temp directory: {tmp_dir}")
        else:
            shutil.rmtree(tmp_dir, ignore_errors=True)

    print("")
    if failures:
        print(f"SMOKE TEST FAILED ({len(failures)} failure(s)):", file=sys.stderr)
        for item in failures:
            print(f"  - {item}", file=sys.stderr)
        return 1

    print("ALL LIVE SMOKE CHECKS PASSED!")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
