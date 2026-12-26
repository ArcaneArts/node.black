"""Three real `nbk sync` and a real server behind one slow line, all on this computer. Nothing
listens in its network. Prints one line of JSON.

    python3 -I measure.py <nbk> <what> <MB/s> <ms> <mode>

what   film:<MB>            one puts a film in, and two get it
       many:<count>:<KB>    a folder with very many files comes to two at once, and one has it
mode   before               everything from the server, with --no-direct
       after                as it is
       all                  also the smallest files from others

Needs room for the film six times on this disk, or once on one that shares copies, as on a Mac.
"""
import base64, concurrent.futures, hashlib, hmac, json, os, re, shutil, signal, socket, struct, subprocess, sys, tempfile, time, urllib.request
nbk, what, rate, delay, mode = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4], sys.argv[5]
here = os.path.dirname(os.path.abspath(__file__))
place = tempfile.mkdtemp(prefix="nbk-direct-", dir=os.environ.get("NBK_MEASURE", here))
procs = []
def over(*_): raise SystemExit(f"no time left: {sys.argv[2:]}")
for one in (signal.SIGALRM, signal.SIGTERM): signal.signal(one, over)
def free():
    with socket.create_server(("127.0.0.1", 0)) as s: return s.getsockname()[1]
def post(at, path, body, key=None):
    ask = urllib.request.Request(at + path, json.dumps(body).encode(), {"content-type": "application/json"})
    if key: ask.add_header("authorization", "Bearer " + key)
    with urllib.request.urlopen(ask) as got: return json.load(got)
