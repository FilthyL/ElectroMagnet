"""How long the first searches after a fresh start take, with their pictures.
   search.py NAME PORT COMMAND..."""
import concurrent.futures, http.cookiejar, json, os, subprocess, sys, tempfile, time, urllib.parse, urllib.request

NAME, PORT, COMMAND = sys.argv[1], sys.argv[2], sys.argv[3:]

with tempfile.TemporaryDirectory() as folder:
    env = {**os.environ, 'DATA_DIR': f'{folder}/data', 'DOWNLOAD_DIR': f'{folder}/files', 'PORT': PORT, 'HOST': '127.0.0.1'}
    log = open(f'{folder}/log', 'w+')
    engine = subprocess.Popen(COMMAND, env=env, stdout=log, stderr=log)
    try:
        web = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))

        def api(path, body=None):
            headers = {'X-Electromagnet': '1', 'Content-Type': 'application/json'}
            data = json.dumps(body).encode() if body is not None else None
            return web.open(urllib.request.Request(f'http://127.0.0.1:{PORT}/api/{path}', data, headers), timeout=40).read()

        for _ in range(100):
            try:
                api('login', {'secret': json.load(open(f'{folder}/data/secret.json'))['token']})
                break
            except (OSError, ValueError, KeyError):
                time.sleep(.1)

        def picture(item):
            begin = time.time()
            try:
                api('search/cover?' + urllib.parse.urlencode({'id': item['id']}))
            except OSError:
                pass
            return time.time() - begin

        for words in ('nosferatu', 'charlie chaplin'):
            begin = time.time()
            try:
                found = json.loads(api('search?' + urllib.parse.urlencode({'q': words, 'kind': 'all'})))['results']
            except OSError as e:
                print(f'{NAME:4} {words:16} {e}')
                continue
            listed, begin = time.time() - begin, time.time()
            with concurrent.futures.ThreadPoolExecutor(6) as pool:
                times = sorted(pool.map(picture, found[:18]))
            print(f'{NAME:4} {words:16} list {listed:5.2f} s, pictures {time.time() - begin:5.2f} s, slowest three {" ".join(f"{t:.2f}" for t in times[-3:])}', flush=True)
    finally:
        engine.kill()
        engine.wait()
    log.seek(0)
    print(''.join(line for line in log if 'slow' in line), end='')
