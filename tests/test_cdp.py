import base64, hashlib, json, socket, struct, threading, time, unittest
from hintslib import cdp

GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"

def frame(opcode, payload, fin=True):
    n = len(payload)
    head = bytes([(0x80 if fin else 0) | opcode])
    head += bytes([n]) if n < 126 else bytes([126]) + struct.pack(">H", n) if n < 65536 else bytes([127]) + struct.pack(">Q", n)
    return head + payload

class FakeBrowser(threading.Thread):
    """Speaks just enough websocket: upgrade, then answers each request depending on its method."""
    def __init__(self):
        super().__init__(daemon=True)
        self.srv = socket.socket()
        self.srv.bind(("127.0.0.1", 0))
        self.srv.listen(1)
        self.port = self.srv.getsockname()[1]
        self.pongs = []
        self.start()

    def read(self, c, n):
        data = b""
        while len(data) < n:
            chunk = c.recv(n - len(data))
            if not chunk:
                raise EOFError
            data += chunk
        return data

    def request(self, c):
        b0, b1 = self.read(c, 2)
        n = b1 & 127
        if n == 126:
            n = struct.unpack(">H", self.read(c, 2))[0]
        elif n == 127:
            n = struct.unpack(">Q", self.read(c, 8))[0]
        mask = self.read(c, 4)
        data = bytes(b ^ mask[i % 4] for i, b in enumerate(self.read(c, n)))
        return b0 & 15, data

    def run(self):
        c, _ = self.srv.accept()
        req = b""
        while b"\r\n\r\n" not in req:
            req += c.recv(4096)
        key = [l.split(b": ")[1] for l in req.split(b"\r\n") if l.lower().startswith(b"sec-websocket-key")][0].decode()
        accept = base64.b64encode(hashlib.sha1((key + GUID).encode()).digest()).decode()
        c.sendall(f"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n".encode())
        try:
            while True:
                op, data = self.request(c)
                if op == 10:
                    self.pongs.append(data)
                    continue
                if op == 8:
                    return
                msg = json.loads(data)
                method = msg["method"]
                if method == "big":      # 70 KB answer split in two fragments, after a ping
                    c.sendall(frame(9, b"hi"))
                    body = json.dumps({"id": msg["id"], "result": {"x": "a" * 70000}}).encode()
                    c.sendall(frame(1, body[:30000], fin=False) + frame(0, body[30000:]))
                elif method == "fail":
                    c.sendall(frame(1, json.dumps({"id": msg["id"], "error": {"message": "nope"}}).encode()))
                elif method == "event_first":  # an unrelated event arrives before the answer
                    c.sendall(frame(1, json.dumps({"method": "Page.loaded"}).encode()))
                    c.sendall(frame(1, json.dumps({"id": msg["id"], "result": {"ok": 1}}).encode()))
                elif method == "close":
                    c.sendall(frame(8, b""))
                else:                    # echo the params back, also for requests over 64 KB
                    c.sendall(frame(1, json.dumps({"id": msg["id"], "result": msg["params"]}).encode()))
        except (EOFError, OSError):
            pass
        finally:
            c.close()
            self.srv.close()

class ConnTest(unittest.TestCase):
    def setUp(self):
        self.b = FakeBrowser()
        self.conn = cdp.Conn(f"ws://127.0.0.1:{self.b.port}/devtools/page/X")

    def tearDown(self):
        self.conn.close()

    def test_round_trip_and_large_request(self):
        self.assertEqual(self.conn.call("echo", {"a": 1}), {"a": 1})
        big = {"s": "é" * 40000}  # over 64 KB on the wire, so the 8-byte length form is used
        self.assertEqual(self.conn.call("echo", big), big)

    def test_fragmented_large_response_and_ping(self):
        self.assertEqual(len(self.conn.call("big")["x"]), 70000)
        for _ in range(50):  # the server reads the pong on its own thread
            if self.b.pongs:
                break
            time.sleep(0.02)
        self.assertEqual(self.b.pongs, [b"hi"])

    def test_skips_events_before_the_answer(self):
        self.assertEqual(self.conn.call("event_first"), {"ok": 1})

    def test_error_and_close(self):
        with self.assertRaisesRegex(cdp.CDPError, "nope"):
            self.conn.call("fail")
        with self.assertRaises(cdp.CDPError):
            self.conn.call("close")

class RefusedTest(unittest.TestCase):
    def test_nothing_listening(self):
        s = socket.socket()
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
        s.close()
        with self.assertRaises(OSError):
            cdp.Conn(f"ws://127.0.0.1:{port}/x", timeout=1)

if __name__ == "__main__":
    unittest.main()