def digits(secret):
    key = base64.b32decode(secret + "=" * (-len(secret) % 8))
    mac = hmac.new(key, struct.pack(">Q", int(time.time()) // 30), hashlib.sha1).digest()
    at = mac[-1] & 15
    return "%06d" % ((struct.unpack(">I", mac[at:at + 4])[0] & 0x7fffffff) % 10**6)
def start(args, env=None, log="log"):
    out = open(os.path.join(place, log + ".log"), "w")
    p = subprocess.Popen(args, stdout=out, stderr=out, stdin=subprocess.PIPE, env={**os.environ, **(env or {})})
    procs.append(p); return p
try:
    real, slow = free(), free()
    start([nbk, "serve", "--listen", f"127.0.0.1:{real}", "--no-ssh", "--person", "Sam", "--folder", place + "/server"], log="serve")
    at, code = f"http://127.0.0.1:{real}", None
    while not code:
        time.sleep(0.05); found = re.search(r"/invite/(\S+)", open(place + "/serve.log").read()); code = found and found[1]
    new = post(at, "/auth/new_authenticator", {"code": code})
    came = post(at, "/auth/new_authenticator_answer", {"id": new["id"], "digits": digits(new["secret"].replace(" ", "")), "code": code, "app": "x"})
    line = subprocess.Popen([sys.executable, "-I", here + "/line.py", str(slow), str(real), rate, delay], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
    procs.append(line)
    def carried():
        line.stdin.write("\n"); line.stdin.flush(); return json.loads(line.stdout.readline())
    def computer(i, through, to="/Work"):
        name = "one two three".split()[i]
        folder = f"{place}/{name}"; os.makedirs(folder, exist_ok=True)
        key = post(at, "/auth/code", {"code": came["codes"][i], "app": name})["key"]
        env = {"NBK_KEY": key, "NBK_LOGINS": f"{place}/{name}.logins", "NBK_DIRECT_ALONE": "1"}
        args = [nbk, "sync", folder, to, "--server", f"http://127.0.0.1:{through}", "--computer", name, "--state", f"{place}/{name}.state"]
        if mode == "before": args.append("--no-direct")
        if mode == "all": env["NBK_DIRECT_FROM"] = "1"
        start(args, env, name); return folder
    def said(name, text): return text in open(f"{place}/{name}.log").read()
    def wait(is_so, most=900):
        began = time.monotonic()
        while not is_so():
            if time.monotonic() - began > most: raise SystemExit("it never came: " + open(place + "/two.log").read()[-600:])
            time.sleep(0.02)
    post(at, "/v1/create", {"in": "/", "name": "Work", "kind": "folder"}, came["key"])
    kind, *size = what.split(":"); size = [int(x) for x in size]
    out = {"what": what, "line": f"{rate} MB/s, {delay} ms", "mode": mode}
    if kind == "film":
        folders = [computer(i, slow) for i in range(3)]
        wait(lambda: all(said(n, "in step") for n in ("one", "two", "three")))
        if mode != "before": wait(lambda: all(said(n, "listens for it") for n in ("one", "two", "three")))
        before = carried(); began = time.monotonic()
        subprocess.run(["head", "-c", str(size[0] * 10**6), "/dev/urandom"], stdout=open(place + "/film", "wb"), check=True)
        os.rename(place + "/film", folders[0] + "/film.mp4"); began = time.monotonic()
        def there():
            try: return post(at, "/v1/get", {"ref": "/Work/film.mp4"}, came["key"])["bytes"] == size[0] * 10**6
            except urllib.error.HTTPError: return False
        while not there(): time.sleep(0.1)
        up = time.monotonic()
        left, done = {1, 2}, {}
        def look():
            for i in list(left):
                if os.path.exists(folders[i] + "/film.mp4"): done[i] = time.monotonic(); left.discard(i)
            return not left
        wait(look)
        out["up"] = round(up - began, 1)
        out["then"] = [round(done[i] - up, 1) for i in (1, 2)]
        for f in folders[1:]: assert subprocess.run(["cmp", folders[0] + "/film.mp4", f + "/film.mp4"]).returncode == 0
    else:
        count, kb = size
        # The first one keeps more in step than the others, and has everything already.
        def folder(above, name): return post(at, "/v1/create", {"in": above, "name": name, "kind": "folder"}, came["key"])["entry"]["ref"]
        many = folder(folder("/Work", "before"), "many")
        parts = [folder(many, str(n)) for n in range((count + 499) // 500)]
        def make(n): post(at, "/v1/create", {"in": parts[n // 500], "name": f"{n}.txt", "text": base64.b64encode(os.urandom(kb * 768)).decode()}, came["key"])
        with concurrent.futures.ThreadPoolExecutor(8) as some: list(some.map(make, range(count)))
        def count_in(folder): return sum(len(fs) for d, _, fs in os.walk(folder) if ".node.black" not in d)
        first = computer(0, real, "/Work")
        def there():
            time.sleep(0.5); return count_in(first) >= count
        wait(there, 1800)
        post(at, "/v1/create", {"in": "/Work", "name": "after", "kind": "folder"}, came["key"])
        folders = [computer(i, slow, "/Work/after") for i in (1, 2)]
        wait(lambda: all(said(n, "in step") for n in ("two", "three")))
        if mode != "before": wait(lambda: all(said(n, "listens for it") for n in ("one", "two", "three")))
        before = carried(); began = time.monotonic()
        post(at, "/v1/move", {"ref": "/Work/before/many", "to": "/Work/after"}, came["key"])
        ends = {}
        def look():
            for name in ("two", "three"):
                if name not in ends and count_in(f"{place}/{name}") >= count: ends[name] = time.monotonic()
            time.sleep(0.1 if count < 2000 else 0.5)
            return len(ends) == 2
        wait(look)
        out["took"] = [round(ends[n] - began, 1) for n in ("two", "three")]
        for f in folders: assert count_in(f) == count
    now = carried()
    out["down_mb"] = round((now["down"] - before["down"]) / 1e6); out["up_mb"] = round((now["up"] - before["up"]) / 1e6)
    print(json.dumps(out), flush=True)
finally:
    for p in procs: p.kill()
    for p in procs: p.wait()
    shutil.rmtree(place, ignore_errors=True)
