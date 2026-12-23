"""How steady a download is, and how steady it looks in the app.
   steady.py NAME SECONDS COMMAND...   With 0 seconds it downloads everything and checks it."""
import hashlib, http.cookiejar, json, os, re, statistics, subprocess, sys, tempfile, time, urllib.request

NAME, SECONDS, COMMAND = sys.argv[1], int(sys.argv[2]), sys.argv[3:]
PAGE = 'https://cdimage.debian.org/debian-cd/current/amd64/'
fetch = lambda url: urllib.request.urlopen(urllib.request.Request(url, headers={'User-Agent': 'curl/8'}), timeout=30).read()
name = re.findall(r'href="(debian-[\d.]+-amd64-DVD-1\.iso)\.torrent"', fetch(PAGE + 'bt-dvd/').decode())[-1]
torrent = fetch(f'{PAGE}bt-dvd/{name}.torrent')
wanted = next(line.split()[0] for line in fetch(PAGE + 'iso-dvd/SHA256SUMS').decode().splitlines() if line.endswith(name))
card = os.environ.get('CARD') or re.search(r'dev (\S+)', subprocess.check_output(['ip', 'route', 'show', 'default'], text=True))[1]
arrived = lambda: int(open(f'/sys/class/net/{card}/statistics/rx_bytes').read())


def spread(values):
    mean = statistics.mean(values)
    jumps = [abs(b - a) for a, b in zip(values, values[1:])]
    return f'{mean / 1e6:6.2f} MB/s, spread {statistics.pstdev(values) / mean * 100:4.1f} %, usual jump per second {statistics.mean(jumps) / mean * 100:4.1f} %, biggest {max(jumps) / mean * 100:4.0f} %'


with tempfile.TemporaryDirectory(dir=os.environ.get('RUNNER_TEMP')) as folder:
    env = {**os.environ, 'DATA_DIR': f'{folder}/data', 'DOWNLOAD_DIR': f'{folder}/files', 'PORT': '8899', 'HOST': '127.0.0.1'}
    engine = subprocess.Popen(COMMAND, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        web = urllib.request.build_opener(urllib.request.ProxyHandler({}), urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))

        def api(path, body=None, kind='application/json'):
            data = json.dumps(body).encode() if isinstance(body, dict) else body
            headers = {'X-Electromagnet': '1', 'Origin': 'http://127.0.0.1:8899', 'Content-Type': kind}
            return json.loads(web.open(urllib.request.Request('http://127.0.0.1:8899/api/' + path, data, headers), timeout=30).read())

        for _ in range(100):
            try:
                api('login', {'secret': json.load(open(f'{folder}/data/secret.json'))['token']})
                break
            except (OSError, ValueError, KeyError):
                time.sleep(.1)
        if os.environ.get('MAX_SEEDS'):
            api('settings', {'maxSeeds': True})
        api('torrents', torrent, 'application/x-bittorrent')
        begin, shown, real, peers, last = time.time(), [], [], [], arrived()
        t = {'progress': 0}
        while t['progress'] < 1 and time.time() - begin < (SECONDS or 900):
            time.sleep(1 - (time.time() - begin) % 1)
            t, now = api('torrents')['torrents'][0], arrived()
            shown.append(t['downloadSpeed']); real.append(now - last); peers.append(t['peers'])
            last = now
        # The first 15 seconds are for finding people, the last few for the leftovers.
        for what, values in (('shown', shown), ('real ', real)):
            print(f'{NAME:10} {what} {spread(values[15:-3] if len(values) > 40 else values)}')
        print(f"{NAME:10} {t['downloaded'] / 1e9:.2f} of {t['length'] / 1e9:.2f} GB in {time.time() - begin:.0f} s, up to {max(peers)} connected, "
              f"{t.get('seedsKnown')} seeds known, {t['status']}", flush=True)
        if SECONDS == 0:
            time.sleep(3)
            path = subprocess.check_output(['find', f'{folder}/files', '-name', name], text=True).strip()
            digest = hashlib.sha256()
            with open(path, 'rb') as file:
                while part := file.read(1 << 22):
                    digest.update(part)
            print(f'{NAME:10} {os.path.getsize(path):,} bytes, SHA-256', 'matches Debian’s' if digest.hexdigest() == wanted else 'IS WRONG', flush=True)
            sys.exit(digest.hexdigest() != wanted)
    finally:
        engine.kill()
        engine.wait()
