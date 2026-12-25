"""A small Chrome DevTools Protocol client over a websocket (standard library only)."""
import base64, json, os, socket, struct, urllib.parse, urllib.request

class CDPError(OSError):
    pass

class Conn:
    """One websocket to a page target. Handles fragmented frames, pings and large messages."""

    def __init__(self, url, timeout=3):
        u = urllib.parse.urlparse(url)
        self.sock = socket.create_connection((u.hostname, u.port), timeout)
        self.buf = b""
        self.next_id = 0
        key = base64.b64encode(os.urandom(16)).decode()
        self.sock.sendall((f"GET {u.path} HTTP/1.1\r\nHost: {u.netloc}\r\nUpgrade: websocket\r\n"
                           f"Connection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n").encode())
        while b"\r\n\r\n" not in self.buf:
            self._fill()
        head, self.buf = self.buf.split(b"\r\n\r\n", 1)
        if b" 101 " not in head.split(b"\r\n", 1)[0]:
            raise CDPError("websocket upgrade refused: " + head.split(b"\r\n", 1)[0].decode(errors="replace"))

    def _fill(self):
        data = self.sock.recv(65536)
        if not data:
            raise CDPError("connection closed")
        self.buf += data

    def _recv(self, n):
        while len(self.buf) < n:
            self._fill()
        out, self.buf = self.buf[:n], self.buf[n:]
        return out

    def _send(self, opcode, payload):
        n = len(payload)
        head = bytes([0x80 | opcode])
        if n < 126:
            head += bytes([0x80 | n])
        elif n < 65536:
            head += bytes([0x80 | 126]) + struct.pack(">H", n)
        else:
            head += bytes([0x80 | 127]) + struct.pack(">Q", n)
        mask = os.urandom(4)
        self.sock.sendall(head + mask + bytes(b ^ mask[i % 4] for i, b in enumerate(payload)))

    def _message(self):
        """The next complete text message; answers pings, raises when the peer closes."""
        data = b""
        while True:
            b0, b1 = self._recv(2)
            n = b1 & 127
            if n == 126:
                n = struct.unpack(">H", self._recv(2))[0]
            elif n == 127:
                n = struct.unpack(">Q", self._recv(8))[0]
            payload = self._recv(n)
            op = b0 & 15
            if op == 8:
                raise CDPError("connection closed by the browser")
            if op == 9:
                self._send(10, payload)
            elif op in (0, 1):
                data += payload
                if b0 & 0x80:
                    return data

    def call(self, method, params=None):
        self.next_id += 1
        want = self.next_id
        self._send(1, json.dumps({"id": want, "method": method, "params": params or {}}).encode())
        while True:
            msg = json.loads(self._message())
            if msg.get("id") == want:
                if "error" in msg:
                    raise CDPError(msg["error"].get("message", "CDP error"))
                return msg.get("result", {})

    def eval(self, expression):
        r = self.call("Runtime.evaluate", {"expression": expression, "returnByValue": True})
        if "exceptionDetails" in r:
            raise CDPError("page script failed: " + r["exceptionDetails"].get("text", ""))
        return r.get("result", {}).get("value")

    def close(self):
        try:
            self.sock.close()
        except OSError:
            pass

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()

def list_tabs(port, timeout=2):
    with urllib.request.urlopen(f"http://127.0.0.1:{port}/json/list", timeout=timeout) as r:
        return json.load(r)
