"""Downloads a few legal, popular torrents with one engine and prints how fast it went.
   race.py NAME COMMAND...   (the engine's settings come from the environment)"""
import concurrent.futures, http.cookiejar, json, os, re, subprocess, sys, tempfile, time, urllib.parse, urllib.request

NAME, COMMAND = sys.argv[1], sys.argv[2:]
SECONDS = 45


def fetch(url):
    return urllib.request.urlopen(urllib.request.Request(url, headers={'User-Agent': 'curl/8'}), timeout=30).read()


def archive(*names):
    """The Internet Archive is sometimes too busy for one item or another."""
    for attempt in range(6):
        name = names[attempt % len(names)]
        try:
            return fetch(f'https://archive.org/download/{name}/{name}_archive.torrent')
        except OSError as e:
            print(f'      ({name}: {e})')
            time.sleep(10)
    raise OSError('the Internet Archive is too busy')


def newest(page, pattern):
    return re.findall(pattern, fetch(page).decode())[-1]


debian = 'https://cdimage.debian.org/debian-cd/current/amd64/bt-dvd/'
ubuntu = 'https://releases.ubuntu.com/24.04/'
torrents = {
    'Debian (people)': lambda: fetch(debian + newest(debian, r'href="(debian-[\d.]+-amd64-DVD-1\.iso\.torrent)"')),
    'Ubuntu (people)': lambda: fetch(ubuntu + newest(ubuntu, r'href="(ubuntu-[\d.]+-desktop-amd64\.iso\.torrent)"')),
    'Archive film (web)': lambda: archive('BigBuckBunny_124', 'night_of_the_living_dead', 'Nosferatu_1922'),
    'Sintel (magnet)': lambda: 'magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10&dn=Sintel&tr=udp%3A%2F%2Ftracker.opentrackr.org%3A1337',
    'Big Buck Bunny (bare magnet)': lambda: 'magnet:?xt=urn:btih:dd8255ecdc7ca55fb0bbf81323d87062db1f6d1c',
}


def searches(api, web):
    """How long results take, and then the first pictures, six at a time as a phone does."""
    for words in ('nosferatu', 'charlie chaplin', 'jazz', 'sherlock holmes'):
        begin = time.time()
        try:
            found = api('search?' + urllib.parse.urlencode({'q': words, 'kind': 'all'}))['results']
        except OSError as e:
            print(f'{NAME:5} search {words:23} failed: {e}')
            continue
        listed, begin = time.time() - begin, time.time()

        def picture(item):
            try:
                return len(web.open('http://127.0.0.1:8899/api/search/cover?' + urllib.parse.urlencode({'id': item['id']}), timeout=30).read()) > 0
            except OSError:
                return False
        with concurrent.futures.ThreadPoolExecutor(6) as pool:
            shown = sum(pool.map(picture, found[:18]))
        print(f'{NAME:5} search {words:23} {len(found)} results in {listed:.2f} s, {shown} pictures in {time.time() - begin:.2f} s', flush=True)


for label, get in {'Search': lambda: None, **torrents}.items():
    try:
        what = get()
    except Exception as e:
        print(f'{NAME:5} {label:30} no torrent: {e}')
        continue
    with tempfile.TemporaryDirectory() as folder:
        env = {**os.environ, 'DATA_DIR': f'{folder}/data', 'DOWNLOAD_DIR': f'{folder}/files', 'PORT': '8899', 'HOST': '127.0.0.1'}
        log = open(f'{folder}/log', 'w+')
        engine = subprocess.Popen(COMMAND, env=env, stdout=log, stderr=log)
        try:
            web = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))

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
            if what is None:
                searches(api, web)
                continue
            begin = time.time()
            api('torrents', {'magnet': what}) if isinstance(what, str) else api('torrents', what, 'application/x-bittorrent')
            first = done = None
            at, top, met = {}, 0, 0
            while time.time() - begin < SECONDS:
                t = api('torrents')['torrents'][0]
                now, have = time.time() - begin, t['downloaded']
                first = first or (have and now)
                top, met = max(top, t['downloadSpeed']), max(met, t['peers'])
                for mark in (10, 20, 45):
                    if now >= mark - .6:
                        at.setdefault(mark, have)
                if t['progress'] >= 1:
                    done = now
                    break
                time.sleep(.5)
            mb = lambda n: f'{n / 1e6:.0f} MB'
            print(f"{NAME:5} {label:30} first data {first and round(first, 1)} s, after 10 s {mb(at.get(10, have))}, 20 s {mb(at.get(20, have))}, "
                  f"end {mb(have)}, top {top / 1e6:.0f} MB/s, at most {met} peers, "
                  f"{t.get('seedsKnown')} seeds and {t.get('leechersKnown')} leechers known, {t['status']}" + (f', finished in {done:.1f} s' if done else ''), flush=True)
        except Exception as e:
            log.seek(0)
            print(f'{NAME:5} {label:30} failed: {e}\n{log.read()[-800:]}')
        finally:
            engine.kill()
            engine.wait()
