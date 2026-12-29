"""A stand-in for Home Assistant behind https, for the tests in
src/win/wss.rs. Python and openssl, nothing else.

    python dev/wss-test-server.py <an empty folder for its certificate>

It prints its port. Then, in another terminal (Git Bash):

    NIMBLEBAR_TEST_WSS=<port> cargo test wss -- --ignored

The certificate is made for this run, for the name localhost, and is never
installed anywhere: the tests check that it is refused, and accept it only by
a flag that exists in tests alone. It takes the token "good" and listens on
this PC only.
"""

import base64
import hashlib
import json
import select
import socket
import ssl
import struct
import subprocess
import sys
import threading
import time
from pathlib import Path


def certificate(folder):
    key, cert = folder / "key.pem", folder / "cert.pem"
    subprocess.run(
        ["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2",
         "-keyout", str(key), "-out", str(cert), "-subj", "/CN=localhost",
         "-addext", "subjectAltName=DNS:localhost"],
        check=True, capture_output=True)
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(cert, key)
    return context


class Gone(Exception):
    pass


class Socket:
    def __init__(self, s):
        self.s = s

    def exactly(self, n):
        out = b""
        while len(out) < n:
            part = self.s.recv(n - len(out))
            if not part:
                raise Gone
            out += part
        return out

    def frame(self):
        first, second = self.exactly(2)
        n = second & 0x7F
        if n == 126:
            n = struct.unpack(">H", self.exactly(2))[0]
        elif n == 127:
            n = struct.unpack(">Q", self.exactly(8))[0]
        assert second & 0x80, "a client must mask what it sends"
        mask = self.exactly(4)
        return first & 0x0F, bytes(b ^ mask[i % 4] for i, b in enumerate(self.exactly(n)))

    def hear(self):
        op, data = self.frame()
        if op == 8:
            raise Gone
        return data.decode() if op == 1 else self.hear()

    def say(self, text, pieces=1):
        """One message, in as many fragments as asked, a ping between them."""
        data = text.encode()
        step = -(-len(data) // pieces)
        parts = [data[i:i + step] for i in range(0, len(data), step)]
        for i, part in enumerate(parts):
            self.send((0x80 if i == len(parts) - 1 else 0) | (1 if i == 0 else 0), part)
            if i == 0 and len(parts) > 1:
                self.send(0x89, b"hello")

    def send(self, first, data):
        n = len(data)
        size = bytes([n]) if n < 126 else b"\x7e" + struct.pack(">H", n) if n < 65536 else b"\x7f" + struct.pack(">Q", n)
        self.s.sendall(bytes([first]) + size + data)


def serve(raw, context):
    try:
        s = context.wrap_socket(raw, server_side=True)
    except (ssl.SSLError, OSError):
        return  # the certificate was refused, as it should be
    head = b""
    while not head.endswith(b"\r\n\r\n"):
        part = s.recv(1)
        if not part:
            return
        head += part
    lines = head.decode().split("\r\n")
    if lines[0].split()[1] != "/api/websocket":
        s.sendall(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
        return
    key = next(l.split(":", 1)[1].strip() for l in lines if l.lower().startswith("sec-websocket-key:"))
    accept = base64.b64encode(hashlib.sha1((key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode()).digest()).decode()
    s.sendall(f"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n".encode())
    try:
        talk(Socket(s))
    except (Gone, OSError):
        pass
    finally:
        s.close()


def talk(w):
    def tell(**m):
        w.say(json.dumps(m))

    tell(type="auth_required", ha_version="test")
    first = w.hear()
    if first.startswith("quiet "):
        end, frames = time.monotonic() + float(first.split()[1]), 0
        while (left := end - time.monotonic()) > 0:
            if select.select([w.s], [], [], left)[0]:
                print("while quiet:", w.frame(), flush=True)
                frames += 1
        w.say(f"frames while quiet: {frames}")
        return
    if json.loads(first)["access_token"] != "good":
        tell(type="auth_invalid", message="Invalid access token or password")
        return
    tell(type="auth_ok", ha_version="test")
    last, watch = 0, None

    def state(s):
        tell(id=watch, type="event", event={"c": {"light.desk": {"+": {"s": s}}}})

    while True:
        m = json.loads(w.hear())
        assert m["id"] > last, "ids must go up"
        last = m["id"]
        if m["type"] == "get_states":
            all_ = [{"entity_id": f"light.n{i}", "attributes": {"friendly_name": f"Ünit {i}"}} for i in range(5000)]
            w.say(json.dumps({"id": last, "type": "result", "success": True, "result": all_}, ensure_ascii=False), pieces=7)
        elif m["type"] == "subscribe_entities":
            watch = last
            tell(id=last, type="result", success=True, result=None)
            tell(id=last, type="event", event={"a": {"light.desk": {"s": "off", "a": {}}}})
        elif m["type"] == "ping":
            tell(id=last, type="pong")
            state("pinged")
        elif m["type"] == "call_service":
            if m["service"] == "drop":
                return
            tell(id=last, type="result", success=True, result=None)
            state("on")


def main():
    context = certificate(Path(sys.argv[1]))
    # Both of this PC's own addresses: "localhost" is tried as ::1 first.
    first = socket.create_server(("127.0.0.1", 0))
    port = first.getsockname()[1]
    second = socket.create_server(("::1", port), family=socket.AF_INET6)
    print(port, flush=True)
    while True:
        for listener in select.select([first, second], [], [])[0]:
            raw, _ = listener.accept()
            threading.Thread(target=serve, args=(raw, context), daemon=True).start()


main()
