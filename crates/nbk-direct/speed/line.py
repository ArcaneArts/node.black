"""A slow line to a server, shared by everybody: `line.py <listen port> <server port> <MB/s> <ms>`.
Prints how many bytes went down and up whenever it gets a line on stdin."""
import socket, sys, threading, time, json, collections

listen, there, rate, delay = int(sys.argv[1]), int(sys.argv[2]), float(sys.argv[3]) * 1e6, float(sys.argv[4]) / 1000
total = {"down": 0, "up": 0}

class Pace:
    """One direction of the line."""
    def __init__(self):
        self.lock, self.free = threading.Lock(), 0.0
    def take(self, count):
        with self.lock:
            now = time.monotonic()
            self.free = max(self.free, now) + count / rate
            return self.free

paces = {"down": Pace(), "up": Pace()}

def carry(a, b, way):
    queue, more = collections.deque(), threading.Condition()
    def send():
        while True:
            with more:
                while not queue:
                    more.wait()
                at, data = queue.popleft()
                more.notify_all()
            wait = at - time.monotonic()
            if wait > 0: time.sleep(wait)
            try:
                if not data: b.shutdown(socket.SHUT_WR); return
                b.sendall(data)
            except OSError: return
    threading.Thread(target=send, daemon=True).start()
    while True:
        try: data = a.recv(1 << 16)
        except OSError: data = b""
        at = paces[way].take(len(data)) + delay / 2
        total[way] += len(data)
        with more:
            while len(queue) > 64: more.wait()
            queue.append((at, data)); more.notify_all()
        if not data: return

door = socket.create_server(("127.0.0.1", listen), backlog=128)
def serve():
    while True:
        here, _ = door.accept()
        try: far = socket.create_connection(("127.0.0.1", there))
        except OSError: here.close(); continue
        for one in (here, far): one.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        threading.Thread(target=carry, args=(here, far, "up"), daemon=True).start()
        threading.Thread(target=carry, args=(far, here, "down"), daemon=True).start()
threading.Thread(target=serve, daemon=True).start()
for _ in sys.stdin:
    print(json.dumps(total), flush=True)
