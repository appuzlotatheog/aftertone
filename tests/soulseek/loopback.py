#!/usr/bin/env python3
"""Exercise the actual Nicotine+ adapter against controlled loopback endpoints.

This test never reads a user's configuration or connects to the public network.
"""

from contextlib import ExitStack, closing
import json
import os
from pathlib import Path
import socket
import struct
import subprocess
import sys
import tempfile
import time
import zlib


ROOT = Path(__file__).resolve().parents[2]


def u32(*values):
    return struct.pack("<" + "I" * len(values), *values)


def name(value):
    data = value.encode()
    return u32(len(data)) + data


def frame(code, payload=b""):
    return u32(4 + len(payload), code) + payload


def read(sock, size):
    data = bytearray()
    while len(data) < size:
        chunk = sock.recv(size - len(data))
        if not chunk:
            raise EOFError("Loopback socket closed")
        data.extend(chunk)
    return bytes(data)


def receive(sock, code):
    for _ in range(60):
        length, opcode = struct.unpack("<II", read(sock, 8))
        payload = read(sock, length - 4)
        if opcode == code:
            return payload
    raise AssertionError(f"Message {code} was not observed")


def peer_init(sock, kind):
    body = b"\x01" + name("AftertoneTestPeer") + name(kind) + u32(0)
    sock.sendall(u32(len(body)) + body)


class Bridge:
    def __init__(self, root, downloads, source):
        self.serial = 0
        self.process = subprocess.Popen([
            sys.executable, "-I", "-B", "-u", str(ROOT / "companion/soulseek/worker.py"),
            str(source), str(root), str(downloads),
        ], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf8")
        self.receive()

    def receive(self):
        reply = json.loads(self.process.stdout.readline())
        assert (reply["v"], reply["id"]) == (1, self.serial), reply
        assert reply["error"] is None, reply
        return reply["data"]

    def send(self, op, **body):
        self.serial += 1
        self.process.stdin.write(json.dumps({"v": 1, "id": self.serial, "op": op, "body": body}) + "\n")
        self.process.stdin.flush()
        return self.receive()

    def until(self, action, condition, timeout=8):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            value = action()
            if condition(value):
                return value
            time.sleep(0.1)
        raise AssertionError(value)

    def close(self):
        if self.process.poll() is None:
            try:
                self.send("shutdown")
                assert self.process.wait(timeout=7) == 0
            finally:
                if self.process.poll() is None:
                    self.process.kill()
                    self.process.wait()


def test():
    source = Path(os.environ.get("AFTERTONE_NICOTINE_SOURCE", ROOT.parent / "nicotine-plus")).resolve()
    asset = ROOT / "fixtures/audio/pale-current.flac"
    data = asset.read_bytes()
    virtual_path = "AftertoneTest\\Controlled\\Pale Current.flac"
    with ExitStack() as stack:
        base = Path(stack.enter_context(tempfile.TemporaryDirectory(prefix="aftertone-slsk-loopback-")))
        root, downloads = base / "nicotine", base / "managed"
        root.mkdir()
        downloads.mkdir()
        listener = stack.enter_context(closing(socket.create_server(("127.0.0.1", 0))))
        listener.settimeout(8)
        with socket.create_server(("127.0.0.1", 0)) as probe:
            peer_port = probe.getsockname()[1]
        config = root / "nicotine.conf"
        config.write_text(
            f"[server]\nserver = ('127.0.0.1', {listener.getsockname()[1]})\nportrange = ({peer_port}, {peer_port})\nupnp = False\ninterface = lo\n"
            "[logging]\ndebug_file_output = False\n"
            f"[transfers]\ndownloaddir = {downloads}\n", encoding="utf8",
        )
        worker = Bridge(root, downloads, source)
        stack.callback(worker.close)
        assert worker.send("snapshot")["state"] == "disconnected"
        worker.send("connect", username="AftertoneTestListener", password="loopback-test-only")
        server = stack.enter_context(closing(listener.accept()[0]))
        server.settimeout(8)
        assert name("AftertoneTestListener") in receive(server, 1)
        server.sendall(frame(1, b"\x01" + name("Controlled test server") + socket.inet_aton("127.0.0.1")[::-1] + name("") + b"\x00"))
        worker.until(lambda: worker.send("snapshot"), lambda status: status["state"] == "connected")
        assert "loopback-test-only" not in config.read_text(encoding="utf8")
        worker.send("search", query="Pale Current")
        token = struct.unpack("<I", receive(server, 26)[:4])[0]
        peer = stack.enter_context(closing(socket.create_connection(("127.0.0.1", peer_port), timeout=8)))
        peer_init(peer, "P")
        file = b"\x01" + name(virtual_path) + struct.pack("<Q", len(data)) + name("") + u32(3, 1, 8, 4, 44100, 5, 16)
        response = name("AftertoneTestPeer") + u32(token, 1) + file + b"\x01" + u32(40000, 0, 0, 0)
        peer.sendall(frame(9, zlib.compress(response)))
        status = worker.until(lambda: worker.send("snapshot"), lambda status: status["total"] == 1)
        result = status["results"][0]
        assert result["peer"] == "AftertoneTestPeer" and result["size"] == len(data)
        assert result["rate"] == 44100 and result["depth"] == 16 and result["duration"] == 8
        peer_listener = stack.enter_context(closing(socket.create_server(("127.0.0.1", 0))))
        peer_listener.settimeout(8)
        worker.send("download", id=result["id"], authorized=True, managed_budget=len(data) * 2)
        assert name("AftertoneTestPeer") in receive(server, 3)
        server.sendall(frame(3, name("AftertoneTestPeer") + socket.inet_aton("127.0.0.1")[::-1]
                             + u32(peer_listener.getsockname()[1], 0) + b"\x00\x00"))
        peer = stack.enter_context(closing(peer_listener.accept()[0]))
        peer.settimeout(8)
        size = struct.unpack("<I", read(peer, 4))[0]
        assert read(peer, size)[0] == 1
        assert name(virtual_path) in receive(peer, 43)
        peer.sendall(frame(40, u32(1, 51) + name(virtual_path) + struct.pack("<Q", len(data))))
        assert receive(peer, 41)[4] == 1
        transfer = stack.enter_context(closing(socket.create_connection(("127.0.0.1", peer_port), timeout=8)))
        peer_init(transfer, "F")
        transfer.sendall(u32(51))
        assert struct.unpack("<Q", read(transfer, 8))[0] == 0
        middle = len(data) // 2
        transfer.sendall(data[:middle])
        worker.until(lambda: worker.send("snapshot"),
                     lambda status: any(0 < row["bytes"] < len(data) for row in status["transfers"]))
        transfer.sendall(data[middle:])
        completed = worker.until(lambda: worker.send("completed"), bool)[0]
        assert completed["id"] == result["id"]
        assert Path(completed["path"]).read_bytes() == data
        worker.send("cancel_search")
        assert worker.send("snapshot")["total"] == 0
        worker.send("disconnect")
        print("Controlled protocol loopback: login, search, incremental peer result, download progress, and byte-identical completion passed.")


if __name__ == "__main__":
    test()
