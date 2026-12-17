"""Pass requests to the real child and change exactly one response."""
import base64
import json
import os
from pathlib import Path
import signal
import subprocess
import sys

root = Path(__file__).parent
mode = (root / "mode").read_text()
real = (root / "real").read_text()
child = subprocess.Popen([real, *sys.argv[1:]], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
pages = 0


def stop():
    child.stdin.close()
    child.wait(timeout=2)


def hit():
    (root / "hit").write_text(f"{mode} {os.getpid()}")


for line in sys.stdin.buffer:
    frame = json.loads(line)
    op = frame["body"]
    if "ReadPage" in op:
        pages += 1
        if mode == "second_exit" and pages == 2:
            stop()
            hit()
            sys.exit(76)
    child.stdin.write(line)
    child.stdin.flush()
    packet = child.stdout.readline()
    reply = json.loads(packet)
    body = reply["body"]
    if mode == "window" and "Opened" in body:
        body["Opened"][-1]["high"]["fixture_v1"] = 0
    elif mode == "anchor" and "Opened" in body:
        body["Opened"][-1]["previous_anchor"] = "0" * 64
    elif "Media" in body and mode.startswith("media_") and op["ReadMedia"]["offset"] > 0:
        chunk = body["Media"]["Chunk"]
        if mode in ("media_rejected", "media_missing", "media_exit"):
            if op["ReadMedia"]["offset"] != 65536:
                raise RuntimeError("expected the second media request")
            stop()
            hit()
            if mode == "media_exit":
                sys.exit(77)
            body["Media"] = "Rejected" if mode == "media_rejected" else "Missing"
            print(json.dumps(reply), flush=True)
            # Allow a faulty parent to complete Close without a second fault.
            close_line = sys.stdin.buffer.readline()
            if close_line:
                close = json.loads(close_line)
                if close["body"] != "Close":
                    raise RuntimeError("unexpected request after media status")
                close["body"] = "Closed"
                print(json.dumps(close))
            break
        if mode == "media_repeat":
            chunk["offset"] = 0
        elif mode == "media_skip":
            chunk["offset"] += 1
        elif mode == "media_early":
            chunk["eof"] = True
        elif mode == "media_block":
            chunk["bytes"] = base64.b64encode(b"x" * 65537).decode()
        elif mode == "media_total":
            chunk["total"] = 2097153
        else:
            raise RuntimeError("unknown media mode")
    elif "Page" in body and pages == 1 and mode != "second_exit" and not mode.startswith("media_"):
        page = body["Page"]
        if mode == "bad_next":
            page["next"]["fixture_v1"] = 3
        elif mode == "stale":
            page["next"]["fixture_v1"] = 1
        elif mode == "more":
            page["has_more"] = False
        elif mode == "empty":
            page["rows"] = []
        elif mode == "wrong_scope":
            page["scope"]["file"] = "other.db"
        elif mode == "high":
            page["rows"][0]["position"]["fixture_v1"] = 5
        elif mode == "order":
            page["rows"].reverse()
        elif mode == "short":
            page["rows"].pop()
            page["next"]["fixture_v1"] = 2
        elif mode == "page_limit":
            page["rows"] *= 33
        elif mode == "too_many":
            page["rows"].append(page["rows"][0])
        elif mode == "version":
            reply["version"] = 2
        elif mode == "id":
            reply["request_id"] += 1
        elif mode == "session":
            reply["session"] += 1
        elif mode == "oversize_field":
            page["rows"][0]["fields"]["wechat"]["user_name"] = "x" * 65537
        elif mode == "exact_frame":
            hit()
            sys.stdout.buffer.write(packet.rstrip(b"\n").ljust(1048576) + b"\n")
            sys.stdout.buffer.flush()
            continue
        elif mode not in ("timeout", "truncated", "oversize_frame"):
            raise RuntimeError("unknown test mode")
    else:
        sys.stdout.buffer.write(packet)
        sys.stdout.buffer.flush()
        if op == "Close":
            stop()
            sys.exit(child.returncode)
        continue
    stop()
    hit()
    if mode == "timeout":
        signal.pause()
    elif mode == "truncated":
        sys.stdout.buffer.write(packet[:-3])
    elif mode == "oversize_frame":
        sys.stdout.buffer.write(packet.rstrip(b"\n").ljust(1048577) + b"\n")
    else:
        print(json.dumps(reply))
    break
